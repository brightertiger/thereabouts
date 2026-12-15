"""The optional nearest family builds without core and passes its brute-force check."""

import json
import random
from pathlib import Path
from typing import cast

from pipeline.config import load
from pipeline.config.release import NEAREST_CHECKS
from pipeline.release.prepared import packs
from pipeline.stages.packs import acceptance_parameters

from .synthetic import dataset as synthetic_dataset


def test_nearest_builds_alone_and_matches_brute_force(tmp_path: Path) -> None:
    assert "nearest" not in load().release.packs.families
    synthetic_dataset(tmp_path)
    config = load(
        overrides=[
            "release.enabled=true",
            'release.version="2026.10"',
            "release.packs.families=[nearest]",
            "release.acceptance.nearest_origins=40",
        ]
    )
    assert packs(config, tmp_path) == {"completed": 3, "skipped": 0}
    root = tmp_path / "packs/2026.10"
    assert not (root / "core").exists()
    report = json.loads((root / "acceptance/nearest.json").read_text())
    assert report["passed"] and report["pack"]["verified"]
    checks = report["checks"]
    assert set(checks) == {"nearest_airport", "nearest_city", "nearest_postal"}
    assert all(c["applicable"] > 0 and not c["failures"] for c in checks.values())
    index = json.loads((root / "index.json").read_text())
    assert set(index["datasets"]["2026.10"]["packs"]) == {"nearest"}
    assert (root / "nearest.tar.zst").is_file()


def test_nearest_settings_stay_out_of_other_families_recipes() -> None:
    settings = load().release.acceptance
    airports = acceptance_parameters(settings, "airports")
    assert "nearest_origins" not in airports
    assert not set(NEAREST_CHECKS) & set(cast(dict[str, float], airports["minimum"]))
    nearest = acceptance_parameters(settings, "nearest")
    assert nearest["nearest_origins"] == 1000
    assert set(NEAREST_CHECKS) <= set(cast(dict[str, float], nearest["minimum"]))


def test_oracle_matches_the_sample_vectors(tmp_path: Path) -> None:
    """The pipeline's own oracle, given the sample tables, answers as the vectors."""
    from pipeline.release import nearest
    from pipeline.release.acceptance import nearest as judge
    from pipeline.release.samples import Dataset, Query
    from tests.tools import build_nearest_sample as sample

    vectors = json.loads(
        (Path(__file__).parents[2] / "fixtures/nearest-vectors.json").read_text()
    )
    sample.write_dataset(tmp_path, *sample.dataset(random.Random(20261215)))
    layers = {kind: nearest.LOADERS[kind](Dataset(tmp_path)) for kind in nearest.TABLES}
    checked = grouped = 0
    for case in vectors["cases"]:
        request, result = case["request"], case["result"]
        types = request.get("airport_types")
        if (
            result["status"] == "invalid_input"
            or (isinstance(types, list) and types != [t.strip().lower() for t in types])
            or request.get("country", "").strip().upper() != request.get("country", "")
        ):
            continue  # Spelling and refusals are the reader's, not the oracle's.
        options = {k: v for k, v in request.items() if k not in {"kind", "lat", "lon"}}
        query = {"values": [request["lat"], request["lon"]], **options}
        expected = nearest.brute(layers[request["kind"]], query)
        if expected is None:
            continue
        check = Query(
            case["id"], "", "nearest", query, {"result": expected, "stable": True}
        )
        assert judge(check, result), case["id"]
        checked += 1
        grouped += any(
            (item.get("postal") or {}).get("codes_at_point", 1) > 1
            for item in result["items"]
        )
    assert checked >= 30 and grouped > 0
