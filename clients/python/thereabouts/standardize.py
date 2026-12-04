"""`standardize`: free text, structured parts, a coordinate pair or an H3 cell to
one standard place record (country, subdivision and city with ISO codes, and an
H3 cell).

The rules and the record live in the Rust core, shared with the Node client and
the command line. This module holds the parser choice (text in, labelled parts
out; `repostal` by default when it is installed) and the record classes. Without
a parser, the core's parser-free path reads the text against the names index.
"""

from __future__ import annotations

from collections.abc import Callable, Iterable, Iterator, Mapping, Sequence
from dataclasses import asdict, dataclass
from functools import cache
from itertools import islice
from typing import TYPE_CHECKING, Any, TypeGuard

from . import _core
from .errors import DataNotInstalledError, IncompatibleDataError

if TYPE_CHECKING:
    from .geocoder import Geocoder

Parts = Sequence[tuple[str, str]]
Parser = Callable[[str], Parts]
"""Text in, labelled parts out: `(label, value)` pairs with libpostal's labels."""

STRUCTURED = ("city", "state", "postal")
BATCH = 256


@dataclass(frozen=True, slots=True)
class StandardCountry:
    alpha2: str
    alpha3: str | None
    numeric: str | None
    name: str


@dataclass(frozen=True, slots=True)
class StandardSubdivision:
    """`iso_3166_2` is null when the name does not match ISO 3166-2;
    `source_code` is the code the data uses."""

    iso_3166_2: str | None
    name: str | None
    source_code: str


@dataclass(frozen=True, slots=True)
class StandardCity:
    id: str
    name: str
    name_en: str | None


@dataclass(frozen=True, slots=True)
class StandardComponent:
    """A piece of the input text that was used, the level it named and how it
    matched (exact, alternate_name)."""

    text: str
    level: str
    match: str


@dataclass(frozen=True, slots=True)
class Standard:
    """The standard record. `level` is the finest level resolved, capped by the
    level asked for; finer fields are null. `h3` and `timezone` are set when the
    answer has a point (a city, a coordinate pair or a cell). `components` and
    `unparsed` explain text input; `candidates` rank an ambiguous answer."""

    status: str
    level: str | None
    country: StandardCountry | None = None
    subdivision: StandardSubdivision | None = None
    city: StandardCity | None = None
    timezone: str | None = None
    h3: str | None = None
    formatted: str | None = None
    components: tuple[StandardComponent, ...] = ()
    unparsed: tuple[str, ...] = ()
    candidates: tuple[Standard, ...] = ()

    def to_dict(self) -> dict[str, Any]:
        """`{"status": ..., "standard": {...}}`, the shape of the JSON contract."""
        data = asdict(self)
        status = data.pop("status")
        data["components"] = [asdict(c) for c in self.components]
        data["unparsed"] = list(self.unparsed)
        data["candidates"] = [c.to_dict()["standard"] for c in self.candidates]
        return {"status": status, "standard": data}

    @classmethod
    def from_dict(cls, value: Mapping[str, Any]) -> Standard:
        """The record of the core's `{"status": ..., "standard": {...}}` tree."""
        return _record(value["status"], value["standard"])


def _record(status: str, f: Mapping[str, Any]) -> Standard:
    return Standard(
        status,
        f["level"],
        StandardCountry(**f["country"]) if f["country"] else None,
        StandardSubdivision(**f["subdivision"]) if f["subdivision"] else None,
        StandardCity(**f["city"]) if f["city"] else None,
        f["timezone"],
        f["h3"],
        f["formatted"],
        tuple(StandardComponent(**c) for c in f["components"]),
        tuple(f["unparsed"]),
        tuple(_record("matched", c) for c in f["candidates"]),
    )


@dataclass(frozen=True)
class Options:
    level: str = "city"
    resolution: int = 8
    country: str | None = None
    prefer: str | None = None
    parser: Parser | str | None = "auto"
    fallback: bool = True  # parser answers nothing at city level: try segments


class _Repostal:
    """repostal as a `Parser`, with a batch form for `standardize_many`."""

    def __init__(
        self, model: str | None, threads: int | None = None, cached: bool = False
    ) -> None:
        import repostal

        self._parser = repostal.Parser(model, threads=threads, local_files_only=cached)

    def __call__(self, text: str) -> Parts:
        return [(c.label, c.value) for c in self._parser.parse(text).components]

    def many(self, texts: list[str]) -> list[Parts]:
        return [
            [(c.label, c.value) for c in r.components]
            for r in self._parser.parse_batch(texts)
        ]


@cache
def repostal_parser(model: str | None = None) -> Parser | None:
    """repostal with `model` (a bundle directory or model name; None: its default
    model, downloaded once on first use and cached), or None when repostal is not
    installed and no model was named."""
    try:
        return _Repostal(model)
    except ImportError as e:
        if _missing(e) and model is None:
            return None
        raise _unloadable(e) from e


def _missing(e: ImportError) -> bool:
    """repostal itself is not installed (not one of its own imports failing)."""
    return isinstance(e, ModuleNotFoundError) and e.name == "repostal"


def _unloadable(e: ImportError) -> Exception:
    if _missing(e):
        return e
    return RuntimeError(f"repostal is installed but cannot load here: {e}")


_cached: list[Parser] = []


def cached_parser() -> Parser | None:
    """repostal's default model when repostal is installed and the model is already
    cached, else None; never downloads (the MCP server's choice)."""
    if not _cached:
        try:
            _cached.append(_Repostal(None, cached=True))
        except FileNotFoundError:  # not cached
            return None
        except ImportError as e:
            if _missing(e):
                return None
            raise _unloadable(e) from e
    return _cached[0]


def _parser(choice: Parser | str | None) -> Parser | None:
    if choice is None or callable(choice):
        return choice
    return repostal_parser(None if choice == "auto" else choice)


MAX_TEXT = 256
"""The longest text one call reads (the core's limit), in characters."""


def options(
    level: str,
    resolution: int,
    country: str | None,
    prefer: str | None,
    parser: Parser | str | None,
) -> Options:
    """Check the public arguments (ValueError), as every call does."""
    whole = isinstance(resolution, int)
    _core.standardize_options(level, int(resolution) if whole else -1, country, prefer)
    return Options(level, int(resolution) if whole else 8, country, prefer, parser)


def _packs(
    g: Geocoder,
) -> tuple[_core.Geocoder, _core.Geocoder | None, Exception | None]:
    """The core handle, and the postal handle or why it is unusable: that error is
    raised only if the rules read a postcode."""
    core = g._handles.get("core")
    try:
        return core, g._handles.get("postal"), None
    except (DataNotInstalledError, IncompatibleDataError) as e:
        return core, None, e


def _call(
    g: Geocoder,
    text: str | None,
    structured: list[tuple[str, str]],
    parser: Parser | None,
    opts: Options,
    explain: bool = False,
) -> Any:
    core, postal, unusable = _packs(g)
    try:
        return _core.standardize(
            core,
            postal,
            text,
            structured,
            parser,
            opts.level,
            opts.resolution,
            opts.country,
            opts.prefer,
            opts.fallback,
            explain,
        )
    except DataNotInstalledError:
        if unusable is not None:
            raise unusable from None
        raise


def _arguments(
    text: object, parts: Mapping[str, object]
) -> tuple[str | None, list[tuple[str, str]]]:
    """Text (anything not a string reads as unusable text) and the given parts."""
    if unknown := set(parts) - set(STRUCTURED):
        raise TypeError(f"unexpected keyword arguments: {', '.join(sorted(unknown))}")
    structured = []
    for k, v in parts.items():
        if v is None:
            continue
        if not isinstance(v, str):
            raise TypeError(f"{k} must be a string")
        structured.append((k, v))
    if text is None or isinstance(text, str):
        return text, structured
    return ("   " if text else ""), structured


def standardize(
    g: Geocoder, text: object, parts: Mapping[str, object], opts: Options
) -> Standard:
    """One text, structured parts, a coordinate pair or an H3 cell. Structured
    parts are never dropped silently: a part the rules could not use is listed in
    `unparsed` and the status is `ambiguous`, not `matched`."""
    t, structured = _arguments(text, parts)
    given = any(v.strip(" ,;") for _, v in structured)
    parser = (
        _parser(opts.parser)
        if not given and _core.standardize_needs_parser(t)
        else None
    )
    return Standard.from_dict(_call(g, t, structured, parser, opts))


def _usable(text: object) -> TypeGuard[str]:
    return isinstance(text, str) and bool(text.strip())


def standardize_many(
    g: Geocoder, texts: Iterable[str | None], opts: Options
) -> Iterator[Standard]:
    """One record per input, in order, as the input streams in; anything that is
    not a non-empty string gives `invalid_input` in its place. A parser with a
    batch form parses BATCH texts at a time."""
    parser = _parser(opts.parser)
    many = getattr(parser, "many", None)
    it = iter(texts)
    while chunk := list(islice(it, BATCH)):
        good = [t for t in chunk if _usable(t) and _core.standardize_needs_parser(t)]
        parsed = dict(zip(good, many(good), strict=True)) if many and good else {}
        for t in chunk:
            if _usable(t):
                parts = parsed.get(t)
                fixed = parser if parts is None else (lambda _t, p=parts: p)
                yield Standard.from_dict(_call(g, t, [], fixed, opts))
            else:
                yield Standard("invalid_input", None)


def explain(
    g: Geocoder, text: str, parser: Parser | None, opts: Options
) -> tuple[Standard, dict[str, Any]]:
    """The record and the rules' own answer (status, level of the decision,
    country and state codes, city and its point, rule), for measuring."""
    record, flat = _call(g, text, [], parser, opts, explain=True)
    return Standard.from_dict(record), flat


def iso_3166_2(code: str, name: str | None, cc: str | None) -> str | None:
    """The ISO 3166-2 code of a data subdivision, or None."""
    return _core.standardize_iso_3166_2(code, name, cc)
