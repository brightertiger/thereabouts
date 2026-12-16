"""Run Thereabouts and reverse_geocoder over the city points; store raw output.

Usage: python run.py [--points PATH] [--out DIR]
Writes predictions/thereabouts.csv, predictions/reverse_geocoder.csv and
environment.json under DIR. Nothing is scored here.
"""

import argparse
import csv
import json
import platform
import sys
import time
from importlib import metadata
from pathlib import Path

REPO = Path(__file__).resolve().parents[3]
DEFAULT_POINTS = REPO / "eval" / "city_points" / "points.csv"
DEFAULT_OUT = REPO / "paper" / "benchmark" / "results" / "city_points"
FIELDS = ["id", "country", "state", "city", "status", "ms"]


def read_points(path: Path) -> list[dict[str, str]]:
    with path.open(newline="", encoding="utf-8") as handle:
        return list(csv.DictReader(handle))


def time_lookups(points, lookup):
    """Warm up over all points once, then time each lookup on its own."""
    for point in points:
        lookup(point)
    rows = []
    for point in points:
        start = time.perf_counter()
        row = lookup(point)
        ms = (time.perf_counter() - start) * 1000
        rows.append({"id": point["id"], **row, "ms": f"{ms:.4f}"})
    return rows


def run_thereabouts(points):
    try:
        from thereabouts import Geocoder
        from thereabouts.errors import DataNotInstalledError
    except ImportError as exc:
        sys.exit(f"thereabouts is not installed: {exc}. pip install thereabouts==0.3.3")
    try:
        geo = Geocoder()
    except DataNotInstalledError:
        sys.exit("The core data pack is not installed: thereabouts data install core")

    def lookup(point):
        res = geo.reverse(lat=float(point["latitude"]), lon=float(point["longitude"]))
        return {
            "country": res.country.code if res.country else "",
            "state": res.state.name if res.state else "",
            "city": res.city.name if res.city else "",
            "status": res.status,
        }

    with geo:
        rows = time_lookups(points, lookup)
        release = getattr(geo._handles, "version", None)  # noqa: SLF001
    return rows, release


def run_reverse_geocoder(points):
    import reverse_geocoder as rg

    # Load the bundled data now, so loading is not counted as a lookup.
    rg.search([(0.0, 0.0)], mode=1, verbose=False)

    def lookup(point):
        hit = rg.search(
            [(float(point["latitude"]), float(point["longitude"]))],
            mode=1,
            verbose=False,
        )[0]
        return {
            "country": hit.get("cc", ""),
            "state": hit.get("admin1", ""),
            "city": hit.get("name", ""),
            "status": "ok",
        }

    return time_lookups(points, lookup)


def write_rows(path: Path, rows) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("w", newline="", encoding="utf-8") as handle:
        writer = csv.DictWriter(handle, fieldnames=FIELDS)
        writer.writeheader()
        writer.writerows(rows)


def cpu_string() -> str:
    try:
        for line in Path("/proc/cpuinfo").read_text().splitlines():
            if line.startswith("model name"):
                return line.split(":", 1)[1].strip()
    except OSError:
        pass
    return platform.processor() or "unknown"


def version(name: str) -> str | None:
    try:
        return metadata.version(name)
    except metadata.PackageNotFoundError:
        return None


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--points", type=Path, default=DEFAULT_POINTS)
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT)
    args = parser.parse_args()
    points = read_points(args.points)

    rows, release = run_thereabouts(points)
    write_rows(args.out / "predictions" / "thereabouts.csv", rows)
    write_rows(
        args.out / "predictions" / "reverse_geocoder.csv", run_reverse_geocoder(points)
    )
    environment = {
        "thereabouts": version("thereabouts"),
        "reverse_geocoder": version("reverse_geocoder"),
        "thereabouts_data_release": release,
        "python": platform.python_version(),
        "platform": platform.platform(),
        "cpu": cpu_string(),
        "points": str(args.points),
        "n_points": len(points),
    }
    (args.out / "environment.json").write_text(
        json.dumps(environment, indent=2) + "\n", encoding="utf-8"
    )


if __name__ == "__main__":
    main()
