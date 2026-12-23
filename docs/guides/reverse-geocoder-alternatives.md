---
description: Thereabouts compared with reverse_geocoder, geopy with Nominatim and timezonefinder for offline reverse geocoding in Python. Which to use for which job, a feature table, measured results against reverse_geocoder on 120 hand-reviewed points, and when another tool is the better choice.
---

# Thereabouts compared with reverse_geocoder, geopy and timezonefinder

You have a latitude and longitude and want a place name, or you want to turn
text into a place, and you want to do it from Python. This page compares four
tools people reach for: Thereabouts,
[reverse_geocoder](https://github.com/thampiman/reverse-geocoder),
[geopy](https://github.com/geopy/geopy) with Nominatim, and
[timezonefinder](https://github.com/jannikmi/timezonefinder). It is written by
the Thereabouts project, so read it with that in mind. The only measured
comparison is against reverse_geocoder, and the benchmark was written by the
Thereabouts authors. Both points are covered in
[Measured results](#measured-results-against-reverse_geocoder).

## Short answer

- **Coordinates to country, region, city and timezone, offline, with a status
  that says when there is no answer:** Thereabouts. It needs a data download of
  460 MB (2.9 GB unpacked).
- **Coordinates to the nearest GeoNames town, with a small install:**
  reverse_geocoder. It bundles its data and needs numpy and scipy. Its latest release, 1.5.1, is dated
  September 2016 in its README.
- **Street addresses, or a name or address to coordinates:** geopy with a
  geocoding service such as Nominatim. It needs the network. Nominatim's public
  server limits use to 1 request per second and is not meant for bulk work.
- **Only the timezone for a coordinate:** timezonefinder. It does that one job
  and is a much smaller install.

Thereabouts does not do street addresses. If you need them, use geopy or
another address geocoder.

## Feature table

Thereabouts facts come from these docs. Facts about the other tools come from
the sources linked under the table. "Not stated" means the source does not say.

| | Thereabouts | reverse_geocoder | geopy with Nominatim | timezonefinder |
| --- | --- | --- | --- | --- |
| Input | Coordinate, H3 cell, town name, postal code, airport code, UN/LOCODE, phone number, IP address, plate, messy place text | Coordinate | Address or place text (`geocode`); coordinate (`reverse`) | Coordinate |
| Returns | Country, subdivision, city, timezone, with a `status` (`matched`, `ambiguous`, `not_found`, ...) | Nearest town: name, country code, admin1, admin2, its latitude and longitude | Address and coordinates, plus the raw Nominatim record | IANA timezone name |
| Works offline | Yes, after a one-time data install | Yes, data is bundled | No, each lookup is a web request | Yes, data ships as a second package |
| API key or rate limit | None | None | geopy needs no key for Nominatim. The public server allows at most 1 request per second and requires an identifying `user_agent` | None |
| Data source | GeoNames, Overture, timezone-boundary-builder and others | GeoNames cities with population over 1,000 | OpenStreetMap, served by Nominatim | timezone-boundary-builder |
| Data licence | ODbL 1.0 for the dataset, with per-source notices | Not stated for the data. GeoNames data is published as CC BY 4.0 | ODbL, with attribution | ODbL |
| Code licence | MIT (plus LGPL-2.1-or-later for an embedded ISO table) | LGPL | MIT | MIT |
| Install size | Package: not stated here. `core` data pack: 460 MB download, 2.9 GB unpacked | Source archive on PyPI 2.2 MB (bundled data). Needs numpy and scipy | Wheel on PyPI 115 KB | Wheel 157 KB, plus the `timezonefinder-data` wheel 32.9 MB |
| Python versions | 3.11 and later | Not stated on PyPI. README says Python 2 and 3 | 3.8 and later | 3.12 and later |
| Languages | City `name` and `name_en`. Source names keep a language tag | Names as in GeoNames. Language handling not stated | `language=` argument on `geocode` and `reverse` | Not applicable: returns IANA names |
| Also available in | Node.js, command line, MCP server | Python package | Python package | Python package |

Sources:

- Thereabouts: [Home](../index.md) (inputs, pack sizes, licences),
  [Python client](../clients/python.md), [Licences](../licenses.md),
  [Dataset guide](https://github.com/brightertiger/thereabouts/blob/main/docs/dataset/README.md) (data sources and licences).
- reverse_geocoder: [PyPI](https://pypi.org/project/reverse_geocoder/) and the
  [README](https://github.com/thampiman/reverse-geocoder/blob/master/README.md).
  Version 1.5.1 is dated 15 September 2016 in the release notes.
- geopy: [PyPI](https://pypi.org/project/geopy/), the
  [documentation](https://geopy.readthedocs.io/en/stable/) and the
  [Nominatim usage policy](https://operations.osmfoundation.org/policies/nominatim/).
- timezonefinder: [PyPI](https://pypi.org/project/timezonefinder/), the
  [README](https://github.com/jannikmi/timezonefinder#readme) and the
  [`timezonefinder-data` page](https://pypi.org/project/timezonefinder-data/).

The Nominatim policy also says that the public server is not for bulk
geocoding, that results must be cached, and that LLMs that suggest the service
must point to the policy. Read it before you use the public server. You can run
your own Nominatim instead; geopy lets you set the `domain`.

## Measured results against reverse_geocoder

The Thereabouts project ran one benchmark, coordinates to place, against
reverse_geocoder. It did not run one against geopy or timezonefinder. The full
write-up is the preprint
[Where Is This Place?](https://doi.org/10.5281/zenodo.25302722). The counts
below are from `paper/benchmark/results/city_points/results.md` and `metrics.json`
in the repository.

**Who wrote the benchmark.** The Thereabouts authors built the 120 test points to
test the city field of Thereabouts. The set follows Thereabouts' conventions. A big city
is named over its parts, so a point in New Delhi, Westminster, Shinjuku or
Brooklyn expects Delhi, London, Tokyo or New York. Neighbouring towns are kept
apart. Howrah, Noida, Thane, Navi Mumbai, Yokohama and Petaling Jaya are not
their larger neighbours. A tool with a different convention loses points on
those. reverse_geocoder returns the nearest place in its data, which is often a
district, so part of the gap is convention and not error. The preprint says the
same. The authors also had the dev points in hand while writing the city rules,
so the 80 holdout points are the headline.

**What "right city" means.** The returned city name must match the expected
name or one of the accepted alternative names, after removing accents and
combining marks, ignoring case, and collapsing spaces and hyphens. No suffix is
stripped and no area is matched as an enclosing place. "Country right" means the
returned ISO country code equals the expected one. "City wrong" means a city came
back and it did not match. "City none" means no city came back. The protocol
is in `paper/benchmark/protocol.md` and was frozen before any scoring run.

**Setup.** 120 hand-reviewed points in 20 countries: 40 dev and 80 holdout.
Thereabouts 0.3.3 with data release 2026.10, against reverse_geocoder 1.5.1 with
its default data in single-process mode. Neither tool was tuned on the points. Run
on a GitHub Actions runner ([run log](https://github.com/brightertiger/thereabouts/actions/runs/49836253061)).

### Headline: the 80 holdout points

| Tool | Country right | City right | City wrong | City none |
| --- | ---: | ---: | ---: | ---: |
| Thereabouts | 80 of 80 (100.0%) | 78 (97.5%) | 2 | 0 |
| reverse_geocoder | 78 of 80 (97.5%) | 31 (38.8%) | 49 | 0 |

### Other splits and the four groups

All 120 points, and the dev points on their own, are secondary because of how
the set was built. The group rows count all 120 points.

| Set | n | Thereabouts city right | reverse_geocoder city right |
| --- | ---: | ---: | ---: |
| Dev | 40 | 37 (92.5%) | 20 (50.0%) |
| All | 120 | 115 (95.8%) | 51 (42.5%) |
| Large-city group | 60 | 57 (95.0%) | 12 (20.0%) |
| Neighbour group | 24 | 24 (100.0%) | 20 (83.3%) |
| Town group | 18 | 18 (100.0%) | 17 (94.4%) |
| Rural group | 18 | 16 (88.9%) | 2 (11.1%) |

Country right over all 120 points: Thereabouts 120, reverse_geocoder 118. The
two reverse_geocoder country misses are both in the rural group (16 of 18 right
there).

reverse_geocoder is close on the towns (17 of 18) and neighbours (20 of 24).
Its large-city score is mostly the convention difference above, for example a
district name returned for a point inside a big city. A few of its large-city
answers are separate municipalities and are wrong under any convention, such as
Noida for a Delhi point. On the rural group the preprint's explanation is that
villages likely fall below the population floor of its data.

### The five places Thereabouts got wrong

| Point | Group | Split | Expected | Thereabouts returned |
| --- | --- | --- | --- | --- |
| dhaka-06 | large-city | dev | Dhaka | Tongi |
| istanbul-05 | large-city | holdout | Istanbul | Bahçeköy |
| tianjin-06 | large-city | dev | Tianjin | Baoyuan |
| ogimachi-01 | rural | holdout | Ogimachi | Shirakawa |
| nieu-bethesda-01 | rural | dev | Nieu-Bethesda | Kwa Noheleni |

Three are at the edge of large cities and two are rural points where it named a
neighbouring or containing settlement. reverse_geocoder gives the same answer
(Tongi) for the Dhaka point.

### Speed

One lookup at a time, after loading and one warm-up pass, over the 120 points:

| Tool | Version | Median | 99th percentile |
| --- | --- | ---: | ---: |
| Thereabouts | 0.3.3 | 0.0191 ms | 0.0359 ms |
| reverse_geocoder | 1.5.1 | 0.0295 ms | 0.0503 ms |

These describe one runner (AMD EPYC 7763, Python 3.12.16, Linux) and are not a
statement about other machines. Start-up time, memory use and batch throughput
were not measured here.

## What was not measured

Nothing on this page says geopy, Nominatim or timezonefinder is more or less
accurate or faster than Thereabouts. Those tools were not measured in the
benchmark. The table above states only what their own documentation says.

## When another tool is the better choice

- **You need street addresses, house numbers or a name or address turned into
  coordinates.** Use geopy with a geocoding service. Thereabouts finds towns and
  cities, and a street address or finer comes back as `unsupported_granularity`.
- **You want the smallest install.** reverse_geocoder is a 2.2 MB source
  archive with its data inside, and timezonefinder is about 33 MB in total.
  Thereabouts needs a 460 MB download for reverse lookups.
- **You only need the timezone.** timezonefinder does that one job and is much
  smaller than the `core` pack. Thereabouts returns a timezone too, as part of a
  larger answer; a standalone `timezone` pack (2.6 MB to download,
  18.9 MB unpacked) is in data release 2026.10 (added 2026-12-23) and needs a
  client newer than 0.3.3.
- **You want the nearest populated place as a district-level name.** For a point
  inside a big city, reverse_geocoder returns a nearby district or town, which
  may be what you want. Thereabouts names the containing city.
- **You need results that follow another provider's data.** geopy supports many
  geocoders, and its answers follow the data of the one you pick.
- **You are on Python older than 3.11.** Thereabouts needs 3.11 or later.
  geopy supports 3.8 and later, and the reverse_geocoder README says Python 2 and 3.
- **You need the newest map data on every call.** Thereabouts data changes only
  with a new data release, and you install it yourself. The current one, 2026.10,
  was published on 11 October 2026; there is no fixed schedule.

## The same lookup in each tool

Each snippet is the tool's own documented example, so the points differ. The
Thereabouts snippet is from the [Python guide](offline-reverse-geocoding-python.md).

Thereabouts:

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

reverse_geocoder, from its
[README](https://github.com/thampiman/reverse-geocoder/blob/master/README.md):

~~~python
import reverse_geocoder as rg

coordinates = (51.5214588,-0.1729636),(9.936033, 76.259952),(37.38605,-122.08385)
results = rg.search(coordinates)   # a list of dicts: name, cc, admin1, admin2, lat, lon
~~~

geopy with Nominatim, from the geopy
[README](https://pypi.org/project/geopy/):

~~~python
from geopy.geocoders import Nominatim

geolocator = Nominatim(user_agent="specify_your_app_name_here")
location = geolocator.reverse("52.509669, 13.376294")
print(location.address)
~~~

timezonefinder, from its
[README](https://github.com/jannikmi/timezonefinder#readme):

~~~python
from timezonefinder import timezone_at

tz = timezone_at(lng=13.358, lat=52.5061)  # 'Europe/Berlin'
~~~

Next: [offline reverse geocoding in Python](offline-reverse-geocoding-python.md),
[the timezone from coordinates guide](timezone-from-coordinates-offline.md), and
[installing data](../clients/data-install.md).
