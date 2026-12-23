"""Draw the frozen accuracy sets. Run once; the CSV files are the record.

    python eval/accuracy/draw.py --cities dataset-canonical_cities.zip \
        --names dataset-names.zip

The two zips are assets of the dataset release. Every choice comes from a hash of
the seed, the set name and the city id, so the same tables give the same bytes.
The plate set comes from eval/plate_country, which was labelled earlier.
"""

import argparse
import csv
import hashlib
import json
import random
import re
import string
import tempfile
import unicodedata
import zipfile
from itertools import pairwise
from pathlib import Path

import duckdb
import yaml

HERE = Path(__file__).resolve().parent
PLATES = HERE.parent / "plate_country"
SEED = "thereabouts-accuracy-1"
PER_SIZE = 500  # queries per set and city size
LARGE = 100_000
LATIN = re.compile("[\u0000-\u024f\u1e00-\u1eff]+")
GEOCODE_FIELDS = ["id", "set", "size", "query", "language", "country", "city_id"]
PLATE_FIELDS = ["id", "split", "kind", "plate", "country"]


def digest(*parts: str) -> str:
    return hashlib.sha256("|".join((SEED, *parts)).encode()).hexdigest()


def fold(text: str) -> str:
    """Case and accents do not make a different name, nor a typo."""
    decomposed = unicodedata.normalize("NFKD", text.casefold())
    return "".join(c for c in decomposed if not unicodedata.combining(c))


def edit(chars: list[str], at: int, rng: random.Random) -> None:
    kind = rng.choice(["delete", "insert", "replace", "swap"])
    if kind == "swap" and at + 1 < len(chars) and chars[at + 1].isalpha():
        chars[at], chars[at + 1] = chars[at + 1], chars[at]
    elif kind == "delete":
        del chars[at]
    elif kind == "insert":
        chars.insert(at, rng.choice(string.ascii_lowercase))
    else:
        chars[at] = rng.choice(string.ascii_lowercase)


def misspell(name: str, typos: int, key: str) -> str:
    """Make `typos` random letter edits, not next to each other."""
    rng = random.Random(key)
    letters = [i for i, c in enumerate(name) if c.isalpha()]
    while True:
        places = sorted(rng.sample(letters, typos), reverse=True)
        if any(a - b < 3 for a, b in pairwise(places)):
            continue
        chars = list(name)
        for at in places:
            edit(chars, at, rng)
        # An edit can undo another or only drop an accent; then draw again.
        if edits(fold(name), fold("".join(chars))) == typos:
            return "".join(chars)


def edits(a: str, b: str) -> int:
    """Edit distance, with a swap of two neighbours counted as one edit."""
    d = [[i + j for j in range(len(b) + 1)] for i in range(len(a) + 1)]
    for i in range(1, len(a) + 1):
        for j in range(1, len(b) + 1):
            d[i][j] = min(
                d[i - 1][j] + 1,
                d[i][j - 1] + 1,
                d[i - 1][j - 1] + (a[i - 1] != b[j - 1]),
            )
            if i > 1 and j > 1 and a[i - 1] == b[j - 2] and a[i - 2] == b[j - 1]:
                d[i][j] = min(d[i][j], d[i - 2][j - 2] + 1)
    return d[-1][-1]


def geocode_rows(cities: str, names: str) -> list[dict[str, str]]:
    db = duckdb.connect()
    table = db.execute(
        "SELECT city_id, name, name_en, country_code, coalesce(population, 0) >= ?"
        " FROM read_parquet(?, hive_partitioning = false) ORDER BY city_id",
        [LARGE, cities],
    ).fetchall()
    own = {i: {fold(name), fold(english or name)} for i, name, english, _, _ in table}
    other: dict[str, list[tuple[str, str]]] = {}
    for city, name, language, kind in db.execute(
        "SELECT city_id, name, language, kind FROM read_parquet(?)"
        " ORDER BY city_id, name, language",
        [names],
    ).fetchall():
        english = kind != "alternate" or (language or "").split("-")[0] == "en"
        if city in own and english:
            own[city].add(fold(name))
        elif city in own and language:
            other.setdefault(city, []).append((name, language))
    foreign = {
        city: kept
        for city, rows in other.items()
        if (kept := [r for r in rows if fold(r[0]) not in own[city]])
    }

    def typeable(name: str) -> bool:
        return bool(LATIN.fullmatch(name)) and sum(map(str.isalpha, name)) >= 5

    result = []
    for size in ("large", "small"):
        pool = [row for row in table if row[4] == (size == "large")]
        for test, usable in (
            ("exact", lambda r: True),
            ("other_language", lambda r: r[0] in foreign),
            ("one_typo", lambda r: typeable(r[1])),
            ("two_typos", lambda r: typeable(r[1])),
        ):
            drawn = sorted(filter(usable, pool), key=lambda r: digest(test, r[0]))
            for city, name, _, country, _ in drawn[:PER_SIZE]:
                query, language, key = name, "", digest(test, "query", city)
                if test == "other_language":
                    query, language = min(
                        foreign[city], key=lambda r: digest(test, city, *r)
                    )
                elif test != "exact":
                    query = misspell(name, 1 if test == "one_typo" else 2, key)
                result.append(
                    {
                        "id": f"{test}-{size}-{city}",
                        "set": test,
                        "size": size,
                        "query": query,
                        "language": language,
                        "country": country,
                        "city_id": city,
                    }
                )
    return result


def plate_rows() -> list[dict[str, str]]:
    """The labelled plates, split as tests/pipeline/sources/plate_evaluation.py does.

    That module reads each caption from its source page. Every caption pattern is a
    plain escaped string, so the pattern itself is the plate text.
    """
    from pipeline.engines.plate_country.policy import code_key

    images = yaml.safe_load((PLATES / "image_transcriptions.yaml").read_text("utf-8"))
    rows, seen = [], set()
    for rule in yaml.safe_load((PLATES / "evaluation.yaml").read_text("utf-8")):
        photographed = rule["method"] == "visual_transcription"
        if photographed:
            plate = images[rule["annotation"]]
        else:
            plate = re.sub(r"\\(\W)", r"\1", rule["pattern"])
            if not re.fullmatch(rule["pattern"], plate):
                raise ValueError(f"Not a literal pattern: {rule['pattern']}")
        identity = f"{rule['country_code']}:{code_key(plate)}"
        if identity in seen:
            continue
        seen.add(identity)
        group = hashlib.sha256(identity.encode()).hexdigest()
        rows.append(
            {
                "id": f"plate-{rule['page_id']}-{group[:8]}",
                "split": "holdout" if int(group[:8], 16) % 5 == 0 else "development",
                "kind": "photo" if photographed else "caption",
                "plate": plate,
                "country": rule["country_code"],
            }
        )
    return rows


def write(path: Path, fields: list[str], rows: list[dict[str, str]]) -> None:
    with path.open("w", newline="", encoding="utf-8") as handle:
        writer = csv.DictWriter(handle, fields, lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cities", type=Path, required=True)
    parser.add_argument("--names", type=Path, required=True)
    parser.add_argument("--out", type=Path, default=HERE)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        for path in (args.cities, args.names):
            with zipfile.ZipFile(path) as archive:
                archive.extractall(work)
        rows = geocode_rows(
            f"{work}/canonical_cities/*/part.parquet", f"{work}/names/part.parquet"
        )
    write(args.out / "geocode.csv", GEOCODE_FIELDS, rows)
    write(args.out / "plates.csv", PLATE_FIELDS, plate_rows())
    source = {
        "seed": SEED,
        "tables": {
            path.name: hashlib.sha256(path.read_bytes()).hexdigest()
            for path in (args.cities, args.names)
        },
    }
    (args.out / "source.json").write_text(json.dumps(source, indent=2) + "\n")


if __name__ == "__main__":
    main()
