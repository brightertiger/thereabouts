"""reverse_table gives one Arrow row per input row, with real nulls."""

from pathlib import Path

import numpy as np
import pyarrow as pa
import pytest

from thereabouts import Geocoder

SAMPLE = Path(__file__).parents[2] / "fixtures/packs/core-sample"
COLUMNS = ["status", "country_code", "city_name", "city_population"]


def test_reverse_table_keeps_rows_and_marks_missing_values_null() -> None:
    lat = [48.8566, 19.0, None, float("nan"), 95.0]
    lon = [2.3522, 72.6, 2.0, 2.0, 0.0]
    with Geocoder(SAMPLE) as geo:
        paris = geo.reverse(lat=48.8566, lon=2.3522).city
        table = geo.reverse_table(lat, lon, columns=COLUMNS)
        numbers = np.array(lat, dtype=float)
        assert geo.reverse_table(numbers, pa.array(lon), columns=COLUMNS) == table
        everything = geo.reverse_table(lat, lon)
        with pytest.raises(ValueError, match="country_code"):
            geo.reverse_table(lat, lon, columns=["country"])
        with pytest.raises(TypeError, match="lat must hold numbers"):
            geo.reverse_table(["48.8566"], [2.3522])
    assert paris is not None
    assert table.column_names == COLUMNS
    assert table.to_pylist() == [
        {
            "status": "matched",
            "country_code": "FR",
            "city_name": paris.name,
            "city_population": paris.population,
        },
        # A point at sea: the column API's code -1 must not decode to a country.
        dict.fromkeys(COLUMNS) | {"status": "not_found"},
        dict.fromkeys(COLUMNS),
        dict.fromkeys(COLUMNS),
        dict.fromkeys(COLUMNS) | {"status": "invalid_input"},
    ]
    assert everything.num_columns == 23
