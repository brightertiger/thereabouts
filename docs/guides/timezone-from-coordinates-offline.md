---
description: Get the IANA timezone for a latitude and longitude offline in Python, with no API key, and turn it into a local time with the standard library.
---

# Get the timezone for coordinates without an API

[![Open in Colab](https://colab.research.google.com/assets/colab-badge.svg)](https://colab.research.google.com/github/brightertiger/thereabouts/blob/main/examples/notebooks/timezone-from-coordinates-offline.ipynb)

You have a latitude and longitude and need the IANA timezone name, such as
`Europe/Paris`. Thereabouts looks it up in your process against data you
install once, so there is no API key, no quota and no network call. This page
gets the timezone for one point, for a column of points, and then a local time.

## Install

~~~sh
pip install thereabouts pandas     # Python 3.11+
thereabouts data install core
~~~

Timezones come with the `core` pack: 460 MB to download and 2.9 GB unpacked in
release 2026.10. See [installing data](../clients/data-install.md).

## One point

~~~python
from thereabouts import Geocoder

with Geocoder() as geo:
    r = geo.reverse(lat=48.8566, lon=2.3522)
    print(r.status, r.timezone)
~~~

~~~text
matched Europe/Paris
~~~

`r.timezone` is an IANA timezone name, or `None` when the lookup has no
timezone for the point. Check `r.status` first. A point in open water comes
back as `not_found`.

## A column of points

~~~python
import pandas as pd

sites = pd.DataFrame(
    {
        "site": ["Paris", "Singapore", "Mumbai", "Open sea"],
        "lat": [48.8566, 1.3521, 18.9220, 19.0],
        "lon": [2.3522, 103.8198, 72.8347, 72.6],
    }
)

with Geocoder() as geo:
    results = list(geo.reverse_many(sites[["lat", "lon"]].to_dict("records")))

sites["timezone"] = [r.timezone for r in results]
sites["status"] = [r.status for r in results]
print(sites)
~~~

~~~text
        site      lat       lon        timezone     status
0      Paris  48.8566    2.3522    Europe/Paris    matched
1  Singapore   1.3521  103.8198  Asia/Singapore    matched
2     Mumbai  18.9220   72.8347    Asia/Kolkata    matched
3   Open sea  19.0000   72.6000             NaN  not_found
~~~

`reverse_many` returns results in input order, so the lists line up with the
rows. Open the `Geocoder` once for the whole frame.

## Turn the timezone into a local time

Python's `zoneinfo` does the conversion. It needs no Thereabouts call and no
network, though on Windows and in some slim containers you also need
`pip install tzdata`.

~~~python
from datetime import UTC, datetime
from zoneinfo import ZoneInfo

moment = datetime(2026, 7, 1, 12, 0, tzinfo=UTC)

for name in sites["timezone"].dropna().unique():
    print(name, moment.astimezone(ZoneInfo(name)).isoformat())
~~~

~~~text
Europe/Paris 2026-07-01T14:00:00+02:00
Asia/Singapore 2026-07-01T20:00:00+08:00
Asia/Kolkata 2026-07-01T17:30:00+05:30
~~~

The offset depends on the date, because of daylight saving time. Always convert
a real timestamp instead of storing a fixed offset for a place.

## Points at sea, or only the timezone

`timezone` returns the timezone and nothing else. With the small `timezone` pack
(`thereabouts data install timezone`) it also answers in open water, and you do not
need `core`. The pack is 2.6 MB to download and 18.9 MB unpacked. It is in data
release 2026.10 (added 2026-12-23) and needs a client newer than 0.3.3. Without the pack,
the same call answers on land from `core`; at sea it returns `not_found` with a `hint`
that names the pack.

~~~python
with Geocoder() as geo:
    t = geo.timezone(lat=0.0, lon=-30.0)
    print(t.status, t.timezone)
~~~

With the `timezone` pack this prints:

~~~text
matched Etc/GMT+2
~~~

Zones at sea are nautical, and their sign is inverted by convention: `Etc/GMT+2` is
two hours *behind* UTC. `zoneinfo` converts these names like any other. See [timezone](../clients/python.md#timezone).

## How exact is it

- Read `r.match` and `r.distance_band`. `contained` is inside a boundary;
  `nearest` and `nearest_distant` are approximate. See
  [results](../clients/python.md#results).
- Where timezones overlap, as in a disputed area, `r.timezone` is `None` and
  `r.timezones` lists the options.
- Data is stored in cells of about 0.7 km², so within about 1 km of a timezone
  border the answer can be the neighbouring timezone.

## When this is the wrong tool

The lookup returns one timezone name for a point in the installed release. It
does not return historic offsets or past rule changes; use the `zoneinfo` or
`tzdata` database for the rules on a given date. If you only have a place name,
not coordinates, geocode it first with `geo.geocode`, which finds towns and
cities, not street addresses.

Next: [add country, state and city columns to a DataFrame](reverse-geocode-pandas-dataframe.md)
and the [Python client reference](../clients/python.md).
