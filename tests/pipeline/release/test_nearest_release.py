"""The optional nearest family builds without core and passes its brute-force check."""

import json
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
