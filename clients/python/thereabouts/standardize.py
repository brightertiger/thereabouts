"""`standardize`: free text, structured parts, a coordinate pair or an H3 cell to
one standard place record (country, subdivision and city with ISO codes, and an
H3 cell).

Text goes through a parser (text in, labelled parts out; `repostal` by default
when it is installed) and then through rule-based linking over the client's own
`geocode`, `postal` and `reverse` calls. Without a parser, a parser-free path
reads the text against the names index directly. Needs the `standardize` extra
(`pycountry`, `h3`); the parser needs the `repostal` extra.
"""

from __future__ import annotations

import re
from collections.abc import Callable, Iterable, Iterator, Mapping, Sequence
from dataclasses import asdict, dataclass
from functools import cache
from itertools import islice
from typing import TYPE_CHECKING, Any, TypeGuard

import h3
import pycountry

from . import _linker as rules

if TYPE_CHECKING:
    from .forward_queries import ForwardQueries
    from .geocoder import Geocoder
    from .results import Result

Parts = Sequence[tuple[str, str]]
Parser = Callable[[str], Parts]
"""Text in, labelled parts out: `(label, value)` pairs with libpostal's labels."""

LEVELS = ("country", "state", "city")
STRUCTURED = ("city", "state", "postal")
STREET = frozenset(
    {
        "house",
        "category",
        "near",
        "house_number",
        "road",
        "unit",
        "level",
        "staircase",
        "entrance",
        "po_box",
    }
)
COORDINATES = re.compile(r"^\s*([-+]?\d{1,2}\.\d+)\s*[,;\s]\s*([-+]?\d{1,3}\.\d+)\s*$")
H3_CELL = re.compile(r"^\s*(8[0-9a-fA-F]{14})\s*$")
BATCH = 256


@dataclass(frozen=True, slots=True)
class StandardCountry:
    alpha2: str
    alpha3: str | None
    numeric: str | None
    name: str


@dataclass(frozen=True, slots=True)
class StandardSubdivision:
    """`iso_3166_2` is null when the name does not match ISO 3166-2 (via pycountry);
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

    def __init__(self, model: str | None, threads: int | None = None) -> None:
        import repostal

        self._parser = repostal.Parser(model, threads=threads)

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
    except ImportError:
        if model is None:
            return None
        raise


def _parser(choice: Parser | str | None) -> Parser | None:
    if choice is None or callable(choice):
        return choice
    return repostal_parser(None if choice == "auto" else choice)


def options(
    level: str,
    resolution: int,
    country: str | None,
    prefer: str | None,
    parser: Parser | str | None,
) -> Options:
    """Check the public arguments."""
    if level not in LEVELS:
        raise ValueError(f"level must be one of {', '.join(LEVELS)}")
    if not isinstance(resolution, int) or not 0 <= resolution <= 8:
        raise ValueError("resolution must be an integer from 0 to 8")
    if prefer not in (None, "population"):
        raise ValueError('prefer must be None or "population"')
    cc = None
    if country is not None and not (cc := rules.country_code(country)):
        raise ValueError(f"unknown country {country!r}")
    return Options(level, resolution, cc, prefer, parser)


def standardize(
    g: Geocoder, text: str | None, parts: Mapping[str, str | None], opts: Options
) -> Standard:
    """One text, structured parts, a coordinate pair or an H3 cell. Structured
    parts are never dropped silently: a part the rules could not use is listed in
    `unparsed` and the status is `ambiguous`, not `matched`."""
    if unknown := set(parts) - set(STRUCTURED):
        raise TypeError(f"unexpected keyword arguments: {', '.join(sorted(unknown))}")
    given = {k: v.strip(" ,;") for k, v in parts.items() if v and v.strip(" ,;")}
    if given or (text is None and opts.country):
        if text:
            raise TypeError("give text or structured parts, not both")
        labelled = [("postcode" if k == "postal" else k, v) for k, v in given.items()]
        answer = rules.link(labelled, g, opts.country)
        unused = [v for v in given.values() if v not in {u[0] for u in answer.used}]
        if unused and answer.status == "matched":
            answer.status, answer.level = "ambiguous", "city"
        return _from_answer(answer, opts, unused)
    if not _usable(text):
        return Standard("invalid_input", None)
    return _text(g, text, _parser(opts.parser), opts, None)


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
        good = [t for t in chunk if _usable(t)]
        parsed = iter(many(good) if many and good else [None] * len(good))
        for t in chunk:
            if _usable(t):
                yield _text(g, t, parser, opts, next(parsed))
            else:
                yield Standard("invalid_input", None)


def _text(
    g: Geocoder, text: str, parser: Parser | None, opts: Options, parts: Parts | None
) -> Standard:
    if m := COORDINATES.match(text):
        lat, lon = float(m[1]), float(m[2])
        if -90 <= lat <= 90 and -180 <= lon <= 180:
            r = g.reverse(lat=lat, lon=lon)
            return _from_point(r, h3.latlng_to_cell(lat, lon, opts.resolution), opts)
    if m := H3_CELL.match(text):
        cell = m[1].lower()
        if h3.is_valid_cell(cell):
            res = h3.get_resolution(cell)
            out = (
                h3.cell_to_parent(cell, opts.resolution)
                if opts.resolution <= res
                else h3.cell_to_center_child(cell, opts.resolution)
            )
            core = cell if res <= 8 else h3.cell_to_parent(cell, 8)  # from_h3: 0-8
            return _from_point(g.from_h3(core), out, opts)
    answer, unparsed = link_text(g, text, parser, opts, parts)
    return _from_answer(answer, opts, unparsed)


def link_text(
    g: ForwardQueries,
    text: str,
    parser: Parser | None,
    opts: Options,
    parts: Parts | None = None,
) -> tuple[rules.Answer, list[str]]:
    """The linking rules for one text: the parser's parts, falling back to the
    parser-free path over the non-street text when the parts give no city; with no
    parser, the parser-free path, routed by script."""
    if parser is None:
        answer = _segments(g, text, opts)
        unparsed = _unused(text, answer)
    else:
        parts = parts if parts is not None else parser(text)
        answer = rules.link(parts, g, opts.country)
        street = [v for label, v in parts if label in STREET]
        if opts.fallback and not (
            answer.status == "matched" and answer.level == "city"
        ):
            rest = text
            for v in street:
                rest = rest.replace(v, " ", 1)
            if (
                rest.strip(" ,;")
                and (alt := _segments(g, rest, opts)).status == "matched"
                and (alt.level == "city" or answer.status == "not_found")
                and (answer.country in (None, alt.country))
            ):
                answer = alt
                answer.rule = "fallback:" + answer.rule
        if answer.status == "not_found":
            answer.used = []
        used = {u[0] for u in answer.used}
        unparsed = street + [
            v for label, v in parts if label not in STREET and v not in used
        ]
    if opts.prefer == "population":
        answer = rules.most_populous(answer)
    return answer, unparsed


def _segments(g: ForwardQueries, text: str, opts: Options) -> rules.Answer:
    return rules.segments(text, g, opts.country, support=not rules.ranked_script(text))


def _unused(text: str, answer: rules.Answer) -> list[str]:
    rest = text
    for used, *_ in answer.used:
        rest = rest.replace(used, "\n", 1)
    return [p for s in rules.SEP.split(rest) if (p := s.strip(" ,;-"))]


# ---- projection to the standard record ------------------------------------------


@cache
def _country(cc: str) -> StandardCountry:
    c = pycountry.countries.get(alpha_2=cc)
    if c is None:
        return StandardCountry(cc, None, None, cc)
    name = getattr(c, "common_name", None) or c.name
    return StandardCountry(cc, c.alpha_3, c.numeric, name)


@cache
def iso_3166_2(code: str, name: str | None, cc: str | None) -> str | None:
    """The ISO 3166-2 code of a subdivision: the data's code when ISO lists it,
    else the ISO subdivision of that country with the same name."""
    if pycountry.subdivisions.get(code=code):  # type: ignore[no-untyped-call]
        return code
    n = rules.norm(name)
    cc = cc or code.split("-")[0]
    subs = pycountry.subdivisions.get(country_code=cc)  # type: ignore[no-untyped-call]
    for sub in subs or ():
        if rules.norm(sub.name) == n:
            return str(sub.code)
    return None


def _fields(
    answer: rules.Answer, level: str
) -> tuple[StandardCountry | None, StandardSubdivision | None, StandardCity | None]:
    """Country, subdivision and city of an answer, down to `level`."""
    rank = LEVELS.index(level)
    country = _country(answer.country) if answer.country else None
    place = answer.place
    if place and place.country and country:
        country = StandardCountry(
            country.alpha2, country.alpha3, country.numeric, place.country.name
        )
    sub = None
    if answer.state and rank >= 1:
        sub = StandardSubdivision(
            iso_3166_2(answer.state, answer.state_name, answer.country),
            answer.state_name,
            answer.state,
        )
    city = None
    if place and place.city and rank >= 2:
        city = StandardCity(place.city.id, place.city.name, place.city.name_en)
    return country, sub, city


def _level_of(country: object, sub: object, city: object) -> str | None:
    return "city" if city else "state" if sub else "country" if country else None


def _project(
    answer: rules.Answer, level: str
) -> tuple[str, str | None, tuple[Any, ...]]:
    """Status and level as seen from the level asked for: an ambiguity finer than
    that level is a match when the coarser field is shared."""
    fields = _fields(answer, level)
    got = _level_of(*fields)
    status = answer.status
    if (
        status == "ambiguous"
        and got == level
        and LEVELS.index(answer.level or "city") > LEVELS.index(level)
    ):
        status = "matched"
    if status == "not_found":
        return status, None, (None, None, None)
    return status, got, fields


def _from_answer(
    answer: rules.Answer, opts: Options, unparsed: Sequence[str] = ()
) -> Standard:
    status, level, (country, sub, city) = _project(answer, opts.level)
    tz = cell = None
    if city and answer.place and (point := rules.point_of(answer.place)):
        tz, cell = answer.place.timezone, h3.latlng_to_cell(*point, opts.resolution)
    candidates: tuple[Standard, ...] = ()
    if status == "ambiguous":
        readings = [rules.reading(k) for k in answer.readings]
        cities = [rules._city(c, "") for c in answer.candidates]
        candidates = tuple(_from_answer(a, opts) for a in (readings + cities)[:10])
    return Standard(
        status,
        level,
        country,
        sub,
        city,
        tz,
        cell,
        _formatted(country, sub, city),
        tuple(StandardComponent(*u) for u in answer.used),
        tuple(unparsed),
        candidates,
    )


def _from_point(r: Result, cell: str, opts: Options) -> Standard:
    """A coordinate pair or a cell: `reverse` answers; the cell is the input's."""
    answer = rules.Answer(
        r.status if r.status in ("matched", "ambiguous") else "not_found",
        "city" if r.city else "state" if r.state else "country",
        r.country.code if r.country else None,
        r.state.code if r.state else None,
        r.state.name if r.state else None,
        place=r if r.city else None,
        rule="reverse",
    )
    status, level, (country, sub, city) = _project(answer, opts.level)
    if r.status == "invalid_input":
        return Standard("invalid_input", None)
    return Standard(
        status,
        level,
        country,
        sub,
        city,
        r.timezone,
        cell,
        _formatted(country, sub, city),
    )


def _formatted(
    country: StandardCountry | None,
    sub: StandardSubdivision | None,
    city: StandardCity | None,
) -> str | None:
    names = [x.name for x in (city, sub, country) if x and x.name]
    return ", ".join(dict.fromkeys(names)) or None
