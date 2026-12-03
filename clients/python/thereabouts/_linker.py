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
    "great britain": "GB", "britain": "GB", "england": "GB", "scotland": "GB",
    "wales": "GB", "northern ireland": "GB", "america": "US",
    "united states": "US", "united states of america": "US", "russia": "RU",
    "россия": "RU", "rossiya": "RU", "south korea": "KR", "korea": "KR",
    "한국": "KR", "대한민국": "KR", "holland": "NL", "the netherlands": "NL",
    "netherlands": "NL", "nederland": "NL", "deutschland": "DE", "espana": "ES",
    "italia": "IT", "brasil": "BR", "mexico": "MX", "turkiye": "TR",
    "turkey": "TR", "saudi": "SA", "ivory coast": "CI", "czechia": "CZ",
    "viet nam": "VN", "vietnam": "VN", "日本": "JP", "中国": "CN", "taiwan": "TW",
    "台灣": "TW", "台湾": "TW", "polska": "PL", "bharat": "IN",
}  # fmt: skip
# Short forms people write for a country: codes (a whole part), never weak.
CODE_ALIASES = {"uk": "GB", "usa": "US", "uae": "AE", "ksa": "SA", "nz": "NZ"}
COUNTRY_NAMES = {
    norm(value): c.alpha_2
    for c in pycountry.countries
    for attr in ("name", "official_name", "common_name")
    if (value := getattr(c, attr, None))
} | ALIASES
COUNTRY_CODES = {c.alpha_2.lower(): c.alpha_2 for c in pycountry.countries}
COUNTRY_CODES |= {c.alpha_3.lower(): c.alpha_2 for c in pycountry.countries}
COUNTRY_CODES |= CODE_ALIASES
# Top-level subdivisions by normalised name and by code suffix (NSW, KA, TX). A
# subdivision named like its own country (Mexico, Panama) is read as the country.
STATE_NAMES: dict[str, set[str]] = defaultdict(set)
STATE_SUFFIXES: dict[str, set[str]] = defaultdict(set)
for _s in pycountry.subdivisions:
    if not _s.parent_code:
        if COUNTRY_NAMES.get(norm(_s.name)) != _s.country_code:
            STATE_NAMES[norm(_s.name)].add(_s.code)
        STATE_SUFFIXES[_s.code.split("-", 1)[1].lower()].add(_s.code)
BIG = 100_000  # a city this size is a reading on a par with a state or country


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
    return _inside(codes, country)


def _inside(keys: Iterable[str], cc: str | None) -> set[str]:
    """The subdivision codes among `keys`, inside country `cc` when given."""
    return {k for k in keys if "-" in k and (not cc or k.startswith(cc + "-"))}


def readings(text: str) -> set[str]:
    """The countries and top-level subdivisions a name may mean."""
    n = norm(text)
    return ({COUNTRY_NAMES[n]} if n in COUNTRY_NAMES else set()) | STATE_NAMES.get(
        n, set()
    )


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
    readings: tuple[str, ...] = ()  # country or subdivision codes, when ambiguous


def reading(code: str) -> Answer:
    """A country or subdivision code as a matched answer."""
    if "-" not in code:
        return Answer("matched", "country", code)
    return Answer("matched", "state", code.split("-")[0], code, state_name(code))


def _settle(a: Answer, text: str, country: str | None, g: ForwardQueries) -> Answer:
    """A state or country read from one name alone stays matched only when the
    name has no other reading of comparable rank: a country or subdivision of that
    name in another country (Georgia), or a city of BIG people or more outside it
    (Manchester, Washington, Lima). Otherwise ambiguous, with every reading."""
    if a.status != "matched" or a.level not in ("state", "country"):
        return a
    key = a.state if a.level == "state" and a.state else a.country or ""
    bare = {k for k in _code_hint(text) if "-" not in k}  # "CA" may be Canada
    others = {
        k
        for k in readings(text) | bare
        if k[:2] != key[:2] and (not country or k[:2] == country)
    }
    cities = [
        c
        for c in good_cands(g.geocode(text, country=country, limit=20))
        if c.match == "exact"
        and c.city
        and (c.city.population or 0) >= BIG
        and not _agrees(c, {key})
    ]
    if not others and not cities:
        return a
    ccs = (
        {key[:2]}
        | {k[:2] for k in others}
        | {c.country.code for c in cities if c.country}
    )
    shared = ccs.pop() if len(ccs) == 1 else None
    return Answer(
        "ambiguous",
        "state" if shared else "country",
        shared,
        candidates=tuple(cities),
        used=a.used,
        rule=a.rule + "+contested",
        readings=(key, *sorted(others)),
    )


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


def _postal(
    pc: str | None, cc: str | None, keys: set[str], g: ForwardQueries
) -> Result | None:
    """The postcode's city: in country `cc`, else in each country the state or
    weak-code `keys` name (at most three), kept only inside those keys."""
    if not pc:
        return None
    for k in [cc] if cc else sorted({k[:2] for k in keys})[:3]:
        p = _postal_city(pc, k, g)
        if p and (not keys or _agrees(p, keys)):
            return p
    return None


def _resolve(
    cands: list[Result],
    cc: str | None,
    codes: set[str],
    pc: str | None,
    g: ForwardQueries,
    rule: str,
    weak: set[str] | None = None,
) -> Answer:
    """The postcode supplies or checks the city, never against a stated state;
    failing a city, the state or country answers (rules d and c). With no
    country, the postcode is read in the countries of the `weak` keys."""
    ccs = {c.country.code for c in cands if c.country}
    pcc = cc or (next(iter(ccs)) if len(ccs) == 1 else None)
    p = _postal(pc, pcc, weak or set(), g)
    if p and codes and not _agrees(p, codes):
        p = None
    pcu = (pc or "", "postal", "exact")
    if len(cands) > 1 and p and p.city:
        pid, pstate = p.city.id, p.state.code if p.state else None
        keep = [c for c in cands if c.city and c.city.id == pid] or [
            c for c in cands if c.state and pstate and c.state.code == pstate
        ]
        if keep and len(keep) < len(cands):
            cands, rule = keep, rule + "+postal"
    if not cands:
        if p:
            return replace(_city(p, rule + ">postal-city"), used=[pcu])
        return _coarse(cc, codes, rule) or Answer("not_found", rule=rule)
    if len(cands) == 1:
        c = cands[0]
        if p and c.city and p.city and c.city.id != p.city.id and _near(c, p) is False:
            return _shared([c, p], rule + "+postal-conflict")
        a = _city(c, rule)
    else:
        a = _shared(cands, rule, cc, next(iter(codes)) if len(codes) == 1 else None)
    if p and any(_postal_agrees(c, p) for c in cands):
        a.used.append(pcu)
    return a


def _postal_agrees(c: Result, p: Result) -> bool:
    return bool(
        c.city
        and p.city
        and (
            c.city.id == p.city.id
            or (c.state and p.state and c.state.code == p.state.code)
            or _near(c, p)
        )
    )


def _is_admin_name(
    text: str, g: ForwardQueries, cc: str | None, codes: set[str]
) -> bool:
    """A city part that is really a country or state name. Kept as a city when an
    exact city of that name lies inside that country, state or the parsed state
    (Berlin, Tokyo, Singapore, Victoria BC)."""
    keys = {k for k in readings(text) if not cc or k[:2] == cc}
    if not keys:
        return False
    return not any(
        c.match == "exact" and _agrees(c, keys | codes)
        for c in good_cands(g.geocode(text, country=cc, limit=20))
    )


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
    alone = not (stext or pc or any(v[x] for x in ("city", *EVIDENCE)))
    cc, weak, codes, used = _admin_parts(ctext, stext, country, alone)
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
    fuzzy, missed = False, []
    for name in cities + [x for label in EVIDENCE for x in v[label]]:
        evidence = name not in cities
        cands, typo = _named(name, g, cc, weak, codes, stext)
        if not cc and pc and len(cands) > 1:  # no country: the postcode picks one
            cands = [c for c in cands if _postal_supports(c, pc, g)] or cands
        fuzzy = fuzzy or (typo and not evidence)
        if not cands and not evidence:
            missed.append(name)
        if evidence and not (
            (codes and cands) or (len(cands) == 1 and _postal_supports(cands[0], pc, g))
        ):
            continue  # a suburb names the city only with a state or postcode behind it
        if cands:
            kind = "evidence" if evidence else "city"
            a = _resolve(cands, cc, codes, pc, g, f"{rule}+{kind}", weak)
            a.used = [*used, (name, "city", cands[0].match or "exact"), *a.used]
            if stext and not codes:  # the state named by the data's own name
                a.used.append((stext, "state", "exact"))
            if weak and ctext and (a.country in weak or a.state in weak):
                level = "country" if a.country in weak else "state"
                a.used.insert(0, (ctext, level, "exact"))
            return a
    if fuzzy:  # rule b: a typo is never matched at city level
        a = _coarse(cc, codes, rule + "+fuzzy") or Answer("ambiguous", "city", cc)
        a.status, a.level, a.used = "ambiguous", "city", used
        return a
    a = _resolve([], cc, codes, pc, g, rule, weak)
    a.used = used + a.used
    return _no_name(a, missed, country, g)


def _no_name(
    a: Answer, missed: list[str], country: str | None, g: ForwardQueries
) -> Answer:
    """No named city: a postcode's city stands unless the city the text names
    lies only in another country (Mumbai with a US postcode); one name alone is
    settled against its other readings."""
    if a.place and missed:
        named = [
            c
            for n in missed
            for c in good_cands(g.geocode(n, limit=20))
            if c.match == "exact"
        ]
        if named and not any(c.country and c.country.code == a.country for c in named):
            return replace(
                _shared([a.place, *named[:9]], a.rule + "+postal-vs-name"), used=[]
            )
    if len(a.used) == 1:
        return _settle(a, a.used[0][0], country, g)
    return a


def _admin_parts(
    ctext: str | None, stext: str | None, country: str | None, alone: bool
) -> tuple[str | None, set[str], set[str], list[tuple[str, str, str]]]:
    """The country, weak-code keys and state codes of the parsed parts. A bare ISO
    code read as the country ("AE" of "1182 AE", "GP", "EC") may as well be a state
    code or a postcode's letters: unless it is the only part, it is a hint that a
    city or state inside it must confirm, never a filter."""
    cc = country or country_code(ctext)
    weak = _code_hint(ctext) if cc and not country and not alone else set()
    if weak:
        cc = None
    codes = state_codes(stext, cc) if stext else set()
    if weak:
        codes = {c for c in codes if c[:2] in weak} or codes
    used = [(ctext, "country", "exact")] if cc and ctext and not country else []
    if stext and codes:
        used.append((stext, "state", "exact"))
    return cc, weak, codes, used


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
    """The country and state codes a bare ISO code of two or three letters may
    mean; empty for a country name or a short form such as "UK" or "USA"."""
    n = norm(text)
    compact = n.replace(" ", "")
    if (
        not n
        or n in COUNTRY_NAMES
        or compact in CODE_ALIASES
        or len(compact) > 3
        or compact not in COUNTRY_CODES
    ):
        return set()
    return {COUNTRY_CODES[compact]} | state_codes(compact)


def _postal_supports(c: Result, pc: str | None, g: ForwardQueries) -> bool:
    """The postcode, read in the city's country, places that city or one near."""
    p = _postal_city(pc, c.country.code if c.country else None, g)
    return bool(p and p.city and c.city and (p.city.id == c.city.id or _near(c, p)))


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
    """Country names (strong unless a state elsewhere has the name: Georgia) and
    every span that may name a country or state. A one-word state name that
    starts a longer segment is part of that segment ("North Rhine-Westphalia")."""
    strong, hints = [], []
    for sp in spans:
        n = norm(sp.text)
        compact = n.replace(" ", "")
        keys: set[str] = set()
        if n in COUNTRY_NAMES:
            if not STATE_NAMES.get(n):
                strong.append((sp, COUNTRY_NAMES[n]))
            keys.add(COUNTRY_NAMES[n])
        if sp.whole and compact in COUNTRY_CODES and len(compact) <= 3:
            keys.add(COUNTRY_CODES[compact])
        if sp.whole or sp.end - sp.start > 1 or sp.start > 0:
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
    """No city: answer from the state and country hints, or the postcode. A state
    or country named by one span alone is settled against its other readings."""
    given, codes = cc, set()
    for _, k in hints:
        codes |= _inside(k, cc)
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
    a = _resolve([], cc, codes, pc, g, rule, codes)
    if a.level in ("state", "country") and a.status == "matched":
        key = (a.state if a.level == "state" else a.country) or ""
        named = [hs for hs, k in hints if key in k]
        if not named:
            return a
        a.used = [(named[-1].text, a.level, "exact")]
        if not any(
            hs.disjoint(named[-1]) and any(x[:2] == key[:2] for x in k)
            for hs, k in hints
        ):
            a = _settle(a, named[-1].text, given, g)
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
    # A span that is a candidate's state as the data names it ("Bavaria") is a
    # hint for that state, as a pycountry name is.
    by_text: dict[str, list[Span]] = defaultdict(list)
    for sp in spans:
        by_text[norm(sp.text)].append(sp)
    data_hints = {
        (o, c.state.code)
        for sp, c, _ in found
        if c.state and c.state.code
        for o in by_text.get(norm(c.state.name), ())
        if o.disjoint(sp)
    }
    hints += [(o, {code}) for o, code in data_hints]
    pick = _supported if support else _ranked
    a = pick(found, hints, cc, pc, segs, g)
    named = [sp for sp, _ in strong] or [
        hs for hs, k in hints if a.country and country_code(hs.text) == a.country
    ]
    a.used += [
        u
        for sp in named[-1:]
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
        for x in _inside(k, cc)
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

    sup = []  # span, city, postcode support, alone
    for sp, c, clash in found:
        agree = any(hs.disjoint(sp) and _agrees(c, k) for hs, k in hints)
        if clash and not agree:
            continue
        alone = every <= sp.tokens() and not clash
        pok = _postal_supports(c, pc, g)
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
            codes |= _inside(keys, cc)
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
