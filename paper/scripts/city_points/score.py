"""Score the city-point predictions and write metrics.json and results.md.

Usage: python score.py [--points PATH] [--dir DIR] [--check]
--check recomputes the metrics and exits 1 if they differ from metrics.json.
"""

import argparse
import csv
import json
import statistics
import sys
import unicodedata
from pathlib import Path

REPO = Path(__file__).resolve().parents[3]
DEFAULT_POINTS = REPO / "eval" / "city_points" / "points.csv"
DEFAULT_DIR = REPO / "paper" / "benchmark" / "results" / "city_points"
TOOLS = ("thereabouts", "reverse_geocoder")
GROUPS = ("large-city", "neighbour", "town", "rural")
COUNTS = ("n", "country_correct", "city_correct", "city_wrong", "city_none")


def normalise(name: str) -> str:
    text = unicodedata.normalize("NFKD", name)
    text = "".join(c for c in text if not unicodedata.combining(c))
    text = text.casefold().replace("-", " ").replace("\u2010", " ")
    return " ".join(text.split())


def read_csv(path: Path) -> list[dict[str, str]]:
    with path.open(newline="", encoding="utf-8") as handle:
        return list(csv.DictReader(handle))


def accepted(point: dict[str, str]) -> set[str]:
    names = [point["expected_name"], *point["accepted_names"].split("|")]
    return {normalise(n) for n in names if n.strip()}


def outcome(point: dict[str, str], pred: dict[str, str]) -> tuple[bool, str]:
    """Return (country correct, city outcome: correct, wrong or none)."""
    country_ok = pred["country"].strip().upper() == point["country_code"].upper()
    city = pred["city"].strip()
    if not city:
        return country_ok, "none"
    return country_ok, "correct" if normalise(city) in accepted(point) else "wrong"


def empty() -> dict[str, int]:
    return dict.fromkeys(COUNTS, 0)


def tally(bucket: dict[str, int], country_ok: bool, city: str) -> None:
    bucket["n"] += 1
    bucket["country_correct"] += country_ok
    bucket[f"city_{city}"] += 1


def percentile(values: list[float], q: float) -> float:
    ordered = sorted(values)
    pos = (len(ordered) - 1) * q
    low = int(pos)
    high = min(low + 1, len(ordered) - 1)
    return ordered[low] + (ordered[high] - ordered[low]) * (pos - low)


def score_tool(points, preds_path: Path) -> dict:
    preds = {row["id"]: row for row in read_csv(preds_path)}
    splits = {"holdout": empty(), "dev": empty(), "all": empty()}
    groups = {g: empty() for g in GROUPS}
    for point in points:
        country_ok, city = outcome(point, preds[point["id"]])
        for key in (point["split"], "all"):
            tally(splits[key], country_ok, city)
        tally(groups[point["group"]], country_ok, city)
    times = [float(preds[p["id"]]["ms"]) for p in points]
    return {
        "splits": splits,
        "groups": groups,
        "ms_median": round(statistics.median(times), 4),
        "ms_p99": round(percentile(times, 0.99), 4),
    }


def compute(points_path: Path, directory: Path) -> dict:
    points = read_csv(points_path)
    env_path = directory / "environment.json"
    env = json.loads(env_path.read_text()) if env_path.exists() else {}
    counts = {s: sum(p["split"] == s for p in points) for s in ("holdout", "dev")}
    tools = {}
    for tool in TOOLS:
        tools[tool] = {"version": env.get(tool)}
        if tool == "thereabouts":
            tools[tool]["data"] = env.get("thereabouts_data_release")
        tools[tool].update(
            score_tool(points, directory / "predictions" / f"{tool}.csv")
        )
    return {"points": {"all": len(points), **counts}, "tools": tools}


def pct(part: int, whole: int) -> str:
    return f"{100 * part / whole:.1f}%" if whole else "n/a"


def table(metrics: dict) -> str:
    lines = ["# City points: results", ""]
    lines += ["Counts are correct / n. Primary result: holdout.", ""]
    head = "| tool | set | n | country | city correct | city wrong | city none |"
    lines += [head, "| --- | --- | ---: | ---: | ---: | ---: | ---: |"]
    for tool, data in metrics["tools"].items():
        sets = [(f"split {k}", v) for k, v in data["splits"].items()]
        sets += [(f"group {k}", v) for k, v in data["groups"].items()]
        for label, c in sets:
            n = c["n"]
            lines.append(
                f"| {tool} | {label} | {n} "
                f"| {c['country_correct']} ({pct(c['country_correct'], n)}) "
                f"| {c['city_correct']} ({pct(c['city_correct'], n)}) "
                f"| {c['city_wrong']} | {c['city_none']} |"
            )
    lines += [
        "",
        "| tool | version | median ms | p99 ms |",
        "| --- | --- | ---: | ---: |",
    ]
    for tool, data in metrics["tools"].items():
        lines.append(
            f"| {tool} | {data['version']} | {data['ms_median']} | {data['ms_p99']} |"
        )
    return "\n".join(lines) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--points", type=Path, default=DEFAULT_POINTS)
    parser.add_argument("--dir", type=Path, default=DEFAULT_DIR)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    metrics = compute(args.points, args.dir)
    target = args.dir / "metrics.json"
    if args.check:
        stored = json.loads(target.read_text(encoding="utf-8"))
        if stored != metrics:
            print(f"{target} differs from the recomputed metrics", file=sys.stderr)
            return 1
        print("metrics.json matches the predictions")
        return 0
    target.write_text(json.dumps(metrics, indent=2) + "\n", encoding="utf-8")
    (args.dir / "results.md").write_text(table(metrics), encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
