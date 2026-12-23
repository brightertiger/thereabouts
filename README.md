# Thereabouts

Thereabouts is an offline geocoding library for Python and Node.js: reverse
geocoding, timezone, postal code and IP address lookup with no API key, plus an
MCP server for offline geocoding. The data packs are downloaded once; after
that, these lookups make no network call.

Use it when you want to:

- reverse geocode coordinates offline in Python or Node.js, with no API key
- get the timezone and city for a latitude and longitude with no network call
- look up the country and city for a postal code or an IP address offline
- give an agent offline geocoding through an MCP server

Give it a coordinate, an H3 cell, a town name, a postal code, an airport code, a
UN/LOCODE, a phone number, an IP address or a vehicle plate. It returns the
country, subdivision, city and timezone it belongs to, as far as the source data
goes, with an explicit status when there is no answer or several. One Rust core
serves the Python and Node libraries, the command line and the MCP server, and
the same data is published as an open Parquet dataset.

## What you can look up

| You have | Call | Data pack |
| --- | --- | --- |
| latitude and longitude | `reverse` | core |
| an H3 cell (resolution 0 to 8) | `h3` / `from_h3` / `fromH3` | core |
| a town or city name | `geocode` | core |
| messy place text, to one standard record | `standardize` | core |
| a postal code, with or without its country | `postal` | postal |
| an airport code (IATA, ICAO, GPS, local) | `airport` | airports |
| a UN/LOCODE | `locode` | locode |
| an international phone number | `phone` | phone |
| an IPv4 or IPv6 address | `ip` | ip |
| a vehicle registration plate | `plate` | plates |
| a coordinate, for the nearest airports, cities or postal codes | `nearest` | nearest |
| a coordinate, for its timezone only, on land or at sea | `timezone` | timezone, or core on land |

Geocoding finds towns and cities, not street addresses. `standardize` reads messy text (a full address works too) into ISO-coded country,
subdivision and city; see [standardize](docs/clients/standardize.md). A phone result is a
calling-code prefix, an IP result is the provider's location for the range, and
a plate result is format evidence, not a vehicle register. A `nearest` distance
is straight-line, not travel distance; see
[find the nearest airport, city or postal code](docs/guides/nearest-airport-city-postal-code.md).

Comparing libraries? See [Thereabouts compared with reverse_geocoder, geopy and timezonefinder](docs/guides/reverse-geocoder-alternatives.md).

## Install

~~~sh
pip install thereabouts            # Python 3.11+, installs the thereabouts command
pip install "thereabouts[mcp]"     # adds the MCP server
npm install thereabouts            # Node 22 or later (tested on 22, 24 and 26), ESM, WebAssembly, no compiler needed
~~~

The npm package also provides `npx thereabouts`, the same command line. Nothing
is bundled: you install data explicitly, and no lookup ever downloads anything.

## Install data

~~~sh
thereabouts data install core postal airports nearest
thereabouts data list
~~~

Packs download from this repository's GitHub Releases, are checked by SHA-256
and are activated atomically. No account or token is needed.
`--from DIR_OR_URL` installs from a local directory or another URL, and
`--data-dir` or `THEREABOUTS_DATA` chooses the store. See
[data installation](docs/clients/data-install.md).

| Pack | Answers | Download | Unpacked |
| --- | --- | ---: | ---: |
| `core` | reverse, H3 cells, city names, timezones | 460 MB | 2.9 GB |
| `postal` | postal codes | 31 MB | 42 MB |
| `ip` | IPv4 and IPv6 addresses | 34 MB | 42 MB |
| `airports` | airport codes | 3.3 MB | 6.4 MB |
| `locode` | UN/LOCODE | 3.3 MB | 6.5 MB |
| `phone` | phone calling-code prefixes | 1.2 MB | 4.4 MB |
| `plates` | vehicle plate formats | 1.2 MB | 3.8 MB |
| `nearest` | nearest airports, cities and postal codes | 38 MB | 46 MB |
| `timezone` | the timezone at a coordinate, on land or at sea | 2.6 MB | 18.9 MB |

Sizes are from the world build of release 2026.10. The `nearest` pack is new in
client 0.3.0 and needs no other pack. The `timezone` pack also needs no other
pack. It is in release 2026.10 (added 2026-12-23) and needs a client newer than 0.3.3.
Without the pack, the [`timezone` lookup](docs/clients/python.md#timezone) answers on land from `core`.
Forward packs work alone; with `core` installed they also return the canonical city and
timezone.

## Quick start

Python:

~~~python
from thereabouts import Geocoder

with Geocoder() as geo:
    r = geo.reverse(lat=48.8566, lon=2.3522)
    print(r.status, r.city.name, r.country.code, r.timezone)
    print(geo.geocode("Paris", country="FR").to_dict())
    print(geo.postal("75001", country="FR").to_dict())
    print(geo.airport("CDG").to_dict())
    print(geo.nearest(lat=48.8566, lon=2.3522, kind="airport").to_dict())
    address = "12 MG Road, Indiranagar, Bengaluru, Karnataka 560038"
    print(geo.standardize(address).to_dict())
~~~

Node:

~~~js
import { Geocoder } from "thereabouts";

const geo = await Geocoder.open();
try {
  const r = await geo.reverse({ lat: 48.8566, lon: 2.3522 });
  console.log(r.status, r.city?.name, r.country?.code, r.timezone);
  console.log(await geo.geocode("Paris", { country: "FR" }));
  console.log(await geo.airport("CDG"));
  console.log(await geo.nearest({ lat: 48.8566, lon: 2.3522, kind: "airport" }));
} finally {
  await geo.close();
}
~~~

Command line:

~~~sh
thereabouts reverse --lat 48.8566 --lon 2.3522 --json
thereabouts geocode "Paris" --country FR
thereabouts airport CDG
thereabouts nearest --lat 48.8566 --lon 2.3522 --kind postal -k 4
thereabouts standardize "12 MG Road, Indiranagar, Bengaluru, Karnataka 560038" --json
thereabouts reverse points.csv --csv      # batch: input columns kept, results appended
thereabouts postal --input codes.csv --code-col zip --country-col cc --csv
~~~

Results use the same fields in every client. Check `status` first: `matched`,
`ambiguous` (ranked `candidates`), `not_found`, `invalid_input` or
`unsupported_granularity`. Add evidence to see why an answer or a miss happened.
Guides: [Python](docs/clients/python.md), [Node](docs/clients/node.md),
[command line](docs/clients/cli.md).

## MCP server and agent skill

`thereabouts mcp` runs a read-only MCP server on stdio with one tool per lookup,
`lookup_many` for lists of up to 100 items, `info` for the installed packs and
`describe` for the dataset tables; setup for Claude Desktop, Claude Code and
other clients is in [the MCP guide](docs/clients/mcp.md). The skill in
[`skills/thereabouts`](skills/thereabouts/SKILL.md) teaches an agent to pick the
right tool, read statuses correctly and answer questions about many places with
DuckDB over the dataset.

[![Thereabouts MCP server](https://glama.ai/mcp/servers/brightertiger/thereabouts/badges/score.svg)](https://glama.ai/mcp/servers/brightertiger/thereabouts)

The server is listed on
[Glama](https://glama.ai/mcp/servers/brightertiger/thereabouts), where you can
browse its tools and quality score, and in the official MCP registry as
`io.github.brightertiger/thereabouts`.

## Dataset

The same data is available as versioned Parquet tables (places, cells, names,
postal codes, airports, IP ranges and more) with provenance and licence notices,
restored by `thereabouts data install dataset` or downloaded as one zip per table
from the release. See the [dataset guide](docs/dataset/README.md) and the
[data dictionary](docs/dataset/DATA_DICTIONARY.md).

## Tutorials

- [Add country, state and city columns to a pandas DataFrame](https://brightertiger.github.io/thereabouts/guides/reverse-geocode-pandas-dataframe/) ([notebook](https://github.com/brightertiger/thereabouts/blob/main/examples/notebooks/reverse-geocode-pandas-dataframe.ipynb))
- [Get the timezone for coordinates without an API](https://brightertiger.github.io/thereabouts/guides/timezone-from-coordinates-offline/) ([notebook](https://github.com/brightertiger/thereabouts/blob/main/examples/notebooks/timezone-from-coordinates-offline.ipynb))
- [Geolocate IP addresses offline in Python](https://brightertiger.github.io/thereabouts/guides/ip-address-to-country-city-python/) ([notebook](https://github.com/brightertiger/thereabouts/blob/main/examples/notebooks/ip-address-to-country-city-python.ipynb))
- [Offline reverse geocoding in Node.js](https://brightertiger.github.io/thereabouts/guides/offline-reverse-geocoding-nodejs/) ([script](https://github.com/brightertiger/thereabouts/blob/main/examples/node/reverse_geocode_guide.mjs))
- [Get a timezone from coordinates in JavaScript, offline](https://brightertiger.github.io/thereabouts/guides/timezone-from-coordinates-javascript/) ([script](https://github.com/brightertiger/thereabouts/blob/main/examples/node/timezone_guide.mjs))

## Licences

Code is MIT, see [LICENSE](LICENSE). The embedded ISO 3166 country and subdivision table is
LGPL-2.1-or-later data from Debian iso-codes; the LGPL text ships with the
packages. Data carries its own notices: the dataset
is ODbL 1.0 with per-source attribution, and the plates data derives from
CC BY-SA sources. Details are in [docs/licenses.md](docs/licenses.md).

## Status

The clients are on [PyPI](https://pypi.org/project/thereabouts/)
(`pip install thereabouts`) and [npm](https://www.npmjs.com/package/thereabouts)
(`npm install thereabouts`). Dataset and packs release
2026.10 is published on this repository's
[GitHub Releases](https://github.com/brightertiger/thereabouts/releases), where
`thereabouts data install` finds it. It was published on
11 October 2026; there is no fixed schedule for the next one. To build from source,
see [the contributing guide](.github/CONTRIBUTING.md).

## Roadmap

Native coordinate frames (UTM/MGRS, geohash, plus codes, ECEF, NMEA and WKT) are
developed on a branch for a later release.

## Citation

If you use Thereabouts in research, cite the software. The evaluation results are in a preprint, [Where Is This Place?](https://doi.org/10.5281/zenodo.25302722), archived on Zenodo, which always resolves to the latest version; its source and benchmark are in [`paper/`](paper/README.md). Cite the preprint for those results:

```bibtex
@misc{thereabouts,
  author       = {Rao, Ujjwal Singh and Singh, Ricky},
  title        = {Thereabouts: offline geographic context from a shared Rust core},
  year         = {2026},
  howpublished = {\url{https://github.com/brightertiger/thereabouts}},
  note         = {Version 0.3.3}
}

@misc{rao2026whereisthisplace,
  author       = {Rao, Ujjwal Singh and Singh, Ricky},
  title        = {Where Is This Place? Evaluating repostal and Thereabouts, Offline Libraries for Address Parsing and Place Lookup},
  year         = {2026},
  howpublished = {Preprint, Zenodo},
  doi          = {10.5281/zenodo.25302722},
  url          = {https://doi.org/10.5281/zenodo.25302722}
}
```

## More

- [Examples](examples/README.md)
- [Documentation index](docs/README.md)
- [Contributing](.github/CONTRIBUTING.md)
- [Changelog](docs/changelog.md)
