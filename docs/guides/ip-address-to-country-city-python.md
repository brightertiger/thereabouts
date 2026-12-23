---
description: Look up the country and city of IPv4 and IPv6 addresses offline in Python, including a pandas column of addresses, with no API key and no rate limit.
---

# Geolocate IP addresses offline in Python

[![Open in Colab](https://colab.research.google.com/assets/colab-badge.svg)](https://colab.research.google.com/github/brightertiger/thereabouts/blob/main/examples/notebooks/ip-address-to-country-city-python.ipynb)

You have IP addresses from a log or an export and want a country, and where
possible a city, for each. Thereabouts looks them up in your process against a
small data pack you install once, so there is no API key, no rate limit and no
address leaves your machine.

## Install

~~~sh
pip install thereabouts pandas     # Python 3.11+
thereabouts data install core ip
~~~

The `ip` pack is 34 MB to download and 42 MB unpacked in release 2026.10. The
`core` pack is 460 MB to download and 2.9 GB unpacked. With `core` installed,
IP results carry the canonical city and timezone; with `ip` alone the pack keeps
its own source fields and the city comes back empty. If you only need a
country, install `ip` alone. See [installing data](../clients/data-install.md).

## One address

~~~python
from thereabouts import Geocoder

with Geocoder() as geo:
    r = geo.ip("8.8.8.8")
    print(r.status, r.country.code if r.country else None)
    print(r.city.name if r.city else None)
~~~

~~~text
matched US
Mountain View
~~~

IPv4 and IPv6 literals both work. The result is the usual `Result`: check
`status` first, and read `country` and `city` as `None` when there is no answer
for that level.

## A column of addresses

The sample below has a public resolver, an IPv6 address, a private range and a
row that is not an address.

~~~python
import pandas as pd

log = pd.DataFrame(
    {
        "address": [
            "8.8.8.8",
            "9.9.9.9",
            "2001:4860:4860::8888",
            "192.0.2.1",
            "10.0.0.7",
            "not-an-ip",
        ]
    }
)

def place_of(result):
    return {
        "status": result.status,
        "country": result.country.code if result.country else None,
        "city": result.city.name if result.city else None,
    }

with Geocoder() as geo:
    found = pd.DataFrame([place_of(geo.ip(a)) for a in log["address"]])

print(log.join(found))
~~~

~~~text
                address         status country           city
0               8.8.8.8        matched      US  Mountain View
1               9.9.9.9        matched      US       Berkeley
2  2001:4860:4860::8888        matched      CA       Montreal
3             192.0.2.1        matched     NaN            NaN
4              10.0.0.7        matched     NaN            NaN
5             not-an-ip  invalid_input     NaN            NaN
~~~

The IPv6 resolver is Google's, and the data places its range in Montreal. That
is the provider's range location, not the server.

Open the `Geocoder` once for the whole column. For very long columns,
`geo.ip_columns(addresses)` returns NumPy columns instead of one result per
address. A missing string there has the code `-1`; see
[batches](../clients/python.md#batches) for how to decode it.

## Read the status

| Input | What to expect |
| --- | --- |
| a public address in a published range | `matched`, with a country and often a city |
| a documentation, private or loopback range | no country; the repository's sample data notes that release 2026.10 answers `matched` with no country and no city, not `not_found` |
| text that is not an address | `invalid_input`; read `hint` |

Test `country is not None`, not only `status == "matched"`, before you count a
row as located. The repository's
[sample data notes](https://github.com/brightertiger/thereabouts/blob/main/examples/data/README.md)
list the reserved ranges.

## What an IP result means

An IP result is the data provider's location for the address range, not the
device. Use the country as a rough signal and the city as a hint, and keep the
`status` and `match` fields next to any number you report.

## When this is the wrong tool

IP geolocation cannot tell you where a person is. Do not use it for anything
that needs the device's real position, such as delivery, fraud decisions on its
own, or legal location checks. If you need a precise position, ask the device
for one.

Next: the [Python client reference](../clients/python.md#lookups) and the
[command line](../clients/cli.md), which runs `thereabouts ip ADDRESS`.
