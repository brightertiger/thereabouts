"""timezone through the Python client and the console, against the sample packs."""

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
    assert "thereabouts data install timezone" in empty.stderr
    with (
        Geocoder(FIXTURES / "packs/nearest-sample") as other,
        pytest.raises(DataNotInstalledError, match="data install timezone"),
    ):
        other.timezone(0.0, 0.0)
