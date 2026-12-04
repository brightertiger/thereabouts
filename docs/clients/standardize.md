# Standardize

`standardize` turns messy location text into one standard place record: the
country with its ISO 3166-1 codes, the subdivision with its ISO 3166-2 code, the
city, an H3 cell and a timezone. It also accepts a coordinate pair or an H3 cell,
and structured parts. Python only for now; offline, no key.

~~~sh
pip install "thereabouts[standardize]"     # pycountry and h3; no parser
thereabouts data install core postal
~~~

The address parser comes from the `repostal` extra. Until repostal 0.1.0 is
released on PyPI, install repostal from source first, then the extra:

~~~sh
pip install "repostal @ git+https://github.com/brightertiger/repostal#subdirectory=python"
pip install "thereabouts[repostal]"
~~~

Installing the `repostal` extra is the opt-in to its model download: with
`parser="auto"`, repostal fetches its default model on first use once it
publishes one. `parser=None` never downloads anything.

~~~python
from thereabouts import Geocoder

with Geocoder() as geo:
    r = geo.standardize("12 MG Road, Indiranagar, Bengaluru, Karnataka 560038")
    r.status                 # "matched"
    r.to_dict()["standard"]  # see "The record"
~~~

## Calls

| Call | Answers |
| --- | --- |
| `geo.standardize(text)` | free text, a coordinate pair (`"48.8566, 2.3522"`) or an H3 cell |
| `geo.standardize(city=, state=, postal=, country=)` | structured parts, no parser; `country=` alone answers the country |
| `geo.standardize_many(texts)` | an iterator with one record per input, in order, as the input streams in; `None` or empty text gives `invalid_input` in its place |

Options, all keyword-only:

| Option | Default | Meaning |
| --- | --- | --- |
| `level` | `"city"` | the finest level to answer: `country`, `state` or `city` |
| `resolution` | `8` | H3 resolution of `h3`, 0 to 8; an input cell of any resolution is accepted |
| `country` | `None` | a country name or code; a hard filter |
| `prefer` | `None` | `"population"`: answer the most populous city instead of `ambiguous` |
| `parser` | `"auto"` | see "Parsers" |

## The record

~~~json
{
  "status": "matched",
  "standard": {
    "level": "city",
    "country": {"alpha2": "IN", "alpha3": "IND", "numeric": "356", "name": "India"},
    "subdivision": {"iso_3166_2": "IN-KA", "name": "Karnataka", "source_code": "IN-KA"},
    "city": {"id": "city:geonames:1277333", "name": "Bengaluru", "name_en": "Bengaluru"},
    "timezone": "Asia/Kolkata",
    "h3": "8860145b49fffff",
    "formatted": "Bengaluru, Karnataka, India",
    "components": [
      {"text": "Bengaluru", "level": "city", "match": "exact"},
      {"text": "Karnataka", "level": "state", "match": "exact"}
    ],
    "unparsed": ["12", "MG Road", "Indiranagar", "560038"],
    "candidates": []
  }
}
~~~

- `status` is `matched`, `ambiguous` (with ranked `candidates`), `not_found` or
  `invalid_input`. Street parts never make a request fail: they go to `unparsed`.
- `level` is the finest level resolved, capped by the level asked for; finer
  fields are null. "Karnataka" gives `level: "state"` and a null city. An
  ambiguity finer than the level asked for is a match: "Springfield" with
  `level="country"` is `matched` United States.
- `h3` and `timezone` are set when the answer has a point: a city, a coordinate
  pair or a cell. A state or country read from text has neither.
- `iso_3166_2` comes from `pycountry`: the data's subdivision code when ISO lists
  it, else the ISO subdivision of that country with the same name, else null.
  `source_code` is the code the data uses.
- `components` and `unparsed` show what the answer used and what it ignored.
- Structured parts are never dropped silently: a part the rules could not use
  (`city="Berlin", state="California"`) is listed in `unparsed`, and the status
  is `ambiguous`, not `matched`.
- A name with several readings of comparable rank is `ambiguous`, with each
  reading as a candidate: a country or state of that name in another country
  ("Georgia"), or a city of 100,000 people or more outside it ("Manchester",
  "Washington", "Lima"). `prefer="population"` takes the most populous city
  among the candidates. "Texas" and "Karnataka" stay `matched`.
- No `confidence` number yet. `matched` can still be wrong: see "Accuracy" for
  how often, counted at the level each answer matched.

## Parsers

A parser is any callable from text to `(label, value)` pairs with libpostal's
labels (`house_number`, `road`, `suburb`, `city_district`, `city`, `state`,
`postcode`, `country`, ...).

| `parser=` | Uses |
| --- | --- |
| `"auto"` | repostal's default model when the `repostal` extra is installed and repostal has a default model (downloaded on first use); otherwise no parser. No repostal release has a default model yet, so today `"auto"` means no parser unless you pass a bundle |
| a directory or model name | repostal with that model bundle |
| a callable | your parser |
| `None` | no parser |

With a parser, its city, state, country and postcode parts are linked to places;
`suburb` and `city_district` are tried as the city when they have a state or a
postcode behind them; street parts are never looked up. When the parts give no
city, the parser-free rules read the text without its street parts, and their
city is taken if it agrees with the parsed country.

Without a parser, every span of one to three words is a candidate name, looked
up in the names index (exact and alternate names only). A city is accepted only
with support from elsewhere in the text: a state or country that contains it, a
postcode that places it within 25 km, or nothing else in the text. Text in
scripts other than Latin and Cyrillic is ranked by agreeing hints instead.

The rules, in short: a typo (fuzzy match) is never `matched`; a city part that is
really a country or state name is read as one, unless a city of that name lies
inside it (Berlin, Tokyo, Singapore); a subdivision named like its own country
("Mexico", "Panama") is read as the country; a bare two- or three-letter ISO code
read as the country ("AE" in "1182 AE") must be confirmed by a city or state
inside it, while "UK" and "USA" are always the country; a postcode supplies the
city when the name does not, never against a state the text states, and turns a
name 25 km away from it into `ambiguous`; with no city, the answer is the state
or country, settled against the name's other readings as above.

Known limits. Without a parser, subdivision names come from ISO 3166-2 as
pycountry spells them (mostly local names: "Bayern", "Toscana"); an English name
such as "Bavaria" counts only next to a city that the data places in it
("Munich, Bavaria" works, "Bavaria" alone does not). A coordinate pair out of
range is read as text. A point in the sea has an `h3` cell and no place.

## Accuracy

Measured on 2026-12-04 with the 2026.10 packs. Two repostal models, both
unreleased: the repostal default (6-layer MiniLM; `std_minilm6_distil`, distilled,
int8, 82 MB), which will ship, and the teacher `std_mdeberta` (mDeBERTa-v3 base,
1.1 GB).

**Development sets.** The rules were written and tuned on these two sets from
the standardize spike, so their numbers flatter the rules. Set A holds 5,000
Overture places in 20 countries (250 each, urban), each written six ways: full
address, without country, short ("locality, region"), and the same three with
no separators, so 30,000 queries. Set B holds 245 hand-written informal strings
(nicknames, typos, exonyms, non-Latin scripts, bare countries and states). The
parser models never saw set A's map cells; the rules did.

**Fresh set.** Set F was drawn once, after the rules were frozen, and nothing was
tuned on it: 1,900 Overture places in new city boxes, 50 in each of the 20 set A
countries (other cities than set A's) and 100 in each of nine countries outside
them (CA, AR, PH, EG, GR, TH, VN, NG, CL), written the same six ways (11,400
queries).

How it is scored: country and state are counted over all rows. City strict
means the same city id. City lenient also accepts a city whose point reverses to
the true city, or lies within 25 km of the place: Overture's locality is often a
suburb, ward or post town. The truth is `reverse` at the place's point. **Wrong**
counts answers that are `matched` and wrong at the level they matched: a city
that is neither strict nor lenient, a wrong state at state level, or a wrong
country at any level, over all rows. The release gate is at most 1 %.

Fresh set F (held out, no tuning):

| Run | City strict | City lenient | Wrong | Latin lenient (wrong) | Non-Latin lenient (wrong) |
| --- | --- | --- | --- | --- | --- |
| repostal default (6-layer MiniLM), then the parser-free rules (default with a parser) | 67.0 | **76.1** | 0.9 | 80.5 (1.0) | 65.2 (0.9) |
| repostal default (6-layer MiniLM) only | 60.4 | 68.2 | 0.8 | 71.9 (0.9) | 59.2 (0.5) |
| std_mdeberta, then the parser-free rules | 67.2 | **76.3** | 0.8 | 81.2 (0.8) | 64.1 (0.8) |
| std_mdeberta only | 61.8 | 69.6 | 0.7 | 73.9 (0.8) | 59.1 (0.5) |
| no parser | 59.7 | 68.4 | **1.1** | 72.8 (0.9) | 57.7 (1.6) |

The parser-free path is above the 1 % gate on set F (1.1 %; 1.6 % on non-Latin
text). Most of its wrong answers come from the ranking rule for non-Latin text,
which matches a city that no other part of the text supports; requiring one
agreeing hint there, as the support rule does for Latin text, would remove about
a third of them. With a parser, the largest group is a postcode's city taken over
a city name the index lacks ("Semarang Kota, 50196" gives a village); answering
`ambiguous` there would remove another third. Neither change is made yet,
because set F is only for measuring.

Development sets A and B (rules tuned here):

| Run | Set A city strict | Set A city lenient | Set A wrong | Latin lenient (wrong) | Non-Latin lenient (wrong) | Set B city (wrong) |
| --- | --- | --- | --- | --- | --- | --- |
| repostal default (6-layer MiniLM), then the parser-free rules | 77.1 | **87.2** | 0.7 | 88.8 (0.8) | 82.5 (0.5) | 66.5 (0.0) |
| repostal default (6-layer MiniLM) only | 71.7 | 81.0 | 0.6 | 81.9 (0.7) | 78.3 (0.3) | 62.1 (0.4) |
| std_mdeberta, then the parser-free rules | 76.9 | 86.8 | 0.8 | 88.9 (0.9) | 80.4 (0.5) | **68.4** (0.0) |
| std_mdeberta only | 71.7 | 80.9 | 0.7 | 82.2 (0.8) | 77.2 (0.3) | 63.6 (0.4) |
| no parser | 71.3 | 80.2 | 0.9 | 84.1 (0.9) | 68.6 (0.8) | 61.7 (0.4) |
| spike: libpostal and linker v2 | 63.5 | 70.9 | 3.0 | 72.4 (3.9) | 66.4 (0.2) | 55.3 (1.6) |
| spike: no parser (segments_s) | 68.8 | 77.3 | 1.4 | 83.5 (1.6) | 59.0 (0.6) | 61.7 (1.2) |

Latin and non-Latin group the countries (JP, TW, KR, RU and SA are non-Latin in
set A; EG, GR and TH join them in set F). With `prefer="population"`, set B rises
to 81.1 % city with 1.6 % wrong (repostal default). Wrong answers by country in
set A, repostal default with the fallback: TR 3.0 %, US 2.1 %, GB 1.5 %, NL 1.4 %,
JP 1.3 %, ZA 1.0 %, and below 1 % elsewhere. The Latin group of set F is at
0.95 % wrong, just inside the gate. Most are districts, suburbs and post towns
that the data does not hold as their own city (TR districts, GB post towns).

Every subdivision in set A's truth (108 in 20 countries) gets an `iso_3166_2`.

Time per query on two cores of a shared, busy 4-core VM: the repostal default
parses in 6.3 ms in batches and 11.7 ms one at a time (6.9 and 13.6 ms on set
F); std_mdeberta takes 44 to 57 ms and 103 to 148 ms. Linking adds 0.8 ms with a
parser; the parser-free path alone is 10 to 16 ms.

Reproduce with `tests/benchmarks/standardize_accuracy.py` (`run`, then `score`)
on the spike's query files and the fresh set's.
