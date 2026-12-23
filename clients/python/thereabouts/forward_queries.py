"""Typed forward verbs over family handles; matching policy stays in Rust."""

from collections.abc import Iterable
from typing import Any

from numpy.typing import NDArray

from .errors import ClosedGeocoderError
from .handles import Handles
from .results import Result


def candidate_limit(limit: int | None) -> int | None:
    """None keeps the core's default; zero makes an unusable limit invalid_input."""
    if limit is None:
        return None
    return limit if isinstance(limit, int) and 1 <= limit <= 100 else 0


class ForwardQueries:
    def __init__(self, handles: Handles) -> None:
        self._handles = handles

    def _ensure_open(self) -> None:
        if self._handles.closed:
            raise ClosedGeocoderError("Geocoder is closed")

    def postal(
        self,
        code: str,
        *,
        country: str | None = None,
        limit: int | None = None,
        evidence: bool = False,
    ) -> Result:
        """Find a postal code in one country, or in every country that uses it.

        Without a country, a code used in several is ambiguous: candidates are
        ranked by population and capped at limit (default 5; no cap with a country).
        """
        self._ensure_open()
        return Result.from_dict(
            self._handles.get("postal").postal(
                code if isinstance(code, str) else "",
                country=country,
                limit=candidate_limit(limit),
                evidence=evidence,
            )
        )

    def postal_columns(
        self,
        codes: Iterable[str],
        *,
        country: str | None = None,
        limit: int | None = None,
    ) -> dict[str, NDArray[Any]]:
        """Return columns, plus offsets and columns for ambiguous candidates."""
        self._ensure_open()
        return self._handles.get("postal").postal_columns(
            [code if isinstance(code, str) else "" for code in codes],
            country=country,
            limit=candidate_limit(limit),
        )

    def airport(
        self,
        code: str,
        *,
        scheme: str | None = None,
        country: str | None = None,
        evidence: bool = False,
    ) -> Result:
        """Find an airport by IATA/ICAO, or an explicitly selected code scheme."""
        self._ensure_open()
        return Result.from_dict(
            self._handles.get("airports").airport(
                code if isinstance(code, str) else "",
                scheme=scheme,
                country=country,
                evidence=evidence,
            )
        )

    def airport_columns(
        self,
        codes: Iterable[str],
        *,
        scheme: str | None = None,
        country: str | None = None,
    ) -> dict[str, NDArray[Any]]:
        """Return airport columns and ambiguous candidate columns."""
        self._ensure_open()
        return self._handles.get("airports").airport_columns(
            [code if isinstance(code, str) else "" for code in codes],
            scheme=scheme,
            country=country,
        )

    def locode(
        self, code: str, *, country: str | None = None, evidence: bool = False
    ) -> Result:
        """Find a locode code within an explicitly named country."""
        self._ensure_open()
        return Result.from_dict(
            self._handles.get("locode").locode(
                code if isinstance(code, str) else "",
                country=country,
                evidence=evidence,
            )
        )

    def locode_columns(
        self, codes: Iterable[str], *, country: str | None = None
    ) -> dict[str, NDArray[Any]]:
        """Return columns, plus offsets and columns for ambiguous candidates."""
        self._ensure_open()
        return self._handles.get("locode").locode_columns(
            [code if isinstance(code, str) else "" for code in codes], country=country
        )

    def phone(
        self, number: str, *, country: str | None = None, evidence: bool = False
    ) -> Result:
        """Find the longest published prefix of an international E.164 number."""
        self._ensure_open()
        return Result.from_dict(
            self._handles.get("phone").phone(
                number if isinstance(number, str) else "",
                country=country,
                evidence=evidence,
            )
        )

    def phone_columns(self, numbers: Iterable[str]) -> dict[str, NDArray[Any]]:
        """Return phone prefix columns and ambiguous country candidates."""
        self._ensure_open()
        return self._handles.get("phone").phone_columns(
            [number if isinstance(number, str) else "" for number in numbers]
        )

    def ip(self, address: str, *, evidence: bool = False) -> Result:
        """Find the published interval containing an IPv4 or IPv6 address."""
        self._ensure_open()
        return Result.from_dict(
            self._handles.get("ip").ip(
                address if isinstance(address, str) else "",
                evidence=evidence,
            )
        )

    def ip_columns(self, addresses: Iterable[str]) -> dict[str, NDArray[Any]]:
        """Return ip interval columns."""
        self._ensure_open()
        return self._handles.get("ip").ip_columns(
            [address if isinstance(address, str) else "" for address in addresses]
        )

    def plate(
        self,
        value: str,
        *,
        country: str | None = None,
        series: str | None = None,
        evidence: bool = False,
    ) -> Result:
        """Find registration evidence; supplied country context remains exact."""
        self._ensure_open()
        return Result.from_dict(
            self._handles.get("plates").plate(
                value if isinstance(value, str) else "",
                country=country,
                series=series,
                evidence=evidence,
            )
        )

    def plate_columns(
        self,
        values: Iterable[str],
        *,
        country: str | None = None,
        series: str | None = None,
    ) -> dict[str, NDArray[Any]]:
        """Return plate columns and ranked format-country candidates."""
        self._ensure_open()
        return self._handles.get("plates").plate_columns(
            [v if isinstance(v, str) else "" for v in values],
            country=country,
            series=series,
        )

    def geocode(
        self,
        name: str,
        *,
        country: str | None = None,
        subdivision: str | None = None,
        limit: int = 5,
        prefer: str | None = None,
        scope: str = "cities",
        evidence: bool = False,
    ) -> Result:
        """Finds towns and cities by name. Street addresses are not supported.

        Country and subdivision are hard filters. Multiple cities remain
        ambiguous unless prefer="population" explicitly selects the first.
        """
        self._ensure_open()
        return Result.from_dict(
            self._handles.get("core").geocode(
                name if isinstance(name, str) else "",
                country=country,
                subdivision=subdivision,
                limit=limit if isinstance(limit, int) and 1 <= limit <= 100 else 0,
                prefer=prefer,
                scope=scope,
                evidence=evidence,
            )
        )

    def geocode_columns(
        self,
        names: Iterable[str],
        *,
        country: str | None = None,
        subdivision: str | None = None,
        limit: int = 5,
        prefer: str | None = None,
        scope: str = "cities",
    ) -> dict[str, NDArray[Any]]:
        """Return city columns and ranked candidate columns for each input name."""
        self._ensure_open()
        return self._handles.get("core").geocode_columns(
            [name if isinstance(name, str) else "" for name in names],
            country=country,
            subdivision=subdivision,
            limit=limit if isinstance(limit, int) and 1 <= limit <= 100 else 0,
            prefer=prefer,
            scope=scope,
        )
