# Node client

Offline geographic context for Node 22 or later (tested on 22, 24 and 26). ESM only, with TypeScript
declarations. The Rust core ships as WebAssembly, so installing needs no
compiler and there are no native add-ons. No data is bundled.

~~~sh
npm install thereabouts
npx thereabouts data install core postal airports     # see data-install.md
~~~

## Open a geocoder

~~~js
import { Geocoder } from "thereabouts";

const geo = await Geocoder.open({ dataDir: "./store" });
try {
  console.log(await geo.reverse({ lat: 48.8566, lon: 2.3522 }));
} finally {
  await geo.close();
}
~~~

| Call | Opens |
| --- | --- |
| `Geocoder.open()` | the store found through `THEREABOUTS_DATA`, then the platform data directory |
| `Geocoder.open({ dataDir })` | that store |
| `Geocoder.open({ pack: "/one/pack" })` | one pack, standalone |
| `Geocoder.open({ packs: { core, postal } })` | explicit packs from one dataset |
| `Geocoder.open({ verify: true })` | the same, with full checksum and structure verification |

`await using` works through `Symbol.asyncDispose`. The module-level `reverse`
opens the default store on first use.

## Lookups

Every method returns a promise and accepts `evidence: true`.

~~~js
await geo.reverse({ lat: 48.8566, lon: 2.3522 });
await geo.fromH3("881fb46625fffff");
await geo.geocode("Paris", { country: "FR", limit: 5 });  // subdivision, prefer: "population"
await geo.postal("75001", { country: "FR" });             // omit country to try every country; limit
await geo.airport("CDG", { scheme: "iata" });             // iata, icao, gps, local, ident
await geo.locode("FRPAR");
await geo.phone("+33 1 2345 6789");
await geo.ip("8.8.8.8");
await geo.plate("AB-123-CD", { country: "FR" });          // series
~~~

Each forward verb needs its pack. Geocoding needs `core` and finds towns and
cities, not street addresses. With `core` installed, forward results also carry
the canonical city and timezone; standalone forward packs leave them null.

The first `geocode` or `standardize` call reads the city-name index into memory,
so it is slower than the ones after it; the other lookups never load it.

### The source record

`country`, `state` and `city` say where a code is. `record` says what it is, as
the source publishes it. Every postal, airport, LOCODE, phone and IP match has
one, and so does every candidate:

~~~js
(await geo.airport("CDG")).record.name;                       // the airport's name
(await geo.locode("BEANR")).record.functions;                 // ["port", ...]
(await geo.postal("75001")).candidates[0]?.record.place_name;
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

`record` is absent for misses and for reverse, geocode and plate results.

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
and timezone. It needs the `core` data pack. The address parser is optional:
`npm install repostal` adds it, and its first use downloads the 82 MB default
model once. `parser: null` never imports it or downloads anything. See
[standardize.md](standardize.md).

~~~js
await geo.standardize("12 MG Road, Indiranagar, Bengaluru, Karnataka 560038");
await geo.standardize("blr karnataka", { level: "state" });
await geo.standardize(null, { city: "Springfield", state: "IL", country: "US" });
await geo.standardize("48.8566, 2.3522", { resolution: 6 });
for await (const r of geo.standardizeMany(texts)) console.log(r.status);   // in order
~~~

## Nearest

`nearest` returns the k closest airports, cities or postal codes to a coordinate,
each with its straight-line distance. It needs only the `nearest` pack
(`npx thereabouts data install nearest`).

~~~js
await geo.nearest({ lat: 48.8566, lon: 2.3522, kind: "airport" });         // 3 large or medium airports
await geo.nearest({ lat: 48.8566, lon: 2.3522, kind: "city", k: 1 });      // nearest city of 100,000+
await geo.nearest({ lat: 48.8566, lon: 2.3522, kind: "postal", k: 4, maxKm: 10 });
~~~

`geo.nearest({ lat, lon, kind, k, maxKm, country, airportTypes, minPopulation })`

| Option | Meaning | Default |
| --- | --- | --- |
| `lat`, `lon` | origin, WGS84 degrees | required |
| `kind` | `"airport"`, `"city"` or `"postal"` | required |
| `k` | how many, 1 to 50 | `3` |
| `maxKm` | drop anything farther | none |
| `country` | two-letter ISO code filter | none |
| `airportTypes` | airport only: OurAirports type names, or `"any"` | `large_airport` and `medium_airport` |
| `minPopulation` | city only | 100,000 |

The result is a frozen snake_case object, the same as Python and the command
line: `status`, `kind`, `origin`, `rank_basis` (always `"distance"`) and
`items`, nearest first. Each item has `distance_km`, `point` and one of:

| Item key | Fields |
| --- | --- |
| `airport` | `ident`, `iata`, `icao`, `name`, `type`, `municipality`, `country`, `region` |
| `city` | `city_id` (the same id `reverse` returns as `city.id`), `name`, `name_en`, `country`, `kind`, `population` |
| `postal` | `country`, `code` (the primary code at the point), `place_name`, `accuracy` (the source's category, not metres), `codes_at_point` (how many codes share this point, the primary included), `other_codes` (up to 9 more of them; empty when there are none) |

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
            "accuracy": "4", "codes_at_point": 2, "other_codes": ["75045"]}}
~~~

Codes that share one point come back as one postal item: `code` is the primary
(shortest, then bytewise first) and `k` counts points, so `k=4` gives four
different places.

| `status` | Meaning |
| --- | --- |
| `matched` | at least one item, nearest first; with `max_km` there can be fewer than k |
| `not_found` | nothing passes the filters within `max_km`; an ordinary miss |
| `invalid_input` | a coordinate out of range or not finite, `k` outside 1 to 50, `maxKm` not above 0, a filter that does not belong to the kind, or an unknown airport type; an unknown `kind` rejects with `RangeError` |

Without the pack, `nearest` rejects with `DataNotInstalledError`: "nearest
data is not installed. Install it once with: npx thereabouts data install nearest".

`distance_km` is the straight-line (great-circle) distance to the source's
point, rounded to 0.001 km: the airport's reference point, the canonical city
point, or a GeoNames place point for a postal code (not the centre of the postal
area, and several codes can share one point). It is not travel distance. See
[the guide](../guides/nearest-airport-city-postal-code.md#what-the-distance-means).

## Timezone

`timezone` returns the IANA timezone at a coordinate, on land or at sea. It reads
the `timezone` pack (`npx thereabouts data install timezone`), which needs no other
pack. Without it but with `core` installed, `timezone` answers on land from `core`;
at sea it returns `not_found` with a `hint` that names the pack. The pack is 2.6 MB
to download and 18.9 MB unpacked. It is in data release 2026.10
(added 2026-12-23) and needs a client newer than 0.3.3.

~~~js
await geo.timezone({ lat: 0.0, lon: -30.0 });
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

With neither pack installed, `timezone` rejects with `DataNotInstalledError`.

## Results

Results are deeply frozen snake_case JSON objects, identical in shape to Python
and the command line: `status`, `kind`, `match`, `point`, `cell`, `city`, `state`,
`country`, `timezone`, `distance_band`, `candidates`, `rank_basis` and optional
`evidence`, `hint` and `timezones`. Use `structuredClone(result)` for a mutable
copy. Results survive `close()`; queries after it fail.

`timezones` belongs to `reverse` and `fromH3`: every timezone in force at the
point. It holds one name when `timezone` is set. Where zones overlap, as in a
disputed area, `timezone` is `null` and `timezones` lists the options. Other
lookups omit it.

`status` is one of `matched`, `ambiguous` (ranked candidates), `not_found`,
`invalid_input` (read `hint`) or `unsupported_granularity`. Cell-centre
coordinates can differ from Python by a few floating-point ULPs, so compare them
within 1e-10 degrees.

## Batches

~~~js
const points = [{ lat: 48.8566, lon: 2.3522 }, { lat: 1.3521, lon: 103.8198 }];
for await (const result of geo.reverseMany(points)) {
  console.log(result.country?.code);
}
~~~

`reverseMany` takes a sync or async iterable of named points, keeps order and
holds one result at a time. Bare coordinate pairs are rejected.

## Errors and performance

Invalid query values return `invalid_input`. Missing or damaged data raises a
`ThereaboutsError` subclass with a stable `code`: `DataNotInstalledError`
(the message names the install command and `family` the pack), `IncompatibleDataError`,
`CorruptPackError`, `ClosedGeocoderError`, `PackNotFoundError`,
`ResourceLimitError`, `InvalidInputError` and `InternalError`.

The WebAssembly host reads pack files with synchronous positioned reads. Scalar
methods return promises but do the work on the calling thread, so run heavy
batches in a worker thread when the event loop must stay responsive.

## Command line

`npx thereabouts` runs the same command tree as the Python and native consoles.
See [cli.md](cli.md). The `mcp` command delegates to the Python MCP server, so
install `thereabouts[mcp]` in a Python environment first; set `THEREABOUTS_PYTHON`
to choose the interpreter (default `python3`). See [mcp.md](mcp.md).
