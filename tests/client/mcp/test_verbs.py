"""The public MCP verbs serialize exactly the current core result model."""

import asyncio
import json
from importlib.metadata import version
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
                names = {c[0] for c in cases} | {
                    "describe",
                    "info",
                    "lookup_many",
                    "nearest",
                    "timezone",
                }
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


def test_lookup_many_returns_compact_rows_and_a_bad_item_fails_alone() -> None:
    names = ("core", "postal", "airports")
    paths = {name: PACKS / f"{name}-sample" for name in names}

    async def check(geo: Geocoder) -> None:
        async with Client(create_server(geo)) as client:

            async def many(verb: str, items: list[Any], **options: Any) -> Any:
                request = {"verb": verb, "items": items, **options}
                return await client.call_tool("lookup_many", request)

            items = [
                {"code": "75001", "country": "FR"},
                {"code": "744301", "country": "IN"},
                {"country": "FR"},
                {"code": "75001", "country": "FR", "zip": "75001"},
                "75001",
                {"code": "75001", "country": "France"},
            ]
            result = await many("postal", items)
            assert not result.is_error, result.content
            rows = result.structured_content["rows"]
            paris = geo.postal("75001", country="FR")
            assert paris.country and paris.state and paris.city
            assert rows[0] == {
                "status": "matched",
                "country.code": "FR",
                "state.name": paris.state.name,
                "city.name": paris.city.name,
                "timezone": "Europe/Paris",
                "hint": None,
            }
            several = geo.postal("744301", country="IN")
            assert rows[1]["status"] == "ambiguous"
            assert rows[1]["candidates"] == len(several.candidates) > 1
            assert [row["status"] for row in rows[2:]] == ["invalid_input"] * 4
            assert "code" in rows[2]["hint"] and "zip" in rows[3]["hint"]
            assert "object" in rows[4]["hint"] and rows[5]["hint"]

            anywhere = await many(
                "postal", [{"code": "75001"}, {"code": "75001", "limit": 1}]
            )
            several = geo.postal("75001")
            assert [
                (row["status"], row.get("candidates"))
                for row in anywhere.structured_content["rows"]
            ] == [
                (answer.status, len(answer.candidates) or None)
                for answer in (several, geo.postal("75001", limit=1))
            ]

            fields = ["status", "record.name", "record.type"]
            airports = await many("airport", [{"code": "CDG"}], fields=fields)
            record = geo.airport("CDG").to_dict()["record"]
            assert record["name"] and record["type"]
            assert airports.structured_content["rows"] == [
                {
                    "status": "matched",
                    "record.name": record["name"],
                    "record.type": record["type"],
                }
            ]

            chosen = await many(
                "reverse",
                [{"lat": 48.8566, "lon": 2.3522}, {"lat": 91, "lon": 0}],
                fields=["city.name", "match"],
            )
            first, second = chosen.structured_content["rows"]
            assert first == {
                "status": "matched",
                "city.name": "Paris",
                "match": "contained",
            }
            # A rejected value says so and why, although neither field was chosen.
            assert second == {
                "status": "invalid_input",
                "hint": geo.reverse(lat=91, lon=0).hint,
                "city.name": None,
                "match": None,
            }
            blank = await many("standardize", [{"text": ""}])
            [row] = blank.structured_content["rows"]
            assert row["status"] == "invalid_input" and "place name" in row["hint"]
            upper = await client.call_tool("airport", {"code": "CDG", "scheme": "IATA"})
            assert (
                upper.structured_content == geo.airport("CDG", scheme="iata").to_dict()
            )
            unknown = await many("reverse", [{}], fields=["town"])
            assert unknown.is_error and "city.name" in str(unknown.content)
            standard = await many("standardize", [{"text": "48.8566, 2.3522"}])
            assert standard.structured_content["rows"][0]["city.name"] == "Paris"
            missing = await many("ip", [{"address": "8.8.8.8"}])
            assert missing.is_error and "data install ip" in str(missing.content)
            assert (await many("postal", items[:1] * 101)).is_error

    with Geocoder(packs=paths, data_dir=PACKS / "no-store") as geo:
        asyncio.run(check(geo))


def test_info_reports_installed_and_missing_packs(tmp_path: Path) -> None:
    async def info() -> Any:
        async with Client(create_server(LazyGeocoder(tmp_path))) as client:
            result = await client.call_tool("info", {})
            assert not result.is_error, result.content
            return result.structured_content

    empty = asyncio.run(info())
    assert empty["data_version"] is None and empty["installed"] == []
    install_fixture(tmp_path, PACKS / "core-sample")
    found = asyncio.run(info())
    manifest = json.loads((PACKS / "core-sample/manifest.json").read_text())
    assert found["data_version"] == manifest["data_version"]
    assert found["client_version"] == version("thereabouts")
    assert [pack["family"] for pack in found["installed"]] == ["core"]
    assert "reverse" in found["installed"][0]["tools"]
    assert {
        "family": "postal",
        "tools": ["postal"],
        "install": "thereabouts data install postal",
    } in found["missing"]


def test_info_names_the_release_being_served(tmp_path: Path) -> None:
    async def check(lazy: LazyGeocoder) -> None:
        async with Client(create_server(lazy)) as client:

            async def info() -> Any:
                return (await client.call_tool("info", {})).structured_content

            point = {"lat": 48.8566, "lon": 2.3522}
            assert not (await client.call_tool("reverse", point)).is_error
            before = await info()
            assert (before["data_version"], before["waiting"]) == ("synthetic", None)
            # A newer release replaces the store's active packs while this one serves.
            (tmp_path / "active.json").unlink()
            install_fixture(tmp_path, PACKS / "core-sample")
            install_fixture(tmp_path, PACKS / "postal-sample")
            after = await info()
            assert after["data_version"] == "synthetic"
            assert [pack["family"] for pack in after["installed"]] == ["core"]
            assert after["waiting"] == {
                "data_version": "2026.10",
                "families": ["core", "postal"],
            }
            assert "postal" not in {pack["family"] for pack in after["missing"]}

    install_fixture(tmp_path, PACKS / "core-synthetic")
    with LazyGeocoder(tmp_path) as lazy:
        asyncio.run(check(lazy))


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
        sea = {"lat": 0.0, "lon": -30.0}
        items = [sea, {"lat": 43.8256, "lon": 87.6168}]

        async def call() -> Any:
            async with Client(create_server(geo)) as client:
                return (
                    await client.call_tool("timezone", sea),
                    await client.call_tool(
                        "lookup_many", {"verb": "timezone", "items": items}
                    ),
                    await client.call_tool("info", {}),
                )

        result, many, info = asyncio.run(call())
        assert result.structured_content == geo.timezone(0.0, -30.0).to_dict()
    assert result.structured_content["timezone"] == "Etc/GMT+2"
    assert many.structured_content is not None
    assert many.structured_content["rows"] == [
        {"status": "matched", "timezone": "Etc/GMT+2", "timezones": ["Etc/GMT+2"]},
        {
            "status": "ambiguous",
            "timezone": None,
            "timezones": ["Asia/Shanghai", "Asia/Urumqi"],
        },
    ]
    assert info.structured_content is not None
    assert info.structured_content["installed"] == [
        {"family": "timezone", "tools": ["timezone"]}
    ]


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
