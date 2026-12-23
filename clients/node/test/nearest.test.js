import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { Geocoder } from "../runtime/index.js";
import {
  FIXTURES,
  ROOT,
  json,
  temporary,
  fixtureStore,
  console,
} from "./helpers.js";

const PACK = path.join(FIXTURES, "packs/nearest-sample");
const camel = {
  max_km: "maxKm",
  airport_types: "airportTypes",
  min_population: "minPopulation",
};

test("nearest: the sample vectors through the library, and the CLI matches native", async (t) => {
  const geo = await Geocoder.open({ packs: { nearest: PACK } });
  try {
    for (const { id, request, result } of json(
      path.join(FIXTURES, "nearest-vectors.json"),
    ).cases) {
      const options = Object.fromEntries(
        Object.entries(request).map(([k, v]) => [camel[k] ?? k, v]),
      );
      const expected = structuredClone(result);
      for (const item of expected.items)
        item.distance_km = Math.round(item.distance_km * 1000) / 1000;
      assert.deepEqual(await geo.nearest(options), expected, id);
    }
    await assert.rejects(
      geo.nearest({ lat: 1, lon: 2, kind: "port" }),
      RangeError,
    );
  } finally {
    await geo.close();
  }

  const root = temporary(t);
  fixtureStore(root, { nearest: PACK });
  const points = path.join(root, "points.csv");
  fs.writeFileSync(points, "id,lat,lon\na,48.8566,2.3522\nb,0,-160\nc,95,0\n");
  for (const args of [
    [
      "nearest",
      "--lat",
      "48.8566",
      "--lon",
      "2.3522",
      "--kind",
      "airport",
      "--json",
    ],
    [
      "nearest",
      "--lat",
      "48.8566",
      "--lon",
      "2.3522",
      "--kind",
      "city",
      "-k",
      "2",
      "--format",
      "csv",
    ],
    [
      "nearest",
      "--lat",
      "0",
      "--lon",
      "-160",
      "--kind",
      "postal",
      "--max-km",
      "5",
      "--strict",
    ],
    [
      "nearest",
      "--lat",
      "1",
      "--lon",
      "2",
      "--kind",
      "airport",
      "--airport-type",
      "any",
      "--airport-type",
      "heliport",
      "--format",
      "ndjson",
    ],
    ["nearest", points, "--kind", "airport", "-k", "2", "--csv"],
    ["nearest", points, "--kind", "city", "--max-km", "50", "--json"],
    ["nearest", points],
  ]) {
    const js = console(root, args),
      rust = spawnSync(
        path.join(ROOT, ".venv/bin/thereabouts"),
        ["--data-dir", root, ...args],
        { encoding: "utf8", timeout: 30_000 },
      );
    assert.deepEqual(
      [js.status, js.stdout, js.stderr],
      [rust.status, rust.stdout, rust.stderr],
      args.join(" "),
    );
  }
});
