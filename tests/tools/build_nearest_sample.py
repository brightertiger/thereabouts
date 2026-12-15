"""Build the synthetic nearest sample pack and its brute-force vectors.

The dataset is generated in a temporary directory, written to a pack through
``thereabouts._core.write_pack`` and answered here by brute force, independently of
the Rust index. Run: ``uv run python -m tests.tools.build_nearest_sample``.
"""

import argparse
import itertools
import json
import math
import random
import shutil
import tempfile
from pathlib import Path
from typing import Any

import pyarrow as pa
import pyarrow.parquet as pq

from tests.tools.build_sample_pack import sha
from thereabouts import _core

ROOT = Path(__file__).resolve().parents[2]
Row = dict[str, Any]
Region = tuple[str, tuple[float, float], list[tuple[float, float]]]
R = 6371.0088
AIRPORT_TYPES = [
    "large_airport",
    "medium_airport",
    "small_airport",
    "heliport",
    "seaplane_base",
    "balloonport",
]
# (country, lat range, lon ranges) in degrees; the poles and both sides of the
# antimeridian are deliberately dense.
REGIONS: list[Region] = [
    ("FR", (48.0, 49.5), [(1.5, 3.5)]),
    ("US", (40.0, 41.5), [(-75.0, -73.0)]),
    ("FJ", (-18.5, -16.5), [(177.0, 180.0), (-180.0, -178.5)]),
    ("RU", (64.5, 66.5), [(179.0, 180.0), (-180.0, -179.0)]),
    ("NO", (89.0, 90.0), [(-180.0, 180.0)]),
    ("AQ", (-90.0, -89.0), [(-180.0, 180.0)]),
    ("BR", (-60.0, 60.0), [(-180.0, 180.0)]),
]


def micro(rng: random.Random, low: float, high: float) -> int:
    return rng.randint(round(low * 1e6), round(high * 1e6))


def location(rng: random.Random, region: Region) -> tuple[int, int]:
    _, lats, lons = region
    low, high = rng.choice(lons)
    return micro(rng, *lats), micro(rng, low, high)


def normalize(code: str) -> str:
    return code.strip(" \t\n\r\x0b\x0c").upper().replace(" ", "")


def dataset(rng: random.Random) -> tuple[list[Row], list[Row], list[Row]]:
    """Rows per table; points are in microdegrees so both sides see the same values."""
    airports: list[Row] = []
    cities: list[Row] = []
    postal: list[Row] = []
    spots: list[tuple[int, int]] = []  # shared duplicate coordinates
    for i in range(320):
        region = REGIONS[i % len(REGIONS)]
        if i % 23 == 0 and spots:
            lat, lon = rng.choice(spots)
        else:
            lat, lon = location(rng, region)
            if i % 17 == 0:
                spots.append((lat, lon))
        kind = rng.choice([*AIRPORT_TYPES[:5], "closed", "large_airport"])
        unlocated = i % 41 == 5
        airports.append(
            {
                "source": "ourairports",
                "source_id": f"{i:04d}",
                "ident": f"X{i:03d}",
                "iata_code": None if i % 3 else f"Q{i:02d}"[-3:],
                "icao_code": None if i % 4 == 1 else f"Z{i:03d}",
                "type": kind,
                "name": f"Airport {i}",
                "municipality": None if i % 5 == 0 else f"Town {i % 37}",
                "country_code": region[0],
                "region_code": f"{region[0]}-{i % 4}",
                "lat": None if unlocated else lat,
                "lon": None if unlocated else lon,
            }
        )
    # Exact poles and the antimeridian itself.
    for j, (lat, lon, country) in enumerate(
        [
            (90_000_000, 0, "NO"),
            (-90_000_000, 45_000_000, "AQ"),
            (-17_000_000, 180_000_000, "FJ"),
            (-17_300_000, -180_000_000, "FJ"),
        ]
    ):
        airports.append(
            {
                "source": "ourairports",
                "source_id": f"edge{j}",
                "ident": f"E{j}",
                "iata_code": None,
                "icao_code": None,
                "type": "medium_airport",
                "name": f"Edge {j}",
                "municipality": None,
                "country_code": country,
                "region_code": None,
                "lat": lat,
                "lon": lon,
            }
        )
    for i in range(300):
        region = REGIONS[(i * 3) % len(REGIONS)]
        if i % 29 == 0 and spots:
            lat, lon = rng.choice(spots)
        else:
            lat, lon = location(rng, region)
        bucket = i % 6
        population = [
            rng.randint(100_000, 9_000_000),
            rng.randint(5_000, 99_999),
            rng.randint(0, 4_999),
            None,
            rng.randint(100_000, 500_000),
            None,
        ][bucket]
        kind = "town" if bucket in (1, 2, 5) else "city"
        cities.append(
            {
                "city_id": f"city:syn:{i:04d}",
                "place_id": f"city:syn:{i:04d}",
                "country_code": region[0],
                "kind": kind,
                "name": f"City {i}",
                "name_en": None if i % 2 else f"City {i} (en)",
                "lat": lat,
                "lon": lon,
                "population": population,
            }
        )
    serial = 0
    for i in range(240):
        region = REGIONS[(i * 5) % len(REGIONS)]
        code = f"{i:05d}"
        copies = 3 if i % 10 == 0 else 1
        for c in range(copies):
            lat, lon = location(rng, region)
            published = code
            if i % 20 == 0 and c == 1:
                published = f"{code[:2]} {code[2:]}"  # same normalized code
            unlocated = i % 10 == 0 and c == 0
            postal.append(
                {
                    "source": "geonames" if c != 2 else "alt",
                    "source_id": f"{9000 - serial:05d}",
                    "country_code": region[0],
                    "postal_code": published,
                    "place_name": f"Place {i}/{c}",
                    "accuracy": str(1 + (i + c) % 6) if (i + c) % 7 else None,
                    "lat": None if unlocated else lat,
                    "lon": None if unlocated else lon,
                }
            )
            serial += 1
    # Codes sharing one point: a group above ten, groups of two to ten, a group of
    # one, and one point used by two countries.
    shared = [
        (
            "FR",
            48_860_000,
            2_340_000,
            ["75"]
            + [f"750{j:02d}" if j % 3 else f"750{j:02d} CEDEX {j}" for j in range(13)],
        ),
        (
            "US",
            40_712_000,
            -74_006_000,
            ["10004", "10001", "10003", "10002", "1000 0", "1000b"],
        ),
        ("FR", 43_738_000, 7_424_000, ["06320", "06240"]),
        ("MC", 43_738_000, 7_424_000, ["98000"]),
    ]
    for country, lat, lon, codes in shared:
        for j, code in enumerate(codes):
            postal.append(
                {
                    "source": "geonames",
                    "source_id": f"s{country}{lat}{j:02d}",
                    "country_code": country,
                    "postal_code": code,
                    "place_name": f"Shared {country} {j}",
                    "accuracy": str(1 + j % 6),
                    "lat": lat,
                    "lon": lon,
                }
            )
    # A later row elsewhere does not move a code out of its group.
    postal.append(
        {
            "source": "zzz",
            "source_id": "late",
            "country_code": "FR",
            "postal_code": "75004",
            "place_name": "Elsewhere",
            "accuracy": None,
            "lat": 48_500_000,
            "lon": 2_000_000,
        }
    )
    return airports, cities, postal


def layers(
    airports: list[Row], cities: list[Row], postal: list[Row]
) -> dict[str, list[Row]]:
    """Index entries exactly as the pack admits them, with their key bytes."""
    out: dict[str, list[Row]] = {"airport": [], "city": [], "postal": []}
    for row in airports:
        if row["lat"] is None or row["type"] == "closed":
            continue
        out["airport"].append(
            {
                "key": f"{row['source']}\0{row['source_id']}".encode(),
                "lat": row["lat"],
                "lon": row["lon"],
                "country": row["country_code"],
                "type": row["type"],
                "item": {
                    "airport": {
                        "ident": row["ident"],
                        "iata": row["iata_code"],
                        "icao": row["icao_code"],
                        "name": row["name"],
                        "type": row["type"],
                        "municipality": row["municipality"],
                        "country": row["country_code"],
                        "region": row["region_code"],
                    }
                },
            }
        )
    for row in cities:
        population = row["population"]
        if not (
            population >= 5000 if population is not None else row["kind"] == "city"
        ):
            continue
        out["city"].append(
            {
                "key": row["city_id"].encode(),
                "lat": row["lat"],
                "lon": row["lon"],
                "country": row["country_code"],
                "population": population or 0,
                "item": {
                    "city": {
                        "city_id": row["city_id"],
                        "name": row["name"],
                        "name_en": row["name_en"],
                        "country": row["country_code"],
                        "kind": row["kind"],
                        "population": population,
                    }
                },
            }
        )
    primary: dict[bytes, Row] = {}
    located = [r for r in postal if r["lat"] is not None]
    for row in sorted(
        located, key=lambda r: (r["source"].encode(), r["source_id"].encode())
    ):
        key = (row["country_code"] + normalize(row["postal_code"])).encode()
        primary.setdefault(key, row)
    groups: dict[tuple[str, int, int], list[Row]] = {}
    for row in primary.values():
        groups.setdefault((row["country_code"], row["lat"], row["lon"]), []).append(row)
    for (country, lat, lon), rows in groups.items():
        rows.sort(
            key=lambda r: (
                len(normalize(r["postal_code"]).encode()),
                normalize(r["postal_code"]).encode(),
            )
        )
        first = rows[0]
        out["postal"].append(
            {
                "key": (country + normalize(first["postal_code"])).encode(),
                "lat": lat,
                "lon": lon,
                "country": country,
                "item": {
                    "postal": {
                        "country": country,
                        "code": first["postal_code"],
                        "place_name": first["place_name"],
                        "accuracy": first["accuracy"],
                        "codes_at_point": len(rows),
                        "other_codes": [r["postal_code"] for r in rows[1:10]],
                    }
                },
            }
        )
    return out


def haversine(lat1: float, lon1: float, lat2: float, lon2: float) -> float:
    radians = math.pi / 180.0
    half_lat = math.sin((lat2 - lat1) * radians / 2.0)
    half_lon = math.sin((lon2 - lon1) * radians / 2.0)
    a = (
        half_lat * half_lat
        + math.cos(lat1 * radians) * math.cos(lat2 * radians) * half_lon * half_lon
    )
    return 2.0 * R * math.asin(math.sqrt(min(a, 1.0)))


class Unstable(Exception):
    """The answer depends on the last bit of a distance; pick another origin."""


def brute(index: dict[str, list[Row]], request: Row) -> Row:
    kind, k = request["kind"], request.get("k", 3)
    max_km = request.get("max_km")
    country = request.get("country")
    types = [
        t.strip().lower()
        for t in request.get("airport_types") or ["large_airport", "medium_airport"]
    ]
    floor = request.get("min_population", 100_000)
    found = []
    for entry in index[kind]:
        if country and entry["country"] != country.strip().upper():
            continue
        if kind == "airport" and "any" not in types and entry["type"] not in types:
            continue
        if kind == "city" and entry["population"] < floor:
            continue
        lat, lon = entry["lat"] / 1e6, entry["lon"] / 1e6
        d = haversine(request["lat"], request["lon"], lat, lon)
        if max_km is not None:
            if abs(d - max_km) < 1e-9:
                raise Unstable
            if d > max_km:
                continue
        found.append((d, entry["key"], entry, (lat, lon)))
    found.sort(key=lambda f: (f[0], f[1]))
    for a, b in itertools.pairwise(found[: k + 1]):
        if (a[0] != b[0] and b[0] - a[0] < 1e-9) or (a[0] == b[0] and a[3] != b[3]):
            raise Unstable
    items = [
        {"distance_km": d, "point": {"lat": p[0], "lon": p[1]}, **entry["item"]}
        for d, _, entry, p in found[:k]
    ]
    return {
        "status": "matched" if items else "not_found",
        "kind": kind,
        "origin": {"lat": request["lat"], "lon": request["lon"]},
        "rank_basis": "distance",
        "items": items,
    }


def requests(rng: random.Random, spots: list[tuple[int, int]]) -> list[tuple[str, Row]]:
    named = [
        (
            "airport default near Paris",
            {"lat": 48.8566, "lon": 2.3522, "kind": "airport"},
        ),
        (
            "airport any type, k=10",
            {
                "lat": 48.8566,
                "lon": 2.3522,
                "kind": "airport",
                "k": 10,
                "airport_types": ["any"],
            },
        ),
        (
            "airport heliports only",
            {
                "lat": 40.7,
                "lon": -74.0,
                "kind": "airport",
                "k": 5,
                "airport_types": ["heliport"],
            },
        ),
        (
            "airport type spelling is normalized",
            {
                "lat": 40.7,
                "lon": -74.0,
                "kind": "airport",
                "airport_types": [" Small_Airport ", "seaplane_base"],
            },
        ),
        (
            "airport country filter crosses the globe",
            {"lat": 48.8566, "lon": 2.3522, "kind": "airport", "k": 4, "country": "fj"},
        ),
        (
            "airport at the north pole",
            {"lat": 90.0, "lon": 0.0, "kind": "airport", "k": 6},
        ),
        (
            "airport near the north pole",
            {
                "lat": 89.7,
                "lon": -120.0,
                "kind": "airport",
                "k": 6,
                "airport_types": ["any"],
            },
        ),
        (
            "airport near the south pole",
            {
                "lat": -89.6,
                "lon": 100.0,
                "kind": "airport",
                "k": 6,
                "airport_types": ["any"],
            },
        ),
        (
            "airport east of the antimeridian",
            {
                "lat": -17.5,
                "lon": 179.99,
                "kind": "airport",
                "k": 8,
                "airport_types": ["any"],
            },
        ),
        (
            "airport west of the antimeridian",
            {
                "lat": 65.5,
                "lon": -179.995,
                "kind": "airport",
                "k": 8,
                "airport_types": ["any"],
            },
        ),
        (
            "airport on the antimeridian",
            {"lat": -17.0, "lon": -180.0, "kind": "airport", "k": 3},
        ),
        (
            "airport with max_km",
            {
                "lat": 48.8566,
                "lon": 2.3522,
                "kind": "airport",
                "k": 50,
                "max_km": 60.0,
                "airport_types": ["any"],
            },
        ),
        (
            "airport type absent from the data",
            {
                "lat": 10.0,
                "lon": 10.0,
                "kind": "airport",
                "k": 50,
                "airport_types": ["balloonport"],
            },
        ),
        ("city default floor", {"lat": 48.8566, "lon": 2.3522, "kind": "city"}),
        (
            "city floor zero includes unknown populations",
            {
                "lat": 48.8566,
                "lon": 2.3522,
                "kind": "city",
                "k": 12,
                "min_population": 0,
            },
        ),
        (
            "city floor 5000 in one country",
            {
                "lat": -17.8,
                "lon": 178.4,
                "kind": "city",
                "k": 7,
                "min_population": 5000,
                "country": "FJ",
            },
        ),
        (
            "city floor 1 excludes unknown populations",
            {
                "lat": 48.8566,
                "lon": 2.3522,
                "kind": "city",
                "k": 12,
                "min_population": 1,
            },
        ),
        (
            "city max_km",
            {
                "lat": 48.8566,
                "lon": 2.3522,
                "kind": "city",
                "k": 10,
                "max_km": 55.0,
                "min_population": 0,
            },
        ),
        (
            "city near the south pole",
            {"lat": -90.0, "lon": 0.0, "kind": "city", "k": 4, "min_population": 0},
        ),
        (
            "city k larger than matches",
            {
                "lat": 0.0,
                "lon": 0.0,
                "kind": "city",
                "k": 50,
                "country": "AQ",
                "min_population": 1_000_000,
            },
        ),
        (
            "postal four nearest",
            {"lat": 48.8566, "lon": 2.3522, "kind": "postal", "k": 4},
        ),
        (
            "postal codes sharing a point count as one",
            {"lat": 48.86, "lon": 2.34, "kind": "postal", "k": 3},
        ),
        (
            "postal point shared by two countries",
            {"lat": 43.7, "lon": 7.4, "kind": "postal", "k": 3},
        ),
        (
            "postal country filter at a shared point",
            {"lat": 43.7, "lon": 7.4, "kind": "postal", "k": 2, "country": "MC"},
        ),
        (
            "postal across the antimeridian",
            {"lat": -17.2, "lon": -179.9, "kind": "postal", "k": 5},
        ),
        (
            "postal max_km",
            {"lat": 40.7, "lon": -74.0, "kind": "postal", "k": 50, "max_km": 75.5},
        ),
        (
            "postal max_km with nothing in range",
            {"lat": 0.0, "lon": -150.0, "kind": "postal", "max_km": 5.0},
        ),
        (
            "postal k larger than matches",
            {"lat": 0.0, "lon": 0.0, "kind": "postal", "k": 50, "country": "US"},
        ),
    ]
    lat, lon = spots[0]
    named.append(
        (
            "duplicate coordinates tie by key",
            {
                "lat": lat / 1e6,
                "lon": lon / 1e6,
                "kind": "airport",
                "k": 5,
                "airport_types": ["any"],
            },
        )
    )
    named.append(
        (
            "duplicate coordinates across layers",
            {
                "lat": lat / 1e6,
                "lon": lon / 1e6,
                "kind": "city",
                "k": 3,
                "min_population": 0,
            },
        )
    )
    for i in range(24):
        kind = ["airport", "city", "postal"][i % 3]
        request = {
            "lat": round(rng.uniform(-90, 90), 6),
            "lon": round(rng.uniform(-180, 180), 6),
            "kind": kind,
            "k": rng.choice([1, 3, 5, 20]),
        }
        if i % 4 == 1:
            request["max_km"] = round(rng.uniform(100, 3000), 3)
        if kind == "airport" and i % 2:
            request["airport_types"] = ["any"]
        if kind == "city" and i % 2:
            request["min_population"] = 5000
        named.append((f"random {i}", request))
    return named


INVALID = [
    ("latitude out of range", {"lat": 91.0, "lon": 0.0, "kind": "airport"}),
    ("longitude out of range", {"lat": 0.0, "lon": -180.5, "kind": "city"}),
    ("k zero", {"lat": 0.0, "lon": 0.0, "kind": "postal", "k": 0}),
    ("k above fifty", {"lat": 0.0, "lon": 0.0, "kind": "postal", "k": 51}),
    ("max_km zero", {"lat": 0.0, "lon": 0.0, "kind": "airport", "max_km": 0.0}),
    ("max_km negative", {"lat": 0.0, "lon": 0.0, "kind": "airport", "max_km": -5.0}),
    ("country not alpha-2", {"lat": 0.0, "lon": 0.0, "kind": "city", "country": "FRA"}),
    (
        "closed airports are not indexed",
        {"lat": 0.0, "lon": 0.0, "kind": "airport", "airport_types": ["closed"]},
    ),
    (
        "empty airport type list",
        {"lat": 0.0, "lon": 0.0, "kind": "airport", "airport_types": []},
    ),
    (
        "airport types on a city query",
        {"lat": 0.0, "lon": 0.0, "kind": "city", "airport_types": ["any"]},
    ),
    (
        "unknown airport type",
        {"lat": 0.0, "lon": 0.0, "kind": "airport", "airport_types": ["spaceport"]},
    ),
    (
        "unknown airport type next to any",
        {"lat": 0.0, "lon": 0.0, "kind": "airport", "airport_types": ["bogus", "any"]},
    ),
    (
        "airport types on a postal query",
        {"lat": 0.0, "lon": 0.0, "kind": "postal", "airport_types": ["heliport"]},
    ),
    (
        "population floor on an airport query",
        {"lat": 0.0, "lon": 0.0, "kind": "airport", "min_population": 0},
    ),
    (
        "population floor on a postal query",
        {"lat": 0.0, "lon": 0.0, "kind": "postal", "min_population": 10},
    ),
]


def table(directory: Path, name: str, rows: list[Row], schema: pa.Schema) -> Row:
    path = directory / name
    path.parent.mkdir(parents=True, exist_ok=True)
    pq.write_table(pa.Table.from_pylist(rows, schema=schema), path, compression="zstd")
    return {
        "path": name,
        "rows": len(rows),
        "size": path.stat().st_size,
        "sha256": sha(path),
    }


def write_dataset(
    directory: Path, airports: list[Row], cities: list[Row], postal: list[Row]
) -> None:
    text, real = pa.string(), pa.float64()

    def degrees(rows: list[Row]) -> list[Row]:
        return [
            {
                **{k: v for k, v in r.items() if k not in ("lat", "lon")},
                "latitude": None if r["lat"] is None else r["lat"] / 1e6,
                "longitude": None if r["lon"] is None else r["lon"] / 1e6,
            }
            for r in rows
        ]

    specs = [
        (
            "airports",
            airports,
            [
                "source",
                "source_id",
                "ident",
                "iata_code",
                "icao_code",
                "type",
                "name",
                "municipality",
                "country_code",
                "region_code",
            ],
            {},
        ),
        (
            "canonical_cities",
            cities,
            ["city_id", "place_id", "country_code", "kind", "name", "name_en"],
            {"population": pa.int64()},
        ),
        (
            "postal_codes",
            postal,
            [
                "source",
                "source_id",
                "country_code",
                "postal_code",
                "place_name",
                "accuracy",
            ],
            {},
        ),
    ]
    tables = []
    for kind, rows, strings, extra in specs:
        schema = pa.schema(
            [(c, text) for c in strings]
            + [("latitude", real), ("longitude", real)]
            + list(extra.items())
        )
        entry = table(directory, f"golden/{kind}/sample.parquet", degrees(rows), schema)
        tables.append({"kind": kind, **entry})
    manifest = {
        "schema_version": "golden-2",
        "completed": True,
        "data_root": ".",
        "tables": tables,
    }
    (directory / "manifest.json").write_text(
        json.dumps(manifest, sort_keys=True) + "\n"
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--pack", type=Path, default=ROOT / "tests/fixtures/packs/nearest-sample"
    )
    parser.add_argument(
        "--vectors", type=Path, default=ROOT / "tests/fixtures/nearest-vectors.json"
    )
    args = parser.parse_args()
    rng = random.Random(20261215)
    airports, cities, postal = dataset(rng)
    spots = [(a["lat"], a["lon"]) for a in airports if a["source_id"] == "0000"]
    index = layers(airports, cities, postal)
    cases = []
    for name, request in requests(rng, spots):
        try:
            result = brute(index, request)
        except Unstable:
            if name.startswith("random"):
                continue
            raise
        cases.append({"id": name, "request": request, "result": result})
    for name, request in INVALID:
        cases.append(
            {
                "id": name,
                "request": request,
                "result": {
                    "status": "invalid_input",
                    "kind": request["kind"],
                    "origin": {"lat": request["lat"], "lon": request["lon"]},
                    "rank_basis": "distance",
                    "items": [],
                },
            }
        )
    with tempfile.TemporaryDirectory() as temp:
        write_dataset(Path(temp), airports, cities, postal)
        shutil.rmtree(args.pack, ignore_errors=True)
        _core.write_pack(
            temp,
            "nearest",
            str(args.pack),
            {
                "data_version": "synthetic",
                "sources": ["synthetic nearest cases"],
                "attribution": "Synthetic fixture; public domain",
                "notices": {"LICENSE": "Public domain"},
            },
        )
    pack = (
        args.pack.relative_to(args.vectors.parent)
        if args.pack.is_relative_to(args.vectors.parent)
        else args.pack
    )
    bundle = {
        "pack": str(pack),
        "note": "distance_km is unrounded here; the pack rounds to 0.001 km",
        "layers": {kind: len(rows) for kind, rows in index.items()},
        "cases": cases,
    }
    args.vectors.write_text(json.dumps(bundle, indent=1, sort_keys=True) + "\n")


if __name__ == "__main__":
    main()
