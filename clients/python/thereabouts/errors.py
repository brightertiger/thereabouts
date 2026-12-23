"""Public failures for pack discovery, integrity and lifecycle."""

# `timezone` has two ways forward; the command line prints the same text.
_TIMEZONE = (
    "timezone data is not installed. Install one of:\n"
    "thereabouts data install core      # answers on land, in every release\n"
    "thereabouts data install timezone  # small, also covers open water"
)


class GeocoderError(Exception):
    """Base class for offline geocoder failures."""

    code = "geocoder_error"


class DataNotInstalledError(GeocoderError):
    """The pack a lookup needs is not installed; `family` names it."""

    code = "data_not_installed"

    def __init__(self, family: str = "core") -> None:
        super().__init__(
            _TIMEZONE
            if family == "timezone"
            else f"{family} data is not installed. "
            f"Install it once with: thereabouts data install {family}"
        )
        self.family = family

    def __reduce__(self) -> tuple[type["DataNotInstalledError"], tuple[str]]:
        # The default would rebuild the error from its message, not its family.
        return type(self), (self.family,)


class ClosedGeocoderError(GeocoderError):
    """An operation was attempted after closing a geocoder."""

    code = "closed_geocoder"


class IncompatibleDataError(GeocoderError):
    """The selected pack requires a different reader or family."""

    code = "incompatible_data"


class CorruptPackError(GeocoderError):
    """A pack's checksum, record, or inventory failed validation."""

    code = "corrupt_pack"


class ResourceLimitError(GeocoderError, OSError):
    """The process ran out of file descriptors; raise the open-file limit."""

    code = "resource_limit"


class InvalidInputError(GeocoderError, ValueError):
    """A value could not be encoded or looked up; the pack itself is fine."""

    code = "invalid_input"


class InternalError(GeocoderError, RuntimeError):
    """A library invariant failed, such as a poisoned lock; please report it."""

    code = "internal_error"


class PackNotFoundError(GeocoderError, FileNotFoundError):
    """An explicitly selected pack directory does not exist."""

    code = "pack_not_found"


class WriterError(GeocoderError, ValueError):
    """A staging or output operation failed during dataset export."""

    code = "writer_error"


class WriterInputError(WriterError):
    """Dataset input, options or staging state prevents export."""

    code = "writer_input_error"
