"""The accuracy harness, end to end on sample packs, and its committed page."""

import csv
import hashlib
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
HARNESS = ROOT / "eval" / "accuracy"
PACKS = ROOT / "tests" / "fixtures" / "packs"
DHANBAD = "city:geonames:1272979"  # in the sample pack
GEOCODE = [  # id, set, size, query, language, country, city_id
    ["right", "exact", "small", "Dhanbad", "", "IN", DHANBAD],
    ["typo", "one_typo", "small", "Dhanbd", "", "IN", DHANBAD],
    ["wrong", "exact", "small", "Dhanbad", "", "IN", "city:geonames:1"],
    ["absent", "exact", "small", "Zzyzxville", "", "IN", DHANBAD],
]


def python(*args: object) -> None:
    subprocess.run([sys.executable, *map(str, args)], check=True, cwd=ROOT)


def write(path: Path, header: str, rows: list[list[str]]) -> None:
    with path.open("w", newline="", encoding="utf-8") as handle:
        csv.writer(handle).writerows([header.split(), *rows])


def test_run_and_render_on_sample_packs(tmp_path: Path) -> None:
    write(
        tmp_path / "geocode.csv", "id set size query language country city_id", GEOCODE
    )
    # A format both the US and the Netherlands use in the sample pack.
    plates = [
        ["a", "holdout", "photo", "LR 911", "NL"],
        ["b", "holdout", "photo", "LR 911", "FJ"],
    ]
    write(tmp_path / "plates.csv", "id split kind plate country", plates)
    out = tmp_path / "out"
    packs = [
        f"--pack={family}={PACKS / name}"
        for family, name in (("core", "core-sample"), ("plates", "plates-sample"))
    ]
    python(HARNESS / "run.py", "--sets", tmp_path, "--out", out, "--repeats", 1, *packs)
    results = json.loads((out / "results.json").read_text(encoding="utf-8"))
    keys = ("n", "right", "wrong", "ambiguous", "no_answer")
    scores = {
        (row["set"], row["country_given"]): [row[k] for k in keys]
        for row in results["geocode"]
    }
    assert scores["exact", True] == [3, 1, 1, 0, 1]
    assert scores["one_typo", True] == [1, 1, 0, 0, 0]
    (plate,) = results["plate"]
    assert [plate[k] for k in keys] == [2, 0, 0, 2, 0]
    assert plate["ambiguous_listed"] == 1
    assert [row["step"] for row in results["opening"]["warm"]][:2] == ["start", "open"]
    assert len(results["standardize"]) == 5

    page = tmp_path / "accuracy.md"
    python(HARNESS / "render.py", "--results", out / "results.json", "--out", page)
    text = page.read_text(encoding="utf-8")
    assert "| Exact name, smaller | 3 | 1 (33.3%) | 1 (33.3%) | 0 (0.0%) |" in text
    assert "Not yet measured" not in text


def test_committed_page_matches_committed_results(tmp_path: Path) -> None:
    page = tmp_path / "accuracy.md"
    python(HARNESS / "render.py", "--out", page)
    committed = ROOT / "docs" / "clients" / "accuracy.md"
    assert page.read_text("utf-8") == committed.read_text("utf-8")
    results = HARNESS / "results.json"
    if results.exists():
        for name, digest in json.loads(results.read_text("utf-8"))["sets"].items():
            assert hashlib.sha256((HARNESS / name).read_bytes()).hexdigest() == digest
