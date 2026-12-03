"""Rules that link address text, or a parser's labelled parts, to places.

No training and no data of its own: country and subdivision names come from
`pycountry`, city names from the core pack's names index through `geocode`, and
postcodes from `postal`. Two entry points:

- `link(parts)`: labelled parts from a parser (city, state, country, postcode,
  with suburb and city_district as evidence). Street parts never reach a lookup.
- `segments(text)`: no parser. Every short span of the text is a candidate name;
  a city is accepted only with support from elsewhere in the text.

The rules and their measured accuracy are listed in docs/clients/standardize.md.
"""

from __future__ import annotations

import math
import re
import unicodedata
from collections import defaultdict
from collections.abc import Iterable, Sequence
from dataclasses import dataclass, field, replace
from typing import TYPE_CHECKING

import pycountry

if TYPE_CHECKING:
    from .forward_queries import ForwardQueries
    from .results import Result

GOOD = ("exact", "alternate_name")  # a fuzzy name match never names a city
NEAR_KM = 25.0
EVIDENCE = ("suburb", "city_district")  # parser labels tried as a city, with support


def norm(text: str | None) -> str:
    """Fold accents and case and turn punctuation into spaces."""
    if not text:
        return ""
    text = unicodedata.normalize("NFKD", text)
    text = "".join(c for c in text if not unicodedata.combining(c))
    text = re.sub(r"[^\w\s]", " ", text.lower().replace("ß", "ss"))
    return re.sub(r"\s+", " ", text).strip()


# Country words people write that pycountry does not list.
ALIASES = {
    "uk": "GB", "u k": "GB", "great britain": "GB", "britain": "GB",
    "england": "GB", "scotland": "GB", "wales": "GB", "northern ireland": "GB",
    "us": "US", "u s": "US", "usa": "US", "u s a": "US", "america": "US",
    "united states": "US", "united states of america": "US", "russia": "RU",
    "россия": "RU", "rossiya": "RU", "south korea": "KR", "korea": "KR",
    "한국": "KR", "대한민국": "KR", "holland": "NL", "the netherlands": "NL",
    "netherlands": "NL", "nederland": "NL", "deutschland": "DE", "espana": "ES",
    "italia": "IT", "brasil": "BR", "mexico": "MX", "turkiye": "TR",
    "turkey": "TR", "uae": "AE", "ksa": "SA", "saudi": "SA", "ivory coast": "CI",
    "czechia": "CZ", "viet nam": "VN", "vietnam": "VN", "日本": "JP", "中国": "CN",
    "taiwan": "TW", "台灣": "TW", "台湾": "TW", "polska": "PL", "bharat": "IN",
    "nz": "NZ",
}  # fmt: skip
# Country names on any span; short words that are also codes count as codes only.
COUNTRY_NAMES = dict(ALIASES)
for _c in pycountry.countries:
    for _attr in ("name", "official_name", "common_name"):
        if _value := getattr(_c, _attr, None):
            COUNTRY_NAMES.setdefault(norm(_value), _c.alpha_2)
for _short in ("us", "u s", "uk", "u k", "nz", "uae", "ksa", "usa", "u s a"):
    COUNTRY_NAMES.pop(_short, None)
COUNTRY_CODES = {c.alpha_2.lower(): c.alpha_2 for c in pycountry.countries}
COUNTRY_CODES |= {c.alpha_3.lower(): c.alpha_2 for c in pycountry.countries}
COUNTRY_CODES |= {"uk": "GB", "usa": "US", "uae": "AE", "ksa": "SA", "nz": "NZ"}
# Top-level subdivisions by normalised name and by code suffix (NSW, KA, TX).
STATE_NAMES: dict[str, set[str]] = defaultdict(set)
STATE_SUFFIXES: dict[str, set[str]] = defaultdict(set)
for _s in pycountry.subdivisions:
    if not _s.parent_code:
        STATE_NAMES[norm(_s.name)].add(_s.code)
        STATE_SUFFIXES[_s.code.split("-", 1)[1].lower()].add(_s.code)


def country_code(text: str | None) -> str | None:
    """ISO alpha-2 for a country name, alias or code, or None."""
    n = norm(text)
    if not n or text is None:
        return None
    code = COUNTRY_NAMES.get(n) or COUNTRY_CODES.get(n.replace(" ", ""))
    if code:
        return code
    try:
        return str(pycountry.countries.lookup(text.strip()).alpha_2)
    except LookupError:
        return None


def state_codes(text: str, country: str | None = None) -> set[str]:
    """ISO 3166-2 codes a subdivision name or code suffix may mean."""
    n = norm(text)
    codes = STATE_NAMES.get(n, set()) | STATE_SUFFIXES.get(n.replace(" ", ""), set())
    return {c for c in codes if not country or c.startswith(country + "-")}


def state_name(code: str) -> str | None:
    sub = pycountry.subdivisions.get(code=code)  # type: ignore[no-untyped-call]
    return str(sub.name) if sub else None


@dataclass
class Answer:
    """What the rules decided, before projection to the standard record.

    `level` is the level the answer is about: for `ambiguous` it is where the
    ambiguity lies, and `country`/`state` hold what every candidate shares.
    """

    status: str  # matched, ambiguous, not_found
    level: str | None = None  # city, state, country
    country: str | None = None
    state: str | None = None
    state_name: str | None = None
    place: Result | None = None  # the city, when matched at city level
    candidates: tuple[Result, ...] = ()
    used: list[tuple[str, str, str]] = field(default_factory=list)  # text, level, match
    rule: str = ""


def _city(c: Result, rule: str) -> Answer:
    return Answer(
        "matched",
        "city",
        c.country.code if c.country else None,
        c.state.code if c.state else None,
        c.state.name if c.state else None,
        place=c,
        rule=rule,
    )


def _shared(
    cands: Sequence[Result], rule: str, cc: str | None = None, code: str | None = None
) -> Answer:
    """Ambiguous between cities: keep the country and state every one shares."""
    ccs = {c.country.code for c in cands if c.country}
    states = {c.state for c in cands}
    a = Answer("ambiguous", "city", candidates=tuple(cands), rule=rule)
    a.country = ccs.pop() if len(ccs) == 1 else cc
    if len(states) == 1 and (st := states.pop()) is not None:
        a.state, a.state_name = st.code, st.name
    elif code:
        a.state, a.state_name = code, state_name(code)
    return a


def _coarse(cc: str | None, codes: set[str], rule: str) -> Answer | None:
    """No city: answer at state level for one state code, else at country level."""
    if len(codes) == 1:
        code = next(iter(codes))
        return Answer(
            "matched",
            "state",
            code.split("-")[0],
            code,
            state_name(code),
            rule=rule + ">state",
        )
    if codes and not cc and len({c.split("-")[0] for c in codes}) == 1:
        cc = next(iter(codes)).split("-")[0]
    if cc:
        return Answer("matched", "country", cc, rule=rule + ">country")
    return None


def _km(a: tuple[float, float], b: tuple[float, float]) -> float:
    la1, lo1, la2, lo2 = map(math.radians, (*a, *b))
    h = (
        math.sin((la2 - la1) / 2) ** 2
        + math.cos(la1) * math.cos(la2) * math.sin((lo2 - lo1) / 2) ** 2
    )
    return 12742 * math.asin(math.sqrt(h))


def point_of(c: Result) -> tuple[float, float] | None:
    p = c.city.point if c.city and c.city.point else c.point
    return (p.lat, p.lon) if p else None


def _near(a: Result, b: Result) -> bool | None:
    pa, pb = point_of(a), point_of(b)
    return None if pa is None or pb is None else _km(pa, pb) <= NEAR_KM


def good_cands(r: Result) -> list[Result]:
    if r.status == "matched":
        return [r] if r.match in GOOD else []
    if r.status == "ambiguous":
        return [c for c in r.candidates if c.match in GOOD]
    return []


def _postal_city(pc: str | None, cc: str | None, g: ForwardQueries) -> Result | None:
    if not (pc and cc):
        return None
    p = g.postal(pc, country=cc)
    return p if p.status == "matched" and p.city else None


def _resolve(
    cands: list[Result],
    cc: str | None,
    codes: set[str],
    pc: str | None,
    g: ForwardQueries,
    rule: str,
) -> Answer:
    """The postcode supplies or checks the city; failing a city, the state or
    country answers (rules d and c)."""
    p = _postal_city(pc, cc, g)
    if len(cands) > 1 and p and p.city:
        pid, pstate = p.city.id, p.state.code if p.state else None
        keep = [c for c in cands if c.city and c.city.id == pid] or [
            c for c in cands if c.state and pstate and c.state.code == pstate
        ]
        if keep and len(keep) < len(cands):
            cands, rule = keep, rule + "+postal"
    if not cands and p:
        a = _city(p, rule + ">postal-city")
        a.used.append((pc or "", "postal", "exact"))
        return a
    if (
        len(cands) == 1
        and p
        and cands[0].city
        and p.city
        and cands[0].city.id != p.city.id
    ):
        near = _near(cands[0], p)
        if near is False:
            return _shared([cands[0], p], rule + "+postal-conflict")
    if len(cands) == 1:
        return _city(cands[0], rule)
    if cands:
        return _shared(cands, rule, cc, next(iter(codes)) if len(codes) == 1 else None)
    return _coarse(cc, codes, rule) or Answer("not_found", rule=rule)


def _is_admin_name(
    text: str, g: ForwardQueries, cc: str | None, codes: set[str]
) -> bool:
    """A city part that is really a country or state name. Kept as a city when an
    exact city of that name lies inside that country, state or the parsed state
    (Berlin, Tokyo, Singapore, Victoria BC)."""
    n = norm(text)
    ccs = {COUNTRY_NAMES[n]} if n in COUNTRY_NAMES else set()
    scs = {c for c in STATE_NAMES.get(n, set()) if not cc or c.startswith(cc + "-")}
    if not ccs and not scs:
        return False
    for c in good_cands(g.geocode(text, country=cc, limit=20)):
        if c.match != "exact":
            continue
        if (c.country and c.country.code in ccs) or (
            c.state and (c.state.code in scs or c.state.code in codes)
        ):
            return False
    return True


def _values(parts: Iterable[tuple[str, str]]) -> dict[str, list[str]]:
    """Distinct values per label, in text order."""
    out: dict[str, list[str]] = defaultdict(list)
    for label, value in parts:
        v = value.strip(" ,;")
        if v and norm(v) not in {norm(x) for x in out[label]}:
            out[label].append(v)
    return out


def link(
    parts: Iterable[tuple[str, str]], g: ForwardQueries, country: str | None = None
) -> Answer:
    """Link a parser's labelled parts. `country` is a hard filter."""
    v = _values(parts)
    ctext, stext = " ".join(v["country"]) or None, " ".join(v["state"]) or None
    pc = v["postcode"][-1] if v["postcode"] else None
    cc = country or country_code(ctext)
    # A bare code read as the country ("GP", "EC", a postcode's "CC") may as well
    # be a state code: it filters cities as a hint, never as a hard filter.
    weak = _code_hint(ctext) if cc and not country else set()
    if weak:
        cc = None
    codes = state_codes(stext, cc) if stext else set()
    used: list[tuple[str, str, str]] = []
    if cc and ctext and not country:
        used.append((ctext, "country", "exact"))
    if stext and codes:
        used.append((stext, "state", "exact"))
    rule = "parts"
    cities = []
    for name in v["city"]:
        if _is_admin_name(name, g, cc, codes):  # rule a: promote, never a city
            n = norm(name)
            if n not in (norm(ctext), norm(stext)):
                if not cc and n in COUNTRY_NAMES:
                    cc = COUNTRY_NAMES[n]
                    used.append((name, "country", "exact"))
                elif not codes and (codes := state_codes(name, cc)):
                    used.append((name, "state", "exact"))
            rule += "+admin-name"
        else:
            cities.append(name)
    fuzzy = False
    for name in cities + [x for label in EVIDENCE for x in v[label]]:
        evidence = name not in cities
        cands, typo = _named(name, g, cc, weak, codes, stext)
        if not cc and pc and len(cands) > 1:  # no country: the postcode picks one
            cands = [c for c in cands if _postal_supports([c], pc, g)] or cands
        fuzzy = fuzzy or (typo and not evidence)
        if evidence and not (codes and cands) and not _postal_supports(cands, pc, g):
            continue  # a suburb names the city only with a state or postcode behind it
        if cands:
            kind = "evidence" if evidence else "city"
            a = _resolve(cands, cc, codes, pc, g, f"{rule}+{kind}")
            a.used = [*used, (name, "city", cands[0].match or "exact"), *a.used]
            if weak and ctext and (a.country in weak or a.state in weak):
                level = "country" if a.country in weak else "state"
                a.used.insert(0, (ctext, level, "exact"))
            return a
    if fuzzy:  # rule b: a typo is never matched at city level
        a = _coarse(cc, codes, rule + "+fuzzy") or Answer("ambiguous", "city", cc)
        a.status, a.level, a.used = "ambiguous", "city", used
        return a
    a = _resolve([], cc, codes, pc, g, rule)
    a.used = used + a.used
    return a


def _named(
    name: str,
    g: ForwardQueries,
    cc: str | None,
    weak: set[str],
    codes: set[str],
    stext: str | None,
) -> tuple[list[Result], bool]:
    """Exact cities of this name inside the country, agreeing with a weak code
    when any does, inside the parsed state; and whether the name was a typo."""
    r = g.geocode(name, country=cc, limit=100 if weak else 20)
    cands = good_cands(r)
    typo = r.status in ("matched", "ambiguous") and not cands
    if weak:
        cands = [c for c in cands if _agrees(c, weak)] or cands
    if stext:
        n = norm(stext)
        cands = [
            c
            for c in cands
            if c.state and (c.state.code in codes or norm(c.state.name) == n)
        ]
    return cands, typo


def _code_hint(text: str | None) -> set[str]:
    """The country and state codes a parsed country of two or three letters may
    mean; empty when it is a country name or only a country code."""
    n = norm(text)
    compact = n.replace(" ", "")
    if not n or n in COUNTRY_NAMES or len(compact) > 3 or compact not in COUNTRY_CODES:
        return set()
    keys = {COUNTRY_CODES[compact]} | state_codes(compact)
    return keys if len(keys) > 1 else set()


def _postal_supports(cands: list[Result], pc: str | None, g: ForwardQueries) -> bool:
    if len(cands) != 1 or not pc or not cands[0].country:
        return False
    p = _postal_city(pc, cands[0].country.code, g)
    return bool(
        p
        and p.city
        and cands[0].city
        and (p.city.id == cands[0].city.id or _near(cands[0], p))
    )


# ---- segments: no parser -------------------------------------------------------

SEP = re.compile(r"[,;/|()\[\]\n]+|\s[-\u2013]\s")
POSTCODE_SEGMENT = re.compile(r"^(?=.*\d)[A-Za-z0-9][A-Za-z0-9 -]{1,9}$")
POSTCODE_TOKEN = re.compile(r"\d{4,}(-\d+)?")


@dataclass(frozen=True)
class Span:
    """Words start..end (exclusive) of segment `seg`; `whole` if that is the segment."""

    seg: int
    start: int
    end: int
    text: str
    whole: bool

    def disjoint(self, o: Span) -> bool:
        return self.seg != o.seg or self.end <= o.start or o.end <= self.start

    def tokens(self) -> set[tuple[int, int]]:
        return {(self.seg, t) for t in range(self.start, self.end)}


def ranked_script(text: str) -> bool:
    """True when the text has a letter outside the Latin and Cyrillic scripts.
    Names in such text (Japanese, Chinese, Korean, Arabic) rarely come with a state
    or postcode the index can confirm, so ranking serves them better than support."""
    return any(
        unicodedata.category(ch).startswith("L")
        and not unicodedata.name(ch, "").startswith(("LATIN", "CYRILLIC"))
        for ch in text
    )


def _agrees(c: Result, keys: set[str]) -> bool:
    return bool(
        (c.state and c.state.code in keys) or (c.country and c.country.code in keys)
    )


def _state_name_clash(n: str, c: Result, cands: list[Result]) -> bool:
    """A span that is a subdivision name names a city inside that subdivision
    (Berlin, Tokyo). A same-name city elsewhere clashes unless it is exact and more
    populous than every such city inside (Mérida MX over Mérida VE)."""
    codes = STATE_NAMES.get(n)
    if not codes:
        return False

    def inside(x: Result) -> bool:
        return x.match == "exact" and x.state is not None and x.state.code in codes

    if inside(c):
        return False
    pops = [x.city.population or 0 for x in cands if inside(x) and x.city]
    return (
        not pops
        or c.match != "exact"
        or (c.city.population or 0 if c.city else 0) <= max(pops)
    )


def _spans(text: str) -> tuple[list[str], list[Span], str | None]:
    segs = [s.strip() for s in SEP.split(text) if s and s.strip()]
    spans, pcs = [], []
    for si, s in enumerate(segs):
        toks = s.split()
        if (
            POSTCODE_SEGMENT.match(s)
            and len(toks) <= 2
            and sum(ch.isdigit() for ch in s) >= 2
        ):
            pcs.append(s)
        pcs += [t for t in toks if POSTCODE_TOKEN.fullmatch(t)]
        for i in range(len(toks)):
            for j in range(i + 1, min(len(toks), i + 3) + 1):
                sp = " ".join(toks[i:j])
                if not any(ch.isdigit() for ch in sp):
                    spans.append(Span(si, i, j, sp, i == 0 and j == len(toks)))
    return segs, spans, pcs[-1] if pcs else None


def _hints(
    segs: list[str], spans: list[Span], caps: bool
) -> tuple[list[tuple[Span, str]], list[tuple[Span, set[str]]]]:
    """Country names (strong) and every span that may name a country or state."""
    strong, hints = [], []
    for sp in spans:
        n = norm(sp.text)
        compact = n.replace(" ", "")
        keys: set[str] = set()
        if n in COUNTRY_NAMES:
            strong.append((sp, COUNTRY_NAMES[n]))
            keys.add(COUNTRY_NAMES[n])
        if sp.whole and compact in COUNTRY_CODES and len(compact) <= 3:
            keys.add(COUNTRY_CODES[compact])
        keys |= STATE_NAMES.get(n, set())
        if (
            sp.end - sp.start == 1
            and 2 <= len(n) <= 3
            and (
                sp.whole
                or sp.end == len(segs[sp.seg].split()) == 2
                or (caps and sp.text.isupper() and sp.text.isalpha())
            )
        ):
            keys |= state_codes(n)  # code suffix: whole segment, "sf ca", or all caps
        if keys:
            hints.append((sp, keys))
    return strong, hints


def _no_city(
    hints: list[tuple[Span, set[str]]],
    cc: str | None,
    pc: str | None,
    g: ForwardQueries,
    rule: str,
) -> Answer:
    """No city: answer from the state and country hints, or the postcode."""
    codes: set[str] = set()
    for _, k in hints:
        codes |= {c for c in k if "-" in c and (not cc or c.startswith(cc + "-"))}
    if len(codes) > 1:  # several readings: keep codes some hint pins down alone,
        codes = {c for c in codes if any(k == {c} for _, k in hints)} or codes
    if len(codes) > 1:  # then those a whole segment names ("Rose Bay, NSW")
        codes = {
            c for c in codes if any(c in k for hs, k in hints if hs.whole)
        } or codes
    if not cc and hints:
        ccs = {c for _, k in hints for c in k if "-" not in c}
        if len(ccs) == 1 and not codes:
            cc = ccs.pop()
        elif codes and len({c.split("-")[0] for c in codes}) == 1:
            cc = next(iter(codes)).split("-")[0]
    a = _resolve([], cc, codes, pc, g, rule)
    if a.level in ("state", "country") and a.status == "matched":
        key = a.state if a.level == "state" else a.country
        a.used = [(hs.text, a.level, "exact") for hs, k in hints if key in k][-1:]
    return a


def segments(
    text: str, g: ForwardQueries, country: str | None = None, support: bool = True
) -> Answer:
    """Link text without a parser. With `support`, a city needs support from
    elsewhere in the text (a state or country that contains it, a postcode that
    places it, or nothing else in the text); without, candidates are ranked by
    how many hints agree (the better rule for non-Latin scripts)."""
    segs, spans, pc = _spans(text)
    strong, hints = _hints(segs, spans, caps=support)
    cc = country or (strong[-1][1] if strong else None)
    country_spans = {sp for sp, _ in strong}
    found: list[tuple[Span, Result, bool]] = []
    for sp in spans:
        n = norm(sp.text)
        cands = good_cands(g.geocode(sp.text, country=cc, limit=20))
        if sp in country_spans:  # a country name is a city only inside it (Singapore)
            cands = [
                c
                for c in cands
                if c.match == "exact"
                and c.country
                and c.country.code == COUNTRY_NAMES[n]
            ]
        found += [(sp, c, _state_name_clash(n, c, cands)) for c in cands]
    pick = _supported if support else _ranked
    a = pick(found, hints, cc, pc, segs, g)
    a.used += [
        u
        for sp, _ in strong[-1:]
        if not country and (u := (sp.text, "country", "exact")) not in a.used
    ]
    return a


def _hint_state(
    hints: list[tuple[Span, set[str]]], cc: str | None, spans: Iterable[Span]
) -> str | None:
    """The one state named elsewhere in the text than the city spans, if any."""
    spans = list(spans)
    codes = {
        x
        for hs, k in hints
        if all(hs.disjoint(sp) for sp in spans)
        for x in k
        if "-" in x and (not cc or x.startswith(cc + "-"))
    }
    return next(iter(codes)) if len(codes) == 1 else None


def _supported(
    found: list[tuple[Span, Result, bool]],
    hints: list[tuple[Span, set[str]]],
    cc: str | None,
    pc: str | None,
    segs: list[str],
    g: ForwardQueries,
) -> Answer:
    """The support rule (segments_s)."""
    every = {(si, t) for si, s in enumerate(segs) for t in range(len(s.split()))}
    postal: dict[str, Result | None] = {}

    def postal_ok(c: Result) -> bool:
        if not pc or not c.country:
            return False
        k = c.country.code
        if k not in postal:
            postal[k] = _postal_city(pc, k, g)
        p = postal[k]
        return bool(p and p.city and c.city and (p.city.id == c.city.id or _near(c, p)))

    sup = []  # span, city, postcode support, alone
    for sp, c, clash in found:
        agree = any(hs.disjoint(sp) and _agrees(c, k) for hs, k in hints)
        if clash and not agree:
            continue
        alone = every <= sp.tokens() and not clash
        pok = postal_ok(c)
        if alone or agree or pok:
            sup.append((sp, c, pok, alone))
    if not sup:
        a = _no_city(hints, cc, pc, g, "seg_s")
        if (
            found
            and not all(clash for *_, clash in found)
            and not (a.status == "matched" and a.level == "city")
        ):  # named cities, none supported: never matched
            if a.status == "matched":
                a.status, a.level = "ambiguous", "city"
            a.rule = "seg_s(unsupported)" + a.rule
        return a
    if any(p for _, _, p, _ in sup):
        sup = [x for x in sup if x[2]]
    if len({c.city.id for _, c, _, _ in sup if c.city}) > 1:  # then the latest span
        last = max((sp.seg, sp.end) for sp, *_ in sup)
        sup = [x for x in sup if (x[0].seg, x[0].end) == last]
    sel: dict[str, tuple[Span, Result]] = {}
    for sp, c, _, _ in sorted(
        sup, key=lambda x: x[0].start - x[0].end
    ):  # longest span first
        if c.city:
            sel.setdefault(c.city.id, (sp, c))
    cands = [c for _, c in sel.values()]
    rule = f"seg_s(n={len(cands)})"
    a = (
        _city(cands[0], rule)
        if len(cands) == 1
        else _shared(
            cands, rule, cc, _hint_state(hints, cc, (sp for sp, _ in sel.values()))
        )
    )
    sp0 = next(iter(sel.values()))[0]
    a.used = [(sp0.text, "city", cands[0].match or "exact")]
    a.used += [
        (hs.text, "state", "exact")
        for hs, k in hints
        if a.state in k and all(hs.disjoint(sp) for sp, _ in sel.values())
    ][:1]
    if any(p for _, _, p, _ in sup) and pc:
        a.used.append((pc, "postal", "exact"))
    return a


def _ranked(
    found: list[tuple[Span, Result, bool]],
    hints: list[tuple[Span, set[str]]],
    cc: str | None,
    pc: str | None,
    segs: list[str],
    g: ForwardQueries,
) -> Answer:
    """Rank by agreeing hints, then whole segment, then span length (segments)."""

    def sat(sp: Span, c: Result) -> int:
        return sum(1 for hs, k in hints if hs.disjoint(sp) and _agrees(c, k))

    cands = [(sp, c) for sp, c, clash in found if not clash or sat(sp, c) > 0]
    cands = [
        (sp, c)
        for sp, c in cands
        if sat(sp, c) > 0 or not any(hs.disjoint(sp) for hs, _ in hints)
    ]
    if not cands:
        return _no_city(hints, cc, pc, g, "seg")

    def score(x: tuple[Span, Result]) -> tuple[int, bool, int]:
        return sat(*x), x[0].whole, x[0].end - x[0].start

    best = max(map(score, cands))
    top = [x for x in cands if score(x) == best]
    sel: dict[str, Result] = {}
    for _, c in top:
        if c.city:
            sel.setdefault(c.city.id, c)
    codes: set[str] = set()
    for hs, keys in hints:
        if any(hs.disjoint(sp) for sp, _ in top):
            codes |= {
                k for k in keys if "-" in k and (not cc or k.startswith(cc + "-"))
            }
    found_cc = {c.country.code for c in sel.values() if c.country}
    a = _resolve(
        list(sel.values()),
        cc or (found_cc.pop() if len(found_cc) == 1 else None),
        codes if len(codes) == 1 else set(),
        pc,
        g,
        f"seg(sat={best[0]})",
    )
    a.used = [(top[0][0].text, "city", top[0][1].match or "exact"), *a.used]
    return a


def most_populous(a: Answer) -> Answer:
    """prefer="population": an ambiguous city answer becomes its most populous city."""
    cities = [c for c in a.candidates if c.city]
    if a.status != "ambiguous" or not cities:
        return a
    best = max(cities, key=lambda c: c.city.population or 0 if c.city else 0)
    return replace(_city(best, a.rule + "+population"), used=a.used)
