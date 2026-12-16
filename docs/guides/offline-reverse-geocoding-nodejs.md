---
description: Turn latitude and longitude into country, region, city and timezone in Node.js with no network call or API key, one point at a time or in batches.
---

# Offline reverse geocoding in Node.js

Reverse geocoding turns a coordinate into a place. With Thereabouts the lookup runs in your process against data you install once, so it needs no network call and no API key. This guide takes a latitude and longitude to country, region, city and timezone in Node.js, first for one point and then for many. For Python, see [offline reverse geocoding in Python](offline-reverse-geocoding-python.md).

## Install

Node 22 or later (tested on 22, 24 and 26), ESM only.

~~~sh
npm install thereabouts
npx thereabouts data install core
~~~

The library bundles no data. The `core` pack is the one reverse lookups use: 460 MB to download and 2.9 GB unpacked in release 2026.10. After the install, no lookup downloads anything. See [installing data](../clients/data-install.md) for sources, versions and the store location.

## The script

Save this as `reverse_geocode_guide.mjs`. It is the file [`examples/node/reverse_geocode_guide.mjs`](https://github.com/brightertiger/thereabouts/blob/main/examples/node/reverse_geocode_guide.mjs).

~~~js
// Offline reverse geocoding in Node.js: one point, then a batch with messy rows.
//
// Needs the core pack:  npx thereabouts data install core
// Run:                  node examples/node/reverse_geocode_guide.mjs
import { Geocoder } from "thereabouts";

const place = (r) => ({
  status: r.status,
  country: r.country?.code ?? null,
  state: r.state?.name ?? null,
  city: r.city?.name ?? null,
});

const geo = await Geocoder.open();
try {
  // One point.
  const one = await geo.reverse({ lat: 48.8566, lon: 2.3522 });
  console.log("one point:", place(one));

  // A batch. reverseMany keeps input order and yields one result at a time.
  const stores = [
    { store: "Paris", lat: 48.8566, lon: 2.3522 },
    { store: "Singapore", lat: 1.3521, lon: 103.8198 },
    { store: "Mumbai", lat: 18.922, lon: 72.8347 },
    { store: "Lost at sea", lat: 19.0, lon: 72.6 },
    { store: "Bad row", lat: 95, lon: 0 },
  ];
  const rows = [];
  for await (const r of geo.reverseMany(stores)) {
    rows.push({ store: stores[rows.length].store, ...place(r) });
  }
  console.table(rows);
} finally {
  await geo.close();
}
~~~

`Geocoder.open()` finds the installed store through `THEREABOUTS_DATA`, then the platform data directory. Open it once and reuse it. `reverse` takes a named `{ lat, lon }` object. `reverseMany` takes a sync or async iterable of such objects, keeps input order and holds one result at a time. Extra keys on a point, such as `store` above, are ignored, and the results line up with your rows by position. Bare `[lat, lon]` pairs are rejected.

## Output

~~~text
one point: {
  status: 'matched',
  country: 'FR',
  state: 'Ile-de-France',
  city: 'Paris'
}
┌─────────┬───────────────┬─────────────────┬─────────┬─────────────────┬─────────────┐
│ (index) │ store         │ status          │ country │ state           │ city        │
├─────────┼───────────────┼─────────────────┼─────────┼─────────────────┼─────────────┤
│ 0       │ 'Paris'       │ 'matched'       │ 'FR'    │ 'Ile-de-France' │ 'Paris'     │
│ 1       │ 'Singapore'   │ 'matched'       │ 'SG'    │ null            │ 'Singapore' │
│ 2       │ 'Mumbai'      │ 'matched'       │ 'IN'    │ 'Maharashtra'   │ 'Mumbai'    │
│ 3       │ 'Lost at sea' │ 'not_found'     │ null    │ null            │ null        │
│ 4       │ 'Bad row'     │ 'invalid_input' │ null    │ null            │ null        │
└─────────┴───────────────┴─────────────────┴─────────┴─────────────────┴─────────────┘
~~~

## Read the status before you trust a row

A miss is an ordinary answer, not an exception.

| `status` | What it means for the row |
| --- | --- |
| `matched` | an answer; `match` and `distance_band` say how exact it is |
| `ambiguous` | ranked `candidates` instead of one answer |
| `not_found` | nothing to report, such as a point in open water |
| `invalid_input` | the coordinate is out of range (latitude 95); read `hint` |

`result.country`, `result.state` and `result.city` are `null` when the lookup has no answer for that level, so use optional chaining as the script does. Some places have no state. A `matched` result can still be approximate: `nearest_distant` means the city is the nearest settlement and farther than the distant threshold. Pass `evidence: true` to see why a lookup missed. See [results](../clients/node.md#results).

## Limits

- Reverse lookups find towns and cities, not street addresses.
- Scalar methods return promises but do the work on the calling thread. For a large batch while the event loop must stay responsive, run it in a worker thread.
- Missing data raises `DataNotInstalledError`, and its message names the install command. See [errors](../clients/node.md#errors-and-performance).

## Links

- [Node client reference](../clients/node.md)
- [`thereabouts` on npm](https://www.npmjs.com/package/thereabouts)
- [Get a timezone from coordinates in JavaScript](timezone-from-coordinates-javascript.md)
