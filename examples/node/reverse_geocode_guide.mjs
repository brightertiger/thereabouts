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
