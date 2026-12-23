"""Forward answers name the thing looked up; postal codes work without a country."""

import hashlib
import json
import shutil
from pathlib import Path

import pyarrow as pa
import pyarrow.parquet as pq
import pytest

from tests.client.conformance.pack_selection import selection
from thereabouts import Geocoder, _core
from thereabouts.results import AirportRecord, LocodeRecord, PostalRecord, Result

FIXTURES = Path(__file__).parents[2] / "fixtures"


def test_typed_records_round_trip() -> None:
    with Geocoder(packs=selection(FIXTURES / "packs/airports-sample")) as geo:
        airport = geo.airport("CDG")
        assert isinstance(airport.record, AirportRecord)
        assert airport.record.name == "Charles de Gaulle International Airport"
        assert Result.from_dict(airport.to_dict()) == airport
        assert geo.airport("NOT-AN-AIRPORT").record is None
    with Geocoder(packs=selection(FIXTURES / "packs/locode-sample")) as geo:
        port = geo.locode("BEANR")
        assert isinstance(port.record, LocodeRecord)
        assert port.record.name == "Antwerpen"
        assert Result.from_dict(json.loads(json.dumps(port.to_dict()))) == port


@pytest.fixture
def shared_code_pack(tmp_path: Path) -> Path:
    """The synthetic postal pack with one code used by both AA and IN."""
    dataset = tmp_path / "dataset"
    shutil.copytree(FIXTURES / "datasets/forward-synthetic", dataset)
    path = dataset / "golden/manifest.json"
    manifest = json.loads(path.read_text())
    table = next(t for t in manifest["tables"] if t["kind"] == "postal_codes")
    parquet = path.parent / manifest["data_root"] / table["path"]
    original = pq.read_table(parquet)
    rows = original.to_pylist()
    row = next(r for r in rows if r["postal_code"] == "560001")
    row["postal_code"] = "00100"
    pq.write_table(pa.Table.from_pylist(rows, schema=original.schema), parquet)
    table.update(
        sha256=hashlib.sha256(parquet.read_bytes()).hexdigest(),
        size=parquet.stat().st_size,
    )
    path.write_text(json.dumps(manifest))
    pack = tmp_path / "postal"
    core = str(FIXTURES / "packs/core-synthetic")
    options = {"data_version": "synthetic", "core_pack": core}
    _core.write_pack(str(path.parent), "postal", str(pack), options)
    return pack


def test_postal_without_a_country_tries_every_country(shared_code_pack: Path) -> None:
    with Geocoder(shared_code_pack) as geo:
        both = geo.postal("00100")
        assert both.status == "ambiguous" and both.rank_basis == "population"
        separate = {c: geo.postal("00100", country=c) for c in ("AA", "IN")}
        assert {
            c.record.country: c
            for c in both.candidates
            if isinstance(c.record, PostalRecord)
        } == separate
        capped = geo.postal("00100", limit=1)
        assert capped.candidates == both.candidates[:1]
        assert (capped.status, capped.city) == ("ambiguous", both.city)
        # One country uses this code, so it is matched without naming it.
        assert geo.postal("a1a 1a1") == geo.postal("a1a 1a1", country="CA")
        assert geo.postal("missing").status == "not_found"
        for bad in (geo.postal("00100", country="India"), geo.postal("00100", limit=0)):
            assert bad.status == "invalid_input" and bad.hint is not None
