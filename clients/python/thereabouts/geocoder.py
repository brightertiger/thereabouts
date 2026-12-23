"""Synchronous offline lookups with explicit coordinates and no downloads."""

from collections.abc import Iterable, Iterator, Mapping, Sequence
from pathlib import Path
from threading import Lock
from types import TracebackType
from typing import TYPE_CHECKING, Any, Protocol

import numpy as np
from numpy.typing import NDArray

from . import standardize as std
from .forward_queries import ForwardQueries
from .handles import Handles
from .results import Nearest, Result, TimezoneResult
from .standardize import Parser, Standard

if TYPE_CHECKING:
    import pyarrow as pa


class Coordinates(Protocol):
    """Named coordinate attributes accepted by reverse_many."""

    @property
    def lat(self) -> float: ...

    @property
    def lon(self) -> float: ...


class Geocoder(ForwardQueries):
    """Open selected families or discover installed packs from one dataset version.

    Forward families use the selected core's pinned catalogue for city detail and
    timezone. A standalone forward path retains source points and country/state
    context; city detail and timezone are null. Use packs to attach a core path.
    """

    def __init__(
        self,
        pack: str | Path | None = None,
        *,
        data_dir: str | Path | None = None,
        verify: bool = False,
        packs: Mapping[str, str | Path] | None = None,
    ) -> None:
        super().__init__(Handles(pack, packs, data_dir, verify))

    def reverse(self, *, lat: float, lon: float, evidence: bool = False) -> Result:
        """Return a flat result; invalid coordinates have status invalid_input."""
        self._ensure_open()
        if any(
            isinstance(v, (bool, np.bool_))
            or not isinstance(v, (int, float, np.integer, np.floating))
            for v in (lat, lon)
        ):
            return Result.from_dict(
                self._handles.get("core").reverse(float("nan"), 0.0)
            )
        return Result.from_dict(
            self._handles.get("core").reverse(lat, lon, evidence=evidence)
        )

    def from_h3(self, cell: str, *, evidence: bool = False) -> Result:
        """Find the stored ancestor of a valid H3 cell at resolution zero to eight."""
        self._ensure_open()
        return Result.from_dict(
            self._handles.get("core").from_h3(
                cell if isinstance(cell, str) else "", evidence=evidence
            )
        )

    def reverse_many(
        self,
        points: Iterable[Mapping[str, float] | Coordinates],
        *,
        evidence: bool = False,
    ) -> Iterator[Result]:
        """Yield named mappings or coordinate objects in order; reject bare tuples."""
        self._ensure_open()
        for point in points:
            self._ensure_open()
            try:
                if isinstance(point, Mapping):
                    lat, lon = point["lat"], point["lon"]
                else:
                    lat, lon = point.lat, point.lon
            except (KeyError, AttributeError) as exc:
                raise TypeError(
                    "Each point must have named lat and lon fields"
                ) from exc
            yield self.reverse(lat=lat, lon=lon, evidence=evidence)

    def reverse_columns(
        self, lat: NDArray[Any], lon: NDArray[Any]
    ) -> dict[str, NDArray[Any]]:
        """Return dictionary string codes/categories and numeric *_valid masks."""
        self._ensure_open()
        if lat.ndim != 1 or lon.ndim != 1:
            raise ValueError("lat and lon must be one-dimensional")
        if lat.dtype.kind not in "ifu" or lon.dtype.kind not in "ifu":
            raise TypeError("lat and lon must have numeric, non-boolean dtypes")
        return self._handles.get("core").reverse_columns(
            np.asarray(lat, dtype=np.float64), np.asarray(lon, dtype=np.float64)
        )

    def reverse_table(
        self, lat: Any, lon: Any, columns: Sequence[str] | None = None
    ) -> "pa.Table":
        """Reverse geocode two coordinate columns into a pyarrow.Table, row for row.

        lat and lon are lists, or NumPy, pandas, Polars or Arrow columns of
        numbers. columns picks and orders the output (default: all), by the names
        reverse_columns uses. Missing values are Arrow nulls, and a row whose lat
        or lon is null or NaN is null throughout. Needs thereabouts[arrow].
        """
        from .arrow import reverse_table

        return reverse_table(self.reverse_columns, lat, lon, columns)

    def standardize(
        self,
        text: str | None = None,
        *,
        level: str = "city",
        resolution: int = 8,
        country: str | None = None,
        prefer: str | None = None,
        parser: Parser | str | None = "auto",
        **parts: str | None,
    ) -> Standard:
        """Resolve free text, a coordinate pair or an H3 cell to a standard record.

        Structured input instead of text: city=, state=, postal= (and country=);
        a part that cannot be used is listed in unparsed and the status is
        ambiguous. level caps the answer (country, state, city); resolution is
        the H3 resolution of the record (0 to 8). country is a hard filter.
        prefer="population" picks the most populous city instead of answering
        ambiguous. parser is "auto" (repostal's default model when repostal is
        installed, downloaded once and cached; else no parser), None (no parser,
        no model download), a repostal model or bundle directory, or a callable
        from text to (label, value) pairs.
        """
        self._ensure_open()
        opts = std.options(level, resolution, country, prefer, parser)
        return std.standardize(self, text, parts, opts)

    def standardize_many(
        self,
        texts: Iterable[str | None],
        *,
        level: str = "city",
        resolution: int = 8,
        country: str | None = None,
        prefer: str | None = None,
        parser: Parser | str | None = "auto",
    ) -> Iterator[Standard]:
        """Yield `standardize` of each text, one record per input, in order, as
        the input streams in; None or empty text gives invalid_input in place."""
        self._ensure_open()
        opts = std.options(level, resolution, country, prefer, parser)
        return std.standardize_many(self, texts, opts)

    def nearest(  # noqa: PLR0913 (the designed keyword-only signature)
        self,
        lat: float,
        lon: float,
        kind: str,
        *,
        k: int = 3,
        max_km: float | None = None,
        country: str | None = None,
        airport_types: str | Iterable[str] | None = None,
        min_population: int | None = None,
    ) -> Nearest:
        """Return the k nearest airports, cities or postal codes, nearest first.

        Needs only the nearest pack. kind is "airport", "city" or "postal".
        airport_types (airport only) takes OurAirports type names or "any";
        None means large_airport and medium_airport. min_population (city only)
        defaults to 100,000. Out-of-range input has status invalid_input.
        """
        self._ensure_open()
        if kind not in ("airport", "city", "postal"):
            raise ValueError("kind must be airport, city or postal")
        if any(
            isinstance(v, (bool, np.bool_))
            or not isinstance(v, (int, float, np.integer, np.floating))
            for v in (lat, lon)
        ):
            lat, lon = float("nan"), 0.0
        types = [airport_types] if isinstance(airport_types, str) else airport_types
        whole = _whole(k, "k")
        return Nearest.from_dict(
            self._handles.get("nearest").nearest(
                float(lat),
                float(lon),
                kind,
                # A k the binding cannot hold becomes 0: the core says invalid_input.
                k=whole if whole is not None and 0 <= whole < 2**63 else 0,
                max_km=max_km,
                country=country,
                airport_types=None if types is None else list(types),
                min_population=_population(min_population),
            )
        )

    def timezone(self, lat: float, lon: float) -> TimezoneResult:
        """Return the IANA timezone at a coordinate, on land or at sea.

        Reads the timezone pack, or the core pack when that is absent: core
        answers on land only, and at sea its hint names the pack. Where zones overlap
        the status is ambiguous, timezone is None and timezones lists them.
        Out-of-range input has status invalid_input.
        """
        self._ensure_open()
        if any(
            isinstance(v, (bool, np.bool_))
            or not isinstance(v, (int, float, np.integer, np.floating))
            for v in (lat, lon)
        ):
            lat, lon = float("nan"), 0.0
        reader = self._handles.first("timezone", "core")
        return TimezoneResult.from_dict(reader.timezone(float(lat), float(lon)))

    def close(self) -> None:
        """Release this handle; repeated close calls are harmless."""
        self._handles.close()

    def __enter__(self) -> "Geocoder":
        self._ensure_open()
        return self

    def __exit__(
        self,
        exc_type: type[BaseException] | None,
        exc_value: BaseException | None,
        traceback: TracebackType | None,
    ) -> None:
        self.close()


def _whole(value: object, name: str) -> int | None:
    """An integral number as int, None for a non-integral one; ValueError for a
    value that is not a number at all."""
    if isinstance(value, (bool, np.bool_)) or not isinstance(
        value, (int, float, np.integer, np.floating)
    ):
        raise ValueError(f"{name} must be a whole number")
    if isinstance(value, (float, np.floating)):
        return int(value) if float(value).is_integer() else None
    return int(value)


def _population(value: object) -> int | None:
    """min_population as the binding's unsigned integer, or ValueError."""
    if value is None:
        return None
    whole = _whole(value, "min_population")
    if whole is None or not 0 <= whole < 2**64:
        raise ValueError("min_population must be a whole number of 0 or more")
    return whole


_default: Geocoder | None = None
_default_lock = Lock()


def reverse(*, lat: float, lon: float, evidence: bool = False) -> Result:
    """Lazily open the default installed core pack, without network access."""
    global _default
    if _default is None:
        with _default_lock:
            if _default is None:
                _default = Geocoder()
    return _default.reverse(lat=lat, lon=lon, evidence=evidence)
