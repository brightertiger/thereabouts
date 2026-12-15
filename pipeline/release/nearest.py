"""Nearest pack acceptance: seeded origins answered by brute force over the inputs.

The oracle admits rows exactly as the design states, independently of the
writer: airports with a point except `closed`; canonical cities of 5,000+ people
or of kind `city` with unknown population; for postal, one code per country and
normalized code (the first located row in bytewise `source`, `source_id` order),
then one row per distinct point, grouping the codes by country and microdegree
coordinates (codes ordered by byte length, then bytewise; the first is the
primary and supplies the row's display fields). It scans every admitted row with
the haversine the core uses. Half the origins are uniform on the sphere, half
fall near an admitted row; in turn they use the default filters, wider filters,
a `country` filter or a `max_km` limit. An answer whose top k+1 holds two
different points within `TIE_KM`, or a distance within `TIE_KM` of `max_km`, is
not applicable: it depends on the last bits of the platform's maths library.
"""

import itertools
import math
import random
import string
from dataclasses import dataclass, field
from typing import Any

import numpy as np
import pyarrow as pa
from numpy.typing import NDArray

from pipeline.config.release import AcceptanceSettings

from .samples import Dataset, Query, rng
from .source import Row

# Nearest kind -> input table, as the writer reads them.
TABLES = {"airport": "airports", "city": "canonical_cities", "postal": "postal_codes"}
CITY_FLOOR = 5_000
DEFAULT_TYPES = ("large_airport", "medium_airport")
DEFAULT_MIN_POPULATION = 100_000
DEFAULT_K = 3
# Codes listed beside the primary in a postal item.
OTHER_CODES = 9
MAX_KM = (1.0, 10.0, 100.0, 1000.0)
EARTH_RADIUS_KM = 6371.0088
TIE_KM = 1e-6
# Rust's char::is_ascii_whitespace, which the postal normalization strips.
ASCII_WHITESPACE = " \t\n\x0c\r"
ASCII_UPPER = str.maketrans(string.ascii_lowercase, string.ascii_uppercase)
DISPLAY = {
    "airport": {
        "ident": "ident",
        "iata": "iata_code",
        "icao": "icao_code",
        "name": "name",
        "type": "type",
        "municipality": "municipality",
        "country": "country_code",
        "region": "region_code",
    },
    "city": {
        "city_id": "city_id",
        "name": "name",
        "name_en": "name_en",
        "country": "country_code",
        "kind": "kind",
        "population": "population",
    },
    "postal": {
        "country": "country_code",
        "code": "postal_code",
        "place_name": "place_name",
        "accuracy": "accuracy",
    },
}


@dataclass
class Layer:
    """Admitted rows of one kind: degrees from rounded microdegrees, and keys.

    `filter` is the airport type (airports) or the population, 0 when unknown
    (cities); display strings stay in `table` and are read only for winners.
    """

    kind: str
    table: pa.Table
    keys: list[bytes]
    filter: list[Any]
    country: NDArray[np.str_]
    lat: NDArray[np.float64]
    lon: NDArray[np.float64]
    cos_lat: NDArray[np.float64]
    # Postal: every code at the row's point, primary first; absent for one code.
    codes: dict[int, list[str]] = field(default_factory=dict)

    def __len__(self) -> int:
        return len(self.keys)

    def item(self, index: int) -> Row:
        row = self.table.slice(index, 1).to_pylist()[0]
        value = {name: row[column] for name, column in DISPLAY[self.kind].items()}
        if self.kind == "postal":
            codes = self.codes.get(index, [value["code"]])
            value["codes_at_point"] = len(codes)
            value["other_codes"] = codes[1 : 1 + OTHER_CODES]
        return value


def micro(values: list[float]) -> NDArray[np.float64]:
    """Rust's `(degrees * 1e6).round()`: halves round away from zero."""
    scaled = np.asarray(values, dtype=np.float64) * 1e6
    rounded: NDArray[np.float64] = np.sign(scaled) * np.floor(np.abs(scaled) + 0.5)
    return rounded


def columns(data: Dataset, kind: str, listed: set[str]) -> tuple[pa.Table, Row]:
    """The display table, plus Python lists of only the columns admission reads."""
    listed = listed | {"latitude", "longitude"}
    table = data.read(TABLES[kind], sorted(listed | set(DISPLAY[kind].values())))
    return table, {name: table.column(name).to_pylist() for name in sorted(listed)}


def layer(
    kind: str,
    table: pa.Table,
    rows: list[int],
    keys: list[bytes],
    filter_: list[Any],
    values: Row,
) -> Layer:
    table = table.take(pa.array(rows, pa.int64()))
    lat = micro([values["latitude"][i] for i in rows]) / 1e6
    lon = micro([values["longitude"][i] for i in rows]) / 1e6
    cos_lat: NDArray[np.float64] = np.cos(lat * (math.pi / 180.0))
    country = np.asarray([values["country_code"][i] for i in rows], dtype=str)
    return Layer(kind, table, keys, filter_, country, lat, lon, cos_lat)


def has_point(values: Row, index: int) -> bool:
    return (
        values["latitude"][index] is not None and values["longitude"][index] is not None
    )


def airports(data: Dataset) -> Layer:
    table, values = columns(
        data, "airport", {"source", "source_id", "type", "country_code"}
    )
    rows = [
        i
        for i, kind in enumerate(values["type"])
        if has_point(values, i) and kind != "closed"
    ]
    keys = [f"{values['source'][i]}\0{values['source_id'][i]}".encode() for i in rows]
    return layer(
        "airport", table, rows, keys, [values["type"][i] for i in rows], values
    )


def cities(data: Dataset) -> Layer:
    table, values = columns(
        data, "city", {"city_id", "kind", "population", "country_code"}
    )
    population, kinds = values["population"], values["kind"]
    rows = [
        i
        for i, count in enumerate(population)
        if (count >= CITY_FLOOR if count is not None else kinds[i] == "city")
    ]
    keys = [values["city_id"][i].encode() for i in rows]
    return layer("city", table, rows, keys, [population[i] or 0 for i in rows], values)


def normalize(code: str) -> str:
    """The postal family's strip_ascii, upper_ascii, remove_ascii_spaces."""
    return code.strip(ASCII_WHITESPACE).translate(ASCII_UPPER).replace(" ", "")


def postal(data: Dataset) -> Layer:
    table, values = columns(
        data, "postal", {"source", "source_id", "country_code", "postal_code"}
    )
    order = sorted(
        (i for i in range(table.num_rows) if has_point(values, i)),
        key=lambda i: (values["source"][i].encode(), values["source_id"][i].encode()),
    )
    first: dict[bytes, int] = {}
    for i in order:
        key = (values["country_code"][i] + normalize(values["postal_code"][i])).encode()
        first.setdefault(key, i)
    lats = micro([values["latitude"][i] for i in first.values()])
    lons = micro([values["longitude"][i] for i in first.values()])
    points: dict[tuple[str, float, float], list[int]] = {}
    for number, i in enumerate(first.values()):
        point = (values["country_code"][i], lats[number], lons[number])
        points.setdefault(point, []).append(i)
    groups = sorted(
        (
            sorted(group, key=lambda i: ordered(group_code(values, i)))
            for group in points.values()
        ),
        key=lambda group: (
            values["country_code"][group[0]].encode(),
            group_code(values, group[0]).encode(),
        ),
    )
    rows = [group[0] for group in groups]
    keys = [(values["country_code"][i] + group_code(values, i)).encode() for i in rows]
    result = layer("postal", table, rows, keys, [None] * len(rows), values)
    result.codes = {
        number: [display_code(values, i) for i in group]
        for number, group in enumerate(groups)
        if len(group) > 1
    }
    return result


def ordered(code: str) -> tuple[int, bytes]:
    """Group order: byte length, then bytewise."""
    encoded = code.encode()
    return len(encoded), encoded


def group_code(values: Row, index: int) -> str:
    """The code string that orders a group and keys its row."""
    return normalize(values["postal_code"][index])


def display_code(values: Row, index: int) -> str:
    """The code string shown as `code` and in `other_codes`."""
    return str(values["postal_code"][index])


LOADERS = {"airport": airports, "city": cities, "postal": postal}


def distances(layer: Layer, lat: float, lon: float) -> NDArray[np.float64]:
    """The core's haversine, vectorized over the layer."""
    radians = math.pi / 180.0
    half_lat = np.sin((layer.lat - lat) * radians / 2.0)
    half_lon = np.sin((layer.lon - lon) * radians / 2.0)
    a = (
        half_lat * half_lat
        + math.cos(lat * radians) * layer.cos_lat * half_lon * half_lon
    )
    result: NDArray[np.float64] = (
        2.0 * EARTH_RADIUS_KM * np.arcsin(np.sqrt(np.minimum(a, 1.0)))
    )
    return result


def admitted(layer: Layer, request: Row) -> NDArray[np.bool_]:
    mask: NDArray[np.bool_] = np.ones(len(layer), dtype=bool)
    if layer.kind == "airport":
        types = request.get("airport_types") or list(DEFAULT_TYPES)
        if "any" not in types:
            mask = np.asarray([kind in types for kind in layer.filter], dtype=bool)
    elif layer.kind == "city":
        floor = request.get("min_population", DEFAULT_MIN_POPULATION)
        mask = np.asarray(layer.filter, dtype=np.int64) >= floor
    if request.get("country"):
        mask &= layer.country == request["country"]
    return mask


def brute(layer: Layer, request: Row) -> Row | None:
    """The exact answer, or None when the order rests on a sub-`TIE_KM` gap."""
    lat, lon = request["values"]
    k = request.get("k", DEFAULT_K)
    distance = distances(layer, lat, lon)
    mask = admitted(layer, request)
    limit = request.get("max_km")
    if limit is not None:
        if np.any(mask & (np.abs(distance - limit) < TIE_KM)):
            return None
        mask &= distance <= limit
    candidates = np.flatnonzero(mask)
    if len(candidates) > k + 1:
        cut = np.partition(distance[candidates], k)[k]
        candidates = candidates[distance[candidates] <= cut]
    ranked = sorted(candidates.tolist(), key=lambda i: (distance[i], layer.keys[i]))
    window = ranked[: k + 1]
    for left, right in itertools.pairwise(window):
        same = (layer.lat[left], layer.lon[left]) == (
            layer.lat[right],
            layer.lon[right],
        )
        if not same and distance[right] - distance[left] < TIE_KM:
            return None
    items = [
        {
            "distance_km": float(distance[i]),
            "point": {"lat": float(layer.lat[i]), "lon": float(layer.lon[i])},
            layer.kind: layer.item(i),
        }
        for i in ranked[:k]
    ]
    return {
        "status": "matched" if items else "not_found",
        "kind": layer.kind,
        "origin": {"lat": lat, "lon": lon},
        "rank_basis": "distance",
        "items": items,
    }


def origin(random_: random.Random, layer: Layer, number: int) -> tuple[float, float]:
    """Even origins are uniform on the sphere; odd ones fall near an admitted row."""
    if number % 2 == 0 or not len(layer):
        lat = math.degrees(math.asin(random_.uniform(-1.0, 1.0)))
        lon = random_.uniform(-180.0, 180.0)
    else:
        index = random_.randrange(len(layer))
        lat = max(
            -90.0, min(90.0, float(layer.lat[index]) + random_.uniform(-0.25, 0.25))
        )
        lon = (
            float(layer.lon[index]) + random_.uniform(-0.25, 0.25) + 180.0
        ) % 360.0 - 180.0
    return round(lat, 6), round(lon, 6)


def variant(random_: random.Random, layer: Layer, number: int) -> Row:
    """In turn: defaults, wider filters, one country, or a distance limit."""
    turn = number // 2 % 4
    if turn == 0 or not len(layer):
        return {}
    if turn == 1:
        wider: dict[str, Row] = {
            "airport": {"airport_types": ["any"]},
            "city": {"min_population": 0},
            "postal": {"k": 10},
        }
        return wider[layer.kind]
    if turn == 2:
        return {"country": str(layer.country[random_.randrange(len(layer))])}
    return {"max_km": random_.choice(MAX_KM)}


def queries(data: Dataset, settings: AcceptanceSettings) -> list[Query]:
    result = []
    for kind in TABLES:
        check = f"nearest_{kind}"
        current = LOADERS[kind](data)
        random_ = rng(settings, check)
        for number in range(settings.nearest_origins):
            request = {
                "kind": "nearest",
                "values": list(origin(random_, current, number)),
                "layer": kind,
                **variant(random_, current, number),
            }
            expected = brute(current, request)
            result.append(
                Query(
                    f"{check}-{number:05d}",
                    check,
                    "nearest",
                    request,
                    {"result": expected, "stable": expected is not None},
                    evidence=False,
                )
            )
    return result


def counts(data: Dataset) -> dict[str, int]:
    """Rows per layer as the design admits them, plus the postal codes."""
    layers = {kind: LOADERS[kind](data) for kind in TABLES}
    postal = layers["postal"]
    codes = len(postal) + sum(len(c) - 1 for c in postal.codes.values())
    return {**{kind: len(rows) for kind, rows in layers.items()}, "postal_codes": codes}
