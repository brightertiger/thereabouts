"""The committed public README is reproducible without a built workspace."""

import importlib.util
import json
import re
from pathlib import Path
from typing import Any

import pytest
from h3.api import basic_int as h3

from pipeline.config import load
from pipeline.release.assemble import assemble
from pipeline.release.readme import closure, render
from pipeline.release.source import external
from pipeline.release.tables import schema_description
from pipeline.runtime.fingerprints import REPOSITORY
from pipeline.runtime.resources import ResourceGuard

from .synthetic import snapshot

# A Paris cell the synthetic dataset stores at resolution 7.
PARIS = int("871fb4662ffffff", 16)


def test_committed_readme_is_the_world_release() -> None:
    """The dataset guide is the current template over the published figures."""
    release = json.loads(
        (
            REPOSITORY / "tests/benchmarks/measurements/WORLD_RELEASE_README.json"
        ).read_text()
    )
    config = load(overrides=[f"release.version='{release['version']}'"])
    generated = render(
        config,
        release["statistics"],
        schema_description(REPOSITORY / config.release.schema),
        release["sources"],
        release["policy"],
        {key: release[key] for key in ("quality_gates", "closure")},
        REPOSITORY / config.release.readme_template,
    )
    assert generated == (REPOSITORY / "docs/dataset/README.md").read_text()
    assert "66,226,650 rows" in generated
    for table in schema_description(REPOSITORY / config.release.schema):
        assert f"/download/v2026.10/dataset-{table}.zip)" in generated


def test_worked_examples_answer_from_an_assembled_dataset(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    config = load()
    config.release.enabled = True
    config.release.version = "2026.10"
    latitude, longitude = h3.cell_to_latlng(PARIS)
    config.release.example_latitude = latitude
    config.release.example_longitude = longitude
    output = tmp_path / "dataset/2026.10"
    source = external(snapshot(tmp_path / "input"), config.h3)
    assemble(source, output, config, ResourceGuard(tmp_path, config.resources), "x")
    examples = re.findall(
        r"```python\n(.*?)```", (output / "README.md").read_text(), re.S
    )
    assert len(examples) == 3
    monkeypatch.setenv("DATASET", str(output))
    for example in examples:
        if "import pandas" in example and importlib.util.find_spec("pandas") is None:
            continue  # pandas hands these filters to the PyArrow reader used above.
        assert "block" in example
        exec(compile(example, "README.md", "exec"), {})
    printed = capsys.readouterr().out
    assert "city:geonames:2988507" in printed and "Paris" in printed


def test_the_closure_paragraph_follows_the_manifest_record() -> None:
    assert "predates this record" in closure(None)
    record: dict[str, Any] = {"unknown_places": "fail", "aliased": [], "excluded": []}
    assert closure(record) == (
        "This export needed no alias and no exclusion; `manifest.json.closure` "
        "records the same."
    )
    record["aliased"] = [
        {
            "table": "phone_prefixes",
            "column": "country_codes",
            "place": "country:TA",
            "to": "country:SH",
            "rows": 1234,
        }
    ]
    record["excluded"] = [
        {"table": "airports", "column": "state_id", "place": "state:x", "rows": 2}
    ]
    text = closure(record)
    assert text.startswith("In this export, assembly rewrote or dropped these")
    assert text.splitlines()[-2:] == [
        "| `phone_prefixes` | `country_codes` | `country:TA` | `country:SH` | 1,234 |",
        "| `airports` | `state_id` | `state:x` | row dropped | 2 |",
    ]
