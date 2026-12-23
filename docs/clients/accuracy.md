# Accuracy and speed

How often each lookup is right on the published world packs. This page is
generated from a results file by [`eval/accuracy`](https://github.com/brightertiger/thereabouts/tree/main/examples/ground-truth/accuracy), which also
holds the test sets. The sets were fixed before anything was scored.

**Not yet measured.** The figures below appear once the accuracy workflow has run on the world packs.

How to read the tables:

- **Right**: one answer (`matched`), and it is the expected one.
- **Wrong**: one answer, and it is not the expected one.
- **Ambiguous**: several candidates and no single answer. "Listed" counts those
  whose candidates include the expected one, and "first" those that rank it first.
- **No answer**: any other status, mostly `not_found`.

## geocode

Each set has 500 cities of 100,000 people or more and 500 smaller ones, drawn at
random from the published city table, so small countries and large ones count by
how many cities they have. A typo is one random letter dropped, added, replaced
or swapped with the next.

The names come from the same tables the pack is built from. The exact and
other-language sets therefore show whether a name is found and how often it is
shared by several cities, not whether the tables are correct. About 1% of the
misspelt names happen to be the name of some other city, and are kept.

Not yet measured.

## plate

Labelled plates from Wikimedia Commons photographs and captions, looked up without
a country; the expected answer is the country. Many formats are used in several
countries, so an ambiguous answer is often the correct reading. The holdout is a
fifth of the plates, chosen by hash. It is small, so one plate moves its figures by
several points. The set is not a sample of plates on the road, and nobody outside
the project has checked its labels.

Not yet measured.

## postal, ip and phone

No accuracy figure. No independent truth is used for these three lookups yet. Each
pack is checked against the dataset it was built from, which shows that the copy is
faithful, not that the answers are right.

## Other lookups

- `reverse`: scored on 120 individually researched points in
  [City Points](https://github.com/brightertiger/thereabouts/blob/main/paper/benchmark/results/city_points/results.md).
- `standardize`: see [its accuracy section](standardize.md#accuracy).
- `airport`, `locode` and `nearest`: no accuracy figure.

## Opening the world core pack

Medians over fresh Python processes, one call after another. "Cold" starts with an
empty disk cache, "warm" with the pack already in it. Memory is the resident size
of the whole process after the step, warm.

Not yet measured.

## Slow `standardize` inputs

Text of many one-letter words is the slowest input known. The first four rows use
no parser; the last gets its parts from a stand-in parser, so the time of a real
parser is not included. `core` and `postal` are installed.

Not yet measured.
