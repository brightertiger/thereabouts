"""Write docs/clients/accuracy.md from the results file.

    python eval/accuracy/render.py [--results results.json] [--out PAGE]

With no results file the page says that nothing has been measured yet.
"""

import argparse
import json
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
PAGE = HERE.parents[2] / "docs" / "clients" / "accuracy.md"
SOURCE = "https://github.com/brightertiger/thereabouts/tree/main/examples/ground-truth"
MISSING = "Not yet measured.\n"
SETS = {
    "exact": "Exact name",
    "other_language": "Name in another language",
    "one_typo": "One typo",
    "two_typos": "Two typos",
}
SIZES = {"large": "100,000 or more", "small": "smaller"}
SPLITS = {"holdout": "Holdout", "development": "Development"}
Row = dict[str, Any]

INTRO = f"""# Accuracy and speed

How often each lookup is right on the published world packs. This page is
generated from a results file by [`eval/accuracy`]({SOURCE}/accuracy), which also
holds the test sets. The sets were fixed before anything was scored.

"""

COLUMNS = """How to read the tables:

- **Right**: one answer (`matched`), and it is the expected one.
- **Wrong**: one answer, and it is not the expected one.
- **Ambiguous**: several candidates and no single answer. "Listed" counts those
  whose candidates include the expected one, and "first" those that rank it first.
- **No answer**: any other status, mostly `not_found`.

"""

GEOCODE = """## geocode

Each set has 500 cities of 100,000 people or more and 500 smaller ones, drawn at
random from the published city table, so small countries and large ones count by
how many cities they have. A typo is one random letter dropped, added, replaced
or swapped with the next.

The names come from the same tables the pack is built from. The exact and
other-language sets therefore show whether a name is found and how often it is
shared by several cities, not whether the tables are correct. About 1% of the
misspelt names happen to be the name of some other city, and are kept.

"""

PLATE = """## plate

Labelled plates from Wikimedia Commons photographs and captions, looked up without
a country; the expected answer is the country. Many formats are used in several
countries, so an ambiguous answer is often the correct reading. The holdout is a
fifth of the plates, chosen by hash. It is small, so one plate moves its figures by
several points. The set is not a sample of plates on the road, and nobody outside
the project has checked its labels.

"""

OTHERS = """## postal, ip and phone

No accuracy figure. No independent truth is used for these three lookups yet. Each
pack is checked against the dataset it was built from, which shows that the copy is
faithful, not that the answers are right.

## Other lookups

- `reverse`: scored on 120 individually researched points in
  [City Points](https://github.com/brightertiger/thereabouts/blob/main/paper/benchmark/results/city_points/results.md).
- `standardize`: see [its accuracy section](standardize.md#accuracy).
- `airport`, `locode` and `nearest`: no accuracy figure.

"""

OPENING = """## Opening the world core pack

Medians over fresh Python processes, one call after another. "Cold" starts with an
empty disk cache, "warm" with the pack already in it. Memory is the resident size
of the whole process after the step, warm.

"""

STANDARDIZE = """## Slow `standardize` inputs

Text of many one-letter words is the slowest input known. The first four rows use
no parser; the last gets its parts from a stand-in parser, so the time of a real
parser is not included. `core` and `postal` are installed.

"""


def table(header: list[str], rows: list[list[str]]) -> str:
    left = ["---"] + ["---:"] * (len(header) - 1)
    return "".join(f"| {' | '.join(row)} |\n" for row in [header, left, *rows])


def counts(row: Row) -> list[str]:
    def share(key: str) -> str:
        return f"{row[key]} ({100 * row[key] / row['n']:.1f}%)"

    listed = f"{row['ambiguous_listed']} / {row['ambiguous_listed_first']}"
    return [
        str(row["n"]),
        *(share(key) for key in ("right", "wrong", "ambiguous")),
        listed,
        share("no_answer"),
    ]


COUNTS = ["n", "Right", "Wrong", "Ambiguous", "Listed / first", "No answer"]


def geocode(rows: list[Row]) -> str:
    parts = []
    for given, title in ((True, "With the country"), (False, "Without a country")):
        found = {(r["set"], r["size"]): r for r in rows if r["country_given"] == given}
        body = [
            [f"{name}, {size}", *counts(found[key, size_key])]
            for key, name in SETS.items()
            for size_key, size in SIZES.items()
            if (key, size_key) in found
        ]
        parts.append(f"{title}:\n\n" + table(["Query, city size", *COUNTS], body))
    return "\n".join(parts)


def plate(rows: list[Row]) -> str:
    found = {r["split"]: r for r in rows}
    return table(
        ["Plates", *COUNTS],
        [[name, *counts(found[key])] for key, name in SPLITS.items() if key in found],
    )


def milliseconds(value: float | None) -> str:
    if value is None:
        return ""
    return f"{value:,.0f} ms" if value >= 100 else f"{value:.3g} ms"


def opening(timings: dict[str, list[Row]]) -> str:
    warm = timings["warm"]
    cold = timings.get("cold") or [{"ms": None}] * len(warm)
    names = {"start": "Python and the client loaded", "peak": "Peak"}
    body = [
        [
            names.get(w["step"], w["step"].capitalize()),
            "" if w["step"] == "start" else milliseconds(c["ms"]),
            "" if w["step"] == "start" else milliseconds(w["ms"]),
            f"{w['rss_mb']:,.0f} MB",
        ]
        for c, w in zip(cold, warm, strict=True)
    ]
    return table(["Step", "Cold", "Warm", "Memory"], body)


def standardize(rows: list[Row]) -> str:
    body = [[r["case"], milliseconds(r["ms"]), milliseconds(r["ms_max"])] for r in rows]
    return table(["Input", "Median", "Slowest"], body)


def measured(run: Row) -> str:
    commit = f", commit `{run['commit'][:9]}`" if run["commit"] else ""
    return (
        f"Measured on {run['date']} with data {run['data_version']} and the client "
        f"built from source (version {run['client_version']}{commit}), on "
        f"{run['platform']}, {run['cpu']}, {run['cores']} cores, "
        f"{run['memory_gb']:.0f} GB of memory, Python {run['python']}. Timings are "
        f"over {run['repeats']} runs.\n\n"
    )


def page(results: Row | None) -> str:
    def section(text: str, render: Any, key: str) -> str:
        return text + (render(results[key]) if results else MISSING) + "\n"

    note = (
        measured(results["run"])
        if results
        else (
            "**Not yet measured.** The figures below appear once the accuracy workflow "
            "has run on the world packs.\n\n"
        )
    )
    return (
        INTRO
        + note
        + COLUMNS
        + section(GEOCODE, geocode, "geocode")
        + section(PLATE, plate, "plate")
        + OTHERS
        + section(OPENING, opening, "opening")
        + section(STANDARDIZE, standardize, "standardize")
    ).rstrip("\n") + "\n"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--results", type=Path, default=HERE / "results.json")
    parser.add_argument("--out", type=Path, default=PAGE)
    args = parser.parse_args()
    if args.results.exists():
        results = json.loads(args.results.read_text(encoding="utf-8"))
    elif args.results == HERE / "results.json":
        results = None
    else:
        parser.error(f"no results file: {args.results}")
    args.out.write_text(page(results), encoding="utf-8")


if __name__ == "__main__":
    main()
