"""standardize end to end on the installed packs and a repostal model bundle.

Skipped unless the core and postal packs are installed, repostal is installed, and
REPOSTAL_BUNDLE names a repostal bundle directory.
"""

import os
from collections.abc import Iterator
from typing import Any

import pytest

from thereabouts import DataNotInstalledError, Geocoder, InvalidInputError
from thereabouts.standardize import MAX_TEXT


@pytest.fixture(scope="module")
def geo() -> Iterator[Geocoder]:
    pytest.importorskip("repostal")
    if not os.environ.get("REPOSTAL_BUNDLE"):
        pytest.skip("REPOSTAL_BUNDLE is not set")
    geo = Geocoder()
    try:
        geo.postal("560038", country="IN")
    except DataNotInstalledError:
        pytest.skip("the core and postal packs are not installed")
    yield geo
    geo.close()


# H3 cells of central Paris (48.8566, 2.3522) at resolutions 6 and 10.
PARIS_6, PARIS_10 = "861fb4667ffffff", "8a1fb4662557fff"


def test_standardize(geo: Geocoder) -> None:
    bundle = os.environ["REPOSTAL_BUNDLE"]
    text = "12 MG Road, Indiranagar, Bengaluru, Karnataka 560038, India"
    for parser in (bundle, None):
        r = geo.standardize(text, parser=parser)
        assert r.status == "matched" and r.level == "city", (parser, r)
        assert r.country and (r.country.alpha2, r.country.alpha3) == ("IN", "IND")
        assert r.country.numeric == "356"
        assert r.subdivision and r.subdivision.iso_3166_2 == "IN-KA"
        assert r.city and r.city.name == "Bengaluru"
        assert r.h3 and int(r.h3[1], 16) == 8 and r.timezone == "Asia/Kolkata"
        assert any(c.level == "city" for c in r.components)
        assert any("MG Road" in u for u in r.unparsed)
        assert r.to_dict()["standard"]["formatted"] == "Bengaluru, Karnataka, India"

    state = geo.standardize(text, level="state", resolution=5, parser=bundle)
    assert (state.status, state.level, state.city, state.h3) == (
        "matched",
        "state",
        None,
        None,
    )
    assert geo.standardize("Karnataka", parser=bundle).level == "state"

    paris = geo.standardize("Paris", parser=None)
    assert paris.status == "ambiguous" and len(paris.candidates) > 1
    preferred = geo.standardize("Paris", prefer="population", parser=None)
    assert preferred.city and preferred.country and preferred.country.alpha2 == "FR"
    houston = geo.standardize("Houston TX", parser=None)
    assert houston.subdivision and houston.subdivision.iso_3166_2 == "US-TX"
    for parser in (bundle, None):  # a name with readings of comparable rank
        manchester = geo.standardize("Manchester", parser=parser)
        assert manchester.status == "ambiguous", (parser, manchester)
        mexico = geo.standardize("Mexico", parser=parser)
        assert (mexico.status, mexico.level) == ("matched", "country"), (parser, mexico)
    dutch = geo.standardize("Amstelveen, Noord-Holland, 1182 AE", parser=bundle)
    assert dutch.country and dutch.country.alpha2 == "NL", dutch

    point = geo.standardize("48.8566, 2.3522", resolution=6)
    assert point.country and point.country.alpha2 == "FR"
    assert point.h3 == PARIS_6
    cell = geo.standardize(PARIS_10, level="country")
    assert (cell.level, cell.subdivision, cell.country) == (
        "country",
        None,
        point.country,
    )

    structured = geo.standardize(city="Springfield", state="IL", country="US")
    assert structured.subdivision and structured.subdivision.iso_3166_2 == "US-IL"
    assert structured.status == "matched" and structured.city
    conflict = geo.standardize(city="Berlin", state="California")
    assert conflict.status == "ambiguous" and conflict.unparsed == ("Berlin",)

    texts = [text, None, "", "Houston TX", "x" * (MAX_TEXT + 1)]
    for parser in (bundle, None):
        many = list(geo.standardize_many(texts, parser=parser))
        statuses = [m.status for m in many]
        assert statuses == [
            "matched",
            "invalid_input",
            "invalid_input",
            "matched",
            "invalid_input",
        ]

    # bounded work per call; malformed parser output is refused
    long = geo.standardize("x" * (MAX_TEXT + 1), parser=None)
    assert long.status == "invalid_input"
    with pytest.raises(InvalidInputError, match="64 parts"):
        geo.standardize("x", parser=lambda _t: [("road", "x")] * 65)
    for bad in ({"city": "Paris"}, ["city"], [("city", "Paris", "x")]):

        def broken(_t: str, b: Any = bad) -> Any:
            return b

        with pytest.raises(ValueError, match="pairs"):
            geo.standardize("Paris", parser=broken)
