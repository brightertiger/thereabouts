"""Score `geocode` and `plate` on the frozen sets, and time opening and `standardize`.

    python eval/accuracy/run.py --out DIR                      # the installed packs
    python eval/accuracy/run.py --out DIR --pack core=PATH --pack plates=PATH

Writes DIR/results.json (counts and timings) and DIR/answers.csv (every answer).
`--drop-caches` also measures opening with an empty disk cache (Linux, with sudo).
"""

import argparse
import csv
import hashlib
import json
import os
import platform
import resource
import statistics
import subprocess
import sys
import time
from collections import Counter
from collections.abc import Callable
from datetime import UTC, datetime
from importlib import metadata
from pathlib import Path
from typing import Any

import psutil

from thereabouts import Geocoder
from thereabouts.results import Result

HERE = Path(__file__).resolve().parent
OUTCOMES = ("right", "wrong", "ambiguous", "no_answer")
LIMIT = 256  # characters, the longest text `standardize` reads
LETTERS = "ABCDEFGHIJKLMNOPQRSTUVWXYZ"
Row = dict[str, Any]


def judge(result: Result, truth: str, answer: Callable[[Result], str | None]) -> Row:
    """Only `matched` is an answer; an ambiguous one may still list the truth."""
    if result.status == "matched":
        outcome = "right" if answer(result) == truth else "wrong"
    elif result.status == "ambiguous":
        outcome = "ambiguous"
    else:
        outcome = "no_answer"
    listed = [answer(c) for c in result.candidates] if outcome == "ambiguous" else []
    return {
        "outcome": outcome,
        "listed_first": truth in listed[:1],
        "listed": truth in listed,
        "status": result.status,
        "answer": answer(result) or " ".join(a or "" for a in listed),
    }


def city(result: Result) -> str | None:
    return result.city.id if result.city else None


def country(result: Result) -> str | None:
    return result.country.code if result.country else None


def tally(rows: list[Row], keys: tuple[str, ...]) -> list[Row]:
    groups: dict[tuple[Any, ...], list[Row]] = {}
    for row in rows:
        groups.setdefault(tuple(row[k] for k in keys), []).append(row)
    tables = []
    for group, members in groups.items():
        counts = Counter(r["outcome"] for r in members)
        tables.append(
            {
                **dict(zip(keys, group, strict=True)),
                "n": len(members),
                **{outcome: counts[outcome] for outcome in OUTCOMES},
                "ambiguous_listed": sum(r["listed"] for r in members),
                "ambiguous_listed_first": sum(r["listed_first"] for r in members),
                "statuses": dict(sorted(Counter(r["status"] for r in members).items())),
            }
        )
    return tables


def read(path: Path) -> list[dict[str, str]]:
    with path.open(newline="", encoding="utf-8") as handle:
        return list(csv.DictReader(handle))


def score(geo: Geocoder, sets: Path, out: Path) -> Row:
    cities = [
        {**row, "country_given": given}
        | judge(
            geo.geocode(row["query"], country=row["country"] if given else None),
            row["city_id"],
            city,
        )
        for given in (True, False)
        for row in read(sets / "geocode.csv")
    ]
    plates = [
        {**row, "set": row["split"], "query": row["plate"]}
        | judge(geo.plate(row["plate"]), row["country"], country)
        for row in read(sets / "plates.csv")
    ]
    fields = ["id", "set", "query", "country", "country_given", "status", "outcome"]
    with (out / "answers.csv").open("w", newline="", encoding="utf-8") as handle:
        writer = csv.DictWriter(handle, [*fields, "answer"], extrasaction="ignore")
        writer.writeheader()
        writer.writerows([*cities, *plates])
    return {
        "geocode": tally(cities, ("country_given", "set", "size")),
        "plate": tally(plates, ("split",)),
    }


def geocoder(args: argparse.Namespace) -> Geocoder:
    if args.pack:
        return Geocoder(packs=dict(p.split("=", 1) for p in args.pack))
    return Geocoder()


def probe(args: argparse.Namespace) -> list[Row]:
    """One process: open the core pack, then make the first call of each kind."""
    steps = []

    def step(name: str, call: Callable[[], object]) -> None:
        start = time.perf_counter()
        call()
        ms = (time.perf_counter() - start) * 1000
        rss = psutil.Process().memory_info().rss
        steps.append({"step": name, "ms": round(ms, 3), "rss_mb": round(rss / 1e6, 1)})

    step("start", lambda: None)
    opened: list[Geocoder] = []

    def open_core() -> None:
        opened.append(geocoder(args))
        opened[0]._handles.get("core")

    step("open", open_core)
    geo = opened[0]
    step("first reverse", lambda: geo.reverse(lat=48.8566, lon=2.3522))
    step("second reverse", lambda: geo.reverse(lat=-33.8688, lon=151.2093))
    step("first geocode", lambda: geo.geocode("Paris", country="FR"))
    step("second geocode", lambda: geo.geocode("Sydney", country="AU"))
    peak = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
    peak_bytes = peak if sys.platform == "darwin" else peak * 1024
    steps.append({"step": "peak", "ms": None, "rss_mb": round(peak_bytes / 1e6, 1)})
    return steps


def opening(args: argparse.Namespace, cold: bool) -> list[Row]:
    """Medians over fresh processes."""
    command = [sys.executable, __file__, "--out", str(args.out), "--probe"]
    for pack in args.pack:
        command += ["--pack", pack]
    runs = []
    for _ in range(args.repeats):
        if cold:
            drop = "sync; echo 3 > /proc/sys/vm/drop_caches"
            subprocess.run(["sudo", "sh", "-c", drop], check=True)
        done = subprocess.run(command, check=True, capture_output=True, text=True)
        runs.append(json.loads(done.stdout))
    summary = []
    for steps in zip(*runs, strict=True):
        times = [s["ms"] for s in steps if s["ms"] is not None]
        summary.append(
            {
                "step": steps[0]["step"],
                "ms": round(statistics.median(times), 3) if times else None,
                "ms_max": max(times, default=None),
                "rss_mb": round(statistics.median(s["rss_mb"] for s in steps), 1),
            }
        )
    return summary


def slow_cases() -> list[tuple[str, str, Any]]:
    """The inputs behind the "5 to 23 s" limit, and one ordinary address."""
    # 64 different letters: Latin, Cyrillic and Greek.
    letters = [*LETTERS, *map(chr, range(0x410, 0x430)), *"ΓΔΘΛΞΠ"]
    parts = [("city" if i % 2 else "suburb", c) for i, c in enumerate(letters)]
    return [
        ("Ordinary address", "221B Baker Street, London NW1 6XE, UK", None),
        ("One letter, `C`", "C", None),
        ("`C C C ...`, 256 characters", ("C " * LIMIT)[:LIMIT].strip(), None),
        (
            "`A B C ...`, 256 characters",
            " ".join(LETTERS[i % 26] for i in range(LIMIT // 2)),
            None,
        ),
        ("64 one-letter parts from a parser", "one-letter parts", lambda _: parts),
    ]


def standardize(geo: Geocoder, repeats: int) -> list[Row]:
    geo.standardize("Paris, France", parser=None)  # load what later calls share
    rows = []
    for name, text, parser in slow_cases():
        times = []
        for _ in range(repeats):
            start = time.perf_counter()
            result = geo.standardize(text, parser=parser)
            times.append((time.perf_counter() - start) * 1000)
        rows.append(
            {
                "case": name,
                "status": result.status,
                "ms": round(statistics.median(times), 3),
                "ms_max": round(max(times), 3),
            }
        )
    return rows


def cpu() -> str:
    try:
        for line in Path("/proc/cpuinfo").read_text().splitlines():
            if line.startswith("model name"):
                return line.split(":", 1)[1].strip()
    except OSError:
        pass
    return platform.processor() or "unknown"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--sets", type=Path, default=HERE)
    parser.add_argument("--pack", action="append", default=[], metavar="FAMILY=PATH")
    parser.add_argument("--repeats", type=int, default=5)
    parser.add_argument("--drop-caches", action="store_true")
    parser.add_argument("--probe", action="store_true", help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.probe:
        print(json.dumps(probe(args)))
        return
    args.out.mkdir(parents=True, exist_ok=True)
    # Opening first: scoring would leave every page of the pack in the disk cache.
    timings = {"cold": opening(args, cold=True)} if args.drop_caches else {}
    timings["warm"] = opening(args, cold=False)
    with geocoder(args) as geo:
        scores = score(geo, args.sets, args.out)
        slow = standardize(geo, args.repeats)
        data_version = geo._handles.version
    results = {
        "schema": 1,
        "run": {
            "date": datetime.now(UTC).date().isoformat(),
            "commit": os.environ.get("ACCURACY_COMMIT"),
            "client_version": metadata.version("thereabouts"),
            "data_version": data_version,
            "python": platform.python_version(),
            "platform": f"{platform.system()} {platform.machine()}",
            "cpu": cpu(),
            "cores": os.cpu_count(),
            "memory_gb": round(psutil.virtual_memory().total / 1e9, 1),
            "repeats": args.repeats,
        },
        "sets": {
            name: hashlib.sha256((args.sets / name).read_bytes()).hexdigest()
            for name in ("geocode.csv", "plates.csv")
        },
        **scores,
        "opening": timings,
        "standardize": slow,
    }
    text = json.dumps(results, indent=2, ensure_ascii=False) + "\n"
    (args.out / "results.json").write_text(text, encoding="utf-8")


if __name__ == "__main__":
    main()
