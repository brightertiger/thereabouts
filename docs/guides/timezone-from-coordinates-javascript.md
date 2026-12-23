---
description: Get the IANA timezone for a latitude and longitude in JavaScript and Node.js, offline with no API key, and turn it into a local time with the built-in Intl API.
---

# Get a timezone from coordinates in JavaScript, offline

You have a latitude and longitude and need the IANA timezone name, such as `Europe/Paris`. Thereabouts looks it up in your Node.js process against data you install once, so there is no API key, no quota and no network call. This page gets the timezone for one point and for a list of points, then a local time. For Python, see [timezone from coordinates in Python](timezone-from-coordinates-offline.md).

## Install

Node 22 or later (tested on 22, 24 and 26), ESM only.

~~~sh
npm install thereabouts
npx thereabouts data install core
~~~

Timezones come with the `core` pack: 460 MB to download and 2.9 GB unpacked in release 2026.10. See [installing data](../clients/data-install.md).

## The script

Save this as `timezone_guide.mjs`. It is the file [`examples/node/timezone_guide.mjs`](https://github.com/brightertiger/thereabouts/blob/main/examples/node/timezone_guide.mjs).

~~~js
// Timezone from coordinates in JavaScript, offline, then a local time.
//
// Needs the core pack:  npx thereabouts data install core
// Run:                  node examples/node/timezone_guide.mjs
import { Geocoder } from "thereabouts";

const sites = [
  { site: "Paris", lat: 48.8566, lon: 2.3522 },
  { site: "Singapore", lat: 1.3521, lon: 103.8198 },
  { site: "Mumbai", lat: 18.922, lon: 72.8347 },
  { site: "Open sea", lat: 19.0, lon: 72.6 },
];

const geo = await Geocoder.open();
try {
  // One point.
  const r = await geo.reverse({ lat: 48.8566, lon: 2.3522 });
  console.log(r.status, r.timezone);

  // Many points, results in input order.
  const zones = [];
  for await (const result of geo.reverseMany(sites)) {
    zones.push({ site: sites[zones.length].site, status: result.status, timezone: result.timezone });
  }
  console.table(zones);

  // Local time with the built-in Intl API. No Thereabouts call, no network.
  const moment = new Date("2026-07-01T12:00:00Z");
  for (const { timezone } of zones) {
    if (!timezone) continue;
    const local = new Intl.DateTimeFormat("en-GB", {
      timeZone: timezone,
      dateStyle: "short",
      timeStyle: "long",
    }).format(moment);
    console.log(timezone, local);
  }
} finally {
  await geo.close();
}
~~~

`result.timezone` is an IANA timezone name, or `null` when the lookup has no timezone for the point. Check `result.status` first. A point in open water comes back as `not_found`. `reverseMany` keeps input order, so the results line up with your list. Open the `Geocoder` once for the whole list.

## Output

~~~text
matched Europe/Paris
┌─────────┬─────────────┬─────────────┬──────────────────┐
│ (index) │ site        │ status      │ timezone         │
├─────────┼─────────────┼─────────────┼──────────────────┤
│ 0       │ 'Paris'     │ 'matched'   │ 'Europe/Paris'   │
│ 1       │ 'Singapore' │ 'matched'   │ 'Asia/Singapore' │
│ 2       │ 'Mumbai'    │ 'matched'   │ 'Asia/Kolkata'   │
│ 3       │ 'Open sea'  │ 'not_found' │ null             │
└─────────┴─────────────┴─────────────┴──────────────────┘
Europe/Paris 01/07/2026, 14:00:00 CEST
Asia/Singapore 01/07/2026, 20:00:00 GMT+8
Asia/Kolkata 01/07/2026, 17:30:00 GMT+5:30
~~~

## Turn the timezone into a local time

`Intl.DateTimeFormat` with a `timeZone` option does the conversion. It needs no Thereabouts call and no network. The offset depends on the date, because of daylight saving time, so always convert a real timestamp instead of storing a fixed offset for a place.

## Points at sea, or only the timezone

`timezone` returns the timezone and nothing else. With the small `timezone` pack
(`npx thereabouts data install timezone`) it also answers in open water, and you do not
need `core`. The pack is 2.6 MB to download and 18.9 MB unpacked. It is in data
release 2026.10 (added 2026-12-23) and needs a client newer than 0.3.3. Without the pack,
the same call answers on land from `core`; at sea it returns `not_found` with a `hint`
that names the pack.

~~~js
const t = await geo.timezone({ lat: 0.0, lon: -30.0 });
console.log(t.status, t.timezone);
~~~

With the `timezone` pack this prints:

~~~text
matched Etc/GMT+2
~~~

Zones at sea are nautical, and their sign is inverted by convention: `Etc/GMT+2` is
two hours *behind* UTC. `Intl` converts these names like any other. See [timezone](../clients/node.md#timezone).

## How exact is it

- Read `result.match` and `result.distance_band`. `contained` is inside a boundary; `nearest` and `nearest_distant` are approximate. See [results](../clients/node.md#results).
- Where timezones overlap, as in a disputed area, `result.timezone` is `null` and `result.timezones` lists the options.
- Data is stored in cells of about 0.7 km², so within about 1 km of a timezone
  border the answer can be the neighbouring timezone.

## Limits

The lookup returns one timezone name for a point in the installed release. It does not return historic offsets or past rule changes; the timezone database that ships with Node (through `Intl`) holds the rules for a given date. If you only have a place name, not coordinates, geocode it first with `geo.geocode`, which finds towns and cities, not street addresses.

## Links

- [Node client reference](../clients/node.md)
- [`thereabouts` on npm](https://www.npmjs.com/package/thereabouts)
- [Offline reverse geocoding in Node.js](offline-reverse-geocoding-nodejs.md)
