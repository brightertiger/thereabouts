"""Behaviour test of the city-points scorer on a few hand-made rows."""

import csv
import json
import subprocess
import sys
from collections.abc import Iterable
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SCORE = ROOT / "paper" / "scripts" / "city_points" / "score.py"
RESULTS = ROOT / "paper" / "benchmark" / "results" / "city_points"
POINT_COLS = [
    "id", "group", "latitude", "longitude", "expected_name", "accepted_names",
    "country_code", "split",
]  # fmt: skip
POINTS = [
    ["a", "large-city", 0, 0, "Sao Paulo", "", "BR", "holdout"],
    ["b", "town", 0, 0, "Delhi", "", "IN", "holdout"],
    ["c", "rural", 0, 0, "Bayeux", "", "FR", "dev"],
    ["d", "neighbour", 0, 0, "Noida", "", "IN", "dev"],
]
PREDS = [  # id, country, state, city, status, ms
    ["a", "BR", "", "SÃO  PAULO", "ok", "0.1"],  # accent and case: correct
    ["b", "IN", "", "New Delhi", "ok", "0.2"],  # wrong city
    ["c", "FR", "", "", "ok", "0.3"],  # no city
    ["d", "PK", "", "Noida", "ok", "0.4"],  # wrong country, right city
]


def write(path: Path, header: list[str], rows: Iterable[Iterable[object]]) -> None:
    with path.open("w", newline="", encoding="utf-8") as handle:
        writer = csv.writer(handle)
        writer.writerow(header)
        writer.writerows(rows)


def run_score(*args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, str(SCORE), *args], capture_output=True, text=True
    )


def test_scorer_on_hand_made_rows(tmp_path: Path) -> None:
    points = tmp_path / "points.csv"
    write(points, POINT_COLS, POINTS)
    (tmp_path / "predictions").mkdir()
    cols = ["id", "country", "state", "city", "status", "ms"]
    for tool in ("thereabouts", "reverse_geocoder"):
        write(tmp_path / "predictions" / f"{tool}.csv", cols, PREDS)
    args = ["--points", str(points), "--dir", str(tmp_path)]
    assert run_score(*args).returncode == 0
    metrics = json.loads((tmp_path / "metrics.json").read_text())
    tool = metrics["tools"]["thereabouts"]
    assert tool["splits"]["all"] == {
        "n": 4, "country_correct": 3, "city_correct": 2,
        "city_wrong": 1, "city_none": 1,
    }  # fmt: skip
    assert tool["splits"]["holdout"]["city_correct"] == 1
    assert tool["groups"]["neighbour"]["country_correct"] == 0
    assert run_score("--check", *args).returncode == 0
    (tmp_path / "predictions" / "thereabouts.csv").write_text(
        "id,country,state,city,status,ms\n"
        + "".join(f"{r[0]},XX,,,ok,0.1\n" for r in PREDS)
    )
    assert run_score("--check", *args).returncode == 1


def test_committed_metrics_match_predictions() -> None:
    if not (RESULTS / "metrics.json").exists():
        return
    assert run_score("--check").returncode == 0
