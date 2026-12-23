"""Build the synthetic timezone sample pack and its brute-force vectors.

The zone cells are laid out like the published `timezone_cells` table: each zone
compacted on its own, from resolution 1 to 8, with overlaps kept. The pack comes from
``thereabouts._core.write_pack``; the answers come from the rows here, by looking up a
point's cell and every ancestor of it, independently of the Rust index.
Run: ``uv run python -m tests.tools.build_timezone_sample``.
"""

import argparse
import json
import random
import shutil
import tempfile
from pathlib import Path
from typing import Any

import h3
import pyarrow as pa

from tests.tools.build_nearest_sample import table
from thereabouts import _core

ROOT = Path(__file__).resolve().parents[2]
Row = dict[str, Any]
RESOLUTION = 8
OUTSIDE = (-60.0, 100.0)
PLACES = {
    "land": (48.8566, 2.3522),
    "open-water": (0.0, -30.0),
    "border-west": (47.59, 7.55),
    "border-east": (47.59, 7.62),
    "overlap": (43.8256, 87.6168),
    "overlap-outside-the-inner-zone": (43.0, 90.0),
    "pentagon": h3.cell_to_latlng(h3.get_pentagons(3)[4]),
    "north-pole": (90.0, 0.0),
    "antimeridian-east": (-17.0, 180.0),
    "antimeridian-west": (-17.0, -180.0),
    "no-zone": OUTSIDE,
}


def zones() -> dict[str, set[str]]:
    """Zone name to its own compacted cells; zones may overlap."""

    def around(name: str, resolution: int, rings: int = 0) -> set[str]:
        cell = h3.latlng_to_cell(*PLACES[name], resolution)
        return set(h3.grid_disk(cell, rings))

    border = {
        child
        for cell in around("border-west", 5, 1)
        for child in h3.cell_to_children(cell, RESOLUTION)
    }
    west = {cell for cell in border if h3.cell_to_latlng(cell)[1] < 7.585}
    return {
        "Europe/Paris": around("land", 4, 1) | set(h3.compact_cells(west)),
        "Europe/Zurich": set(h3.compact_cells(border - west)),
        "Etc/GMT+2": around("open-water", 1),
        "Asia/Shanghai": around("overlap", 2),
        # A finer zone inside a coarser one: the reader must see both.
        "Asia/Urumqi": around("overlap", 5, 1),
        "Etc/GMT-3": around("pentagon", 3),
        "Etc/UTC": around("north-pole", 3, 1),
        "Pacific/Fiji": around("antimeridian-east", 4, 1),
    }


def brute(cells: dict[str, set[str]], lat: float, lon: float) -> Row:
    cell = h3.latlng_to_cell(lat, lon, RESOLUTION)
    path = {h3.cell_to_parent(cell, r) for r in range(RESOLUTION + 1)}
    found = sorted(name for name, stored in cells.items() if path & stored)
    status = {0: "not_found", 1: "matched"}.get(len(found), "ambiguous")
    return {
        "status": status,
        "timezone": found[0] if len(found) == 1 else None,
        "timezones": found,
        "origin": {"lat": lat, "lon": lon},
    }


def cases(cells: dict[str, set[str]]) -> list[Row]:
    points = dict(PLACES)
    chosen = random.Random(20261223)
    for name, stored in cells.items():
        for number in range(12):
            lat, lon = h3.cell_to_latlng(chosen.choice(sorted(stored)))
            points[f"{name}-{number:02d}"] = (
                round(max(-90.0, min(90.0, lat + chosen.uniform(-0.3, 0.3))), 6),
                round((lon + chosen.uniform(-0.3, 0.3) + 180.0) % 360.0 - 180.0, 6),
            )
    result = [
        {
            "id": name,
            "request": {"lat": lat, "lon": lon},
            "result": brute(cells, lat, lon),
        }
        for name, (lat, lon) in points.items()
    ]
    result.append(
        {
            "id": "invalid-latitude",
            "request": {"lat": 91.0, "lon": 0.0},
            "result": {
                "status": "invalid_input",
                "timezone": None,
                "timezones": [],
                "origin": {"lat": 91.0, "lon": 0.0},
                "hint": "Use finite latitude in [-90, 90] and longitude in [-180, 180]",
            },
        }
    )
    return result


def write_dataset(directory: Path, cells: dict[str, set[str]]) -> None:
    rows = [
        {"tzid": name, "h3": cell, "h3_uint64": h3.str_to_int(cell)}
        for name, stored in cells.items()
        for cell in sorted(stored)
    ]
    columns: list[Any] = [
        ("tzid", pa.string()),
        ("h3", pa.string()),
        ("h3_uint64", pa.uint64()),
    ]
    schema = pa.schema(columns)
    entry = table(directory, "golden/timezone_cells/sample.parquet", rows, schema)
    manifest = {
        "schema_version": "golden-2",
        "completed": True,
        "data_root": ".",
        "tables": [{"kind": "timezone_cells", **entry}],
    }
    (directory / "manifest.json").write_text(
        json.dumps(manifest, sort_keys=True) + "\n"
    )


def main() -> None:
    fixtures = ROOT / "tests/fixtures"
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pack", type=Path, default=fixtures / "packs/timezone-sample")
    parser.add_argument(
        "--vectors", type=Path, default=fixtures / "timezone-vectors.json"
    )
    args = parser.parse_args()
    cells = zones()
    with tempfile.TemporaryDirectory() as temp:
        write_dataset(Path(temp), cells)
        shutil.rmtree(args.pack, ignore_errors=True)
        _core.write_pack(
            temp,
            "timezone",
            str(args.pack),
            {
                "data_version": "synthetic",
                "sources": ["synthetic timezone cells"],
                "attribution": "Synthetic fixture; public domain",
                "notices": {"LICENSE": "Public domain"},
            },
        )
    bundle = {"pack": "packs/timezone-sample", "cases": cases(cells)}
    args.vectors.write_text(json.dumps(bundle, indent=1, sort_keys=True) + "\n")


if __name__ == "__main__":
    main()
