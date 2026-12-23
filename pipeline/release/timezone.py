"""Timezone pack acceptance: seeded points answered from the source cells.

The oracle reads `timezone_cells` independently of the writer: a point's zones are
those of every stored cell, at any resolution, that is its resolution-8 cell or an
ancestor of it. In turn the points are uniform on the sphere, fall near a stored
cell (most stored cells are small ones along a zone border) or fall in a cell that
two zones store.
"""

import math
import random
from dataclasses import dataclass
from typing import Any

import numpy as np
import pyarrow.compute as pc
from h3.api import basic_int as h3
from numpy.typing import NDArray

from pipeline.config.release import AcceptanceSettings

from .samples import Dataset, Query, rng
from .source import Row

TABLE = "timezone_cells"
RESOLUTION = 8
# Degrees around a stored cell's centre; a resolution-8 cell is about 0.01 across.
SPREAD = 0.05
OCEAN = "Etc/"


@dataclass(frozen=True)
class Zones:
    """The table sorted by cell: one row per zone and cell."""

    cells: NDArray[np.uint64]
    codes: NDArray[np.int32]
    names: list[str]
    # Positions of rows whose cell another zone also stores.
    shared: NDArray[np.int64]

    def at(self, cell: int) -> list[str]:
        found: set[str] = set()
        for resolution in range(RESOLUTION + 1):
            key = np.uint64(h3.cell_to_parent(cell, resolution))
            low = int(np.searchsorted(self.cells, key, "left"))
            high = int(np.searchsorted(self.cells, key, "right"))
            found.update(self.names[code] for code in self.codes[low:high])
        return sorted(found)


def load(data: Dataset) -> Zones:
    table = data.read(TABLE, ["h3_uint64", "tzid"])
    if not len(table):
        raise ValueError(f"The dataset has no {TABLE} rows")
    zones: Any = pc.dictionary_encode(table["tzid"].combine_chunks())
    cells: NDArray[Any] = table["h3_uint64"].to_numpy()
    order = np.argsort(cells, kind="stable")
    cells = cells[order].astype(np.uint64)
    same = cells[1:] == cells[:-1]
    return Zones(
        cells,
        zones.indices.to_numpy()[order].astype(np.int32),
        zones.dictionary.to_pylist(),
        np.flatnonzero(np.append(same, False)),
    )


def point(random_: random.Random, zones: Zones, number: int) -> tuple[float, float]:
    if number % 3 == 0:
        lat = math.degrees(math.asin(random_.uniform(-1.0, 1.0)))
        return round(lat, 6), round(random_.uniform(-180.0, 180.0), 6)
    overlap = number % 3 == 2 and len(zones.shared)
    row = (
        int(zones.shared[random_.randrange(len(zones.shared))])
        if overlap
        else random_.randrange(len(zones.cells))
    )
    lat, lon = h3.cell_to_latlng(int(zones.cells[row]))
    if not overlap:
        lat = max(-90.0, min(90.0, lat + random_.uniform(-SPREAD, SPREAD)))
        lon = (lon + random_.uniform(-SPREAD, SPREAD) + 180.0) % 360.0 - 180.0
    return round(lat, 6), round(lon, 6)


def queries(data: Dataset, settings: AcceptanceSettings) -> list[Query]:
    zones = load(data)
    random_ = rng(settings, "timezone")
    result = []
    for number in range(settings.timezone_points):
        lat, lon = point(random_, zones, number)
        expected: Row = {"timezones": zones.at(h3.latlng_to_cell(lat, lon, RESOLUTION))}
        result.append(
            Query(
                f"timezone-{number:05d}",
                "timezone",
                "timezone",
                {"kind": "timezone", "values": [lat, lon]},
                expected,
                evidence=False,
            )
        )
    return result


def counts(data: Dataset) -> dict[str, int]:
    """Source rows, distinct cells, zones, and the rows of open-water zones."""
    zones = load(data)
    ocean = [code for code, name in enumerate(zones.names) if name.startswith(OCEAN)]
    return {
        "rows": len(zones.cells),
        "cells": len(np.unique(zones.cells)),
        "zones": len(zones.names),
        "ocean_rows": int(np.isin(zones.codes, ocean).sum()),
    }
