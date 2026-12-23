"""Derive the reverse pack from a published core pack, compare them and report sizes.

The `data-reverse` workflow installs a release's core pack and runs this on it:

    python -m tests.tools.build_reverse_world --core STORE/packs/core/2026.10 \
        --core-archive core.tar.zst --work W

Without `--core-archive` the core pack is archived first, which is how the committed
sample is measured. The two packs must give the same answers on a fixed sample: seeded
points spread evenly over the sphere, sea included, and the labelled settlements in
`eval/city_points/points.csv`. Any difference stops the build. W/out receives the
archive, its `.sha256`, the version index entry and `reverse-stats.json`. Nothing is
published.
"""

import argparse
import csv
import json
import shutil
from pathlib import Path
from typing import Any

import numpy as np
from h3.api import basic_int as h3
from numpy.typing import NDArray

from pipeline.config import load
from pipeline.release import bundle
from pipeline.runtime.resources import ResourceGuard
from thereabouts import Geocoder

FAMILY = "reverse"
SEED = 20261223
POINTS = 200_000
# Points also compared as whole results, not only as columns.
RESULTS = 5_000
SETTLEMENTS = Path(__file__).parents[2] / "eval/city_points/points.csv"
# The brief's gate: the pack is worth shipping at this ratio to core or better.
WORTHWHILE = 4
Row = dict[str, Any]
Floats = NDArray[np.float64]


def sample() -> tuple[Floats, Floats]:
    """The fixed points, ordered by area so each block is read once."""
    random = np.random.default_rng(SEED)
    lat = np.degrees(np.arcsin(random.uniform(-1.0, 1.0, POINTS)))
    lon = random.uniform(-180.0, 180.0, POINTS)
    with SETTLEMENTS.open(newline="") as stream:
        rows = [
            (float(r["latitude"]), float(r["longitude"]))
            for r in csv.DictReader(stream)
        ]
    lat = np.concatenate([lat, [row[0] for row in rows]])
    lon = np.concatenate([lon, [row[1] for row in rows]])
    order = np.argsort(
        [h3.latlng_to_cell(a, b, 3) for a, b in zip(lat, lon, strict=True)]
    )
    return lat[order], lon[order]


def compare(core: Path, reverse: Path) -> Row:
    """Every column of every point, and whole results for some, must be equal."""
    lat, lon = sample()
    with Geocoder(core) as full, Geocoder(reverse) as small:
        expected = full.reverse_columns(lat, lon)
        actual = small.reverse_columns(lat, lon)
        if expected.keys() != actual.keys():
            raise ValueError("The packs return different columns")
        for name, values in expected.items():
            # NaN is the null of a float column; it equals itself here.
            if not np.array_equal(
                values, actual[name], equal_nan=values.dtype.kind == "f"
            ):
                raise ValueError(f"The packs disagree on {name}")
        for index in range(0, len(lat), max(1, len(lat) // RESULTS)):
            a, b = float(lat[index]), float(lon[index])
            if full.reverse(lat=a, lon=b) != small.reverse(lat=a, lon=b):
                raise ValueError(f"The packs disagree at {a}, {b}")
    return {
        "points": len(lat),
        "with_country": int((expected["country_code"] >= 0).sum()),
        "with_city": int((expected["city_id"] >= 0).sum()),
        "different": 0,
    }


def sizes(pack: Path, archive: Path) -> Row:
    files = bundle.members(pack)
    kinds: dict[str, int] = {}
    for record in files:
        kind = record.get("kind", "manifest")
        kinds[kind] = kinds.get(kind, 0) + record["size"]
    return {
        "download": archive.stat().st_size,
        "unpacked": sum(kinds.values()),
        "unpacked_by_kind": kinds,
        "files": len(files),
    }


def build(core: Path, core_archive: Path | None, work: Path) -> tuple[Row, Path]:
    version = json.loads((core / "manifest.json").read_text())["data_version"]
    root = work / "packs" / version
    output = root / FAMILY
    root.mkdir(parents=True, exist_ok=True)
    bundle.transport().write_reverse_pack(str(core), str(output))
    agreement = compare(core, output)
    guard = ResourceGuard(root, load().resources)
    archive = bundle.archive(output, guard)
    if core_archive is None:
        core_archive = root / f"core{bundle.transport().ARCHIVE_SUFFIX}"
        bundle.transport().archive_pack(str(core), str(core_archive))
    before, after = sizes(core, core_archive), sizes(output, archive)
    ratios = {k: before[k] / after[k] for k in ("download", "unpacked")}
    stats = {
        "data_version": version,
        "agreement": agreement,
        "core": before,
        "reverse": after,
        "times_smaller": ratios,
        "worthwhile": min(ratios.values()) >= WORTHWHILE,
    }
    return stats, archive


def summary(stats: Row) -> str:
    lines = [
        f"### Reverse pack from core {stats['data_version']}",
        "",
        "| | core | reverse | times smaller |",
        "| --- | ---: | ---: | ---: |",
    ]
    for name in ("download", "unpacked"):
        core, reverse = (stats[pack][name] / 1e6 for pack in ("core", FAMILY))
        ratio = stats["times_smaller"][name]
        lines.append(f"| {name}, MB | {core:.1f} | {reverse:.1f} | {ratio:.2f} |")
    for kind, size in sorted(stats[FAMILY]["unpacked_by_kind"].items()):
        core = stats["core"]["unpacked_by_kind"].get(kind, 0) / 1e6
        lines.append(f"| {kind}, MB | {core:.1f} | {size / 1e6:.1f} | |")
    met = "met" if stats["worthwhile"] else "NOT met"
    agreement = stats["agreement"]
    return "\n".join(
        [
            *lines,
            "",
            f"At least {WORTHWHILE} times smaller on both: {met}.",
            f"Identical answers on {agreement['points']:,} points, "
            f"{agreement['with_city']:,} of them with a city.",
        ]
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--core", type=Path, required=True)
    parser.add_argument("--core-archive", type=Path)
    parser.add_argument("--work", type=Path, required=True)
    args = parser.parse_args()
    stats, archive = build(args.core, args.core_archive, args.work)
    out = args.work / "out"
    out.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(archive, out / archive.name)
    index = bundle.index(archive.parent, stats["data_version"], [FAMILY])
    shutil.copyfile(index, out / f"index-{FAMILY}.json")
    entry = json.loads(index.read_text())["datasets"][stats["data_version"]]
    digest = entry["packs"][FAMILY]["sha256"]
    (out / f"{archive.name}.sha256").write_text(f"{digest}  {archive.name}\n")
    (out / f"{FAMILY}-stats.json").write_text(json.dumps(stats, indent=2) + "\n")
    (out / "summary.md").write_text(summary(stats) + "\n")
    print(summary(stats))


if __name__ == "__main__":
    main()
