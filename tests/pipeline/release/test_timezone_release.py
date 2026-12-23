"""Timezone acceptance: the oracle agrees with the pack and catches a wrong one."""

import json
import shutil
from pathlib import Path

import pytest

from pipeline.config import load
from pipeline.config.release import TIMEZONE_CHECKS
from pipeline.release import acceptance, timezone
from pipeline.release.samples import Dataset
from pipeline.stages.packs import acceptance_parameters
from tests.tools import build_timezone_sample as sample

PACK = Path(__file__).parents[2] / "fixtures/packs/timezone-sample"


def test_acceptance_agrees_with_the_source_cells_and_rejects_a_wrong_pack(
    tmp_path: Path,
) -> None:
    release = load().release
    assert "timezone" not in release.packs.families
    alone = load(overrides=["release.packs.families=[timezone]"]).release.packs
    assert alone.families == ["timezone"]
    settings = release.acceptance
    assert set(TIMEZONE_CHECKS) <= set(settings.minimum)
    assert "timezone_points" not in acceptance_parameters(settings, "nearest")
    settings.timezone_points = 600
    packs = tmp_path / "packs"
    shutil.copytree(PACK, packs / "timezone")
    zones = sample.zones()
    sample.write_dataset(tmp_path, zones)
    counts = timezone.counts(Dataset(tmp_path))
    assert counts["zones"] == len(zones) and counts["ocean_rows"] > 0
    report = acceptance.accept(tmp_path, packs, "timezone", "synthetic", settings)
    check = json.loads(report.read_text())["checks"]["timezone"]
    assert check["applicable"] == check["agreed"] == 600

    zones["Asia/Kashgar"] = zones["Asia/Urumqi"]  # A zone the pack does not have.
    sample.write_dataset(tmp_path, zones)
    with pytest.raises(ValueError, match="timezone"):
        acceptance.accept(tmp_path, packs, "timezone", "synthetic", settings)
