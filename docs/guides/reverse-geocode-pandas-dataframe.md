---
description: Add country, state and city columns to a pandas DataFrame from latitude and longitude columns, offline in Python, with no API key and no rate limit.
---

# Add country, state and city columns to a pandas DataFrame from latitude and longitude

[![Open in Colab](https://colab.research.google.com/assets/colab-badge.svg)](https://colab.research.google.com/github/brightertiger/thereabouts/blob/main/examples/notebooks/reverse-geocode-pandas-dataframe.ipynb)

You have a DataFrame with latitude and longitude columns and want the country,
state and city for each row. Thereabouts does this in your process against
data you install once, so there is no API key, no rate limit and no network
call per row. For a single point, see
[offline reverse geocoding in Python](offline-reverse-geocoding-python.md).

## Install

~~~sh
pip install thereabouts pandas     # Python 3.11+
thereabouts data install core
~~~

The `core` pack is 460 MB to download and 2.9 GB unpacked in release 2026.10.
See [installing data](../clients/data-install.md).

## Some messy rows

Real exports have missing values, swapped columns and points in the sea. The
frame below has all three kinds of problem.

~~~python
import pandas as pd

df = pd.DataFrame(
    {
        "store": ["Paris", "Singapore", "Mumbai", "Lost at sea", "No GPS", "Bad row"],
        "lat": [48.8566, 1.3521, 18.9220, 19.0, None, 95.0],
        "lon": [2.3522, 103.8198, 72.8347, 72.6, None, 0.0],
    }
)
~~~

## Reverse geocode every row

Open the `Geocoder` once and reuse it for the whole frame. `reverse_many`
takes mappings with `lat` and `lon` and returns results in input order, so
the results line up with the rows.

~~~python
from thereabouts import Geocoder

def place_columns(result):
    return {
        "country": result.country.code if result.country else None,
        "state": result.state.name if result.state else None,
        "city": result.city.name if result.city else None,
        "timezone": result.timezone,
        "status": result.status,
    }

has_point = df[["lat", "lon"]].notna().all(axis=1)
points = df.loc[has_point, ["lat", "lon"]].to_dict("records")

with Geocoder() as geo:
    results = list(geo.reverse_many(points))

found = pd.DataFrame(
    [place_columns(r) for r in results], index=df.index[has_point]
)
out = df.join(found)
print(out)
~~~

~~~text
         store      lat       lon country          state       city  \
0        Paris  48.8566    2.3522      FR  Ile-de-France      Paris   
1    Singapore   1.3521  103.8198      SG            NaN  Singapore   
2       Mumbai  18.9220   72.8347      IN    Maharashtra     Mumbai   
3  Lost at sea  19.0000   72.6000     NaN            NaN        NaN   
4       No GPS      NaN       NaN     NaN            NaN        NaN   
5      Bad row  95.0000    0.0000     NaN            NaN        NaN   

         timezone         status  
0    Europe/Paris        matched  
1  Asia/Singapore        matched  
2    Asia/Kolkata        matched  
3             NaN      not_found  
4             NaN            NaN  
5             NaN  invalid_input  
~~~

Singapore has no state, so that cell is empty even though the row matched.

Rows without a coordinate are left out of the call and come back with empty
place columns, because `join` matches on the index. Every row that went in
gets a `status`.

## Read the status before you trust a row

Each result has a `status`. A miss is an ordinary answer, not an exception.

| `status` | What it means for the row |
| --- | --- |
| `matched` | an answer; `match` and `distance_band` say how exact it is |
| `not_found` | nothing to report, such as a point in open water |
| `invalid_input` | the coordinate is out of range (latitude 95) |

~~~python
print(out["status"].value_counts(dropna=False))
needs_review = out[out["status"] != "matched"]
~~~

~~~text
status
matched          3
not_found        1
NaN              1
invalid_input    1
Name: count, dtype: int64
~~~

A `matched` result can still be approximate. If you need to know, add
`match` and `distance_band` to `place_columns`; `nearest_distant` means the
city is the nearest settlement and farther than the distant threshold. See
[results](../clients/python.md#results).

## Large frames

`reverse_many` yields one result at a time. For millions of rows use
`reverse_columns`, which takes two NumPy arrays and returns dictionary-encoded
string columns, numeric arrays and validity masks, with candidates omitted.

Each string field, such as `country_code`, is an array of integer codes, and
`<field>_categories` holds the strings they point to. **A missing string has the
code `-1`.** Do not decode with `categories[codes]`: NumPy reads `-1` as "the last
one", so a point at sea would get a real country. pandas reads `-1` as missing,
so build a categorical from the codes:

~~~python
def text_column(cols, field):
    return pd.Categorical.from_codes(cols[field], cols[f"{field}_categories"])

with Geocoder() as geo:
    cols = geo.reverse_columns(
        df.loc[has_point, "lat"].to_numpy(), df.loc[has_point, "lon"].to_numpy()
    )

found = pd.DataFrame(
    {
        "country": text_column(cols, "country_code"),
        "city": text_column(cols, "city_name"),
        "timezone": text_column(cols, "timezone"),
        "status": text_column(cols, "status"),
    },
    index=df.index[has_point],
)
print(df[["store"]].join(found))
~~~

~~~text
         store country       city        timezone         status
0        Paris      FR      Paris    Europe/Paris        matched
1    Singapore      SG  Singapore  Asia/Singapore        matched
2       Mumbai      IN     Mumbai    Asia/Kolkata        matched
3  Lost at sea     NaN        NaN             NaN      not_found
4       No GPS     NaN        NaN             NaN            NaN
5      Bad row     NaN        NaN             NaN  invalid_input
~~~

Numeric fields, such as `point_lat` and `city_population`, come with a `_valid`
mask instead; keep only the values it marks:
`pd.Series(cols["city_population"]).where(cols["city_population_valid"])`.
See the [Python client](../clients/python.md#batches) for the same rule with NumPy.

## One table for pandas, Polars and DuckDB

`reverse_table` returns the columns you name as an Arrow table, one row per input
row, with real nulls. Rows without a coordinate can stay in: they come back null.
It needs the `arrow` extra.

~~~sh
pip install "thereabouts[arrow]"     # and pandas, polars or duckdb
~~~

**pandas**

~~~python
import pandas as pd
from thereabouts import Geocoder

COLUMNS = ["status", "country_code", "state_name", "city_name", "timezone"]

df = pd.DataFrame(
    {"lat": [48.8566, 1.3521, 19.0, None], "lon": [2.3522, 103.8198, 72.6, None]}
)
with Geocoder() as geo:
    table = geo.reverse_table(df["lat"], df["lon"], columns=COLUMNS)
out = df.join(table.to_pandas().set_index(df.index))
~~~

**Polars**

~~~python
import polars as pl

frame = pl.DataFrame(
    {"lat": [48.8566, 1.3521, 19.0, None], "lon": [2.3522, 103.8198, 72.6, None]}
)
with Geocoder() as geo:
    table = geo.reverse_table(frame["lat"], frame["lon"], columns=COLUMNS)
out = frame.hstack(pl.from_arrow(table))
~~~

**DuckDB** reads the table by its variable name:

~~~python
import duckdb

con = duckdb.connect()
con.sql("CREATE TABLE points AS SELECT * FROM (VALUES (48.8566, 2.3522), (19.0, 72.6)) t(lat, lon)")
points = con.sql("SELECT lat, lon FROM points").to_arrow_table()
with Geocoder() as geo:
    places = geo.reverse_table(points["lat"], points["lon"], columns=COLUMNS)
print(con.sql("SELECT country_code, count(*) AS n FROM places GROUP BY ALL ORDER BY ALL"))
~~~

The [Python client](../clients/python.md#arrow-tables) lists every column.

## When this is the wrong tool

Thereabouts returns country, subdivision, city and timezone for a point. It
finds towns and cities, not street addresses; a street address or finer is
reported as `unsupported_granularity`. For street-level results use a service
that holds address data.

Next: [timezone from coordinates](timezone-from-coordinates-offline.md) and the
[Python client reference](../clients/python.md).
