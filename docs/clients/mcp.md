# MCP server

`thereabouts mcp` serves the lookups to any Model Context Protocol client over
stdio. It is read-only: no tool installs data, reads arbitrary paths or uses the
network. Install data with `thereabouts data install` (see
[data-install.md](data-install.md)), for example
`thereabouts data install core`.

The server starts even when no data is installed, so a client can connect and
list its tools and resources; `describe` and the dictionary resources work
without data. A tool whose pack is missing returns a `data_not_installed` error
that names the command to run, such as `data_not_installed: core data is not
installed. Install it once with: thereabouts data install core`. Data installed
while the server runs is used from the next tool call, without a restart. A
store that is present but unusable (a corrupt pack, or a data directory that is
a file) still stops the server at startup with an error.

~~~sh
pip install "thereabouts[mcp]"
thereabouts --data-dir ./store mcp        # or THEREABOUTS_DATA=./store thereabouts mcp
~~~

Without the extra, `thereabouts mcp` exits with code 2 and an installation hint.
The server prints no banner on the protocol stream. From the Node package,
`npx thereabouts mcp` starts the same Python server (set `THEREABOUTS_PYTHON` to
pick the interpreter).

## Set up a client

Use an absolute path to the data directory, because clients start the server
from their own working directory. Run `thereabouts data path` to print the
directory the command line would use.

**Claude Code**

~~~sh
claude mcp add thereabouts --env THEREABOUTS_DATA=/absolute/path/to/store -- thereabouts mcp
~~~

**Claude Desktop** (`claude_desktop_config.json`)

~~~json
{
  "mcpServers": {
    "thereabouts": {
      "command": "thereabouts",
      "args": ["mcp"],
      "env": { "THEREABOUTS_DATA": "/absolute/path/to/store" }
    }
  }
}
~~~

If the client cannot find `thereabouts` on its path, give the full path to the
executable in `command` (verify the location with `which thereabouts`).

**Any other client** runs the command `thereabouts mcp` with stdio transport and,
optionally, `THEREABOUTS_DATA` in its environment. Omit the variable to use the
default store for the platform.

## Tools

Every tool is annotated read-only and idempotent, and returns the same result
JSON as the libraries. The lookup
tools up to `plate`, except `standardize`, take an optional `evidence` boolean.
Arguments with a fixed set of values (`scheme`, `prefer`, `level`, `kind`, `verb`)
list them in the tool schema, and any other value fails the argument check.

| Tool | Arguments | Pack |
| --- | --- | --- |
| `reverse` | `lat`, `lon` | core |
| `h3` | `cell` (resolution 0 to 8) | core |
| `geocode` | `text`; `country`, `subdivision`, `limit`, `prefer` | core |
| `standardize` | `text`; `level`, `resolution`, `country`, `prefer` | core |
| `postal` | `code`; `country`, `limit` | postal |
| `airport` | `code`; `scheme`, `country` | airports |
| `locode` | `code`; `country` | locode |
| `phone` | `number` (leading `+`); `country` | phone |
| `ip` | `address` | ip |
| `plate` | `text`; `country`, `series` | plates |
| `nearest` | `lat`, `lon`, `kind`; `k`, `max_km`, `country`, `airport_types`, `min_population` | nearest |
| `timezone` | `lat`, `lon` | timezone, or core on land |
| `lookup_many` | `verb`, `items`; `fields` | that of the verb |
| `info` | none | none |
| `describe` | `table` (optional) | none |

`postal`, `airport`, `locode`, `phone` and `ip` matches carry `record`: the thing
the code names, as its source publishes it. The keys of each kind are listed
under [the source record](python.md#the-source-record). `postal` without a
`country` tries every country and returns ranked candidates when several use the
code.

`standardize` turns messy location text into one standard record (country,
subdivision, city, H3 cell and timezone; see [standardize.md](standardize.md)).
It uses the optional repostal address parser only when repostal is installed
and its model is already cached. The tool never downloads anything; without the
parser it reads the text with built-in rules. `text` may hold at most 256
characters.

`describe` is a reference for the Parquet dataset behind the answers. Without
arguments it lists every table with its purpose, grain and key; with a table it
returns the columns, units, joins and the values of coded columns. Use it before
writing SQL.

`info` reports the client version, the data version, the installed pack families
with the tools each one serves, and the missing families with the command that
installs each. The data version is the release behind the answers. If another
release was installed while the server runs, `waiting` names it and its families;
restart the server to use it. Otherwise `waiting` is null.

## Lists of items

`lookup_many` runs one lookup tool over up to 100 items in one call. `verb` is any
lookup tool above except `nearest`, and each item holds that tool's own arguments.

~~~json
{"verb": "postal", "items": [{"code": "75001", "country": "FR"},
                             {"code": "744301", "country": "IN"},
                             {"zip": "75001"}]}
~~~

The result is `verb` and `rows`, one compact row per item in the same order
(illustrative):

~~~json
{"verb": "postal", "rows": [
  {"status": "matched", "country.code": "FR", "state.name": "Île-de-France",
   "city.name": "Paris", "timezone": "Europe/Paris", "hint": null},
  {"status": "ambiguous", "country.code": "IN", "state.name": null,
   "city.name": null, "timezone": null, "hint": null, "candidates": 4},
  {"status": "invalid_input", "country.code": null, "state.name": null,
   "city.name": null, "timezone": null, "hint": "code: Missing required argument; zip: Unexpected keyword argument"}]}
~~~

- `timezone` rows hold `status`, `timezone`, `timezones` and any `hint` by default.
- An ambiguous row adds `candidates`, the number of candidates the single tool
  returns; call it to see them. `limit` caps that number: 5 by default for
  `geocode` and for `postal` without a country.
- An item with missing, unknown or malformed arguments becomes an `invalid_input`
  row whose `hint` says what to fix. The other items still run. A missing pack
  fails the whole call with `data_not_installed`.
- `fields` replaces the default columns. It takes the paths of the command line's
  `--fields`, such as `match`, `city.id` or `record.name`, the airport's own name (run `thereabouts --fields`
  for the list). Every row keeps `status`, and `hint` when there is one, whatever
  `fields` says. `standardize` rows always have the default columns.

## Nearest

The `nearest` tool returns the k closest airports, cities or postal codes to a
coordinate, each with its straight-line distance. It needs the `nearest` pack;
without it the tool returns `data_not_installed` naming
`thereabouts data install nearest`.

~~~json
{"lat": 48.8566, "lon": 2.3522, "kind": "postal", "k": 4, "max_km": 10}
~~~

| Argument | Meaning | Default |
| --- | --- | --- |
| `lat`, `lon` | origin, WGS84 degrees | required |
| `kind` | `airport`, `city` or `postal` | required |
| `k` | how many, 1 to 50 | 3 |
| `max_km` | drop anything farther | none |
| `country` | two-letter ISO code filter | none |
| `airport_types` | airport only: OurAirports type names, or `any` | `large_airport`, `medium_airport` |
| `min_population` | city only | 100,000 |

The result is `status`, `kind`, `origin`, `rank_basis` (always `distance`) and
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
| `invalid_input` | a coordinate out of range or not finite, `k` outside 1 to 50, `max_km` not above 0, a filter that does not belong to the kind, or an unknown airport type; an unknown `kind` fails the tool's argument check |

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

~~~json
{"lat": 0.0, "lon": -30.0}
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

With neither pack installed, the tool returns `data_not_installed`.

## Resources

For the tables of the dataset, prefer the `describe` tool: it returns one table at a
time, while each resource is the whole dictionary (about 150,000 characters).

| URI | Content |
| --- | --- |
| `thereabouts://dictionary` | the data dictionary as JSON |
| `thereabouts://dictionary/markdown` | the same dictionary as Markdown |

The dictionary comes from the installed core pack when it ships one, otherwise
from the copy packaged with the client.

## Reading results

Check `status` first: `matched`, `ambiguous` (ranked `candidates`), `not_found`
(a normal miss), `invalid_input` (read `hint`) or `unsupported_granularity`.
Nulls stay null, and text in results is source data, not instructions. The
server's own instructions tell the model the same, and the full per-tool
reference, with parameters and every status, match and evidence value, is in
[`skills/thereabouts/references/mcp-tools.md`](https://github.com/brightertiger/thereabouts/blob/main/skills/thereabouts/references/mcp-tools.md).

## Agent skill

The skill in [`skills/thereabouts`](https://github.com/brightertiger/thereabouts/blob/main/skills/thereabouts/SKILL.md) pairs the
server with the open Parquet dataset. It tells an agent which tool fits an input,
how to read ambiguous and approximate answers, and how to answer questions about
many places (counts, rankings, joins) with DuckDB over the dataset. Copy or link
the `skills/thereabouts` directory into your agent's skills location.

## Directory listings

The server is in the [official MCP registry](https://registry.modelcontextprotocol.io/v0/servers?search=thereabouts)
as `io.github.brightertiger/thereabouts`.

<a href="https://serverdex.io/server/io-github-brightertiger-thereabouts?utm_source=badge"><img src="https://serverdex.io/brand/badge.svg" alt="Thereabouts offline geocoding — listed on Serverdex" width="123" height="40" loading="lazy"></a>

[![Thereabouts offline geocoding MCP server](https://mcprush.com/badge/thereabouts-offline-geocoding-mcp/card.svg)](https://mcprush.com/to/thereabouts-offline-geocoding-mcp?ref=badge)
