"""The published quick starts run as written with only the packs they install."""

import json
import re
import shlex
import sys
import tomllib
from pathlib import Path

import pytest

from thereabouts import _core

from .cli.helpers import FIXTURES, install_fixture

ROOT = Path(__file__).parents[2]


def blocks(page: str, language: str) -> list[str]:
    return re.findall(rf"~~~{language}\n(.*?)~~~", (ROOT / page).read_text(), re.S)


@pytest.fixture
def store(
    request: pytest.FixtureRequest, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> str:
    """A default store with the packs named by the page's own install command."""
    page: str = request.param
    installs = re.search(
        r"^thereabouts data install (.+)$", (ROOT / page).read_text(), re.M
    )
    assert installs is not None
    for family in installs[1].split():
        pack = FIXTURES / f"packs/{family}-sample"
        install_fixture(tmp_path / "store", pack, "2026.10")
    monkeypatch.setenv("THEREABOUTS_DATA", str(tmp_path / "store"))
    # The optional parser would download its model; a plain install has none.
    monkeypatch.setitem(sys.modules, "repostal", None)
    monkeypatch.chdir(tmp_path)
    return page


@pytest.mark.parametrize(
    "store",
    ["README.md", "docs/index.md", "clients/python/thereabouts/README.md"],
    indirect=True,
)
def test_python_quick_start(store: str, capsys: pytest.CaptureFixture[str]) -> None:
    example = next(b for b in blocks(store, "python") if "with Geocoder(" in b)
    exec(compile(example, store, "exec"), {})
    assert "Paris" in capsys.readouterr().out


@pytest.mark.parametrize("store", ["README.md", "docs/index.md"], indirect=True)
def test_command_line_quick_start(store: str) -> None:
    Path("points.csv").write_text("lat,lon\n48.8566,2.3522\n")
    Path("codes.csv").write_text("zip,cc\n75001,FR\n")
    example = next(b for b in blocks(store, "sh") if "thereabouts reverse" in b)
    commands = example.strip().splitlines()
    assert len(commands) > 3
    for command in commands:
        assert _core.run_cli(shlex.split(command, comments=True)) == 0, command


def test_status_page_names_the_package_version() -> None:
    version = tomllib.loads((ROOT / "pyproject.toml").read_text())["project"]["version"]
    node = json.loads((ROOT / "clients/node/package.json").read_text())["version"]
    page = (ROOT / "docs/clients/status.md").read_text()
    assert page.startswith(f"# Client status: {version}\n") and node == version
