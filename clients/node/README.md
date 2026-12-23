# Thereabouts for Node

Thereabouts is an offline geocoding library for Node.js: reverse geocoding,
timezone, postal code and IP address lookup with no API key. The data packs are
downloaded once; after that, these lookups make no network call. It also has an
MCP server for offline geocoding, which runs on the Python package:
`npx thereabouts mcp` starts it once `thereabouts[mcp]` is installed.

Use it when you want to:

- reverse geocode coordinates offline in Node.js, with no API key
- get the timezone and city for a latitude and longitude with no network call
- look up the country and city for a postal code or an IP address offline
- give an agent offline geocoding through an MCP server

It returns country, subdivision, city and timezone for coordinates, H3 cells,
town names, postal codes, airports, UN/LOCODEs, phone numbers, IP addresses and
vehicle plates, as far as the source data goes, from one Rust core compiled to
WebAssembly. Node 22 or later (tested on 22, 24 and 26), ESM, with TypeScript
declarations. No compiler is needed to install. No geographic data is bundled,
and lookups never download data. The code is MIT licensed; the embedded ISO 3166 table is LGPL-2.1-or-later data from Debian iso-codes.

~~~sh
npm install thereabouts
npx thereabouts data install core postal airports locode phone ip plates nearest
~~~

~~~js
import { Geocoder } from "thereabouts";

const geo = await Geocoder.open();
try {
  console.log(await geo.reverse({ lat: 48.8566, lon: 2.3522 }));
  console.log(await geo.geocode("Paris", { country: "FR", limit: 5 }));
  console.log(await geo.postal("75001", { country: "FR" }));
  console.log(await geo.airport("CDG", { scheme: "iata" }));
  console.log(await geo.locode("FRPAR"));
  console.log(await geo.phone("+33 1 2345 6789"));
  console.log(await geo.ip("8.8.8.8"));
  console.log(await geo.plate("AB-123-CD", { country: "FR" }));
  console.log(await geo.standardize("12 MG Road, Indiranagar, Bengaluru, Karnataka 560038"));
  console.log(await geo.nearest({ lat: 48.8566, lon: 2.3522, kind: "airport" }));
  for await (const result of geo.reverseMany([{ lat: 48.8566, lon: 2.3522 }])) {
    console.log(result.city?.name);
  }
} finally {
  await geo.close();
}
~~~

Each lookup needs only its own pack, so install the ones you use: core answers
reverse, geocode and standardize.

standardize turns messy place text, a coordinate pair or an H3 cell into one record
with ISO-coded country, subdivision and city, an H3 cell and a timezone. The
address parser is optional: npm install repostal adds it, and its first use
downloads an 82 MB model once; parser: null never imports it. See the
[standardize guide](https://github.com/brightertiger/thereabouts/blob/main/docs/clients/standardize.md).

nearest({lat, lon, kind, k, maxKm, country, airportTypes, minPopulation}) returns
the k (default 3, at most 50) nearest airports, cities or postal codes to a
coordinate, each with its straight-line distance_km, from the standalone
nearest pack (npx thereabouts data install nearest). Its result is its own
object: status, kind, origin, rank_basis and items, nearest first. Postal codes
that share one point are one item: code is the primary, codes_at_point counts
them and other_codes lists up to 9 more. See the
[Node guide](https://github.com/brightertiger/thereabouts/blob/main/docs/clients/node.md#nearest).

timezone({lat, lon}) returns the IANA timezone at a coordinate: status, timezone,
timezones, origin and sometimes hint. The standalone timezone pack covers land and
sea; without it the core pack answers on land, and at sea the status is not_found
with a hint that names the pack. See the
[Node guide](https://github.com/brightertiger/thereabouts/blob/main/docs/clients/node.md#timezone).

fromH3(cell, {evidence}) resolves stored ancestors at resolutions zero through
eight. geocode finds towns and cities; street addresses are unsupported.
Its options are country, subdivision, limit, prefer ("population"), scope
("cities") and evidence. Airport also accepts country for local codes; LOCODE
and phone accept country; plate accepts country and series. All verbs accept
evidence. Reverse takes a named coordinate object; bare coordinate pairs are
rejected. Invalid query values return invalid_input; corrupt or incompatible
packs raise coded error classes. Missing data names the exact install command.

Results are deeply frozen, detached snake_case JSON objects. Ambiguity retains
only the flat fields shared by every candidate, plus ranked candidates.
structuredClone(result) makes a mutable copy. Results survive close();
queries and suspended iterators fail after close. reverseMany accepts sync
or async iterables, preserving order with one result at a time. reverse at
module level lazily opens the default store. Scalar methods return promises;
the WASM host uses synchronous positioned reads, so heavy work should run in
a Node worker when event-loop isolation is needed.

Geocoder.open({pack: "/one/pack"}) selects a standalone family.
Geocoder.open({packs: {core: "/core", postal: "/postal"}}) attaches explicit
families from one dataset. Forward packs with a matching core gain city detail
and time zones; standalone forward packs retain their own source fields and
have null city/timezone detail. Catalogue pins are checked before enrichment.
verify: true checks full checksums and structures. Normal open checks
manifests, inventory and sizes. Keep pack files immutable.

## Commands and data

~~~sh
npx thereabouts --data-dir ./store data install core postal
npx thereabouts --data-dir ./store reverse --lat 48.8566 --lon 2.3522 --json
npx thereabouts --data-dir ./store reverse points.csv --csv
npx thereabouts --data-dir ./store postal --input codes.csv --country-col country --csv
npx thereabouts --data-dir ./store nearest --lat 48.8566 --lon 2.3522 --kind city -k 1
npx thereabouts --data-dir ./store data verify --full
~~~

The command grammar is specified in the repository's [cli.md](https://github.com/brightertiger/thereabouts/blob/main/docs/clients/cli.md);
the wire format is specified in [pack-format.md](https://github.com/brightertiger/thereabouts/blob/main/docs/dataset/pack-format.md). There is no separate JavaScript decoder.
Table/JSON/NDJSON/CSV rendering, field projection, streaming batch parsing and
lookup exit status come from the shared Rust CLI module. JavaScript hosts the
shared command grammar and owns process IO. mcp delegates to the optional installed Python
MCP host (THEREABOUTS_PYTHON overrides the default python3 executable).

The store is shared with Python/native: packs/<family>/<dataset-version>
and active.json, with old family pointers still discoverable. Discovery uses
dataDir, THEREABOUTS_DATA, then the platform user-data directory. The default
release is the project's public GitHub releases (no token needed;
THEREABOUTS_RELEASE_TOKEN or GITHUB_TOKEN only serve a private copy), and
--from or THEREABOUTS_RELEASE_URL selects another source. `data install dataset` restores
the Parquet dataset under dataset/<version>/.
Install uses Node fetch, exact Range resume, sha256, strict ustar extraction,
WASM pack verification and atomic activation. An interrupted transfer resumes
on the next explicit install. Redirects cannot downgrade from HTTPS, and the
token goes only to the GitHub API origin, never across a redirect. The only
runtime npm dependency is undici for environment proxy support; there are no
native add-ons or platform packages.

Native and Node installs share an exclusively created `.lock` file in the store.
The lease records PID, creation time and a unique token. Live contention exits
2 with “another install is running”; dead owners are recovered automatically,
with a short grace period for incomplete records. A live PID never expires by
age. If the OS reuses a dead installer's PID, its stale lease can therefore
block installation: inspect `.lock`, confirm the named process is unrelated and
that no install is running, then remove `<data-dir>/.lock` and retry. Never
remove a live installer's lease. No coordination socket is used.

## More

[Node guide](https://github.com/brightertiger/thereabouts/blob/main/docs/clients/node.md), [installing data](https://github.com/brightertiger/thereabouts/blob/main/docs/clients/data-install.md),
[command line](https://github.com/brightertiger/thereabouts/blob/main/docs/clients/cli.md), [MCP server](https://github.com/brightertiger/thereabouts/blob/main/docs/clients/mcp.md) and
[contributing](https://github.com/brightertiger/thereabouts/blob/main/.github/CONTRIBUTING.md).
