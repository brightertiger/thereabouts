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
