"""timezone through the Python client and the console, against the sample packs."""

import csv
import json
from pathlib import Path

import pytest

from tests.client.cli.helpers import console, install_fixture
from thereabouts import DataNotInstalledError, Geocoder

FIXTURES = Path(__file__).parents[2] / "fixtures"
PACK = FIXTURES / "packs/timezone-sample"
CORE = FIXTURES / "packs/core-sample"


def test_python_client_matches_the_vectors() -> None:
    cases = json.loads((FIXTURES / "timezone-vectors.json").read_text())["cases"]
    with Geocoder(PACK) as geo:
        for case in cases:
            answer = geo.timezone(**case["request"])
            assert answer.to_dict() == case["result"], case["id"]


def test_console_prefers_the_timezone_pack_and_falls_back_to_core(
    tmp_path: Path,
) -> None:
    sea = ("timezone", "--lat", "0", "--lon", "-30")
    install_fixture(tmp_path / "pack", PACK)
    result = console(tmp_path / "pack", *sea, "--json")
    assert result.returncode == 0, result.stderr
    assert json.loads(result.stdout) == {
        "status": "matched",
        "timezone": "Etc/GMT+2",
        "timezones": ["Etc/GMT+2"],
        "origin": {"lat": 0.0, "lon": -30.0},
    }
    overlap = ("timezone", "--lat", "43.8256", "--lon", "87.6168")
    table = console(tmp_path / "pack", *overlap, "--format", "table")
    assert "Asia/Shanghai, Asia/Urumqi" in table.stdout

    install_fixture(tmp_path / "core", CORE)
    missed = console(tmp_path / "core", *sea, "--strict", "--json")
    assert missed.returncode == 1
    answer = json.loads(missed.stdout)
    assert answer["status"] == "not_found"
    assert "thereabouts data install timezone" in answer["hint"]
    with Geocoder(data_dir=tmp_path / "core") as geo:
        land = geo.timezone(48.8566, 2.3522)
        assert (land.timezone, land.hint) == ("Europe/Paris", None)

    empty = console(tmp_path / "empty", *sea)
    assert empty.returncode == 3
    # Both ways forward are named: core works today, the timezone pack also at sea.
    assert "thereabouts data install core " in empty.stderr
    assert "thereabouts data install timezone " in empty.stderr
    with (
        Geocoder(FIXTURES / "packs/nearest-sample") as other,
        pytest.raises(
            DataNotInstalledError,
            match=r"data install core .*\n.*data install timezone ",
        ),
    ):
        other.timezone(0.0, 0.0)


def test_a_coordinate_that_is_not_finite_is_invalid_input(tmp_path: Path) -> None:
    for family, extra in (("timezone", []), ("nearest", ["--kind", "city"])):
        store = tmp_path / family
        install_fixture(store, FIXTURES / f"packs/{family}-sample")
        for value in ("nan", "inf"):
            query = [family, "--lat", value, "--lon", "0", *extra]
            for output in ("--json", "--csv"):
                refused = console(store, *query, output)
                assert refused.returncode == 2, refused.stderr
                assert "invalid_input" in refused.stdout and not refused.stderr


def test_a_file_of_coordinates_is_answered_row_by_row(tmp_path: Path) -> None:
    install_fixture(tmp_path, FIXTURES / "packs/timezone-sample")
    points = tmp_path / "points.csv"
    points.write_text("site,lat,lon\nsea,0,-30\nxj,43.8256,87.6168\nbad,north,0\n")
    answered = console(tmp_path, "timezone", str(points), "--csv")
    assert answered.returncode == 5  # One bad row; the others are answered.
    rows = list(csv.DictReader(answered.stdout.splitlines()))
    assert [row["thereabouts_status"] for row in rows] == [
        "matched",
        "ambiguous",
        "invalid_input",
    ]
    assert rows[0]["thereabouts_timezone"] == "Etc/GMT+2"
    assert json.loads(rows[1]["thereabouts_timezones"]) == [
        "Asia/Shanghai",
        "Asia/Urumqi",
    ]
    assert "numeric lat and lon" in rows[2]["thereabouts_hint"]


def test_only_place_batches_have_a_timezones_column(tmp_path: Path) -> None:
    for family, verb, column, value in (
        ("core", "h3", "cell", "881fb46625fffff"),
        ("postal", "postal", "code", "75001"),
    ):
        store = tmp_path / family
        install_fixture(store, FIXTURES / f"packs/{family}-sample")
        rows = store / "rows.csv"
        rows.write_text(f"{column}\n{value}\n")
        answered = console(store, verb, "--input", str(rows), "--csv")
        header = answered.stdout.splitlines()[0].split(",")
        assert ("thereabouts_timezones" in header) is (family == "core"), header
