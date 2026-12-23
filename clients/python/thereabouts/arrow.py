"""Arrow output of the column API, behind the optional `arrow` extra."""

from collections.abc import Callable, Sequence
from typing import Any

import numpy as np
from numpy.typing import NDArray

try:
    import pyarrow as pa
except ModuleNotFoundError as exc:
    raise ModuleNotFoundError(
        "reverse_table needs PyArrow; install it with: "
        'pip install "thereabouts[arrow]"',
        name=exc.name,
    ) from exc

Columns = dict[str, NDArray[Any]]


def _coordinates(values: Any, name: str) -> NDArray[np.float64]:
    """One coordinate column as float64, with NaN for a missing value."""
    if not hasattr(values, "__arrow_c_stream__"):
        values = [pa.array(values, from_pandas=True)]
    column = pa.chunked_array(values)
    kind = column.type
    if not (
        pa.types.is_floating(kind)
        or pa.types.is_integer(kind)
        or pa.types.is_decimal(kind)
        or pa.types.is_null(kind)
    ):
        raise TypeError(f"{name} must hold numbers, not {kind}")
    return np.asarray(column.cast(pa.float64()).to_numpy(), dtype=np.float64)


def _column(source: Columns, name: str, missing: NDArray[np.bool_]) -> "pa.Array[Any]":
    values = source[name]
    if f"{name}_categories" in source:
        # A missing string has code -1; as a null index it stays null in take.
        codes = pa.array(values, pa.int32(), mask=(values < 0) | missing)
        return pa.array(source[f"{name}_categories"], pa.string()).take(codes)
    return pa.array(values, mask=~source[f"{name}_valid"] | missing)


def reverse_table(
    lookup: Callable[[NDArray[Any], NDArray[Any]], Columns],
    lat: Any,
    lon: Any,
    columns: Sequence[str] | None,
) -> pa.Table:
    """Build the table from `lookup`, which is Geocoder.reverse_columns."""
    # An empty lookup names the columns, so a typo fails before a long run.
    empty = lookup(np.empty(0), np.empty(0))
    known = [name for name in empty if not name.endswith(("_categories", "_valid"))]
    chosen = known if columns is None else list(columns)
    if unknown := [name for name in chosen if name not in known]:
        raise ValueError(f"Unknown columns {unknown}; choose from: {', '.join(known)}")
    lats, lons = _coordinates(lat, "lat"), _coordinates(lon, "lon")
    if len(lats) != len(lons):
        raise ValueError("lat and lon must have equal lengths")
    missing = np.isnan(lats) | np.isnan(lons)
    found = lookup(lats, lons)
    return pa.table({name: _column(found, name, missing) for name in chosen})
