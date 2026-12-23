"""nearest through the Python client and the console, against the sample pack."""

import json
from pathlib import Path

import pytest

from tests.client.cli.helpers import console, install_fixture
from thereabouts import Geocoder

FIXTURES = Path(__file__).parents[2] / "fixtures"
PACK = FIXTURES / "packs/nearest-sample"


def test_python_client_matches_the_vectors() -> None:
    cases = json.loads((FIXTURES / "nearest-vectors.json").read_text())["cases"]
    with Geocoder(PACK) as geo:
        for case in cases:
            request = dict(case["request"])
            lat, lon, kind = request.pop("lat"), request.pop("lon"), request.pop("kind")
            expected = case["result"]
            for item in expected["items"]:
                item["distance_km"] = round(item["distance_km"], 3)
            assert geo.nearest(lat, lon, kind, **request).to_dict() == expected, case[
                "id"
            ]
        with pytest.raises(ValueError, match="kind"):
            geo.nearest(1.0, 2.0, "port")


def test_console_prints_the_same_result(tmp_path: Path) -> None:
    install_fixture(tmp_path, PACK)
    args = ("nearest", "--lat", "48.8566", "--lon", "2.3522", "--kind", "city")
    result = console(tmp_path, *args, "-k", "2", "--json")
    assert result.returncode == 0, result.stderr
    with Geocoder(PACK) as geo:
        assert (
            json.loads(result.stdout)
            == geo.nearest(48.8566, 2.3522, "city", k=2).to_dict()
        )
    assert console(tmp_path, *args, "-k", "0").returncode == 2
    points = tmp_path / "points.csv"
    points.write_text("id,lat,lon\na,48.8566,2.3522\nb,95,0\n")
    batch = console(tmp_path, "nearest", str(points), "--kind", "city", "-k", "2")
    assert batch.returncode == 5, batch.stderr
    row, bad = map(json.loads, batch.stdout.splitlines())
    assert row["thereabouts_items"] == json.loads(result.stdout)["items"]
    assert (bad["id"], bad["thereabouts_status"]) == ("b", "invalid_input")
