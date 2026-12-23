# Changelog

## Unreleased

- New `timezone` lookup in Python, Node, the CLI and MCP, and an optional standalone
  `timezone` pack that also covers open water. Without the pack the lookup answers on
  land from `core`. The pack is in data release 2026.10
  (added 2026-12-23) and needs a client newer than 0.3.3.
- `reverse` and `from_h3` return `timezones`, every zone at the point, without
  `evidence`. CSV output of a single `reverse` or `h3` lookup gains a `timezones` column
  at the end of the row, or before `evidence` with `--evidence`, so `evidence` moves one
  place right. Batches of those two verbs gain `thereabouts_timezones` in
  the same place.
- Installs show progress, resume dropped downloads, and fall back to the public URL when
  a token is refused.
- `data update` upgrades every installed family; `data prune` frees old versions and
  partial downloads; `info` shows the data's age. `data update --check` reports download
  and disk size, says when a newer release lacks an installed family, and exits 10 with
  `--exit-code` when a newer release can be installed.
- Fix: `nearest` with a coordinate that is not finite returns `invalid_input` (exit 2),
  not a data error (exit 4).
- Fix: when a server ignores a resume request and sends the whole file, the download
  starts again from zero instead of failing.
- Changed: after the last retry, HTTP 5xx, 408 and 429 during an install exit 2, not 4.
- Docs: an accuracy and speed page for `geocode` and `plate`, generated from frozen test
  sets by a repeatable workflow.
- Postal, airport, LOCODE, phone and IP matches and candidates carry `record`, the thing
  the code names (for an airport: its name, type, municipality and codes). `evidence` is
  unchanged.
- `postal` works without a country and takes `limit`. A missing country is no longer
  `invalid_input`: one hit is `matched`, several are `ambiguous` with candidates.
- Opening `core` no longer loads the city-name index; the first `geocode` or
  `standardize` does.
- CLI: every lookup verb except `standardize` reads CSV or NDJSON files, with column flags
  for the main input and its context. `reverse`, `nearest` and `timezone` take the
  file as their value (`nearest FILE --kind airport`); the others take `--input FILE`. `--lat-col` and
  `--lon-col` also name NDJSON keys. In Node, a batch row that is not valid UTF-8 now
  fails alone.
- MCP: `info` reports installed packs and the data version; `lookup_many` looks up to
  100 items in one call. `scheme` and `prefer` list their allowed values and accept
  any letter case; other values now fail the argument check instead of returning
  `invalid_input`.
- Python: `reverse_table` returns a PyArrow table with real nulls (`thereabouts[arrow]`).
- Missing-data errors in the libraries now say what is missing and how to install it.
  Python's `DataNotInstalledError` has a `family` attribute, and the Node command line
  suggests `npx thereabouts data install <pack>`.
- NumPy 2.4 and later are supported (`numpy>=2.0,<3`), and the `mcp` extra accepts MCP
  2.2 and later 2.x. CI tests the clients against the newest of both.
- Quick starts install every pack they call.
- Docs: the dataset guide covers the world release, with download links; the column
  API's `-1` code for a missing string is documented.

## 0.3.3 — 2026-12-16

- Fix: the npm package now declares `engines.node` as `>=22` (it was `^22 || ^24`). On any
  other Node version, such as 23 or 26, `npm install thereabouts` previously fell back to
  the 0.0.1 placeholder; it now installs the current release. Node 26 is added to the CI
  test matrix.

## 0.3.2 — 2026-12-16

- The MCP server now starts without data installed: clients and MCP directories
  can connect and list its tools, and each tool that needs data reports the
  install command (`thereabouts data install core`) as a `data_not_installed`
  error. Data installed while the server runs is used without a restart.

## 0.3.1 — 2026-12-15

- Package metadata only: clearer summaries on PyPI and npm, MCP registry entry.
  No code or data changes.

## 0.3.0 — 2026-12-15

- New `nearest` lookup in the Python and Node clients, the command line and the
  MCP server: a latitude and longitude in, the k nearest airports, cities or
  postal codes out, each with a straight-line (great-circle) distance in
  kilometres. Options: `k` (1 to 50, default 3), `max_km`, `country`,
  `airport_types` (default large and medium airports) and `min_population`
  (default 100,000). The answer is exact and the same in every client. See
  [find the nearest airport, city or postal code](guides/nearest-airport-city-postal-code.md).
- New data pack `nearest`, built from the published 2026.10 `airports`,
  `canonical_cities` and `postal_codes` tables. It needs no other pack:
  `thereabouts data install nearest`.
- `reverse` is unchanged and still never picks a nearest city.
- Not included: travel time or road distance, seaports and other layers,
  starting from a code in one call (chain `postal` or `airport` with
  `nearest`), CSV batch input, and an airport scheduled-service flag (the
  dataset does not carry it).

## 0.2.1 — 2026-12-15

- The PyPI page now carries project links (documentation, repository, issues,
  changelog) and keywords. The npm package has keywords too.
- Documentation: a new guide, "Offline reverse geocoding in Python", and search
  and sharing metadata on the docs site.
- No code changes.
- Client version 0.2.1. The data release is unchanged (2026.10).

## 0.2.0 — 2026-12-04

- New `standardize` in the Python and Node clients, the command line and the MCP
  server. It turns messy location text, a coordinate pair, an H3 cell or
  structured parts into one record: country with ISO 3166-1 codes, subdivision
  with its ISO 3166-2 code, city, H3 cell and timezone. See
  [standardize](clients/standardize.md).
- The rules now live in the Rust core, so all four surfaces give the same
  answers. Python no longer needs `pycountry` or `h3`, and the `standardize`
  extra is gone: `pip install thereabouts` is enough.
- The address parser stays optional: `pip install "thereabouts[repostal]"` or
  `npm install repostal`. With `parser="auto"` the first use downloads the 82 MB
  default model once. The MCP tool never downloads a model.
- Node adds `geo.standardize(text, options)` and `geo.standardizeMany(texts, options)`;
  the command line adds `thereabouts standardize TEXT`; the MCP server adds a
  read-only `standardize` tool.
- The Python wheel grows by about 4 % (7.7 MB to 7.9 MB). Linking a parser's
  parts to places takes about 0.5 ms per query.
- Limits: text and each part may hold 256 characters, a parser 64 parts; longer
  input gives an `invalid_input` record in place, so batches keep their length.
  A parser function that returns the wrong shape or too much is an error.
- `parser="auto"` reports a repostal that is installed but cannot load
  (`RuntimeError` in Python, `parser_unavailable` in Node, exit code 2 on the
  command line) instead of going parser-free.
- One new rule: a city name the index lacks, next to a postcode, makes the
  postcode's city a candidate, so the answer is `ambiguous`. On a fresh set (G)
  about 0.8 % of answers with the parser are wrong; without a parser it is
  1.5 %, so the parser is recommended. See [standardize](clients/standardize.md).
- Licence: the code is MIT; the embedded ISO 3166 table is LGPL-2.1-or-later
  data from Debian iso-codes, and the packages ship its licence text.
- The repostal extra and the Node peer dependency need repostal 0.2.0 or later.
- Client version 0.2.0. The data release is unchanged (2026.10).

## Dataset 2026.10 — 2026-10-11

- `cells.block` holds each row's resolution-3 block as lowercase hex. It is
  constant per Parquet row group, so `WHERE block = ?` reads one row group in
  DuckDB and PyArrow; key statistics alone admit almost every row group.
- New `blocks` table: every covered block with its cells file, row group, row
  count and resolution-8 reference cells, including blocks without cells.
- Declared and enforced keys: `(source, source_id)` on airports, postal_codes,
  ip_ranges, trade_locations, phone_metadata, phone_prefixes, timezone_cells and
  zone_tables; `country_code` on countries; `code` on subdivisions. Assembly
  refuses a repeated key, and every relationship references a declared key.
- `countries.region_code` is documented as the UN M49 region code it holds.
- The committed dataset README documents every table.
- Planned for the next major schema, breaking: one H3 key per table (hex `h3` or
  signed `int64`, never `uint64`); per-row `provenance` split into a `sources`
  table and `<table>_evidence` tables; cells `group=` directories renamed or
  replaced by files sorted by `block`.

## 0.1.0 — 2026-10-11

- One Rust core owns format 2.2, results, reverse and all forward lookups.
- Python abi3 bindings and Node ESM/WASM expose the same result semantics.
- Explicit CLI verbs, streaming batch input, four output formats and shared stores.
- Resumable explicit installation, checksums, catalogue pins and atomic activation.
- Dictionary-coded, compressed forward blocks; shared core catalogue; lazy evidence.
- Grouped and legacy cell-layout inputs; real pipeline writer integration and
  deterministic installable release archives.
- Retired the v1 runtime, Python binary reader, Cython extension and hand-written
  Node reader. Old binary packs require rebuilding; they are not silently converted.
- Ambiguity keeps agreed flat fields. Reverse reports distance bands.
- Generated data dictionary (tables, joins, enumerations, tools, result fields),
  served by the MCP server, plus an executable agent skill in skills/thereabouts.
- Added wheel, sdist, npm and synthetic pipeline workflows. Publication is gated
  by an explicit manual run on a matching tag and release-environment approval.

The owner publishes 0.1.0 to supersede the PyPI/npm 0.0.1 placeholders.
No registry release has been made by this work. Code licensing and public release
endpoint remain owner decisions; the real names and plate-table gaps are recorded
in docs/clients/status.md.
