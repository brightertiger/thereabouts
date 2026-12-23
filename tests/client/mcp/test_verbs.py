"""The public MCP verbs serialize exactly the current core result model."""

import asyncio
from pathlib import Path
from typing import Any

import pytest
from mcp import Client

from thereabouts import ClosedGeocoderError, Geocoder
from thereabouts.mcp_service.server import LazyGeocoder, create_server

from ..cli.helpers import install_fixture

PACKS = Path(__file__).parents[2] / "fixtures/packs"


def test_every_verb_returns_the_public_json() -> None:
    paths = {
        name: PACKS / f"{name}-sample"
        for name in ("core", "postal", "airports", "locode", "phone", "ip", "plates")
    }
    with Geocoder(packs=paths) as geo:
        cases: list[tuple[str, dict[str, Any], dict[str, Any]]] = [
            (
                "reverse",
                {"lat": 48.8566, "lon": 2.3522},
                geo.reverse(lat=48.8566, lon=2.3522).to_dict(),
            ),
            ("h3", {"cell": "bad"}, geo.from_h3("bad").to_dict()),
            (
                "geocode",
                {"text": "Paris", "country": "FR"},
                geo.geocode("Paris", country="FR").to_dict(),
            ),
            (
                "postal",
                {"code": "75001", "country": "FR"},
                geo.postal("75001", country="FR").to_dict(),
            ),
            ("airport", {"code": "CDG"}, geo.airport("CDG").to_dict()),
            (
                "locode",
                {"code": "ANR", "country": "BE"},
                geo.locode("ANR", country="BE").to_dict(),
            ),
            ("phone", {"number": "+3225551234"}, geo.phone("+3225551234").to_dict()),
            ("ip", {"address": "8.8.8.8"}, geo.ip("8.8.8.8").to_dict()),
            ("plate", {"text": "AB-123-CD"}, geo.plate("AB-123-CD").to_dict()),
            (
                "standardize",
                {"text": "48.8566, 2.3522", "level": "state"},
                geo.standardize("48.8566, 2.3522", level="state").to_dict(),
            ),
        ]

        async def check() -> None:
            async with Client(create_server(geo)) as client:
                tools = (await client.list_tools()).tools
                names = {c[0] for c in cases} | {"describe", "nearest", "timezone"}
                assert {tool.name for tool in tools} == names
                for tool in tools:
                    assert tool.annotations is not None
                    assert tool.annotations.read_only_hint
                    assert not tool.annotations.open_world_hint
                    assert "path" not in tool.input_schema.get("properties", {})
                for verb, request, expected in cases:
                    result = await client.call_tool(verb, request)
                    assert not result.is_error
                    assert result.structured_content == expected
                evidence = await client.call_tool(
                    "reverse", {"lat": 48.8566, "lon": 2.3522, "evidence": True}
                )
                assert (
                    evidence.structured_content
                    == geo.reverse(lat=48.8566, lon=2.3522, evidence=True).to_dict()
                )
                assert (await client.call_tool("install", {})).is_error

        asyncio.run(check())


def test_closed_handle_error_has_stable_code() -> None:
    geo = Geocoder(PACKS / "core-sample")
    geo.close()

    async def check() -> None:
        async with Client(create_server(geo)) as client:
            result = await client.call_tool("reverse", {"lat": 0.0, "lon": 0.0})
            assert result.is_error
            assert "closed_geocoder" in str(result.content)

    asyncio.run(check())


def test_nearest_tool_returns_the_client_json() -> None:
    arguments = {"lat": 48.8566, "lon": 2.3522, "kind": "airport", "k": 2}
    with Geocoder(PACKS / "nearest-sample") as geo:
        expected = geo.nearest(48.8566, 2.3522, "airport", k=2).to_dict()

        async def call(request: dict[str, Any]) -> Any:
            async with Client(create_server(geo)) as client:
                return await client.call_tool("nearest", request)

        result = asyncio.run(call(arguments))
        negative = asyncio.run(
            call({**arguments, "kind": "city", "min_population": -1})
        )
    assert not result.is_error
    assert result.structured_content == expected
    assert negative.is_error and "invalid_input" in str(negative.content)


def test_timezone_tool_returns_the_client_json() -> None:
    with Geocoder(PACKS / "timezone-sample") as geo:

        async def call() -> Any:
            async with Client(create_server(geo)) as client:
                return await client.call_tool("timezone", {"lat": 0.0, "lon": -30.0})

        result = asyncio.run(call())
        assert result.structured_content == geo.timezone(0.0, -30.0).to_dict()
    assert result.structured_content["timezone"] == "Etc/GMT+2"


def test_server_starts_without_data_and_serves_data_installed_later(
    tmp_path: Path,
) -> None:
    lazy = LazyGeocoder(tmp_path)

    async def check() -> None:
        with lazy:
            async with Client(create_server(lazy)) as client:
                assert "reverse" in {t.name for t in (await client.list_tools()).tools}
                assert not (await client.call_tool("describe", {})).is_error
                missing = await client.call_tool(
                    "reverse", {"lat": 48.8566, "lon": 2.3522}
                )
                assert missing.is_error
                assert "data_not_installed" in str(missing.content)
                assert "thereabouts data install core" in str(missing.content)
                missing = await client.call_tool("timezone", {"lat": 0.0, "lon": 0.0})
                assert "thereabouts data install core " in str(missing.content)
                assert "thereabouts data install timezone " in str(missing.content)

                install_fixture(tmp_path, PACKS / "core-sample")
                found = await client.call_tool(
                    "reverse", {"lat": 48.8566, "lon": 2.3522}
                )
                assert not found.is_error
                assert found.structured_content is not None
                assert found.structured_content["status"] == "matched"

    asyncio.run(check())
    assert lazy.geocoder is not None  # opened once, then closed with the server
    with pytest.raises(ClosedGeocoderError):
        lazy.geocoder.reverse(lat=0.0, lon=0.0)
