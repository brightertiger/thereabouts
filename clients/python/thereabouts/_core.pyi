from collections.abc import Callable
from typing import Any

import numpy as np
from numpy.typing import NDArray

MAX_ARCHIVE_BYTES: int
MAX_UNPACKED_BYTES: int
DEFAULT_RELEASE_URL: str
GITHUB_API_URL: str
GITHUB_API_VARIABLE: str
TOKEN_VARIABLES: list[str]
DATASET_MANIFEST: str
DATASET_MANIFEST_FORMAT: int
MAX_ZIP_ENTRIES: int
INDEX_FORMAT: int
ARCHIVE_SUFFIX: str
WRITER_REVISION: str
CORE_REVISION: str
ERROR_KINDS: list[tuple[str, int, str]]
RESULT_FIELDS: list[str]

class Geocoder:
    def reverse(
        self, lat: float, lon: float, *, evidence: bool = False
    ) -> dict[str, Any]: ...
    def from_h3(self, cell: str, *, evidence: bool = False) -> dict[str, Any]: ...
    def reverse_columns(
        self, lat: NDArray[np.float64], lon: NDArray[np.float64]
    ) -> dict[str, NDArray[Any]]: ...
    def postal(
        self,
        code: str,
        *,
        country: str | None = None,
        limit: int | None = None,
        evidence: bool = False,
    ) -> dict[str, Any]: ...
    def postal_columns(
        self,
        codes: list[str],
        *,
        country: str | None = None,
        limit: int | None = None,
    ) -> dict[str, NDArray[Any]]: ...
    def airport(
        self,
        code: str,
        *,
        scheme: str | None = None,
        country: str | None = None,
        evidence: bool = False,
    ) -> dict[str, Any]: ...
    def airport_columns(
        self, codes: list[str], *, scheme: str | None = None, country: str | None = None
    ) -> dict[str, NDArray[Any]]: ...
    def locode(
        self, code: str, *, country: str | None = None, evidence: bool = False
    ) -> dict[str, Any]: ...
    def locode_columns(
        self, codes: list[str], *, country: str | None = None
    ) -> dict[str, NDArray[Any]]: ...
    def phone(
        self, number: str, *, country: str | None = None, evidence: bool = False
    ) -> dict[str, Any]: ...
    def phone_columns(self, numbers: list[str]) -> dict[str, NDArray[Any]]: ...
    def ip(self, address: str, *, evidence: bool = False) -> dict[str, Any]: ...
    def ip_columns(self, addresses: list[str]) -> dict[str, NDArray[Any]]: ...
    def plate(
        self,
        value: str,
        *,
        country: str | None = None,
        series: str | None = None,
        evidence: bool = False,
    ) -> dict[str, Any]: ...
    def plate_columns(
        self,
        values: list[str],
        *,
        country: str | None = None,
        series: str | None = None,
    ) -> dict[str, NDArray[Any]]: ...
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
    ) -> dict[str, Any]: ...
    def geocode_columns(
        self,
        names: list[str],
        *,
        country: str | None = None,
        subdivision: str | None = None,
        limit: int = 5,
        prefer: str | None = None,
        scope: str = "cities",
    ) -> dict[str, NDArray[Any]]: ...
    def nearest(
        self,
        lat: float,
        lon: float,
        kind: str,
        *,
        k: int = 3,
        max_km: float | None = None,
        country: str | None = None,
        airport_types: list[str] | None = None,
        min_population: int | None = None,
    ) -> dict[str, Any]: ...
    def timezone(self, lat: float, lon: float) -> dict[str, Any]: ...
    def close(self) -> None: ...

def open(
    path: str,
    *,
    verify: bool = False,
    core: Geocoder | None = None,
    max_open_files: int | None = None,
) -> Geocoder: ...
def write_pack(
    dataset_dir: str, family: str, output_dir: str, options: dict[str, Any]
) -> dict[str, Any]: ...
def archive_pack(pack_dir: str, output: str) -> dict[str, Any]: ...
def inspect_archive(path: str) -> dict[str, Any]: ...
def inspect_zip(path: str) -> dict[str, Any]: ...
def verify_pack(path: str) -> dict[str, Any]: ...
def pack_info(path: str) -> dict[str, Any]: ...
def data_directory(explicit: str | None = None) -> str: ...
def installed_pack(root: str, family: str) -> str: ...
def run_cli(argv: list[str] | None = None) -> int: ...
def platform_directory(platform: str) -> str: ...
def standardize(
    core_pack: Geocoder,
    postal_pack: Geocoder | None,
    text: str | None,
    structured: list[tuple[str, str]],
    parser: Callable[[str], Any] | None,
    level: str,
    resolution: int,
    country: str | None = None,
    prefer: str | None = None,
    fallback: bool = True,
    explain: bool = False,
) -> Any: ...
def standardize_options(
    level: str, resolution: int, country: str | None = None, prefer: str | None = None
) -> None: ...
def standardize_needs_parser(text: str | None) -> bool: ...
def standardize_iso_3166_2(
    code: str, name: str | None = None, country: str | None = None
) -> str | None: ...
