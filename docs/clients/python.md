# Python client

Offline geographic context for Python 3.11+. The wheel is abi3 and contains the
shared Rust core; NumPy is the only mandatory dependency. No data is bundled.

~~~sh
pip install thereabouts
thereabouts data install core postal airports     # see data-install.md
~~~

Add the MCP server with `pip install "thereabouts[mcp]"`; see [mcp.md](mcp.md).
Add [Arrow tables](#arrow-tables) with `pip install "thereabouts[arrow]"`.

## Open a geocoder

~~~python
from thereabouts import Geocoder

with Geocoder() as geo:                       # discovers the installed store
    print(geo.reverse(lat=48.8566, lon=2.3522).to_dict())
~~~

| Call | Opens |
| --- | --- |
| `Geocoder()` | the store found through `THEREABOUTS_DATA`, then the platform data directory |
| `Geocoder(data_dir="./store")` | that store |
| `Geocoder("/path/to/pack")` | one pack, standalone |
| `Geocoder(packs={"core": "...", "postal": "..."})` | explicit packs from one dataset |
| `Geocoder(..., verify=True)` | the same, with full checksum and structure verification |

Opening checks manifests, inventory and sizes. `close()` is idempotent, and
results remain usable after it. Keep pack files unchanged while open.

## Lookups

Keyword arguments name every option. Every lookup accepts `evidence=True`.

~~~python
geo.reverse(lat=48.8566, lon=2.3522)
geo.from_h3("881fb46625fffff")                    # ancestor at resolution 0 to 8
geo.geocode("Paris", country="FR", limit=5)       # also subdivision=, prefer="population"
geo.postal("75001", country="FR")                 # omit country to try every country; limit=
geo.airport("CDG", scheme="iata")                 # iata, icao, gps, local, ident; country=
geo.locode("FRPAR")                               # or a 3-character code with country=
geo.phone("+33 1 2345 6789")                      # leading + required; country=
geo.ip("8.8.8.8")
geo.plate("AB-123-CD", country="FR")              # series=
~~~

Each forward verb needs its pack: `postal`, `airports`, `locode`, `phone`, `ip`
or `plates`. Geocoding needs `core` and finds towns and cities, not street
addresses. Country and subdivision are hard filters. With `core` installed, a
forward result also carries the canonical city and timezone; a standalone
forward pack keeps its own source fields and leaves city and timezone empty.
How often each lookup is right is on the [accuracy page](accuracy.md).

The module-level `thereabouts.reverse(lat=, lon=)` opens the default store on
first use. The first `geocode` or `standardize` call reads the city-name index
into memory, so it is slower than the ones after it; the other lookups never load
it.

### The source record

`country`, `state` and `city` say where a code is. `record` says what it is, as
the source publishes it. Every postal, airport, LOCODE, phone and IP match has
one, and so does every candidate:

~~~python
geo.airport("CDG").record.name                    # the airport's name
geo.locode("BEANR").record.functions              # ("port", ...)
geo.postal("75001").candidates[0].record.place_name
~~~

| `kind` | `record` keys |
| --- | --- |
| `airport` | `code`, `scheme` (the code and scheme that matched), `name`, `type`, `municipality`, `region` |
| `trade_location` | `code`, `name`, `name_ascii`, `function` (flags as published), `functions` (in words: `port`, `rail_terminal`, `road_terminal`, `airport`, `postal_exchange_office`, `inland_clearance_depot`, `fixed_transport`, `border_crossing`), `region`, `iata`, `status` |
| `postal` | `country`, `code` (normalized), `place_name`, `accuracy` (the source's category, not metres), `admin1_name` to `admin3_code`, `source_rows`, `chosen_by` |
| `phone_prefix` | `prefix`, `scheme` (`prefix` or `calling_code`), `description`, `language`, `calling_code`, `source_rows`, `chosen_by` |
| `ip_range` | `ip_start`, `ip_end`, `country`, `region`, `city` (the provider's own text) |

A postal or phone answer can merge several source rows. `source_rows` counts
them and `record` is the primary one. `chosen_by` says how it was chosen:
`source_order` is the first row by source and `source_id` (the row that also
gives `point`), and `english` is the first English description of a phone
prefix. It is null for a single row. `evidence` lists every row.

`record` is `None` for misses and for reverse, geocode and plate results, and
`to_dict()` then omits it. The column APIs (`airport_columns` and the others)
do not carry it.

### Postal codes without a country

Without a country, `postal` tries the code in every country of the pack. One hit
is `matched`. Several are `ambiguous`, ranked by population, which is not a
likelihood: pass the country when you know it. `limit` (1 to 100) caps the
candidates; the default is 5 without a country and all of them with one. The
flat fields always describe every candidate, listed or not. A malformed country
is `invalid_input`.

## Standardize

`standardize` turns free text, a coordinate pair or an H3 cell into one standard
record: country with ISO 3166-1 codes, subdivision with ISO 3166-2, city, H3 cell
and timezone. It needs the `core` data pack and no extra install. The address
parser is optional: `pip install "thereabouts[repostal]"` adds it, and its first
use downloads the 82 MB default model once. `parser=None` never downloads. See
[standardize.md](standardize.md).

~~~python
geo.standardize("12 MG Road, Indiranagar, Bengaluru, Karnataka 560038").to_dict()
geo.standardize("blr karnataka", level="state")
geo.standardize(city="Springfield", state="IL", country="US")
geo.standardize("48.8566, 2.3522", resolution=6)
geo.standardize_many(texts)                       # an iterator, in order
~~~

## Nearest

`nearest` returns the k closest airports, cities or postal codes to a coordinate,
each with its straight-line distance. It needs only the `nearest` pack
(`thereabouts data install nearest`).

~~~python
geo.nearest(lat=48.8566, lon=2.3522, kind="airport")              # 3 large or medium airports
geo.nearest(lat=48.8566, lon=2.3522, kind="city", k=1)            # nearest city of 100,000+
geo.nearest(lat=48.8566, lon=2.3522, kind="postal", k=4, max_km=10)
~~~

`Geocoder.nearest(lat, lon, kind, *, k=3, max_km=None, country=None, airport_types=None, min_population=None)`

| Parameter | Meaning | Default |
| --- | --- | --- |
| `lat`, `lon` | origin, WGS84 degrees | required |
| `kind` | `"airport"`, `"city"` or `"postal"` | required |
| `k` | how many, 1 to 50 | `3` |
| `max_km` | drop anything farther | `None` |
| `country` | two-letter ISO code filter | `None` |
| `airport_types` | airport only: OurAirports type names, or `"any"` | `None`: `large_airport` and `medium_airport` |
| `min_population` | city only | `None`: 100,000 |

`max_km` is applied to the exact distance, so a reported `distance_km`, which is
rounded to 0.001, can exceed `max_km` by under a metre.

The result has `status`, `kind`, `origin`, `rank_basis` (always `"distance"`)
and `items`, nearest first. `to_dict()` gives the JSON form shared with Node and
the command line. Each item has `distance_km`, `point` and one of:

| Item key | Fields |
| --- | --- |
| `airport` | `ident`, `iata`, `icao`, `name`, `type`, `municipality`, `country`, `region` |
| `city` | `city_id` (the same id `reverse` returns as `city.id`), `name`, `name_en`, `country`, `kind`, `population` |
| `postal` | `country`, `code` (the primary), `place_name`, `accuracy` (the source's category, not metres), `codes_at_point`, `other_codes` (at most 9) |

Postal codes that share one point in one country come back as one item, so `k`
counts places, not codes. `code` is the primary (shortest, then first in byte
order, compared without spaces and in upper case), `codes_at_point` counts every
code at the point and `other_codes` lists the next ones, at most nine. Codes are
shown as published, spaces included.

The examples are illustrative: they show the shape, not real output.

~~~json
{"status": "matched", "kind": "airport", "origin": {"lat": 48.8566, "lon": 2.3522},
 "rank_basis": "distance",
 "items": [{"distance_km": 14.953,
            "point": {"lat": 48.7233, "lon": 2.3794},
            "airport": {"ident": "LFPO", "iata": "ORY", "icao": "LFPO",
                        "name": "Paris-Orly Airport", "type": "large_airport",
                        "municipality": "Paris", "country": "FR", "region": "FR-IDF"}}]}
~~~

A `city` item and a `postal` item, each inside `items`:

~~~json
{"distance_km": 2.104, "point": {"lat": 48.8534, "lon": 2.3488},
 "city": {"city_id": "city:geonames:2988507", "name": "Paris", "name_en": "Paris",
          "country": "FR", "kind": "city", "population": 2100000}}
~~~

~~~json
{"distance_km": 0.871, "point": {"lat": 48.8592, "lon": 2.3417},
 "postal": {"country": "FR", "code": "75001", "place_name": "Paris 01 Louvre",
            "accuracy": "4", "codes_at_point": 3,
            "other_codes": ["75040 CEDEX 01", "75041 CEDEX 01"]}}
~~~

| `status` | Meaning |
| --- | --- |
| `matched` | at least one item, nearest first; with `max_km` there can be fewer than k |
| `not_found` | nothing passes the filters within `max_km`; an ordinary miss |
| `invalid_input` | a coordinate out of range or not finite, `k` outside 1 to 50, `max_km` not above 0, a filter that does not belong to the kind, or an unknown airport type; an unknown `kind` raises `ValueError` |

Without the pack, `nearest` raises `DataNotInstalledError`: "nearest data is not
installed. Install it once with: thereabouts data install nearest".

`distance_km` is the straight-line (great-circle) distance to the source's
point, rounded to 0.001 km: the airport's reference point, the canonical city
point, or a GeoNames place point for a postal code (not the centre of the postal
area, and several codes can share one point). It is not travel distance. See
[the guide](../guides/nearest-airport-city-postal-code.md#what-the-distance-means).

## Timezone

`timezone` returns the IANA timezone at a coordinate, on land or at sea. It reads
the `timezone` pack (`thereabouts data install timezone`), which needs no other
pack. Without it but with `core` installed, `timezone` answers on land from `core`;
at sea it returns `not_found` with a `hint` that names the pack. The pack is 2.6 MB
to download and 18.9 MB unpacked. It is in data release 2026.10
(added 2026-12-23) and needs a client newer than 0.3.3.

~~~python
geo.timezone(lat=0.0, lon=-30.0)
~~~

~~~json
{"status": "matched", "timezone": "Etc/GMT+2", "timezones": ["Etc/GMT+2"],
 "origin": {"lat": 0.0, "lon": -30.0}}
~~~

| `status` | Meaning |
| --- | --- |
| `matched` | one zone: `timezone` names it and `timezones` holds the same name |
| `ambiguous` | zones overlap here: `timezone` is null and `timezones` lists them all |
| `not_found` | no zone is stored for the point; from `core`, this includes open water |
| `invalid_input` | a coordinate out of range or not finite; read `hint` |

Open water has nautical zones such as `Etc/GMT+2`. Their sign is inverted by
convention: `Etc/GMT+2` is two hours *behind* UTC. The zone is that of the H3
resolution-8 cell that holds the point (about 0.7 km² each), so within about 1 km
of a zone border the answer can be the neighbouring zone.

The result is a frozen `TimezoneResult`; `to_dict()` gives the JSON form. With
neither pack installed, `timezone` raises `DataNotInstalledError`.

## Results

A `Result` is a frozen dataclass with `status`, `kind`, `match`, `point`, `cell`,
`city`, `state`, `country`, `timezone`, `distance_band`, `rank_basis`,
`candidates` and optional `evidence`, `hint` and `timezones`. `to_dict()` gives
the JSON form shared with Node and the command line.

`timezones` belongs to `reverse` and `from_h3`: every timezone in force at the
point. It holds one name when `timezone` is set. Where zones overlap, as in a
disputed area, `timezone` is `None` and `timezones` lists the options. Other
lookups leave it empty, and `to_dict()` then omits it.

| `status` | Meaning |
| --- | --- |
| `matched` | one answer; read `match` and `distance_band` for how exact it is |
| `ambiguous` | ranked `candidates`; the flat fields hold only what they share |
| `not_found` | a normal miss, such as open water; evidence says why |
| `invalid_input` | the query cannot be interpreted; `hint` names the fix |
| `unsupported_granularity` | a street address or finer |

A `matched` reverse result can still be approximate: `nearest_distant` means the
city is the nearest settlement and more than the distant threshold away.

## Batches

~~~python
points = [{"lat": 48.8566, "lon": 2.3522}, {"lat": 1.3521, "lon": 103.8198}]
for result in geo.reverse_many(points):           # in order, one at a time
    print(result.country.code if result.country else None)

import numpy as np
cols = geo.reverse_columns(np.array([48.8566, 1.3521]), np.array([2.3522, 103.8198]))
~~~

`reverse_many` takes mappings with `lat` and `lon`, or objects with those
attributes, and rejects bare coordinate pairs. `reverse_columns` returns
dictionary-encoded string columns, fixed-width numeric arrays and validity masks;
candidates are omitted. Forward verbs have `*_columns` forms, such as
`postal_columns` and `ip_columns`.

Each string field is an int32 code array with a `<field>_categories` array of the
strings. **Code `-1` means the string is missing**; test for it before indexing,
because `categories[-1]` is the last category, not a missing value:

~~~python
codes, names = cols["country_code"], cols["country_code_categories"]
countries = [names[code] if code >= 0 else None for code in codes]
~~~

pandas decodes it directly, with `-1` as missing:
`pd.Categorical.from_codes(codes, names)`. Numeric fields have a boolean
`<field>_valid` mask; a slot it marks false holds no value.

### Arrow tables

`reverse_table` returns the same columns as a `pyarrow.Table` with real nulls,
which pandas, Polars and DuckDB all read. It needs PyArrow:
`pip install "thereabouts[arrow]"`.

~~~python
table = geo.reverse_table(
    [48.8566, 19.0, None],
    [2.3522, 72.6, None],
    columns=["status", "country_code", "city_name", "timezone"],
)
~~~

`lat` and `lon` can be lists, or NumPy, pandas, Polars or Arrow columns of
numbers. There is one output row per input row, in order. A row whose `lat` or
`lon` is null or NaN is null in every column, `status` included; an
out-of-range coordinate has status `invalid_input`. `columns` picks and orders
the output, by default all of:

- text: `status`, `kind`, `match`, `country_code`, `country_code3`,
  `country_name`, `state_code`, `state_name`, `city_id`, `city_name`,
  `city_name_en`, `city_kind`, `timezone`, `cell`, `rank_basis`, `hint`
- numbers: `point_lat`, `point_lon`, `city_point_lat`, `city_point_lon`,
  `distance_band_greater_than_km`, `distance_band_at_most_km`, `city_population`

An unknown name raises `ValueError` before any lookup. See the
[pandas, Polars and DuckDB examples](../guides/reverse-geocode-pandas-dataframe.md#one-table-for-pandas-polars-and-duckdb).

## Errors

Invalid query values return `status="invalid_input"`. Data, discovery and
lifecycle failures raise subclasses of `GeocoderError`, each with a stable `code`.

| Exception | Code |
| --- | --- |
| `DataNotInstalledError` | `data_not_installed`; the message names the install command and `family` the pack |
| `IncompatibleDataError` | `incompatible_data` |
| `CorruptPackError` | corrupt checksum, record or inventory |
| `ClosedGeocoderError` | `closed_geocoder` |
| `PackNotFoundError` | a selected pack is missing |

Nothing here downloads data. Install it with the command line, then open the store.

## Command line

The `thereabouts` console installs with the package. Its grammar and exit codes
are in [cli.md](cli.md). Table, JSON, NDJSON and CSV output are shared with Node.
