---
description: Find the nearest airports, cities or postal codes to a latitude and longitude offline, in Python, Node or the command line, with straight-line distances and no API key.
---

# Find the nearest airport, city or postal code offline

`nearest` takes a latitude and longitude and returns the closest airports,
cities or postal codes, each with its straight-line distance in kilometres. It
runs in your process against data you install once, so it needs no network
call and no API key. The answer is exact: the k results are the k closest
points in the pack, not an approximation.

## Install

~~~sh
pip install thereabouts            # or: npm install thereabouts
thereabouts data install nearest
~~~

The `nearest` pack needs no other pack. It holds three layers built from the
published dataset: airports (every airport with a point, except closed ones),
canonical cities and towns of 5,000 people or more, and postal codes, one
item per distinct point. See [installing data](../clients/data-install.md).

## The call

One kind per call: `airport`, `city` or `postal`.

| Parameter | Meaning | Default |
| --- | --- | --- |
| `lat`, `lon` | origin, WGS84 degrees | required |
| `kind` | `airport`, `city` or `postal` | required |
| `k` | how many results, 1 to 50 | 3 |
| `max_km` | drop anything farther than this | none |
| `country` | two-letter ISO code; only results in that country | none |
| `airport_types` | airport only: OurAirports type names, or `any` | `large_airport`, `medium_airport` |
| `min_population` | city only: smallest population to include | 100,000 |

Results come back nearest first. Each item has `distance_km`, the `point` it
was measured to, and one of `airport`, `city` or `postal`.

## Three examples

The results below are illustrative: they show the shape, not real output.

**The three nearest large or medium airports.**

~~~python
from thereabouts import Geocoder

with Geocoder() as geo:
    r = geo.nearest(lat=48.8566, lon=2.3522, kind="airport")
    for item in r.to_dict()["items"]:
        print(item["distance_km"], item["airport"]["iata"], item["airport"]["name"])
~~~

~~~json
{"status": "matched", "kind": "airport", "origin": {"lat": 48.8566, "lon": 2.3522},
 "rank_basis": "distance",
 "items": [{"distance_km": 14.953,
            "point": {"lat": 48.7233, "lon": 2.3794},
            "airport": {"ident": "LFPO", "iata": "ORY", "icao": "LFPO", "name": "Paris-Orly Airport",
                        "type": "large_airport", "municipality": "Paris", "country": "FR",
                        "region": "FR-IDF"}}]}
~~~

Pass `airport_types=["small_airport"]` or `"any"` to include smaller fields.

**The nearest city of 100,000 people or more**, in Node:

~~~js
const r = await geo.nearest({ lat: 45.9, lon: 6.12, kind: "city", k: 1 });
console.log(r.items[0]?.city.name, r.items[0]?.distance_km);
~~~

Lower `minPopulation` (Python `min_population`) to reach towns; the pack holds
cities and towns down to 5,000 people. It also holds places the source calls a
city whose population is unknown; they count as population 0, so only
`min_population=0` reaches them.

**The four nearest postal codes within 10 km**, on the command line:

~~~sh
thereabouts nearest --lat 48.8566 --lon 2.3522 --kind postal -k 4 --max-km 10 --json
~~~

With `max_km`, fewer than k items can come back. If nothing is within reach
the status is `not_found`, which is an ordinary answer, not an error. `max_km`
is applied to the exact distance, so a reported `distance_km`, which is rounded
to 0.001, can exceed `max_km` by under a metre.

## Start from a postal code or an airport code

`nearest` starts from a coordinate. To start from a code, look the code up
first and pass its point on:

~~~python
with Geocoder() as geo:
    here = geo.postal("75001", country="FR")
    if here.status == "matched" and here.point:
        r = geo.nearest(lat=here.point.lat, lon=here.point.lon, kind="airport")

    cdg = geo.airport("CDG")
    if cdg.status == "matched" and cdg.point:
        r = geo.nearest(lat=cdg.point.lat, lon=cdg.point.lon, kind="city", k=1)
~~~

The first call needs its own pack (`postal` or `airports`). Check its status:
an `ambiguous` code has several candidates, and you choose which point to use.

## What the distance means

- `distance_km` is the straight-line (great-circle) distance from your
  coordinate to the source's point, rounded to a metre. It is not road
  distance or travel time.
- For an airport, the point is the airport's reference point from OurAirports,
  not the terminal or the nearest runway end.
- For a city, the point is the canonical city's published point, the same
  anchor other results report as `city.point`, not the nearest edge of the city.
- For a postal code, the point is a GeoNames place point, not the centre of the
  postal area. Codes that share one point in one country come back as one item,
  so `k=4` gives four different places. `code` is the primary (the shortest code,
  then the first in byte order, compared without spaces and in upper case), shown
  as published; `codes_at_point` counts every code there and
  `other_codes` lists up to nine more. The same point in two countries gives two
  items at the same distance. `place_name` and `accuracy` are the primary's;
  `accuracy` is the source's positional-accuracy category, not metres.
- Postal coverage is partial in some countries: a missing code means the
  source does not list it, not that none exists nearby.
- `reverse` is unchanged. It still returns the published city label for a
  point and never picks a nearest city; use `nearest` when you want distances.

Ties are ordered by the unrounded distance, then by key, so the same query
gives the same order in every client. A search far from anything with a strict
filter and no `max_km` can scan a whole layer; set `max_km` when you know the
radius you care about.

## Not included

Travel time and road distance, bearings, seaports, starting from a code in one
call, and whether an airport has scheduled service (the dataset does not carry
that flag).

To add the nearest airport to every row of a CSV file, use the command line:
`thereabouts nearest points.csv --kind airport -k 1 --csv`.

Next: the [Python client](../clients/python.md#nearest),
[Node client](../clients/node.md#nearest),
[command line](../clients/cli.md#nearest) and
[MCP server](../clients/mcp.md#nearest).
