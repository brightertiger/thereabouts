# Accuracy and speed

How often each lookup is right on the published world packs. This page is
generated from a results file by [`eval/accuracy`](https://github.com/brightertiger/thereabouts/tree/main/examples/ground-truth/accuracy), which also
holds the test sets. The sets were fixed before anything was scored.

Measured on 2026-12-23 with data 2026.10 and the client built from source (version 0.3.3, commit `3b2f53f64`), on Linux x86_64, AMD EPYC 9V45 96-Core Processor, 4 cores, 17 GB of memory, Python 3.12.3. Timings are over 5 runs.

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

With the country:

| Query, city size | n | Right | Wrong | Ambiguous | Listed / first | No answer |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Exact name, 100,000 or more | 500 | 412 (82.4%) | 0 (0.0%) | 88 (17.6%) | 88 / 72 | 0 (0.0%) |
| Exact name, smaller | 500 | 416 (83.2%) | 0 (0.0%) | 84 (16.8%) | 77 / 23 | 0 (0.0%) |
| Name in another language, 100,000 or more | 500 | 476 (95.2%) | 0 (0.0%) | 24 (4.8%) | 24 / 18 | 0 (0.0%) |
| Name in another language, smaller | 500 | 447 (89.4%) | 0 (0.0%) | 53 (10.6%) | 49 / 14 | 0 (0.0%) |
| One typo, 100,000 or more | 500 | 294 (58.8%) | 15 (3.0%) | 87 (17.4%) | 80 / 65 | 104 (20.8%) |
| One typo, smaller | 500 | 278 (55.6%) | 9 (1.8%) | 112 (22.4%) | 82 / 31 | 101 (20.2%) |
| Two typos, 100,000 or more | 500 | 113 (22.6%) | 10 (2.0%) | 19 (3.8%) | 14 / 13 | 358 (71.6%) |
| Two typos, smaller | 500 | 118 (23.6%) | 5 (1.0%) | 24 (4.8%) | 19 / 6 | 353 (70.6%) |

Without a country:

| Query, city size | n | Right | Wrong | Ambiguous | Listed / first | No answer |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Exact name, 100,000 or more | 500 | 352 (70.4%) | 0 (0.0%) | 148 (29.6%) | 148 / 123 | 0 (0.0%) |
| Exact name, smaller | 500 | 384 (76.8%) | 0 (0.0%) | 116 (23.2%) | 102 / 33 | 0 (0.0%) |
| Name in another language, 100,000 or more | 500 | 452 (90.4%) | 0 (0.0%) | 48 (9.6%) | 48 / 37 | 0 (0.0%) |
| Name in another language, smaller | 500 | 437 (87.4%) | 0 (0.0%) | 63 (12.6%) | 58 / 19 | 0 (0.0%) |
| One typo, 100,000 or more | 500 | 219 (43.8%) | 30 (6.0%) | 163 (32.6%) | 141 / 107 | 88 (17.6%) |
| One typo, smaller | 500 | 229 (45.8%) | 19 (3.8%) | 169 (33.8%) | 115 / 35 | 83 (16.6%) |
| Two typos, 100,000 or more | 500 | 101 (20.2%) | 27 (5.4%) | 52 (10.4%) | 26 / 24 | 320 (64.0%) |
| Two typos, smaller | 500 | 111 (22.2%) | 26 (5.2%) | 50 (10.0%) | 23 / 7 | 313 (62.6%) |

## plate

Labelled plates from Wikimedia Commons photographs and captions, looked up without
a country; the expected answer is the country. Many formats are used in several
countries, so an ambiguous answer is often the correct reading. The holdout is a
fifth of the plates, chosen by hash. It is small, so one plate moves its figures by
several points. The set is not a sample of plates on the road, and nobody outside
the project has checked its labels.

| Plates | n | Right | Wrong | Ambiguous | Listed / first | No answer |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Holdout | 28 | 9 (32.1%) | 0 (0.0%) | 19 (67.9%) | 11 / 4 | 0 (0.0%) |
| Development | 99 | 24 (24.2%) | 3 (3.0%) | 64 (64.6%) | 42 / 15 | 8 (8.1%) |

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

| Step | Cold | Warm | Memory |
| --- | ---: | ---: | ---: |
| Python and the client loaded |  |  | 48 MB |
| Open | 1,043 ms | 942 ms | 228 MB |
| First reverse | 4.63 ms | 2.75 ms | 228 MB |
| Second reverse | 1.86 ms | 0.203 ms | 228 MB |
| First geocode | 0.955 ms | 0.079 ms | 228 MB |
| Second geocode | 0.03 ms | 0.02 ms | 228 MB |
| Peak |  |  | 228 MB |

## Slow `standardize` inputs

Text of many one-letter words is the slowest input known. The first four rows use
no parser; the last gets its parts from a stand-in parser, so the time of a real
parser is not included. `core` and `postal` are installed.

| Input | Median | Slowest |
| --- | ---: | ---: |
| Ordinary address | 0.052 ms | 2.98 ms |
| One letter, `C` | 0.008 ms | 0.02 ms |
| `C C C ...`, 256 characters | 0.727 ms | 0.761 ms |
| `A B C ...`, 256 characters | 0.786 ms | 1.56 ms |
| 64 one-letter parts from a parser | 1,159 ms | 11,802 ms |
