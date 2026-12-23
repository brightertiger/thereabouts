---
description: Turn latitude and longitude into country, region, city and timezone in Python with no network call or API key, one point at a time or in batches.
---

# Offline reverse geocoding in Python

Reverse geocoding turns a coordinate into a place. With Thereabouts the lookup
runs in your process against data you install once, so it needs no network
call and no API key. This guide takes a latitude and longitude to country,
region, city and timezone, first for one point and then for many.

## Install

~~~sh
pip install thereabouts            # Python 3.11+
thereabouts data install core
~~~

The library bundles no data. The `core` pack is the one reverse lookups use:
460 MB to download and 2.9 GB unpacked in release 2026.10. After the install,
no lookup downloads anything. See [installing data](../clients/data-install.md)
for sources, versions and the store location.

## One coordinate

~~~python
from thereabouts import Geocoder

with Geocoder() as geo:
    r = geo.reverse(lat=48.8566, lon=2.3522)
    print(r.status)           # "matched", "ambiguous", "not_found", ...
    print(r.country.code)     # ISO 3166-1 alpha-2 code
    print(r.state.name if r.state else None)
    print(r.city.name if r.city else None)
    print(r.timezone)         # IANA timezone name, or None
~~~

`Geocoder()` finds the installed store through `THEREABOUTS_DATA`, then the
platform data directory. Arguments are keyword-only. `r.country`, `r.state` and
`r.city` are `None` when the lookup has no answer for that level, so check
`r.status` first. For the full JSON form use `r.to_dict()`.

A `matched` result can still be approximate. `r.distance_band` and `r.match`
say how exact it is, and `nearest_distant` means the city is the nearest
settlement and farther than the distant threshold. A point in open water comes
back as `not_found`. Pass `evidence=True` to see why. See
[results](../clients/python.md#results) for every status.

## Many coordinates

~~~python
points = [
    {"lat": 48.8566, "lon": 2.3522},
    {"lat": 1.3521, "lon": 103.8198},
]

with Geocoder() as geo:
    for r in geo.reverse_many(points):        # results come back in input order
        print(r.country.code if r.country else None, r.timezone)
~~~

`reverse_many` takes mappings with `lat` and `lon`, or objects with those
attributes. Bare `(lat, lon)` tuples are rejected. For arrays or data frames
use `reverse_columns`:

~~~python
import numpy as np

with Geocoder() as geo:
    cols = geo.reverse_columns(
        np.array([48.8566, 1.3521]), np.array([2.3522, 103.8198])
    )
~~~

It returns dictionary-encoded string columns, fixed-width numeric arrays and
validity masks, with candidates omitted. A missing string has the code `-1`; see
[batches](../clients/python.md#batches) for how to decode it. Open the `Geocoder` once and reuse it
across a batch rather than opening it per point.

## What it covers and what it does not

- It returns country, subdivision, city and timezone, plus the H3 cell for the
  point.
- It does not return street addresses. Geocoding finds towns and cities, and a
  street address or finer is reported as `unsupported_granularity`.
- Results depend on the data pack you installed. Without `core`, opening
  fails with a `DataNotInstalledError` whose message names the install command.

Choosing a library? See
[Thereabouts compared with reverse_geocoder, geopy and timezonefinder](reverse-geocoder-alternatives.md).

Next: the [Python client reference](../clients/python.md), the same lookup on
the [command line](../clients/cli.md), and
[standardize](../clients/standardize.md) for messy place text.
