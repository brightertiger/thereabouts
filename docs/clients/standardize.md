# Standardize

`standardize` turns messy location text into one standard place record: the
country with its ISO 3166-1 codes, the subdivision with its ISO 3166-2 code, the
city, an H3 cell and a timezone. It also accepts a coordinate pair or an H3 cell,
and structured parts. Python only for now; offline, no key.

~~~sh
pip install "thereabouts[standardize]"     # pycountry and h3
pip install "thereabouts[repostal]"        # adds the repostal address parser
thereabouts data install core postal
~~~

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
| `geo.standardize(city=, state=, postal=, country=)` | structured parts, no parser |
| `geo.standardize_many(texts)` | an iterator of records, in order; the parser reads a batch at a time |

Options, all keyword-only:

| Option | Default | Meaning |
| --- | --- | --- |
| `level` | `"city"` | the finest level to answer: `country`, `state` or `city` |
| `resolution` | `8` | H3 resolution of `h3`, 0 to 8 |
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
- No `confidence` number yet: the rules never answer `matched` without support
  from the text, and say `ambiguous` instead.

## Parsers

A parser is any callable from text to `(label, value)` pairs with libpostal's
labels (`house_number`, `road`, `suburb`, `city_district`, `city`, `state`,
`postcode`, `country`, ...).

| `parser=` | Uses |
| --- | --- |
| `"auto"` | repostal's default model when repostal is installed and has one; otherwise no parser |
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
inside it (Berlin, Tokyo, Singapore); a postcode supplies the city when the name
does not, and turns a name 25 km away from it into `ambiguous`; with no city, the
answer is the state or country.

## Accuracy

Measured on 2026-12-03 with the 2026.10 packs, on two evaluation sets from the
standardize spike. Set A holds 5,000 Overture places in 20 countries (250 each,
urban), each written six ways: full address, without country, short
("locality, region"), and the same three with no separators, so 30,000 queries.
The truth is `reverse` at the place's point. Set B holds 245 hand-written
informal strings (nicknames, typos, exonyms, non-Latin scripts, bare countries
and states). The parser models never saw set A's map cells. Two repostal
models, both unreleased: `std_mmbert_distil` (176 MB, a distilled mmBERT-small
standing in for the smaller model that will ship) and the teacher `std_mdeberta`
(mDeBERTa-v3 base, 1.1 GB).

How it is scored: country and state are counted over all rows. City strict
means the same city id. City lenient also accepts a city whose point reverses to
the true city, or lies within 25 km of the place: Overture's locality is often a
suburb, ward or post town. Truly wrong means `matched` with a city that is
neither, over all rows; the release gate is at most 1 %.

| Run | Set A city strict | Set A city lenient | Set A truly wrong | Latin lenient (wrong) | Non-Latin lenient (wrong) | Set B city | Set B wrong |
| --- | --- | --- | --- | --- | --- | --- | --- |
| std_mmbert_distil, then the parser-free rules (default) | 77.6 | **87.5** | 0.7 | 88.7 (0.8) | 83.7 (0.5) | 67.5 | 0.0 |
| std_mmbert_distil only | 72.6 | 81.8 | 0.5 | 82.3 (0.6) | 80.3 (0.3) | 62.1 | 0.0 |
| std_mdeberta, then the parser-free rules | 76.9 | 86.8 | 0.7 | 88.6 (0.8) | 81.4 (0.5) | **68.9** | 0.0 |
| std_mdeberta only | 72.5 | 81.9 | 0.5 | 83.2 (0.6) | 78.2 (0.3) | 64.1 | 0.0 |
| no parser | 71.2 | 80.0 | 0.8 | 83.8 (0.9) | 68.6 (0.6) | 61.7 | 0.0 |
| spike: libpostal and linker v2 | 63.5 | 70.9 | 0.6 | 72.4 (0.7) | 66.4 (0.2) | 55.3 | 0.0 |
| spike: no parser (segments_s) | 68.8 | 77.3 | 1.2 | 83.5 (1.5) | 59.0 (0.5) | 61.7 | 0.0 |

Latin and non-Latin group the countries (JP, TW, KR, RU and SA are non-Latin).
With std_mmbert_distil, country is right on 90.1 % of set A and state on 88.7 %; with
`prefer="population"`, set B rises to 81.6 % city with 0.8 % wrong. Truly wrong
answers by country, with std_mmbert_distil: TR 3.8 %, US 2.1 %, JP 1.6 %, GB 1.5 %,
and 0.9 % or less elsewhere. Most are districts or suburbs that the data does not
hold as their own city (TR districts, GB post towns).

Every subdivision in set A's truth (108 in 20 countries) gets an `iso_3166_2`.

Time per query on two cores of a shared 4-core VM: std_mmbert_distil parses in 17 ms
in batches (33 ms one at a time; std_mdeberta 44 and 103 ms), then 0.6 ms of
linking; the parser-free path alone is 8 ms.

Reproduce with `tests/benchmarks/standardize_accuracy.py` (`run`, then `score`)
on the spike's query files.
