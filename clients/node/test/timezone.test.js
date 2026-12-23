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

const PACK = path.join(FIXTURES, "packs/timezone-sample");
const CORE = path.join(FIXTURES, "packs/core-sample");
const OTHER = path.join(FIXTURES, "packs/nearest-sample");

test("timezone: the sample vectors, the core fallback, and the CLI matches native", async (t) => {
  const geo = await Geocoder.open({ packs: { timezone: PACK } });
  try {
    for (const { id, request, result } of json(
      path.join(FIXTURES, "timezone-vectors.json"),
    ).cases)
      assert.deepEqual(await geo.timezone(request), result, id);
  } finally {
    await geo.close();
  }
  const core = await Geocoder.open({ packs: { core: CORE } });
  try {
    const land = await core.timezone({ lat: 48.8566, lon: 2.3522 });
    assert.equal(land.timezone, "Europe/Paris");
    assert.equal(land.hint, undefined);
    const sea = await core.timezone({ lat: 0, lon: -30 });
    assert.equal(sea.status, "not_found");
    assert.match(sea.hint, /thereabouts data install timezone/);
  } finally {
    await core.close();
  }

  const stores = {
    pack: { timezone: PACK },
    core: { core: CORE },
    other: { nearest: OTHER }, // Neither timezone nor core: both ways are named.
  };
  for (const [name, packs] of Object.entries(stores)) {
    const root = temporary(t);
    fixtureStore(root, packs);
    const points = path.join(root, "points.csv");
    fs.writeFileSync(
      points,
      "site,lat,lon\nsea,0,-30\noverlap,43.8256,87.6168\nbad,north,0\n",
    );
    for (const args of [
      ["timezone", "--lat", "0", "--lon", "-30", "--json"],
      ["timezone", "--lat", "0", "--lon", "-30", "--strict"],
      ["timezone", "--lat", "43.8256", "--lon", "87.6168", "--csv"],
      ["timezone", "--lat", "48.8566", "--lon", "2.3522", "--format", "table"],
      ["timezone", "--lat", "91", "--lon", "0"],
      ["timezone", "--lat", "nan", "--lon", "0", "--json"],
      ["nearest", "--lat", "0", "--lon", "inf", "--kind", "city", "--json"],
      ["timezone", points, "--csv"],
      ["timezone", points, "--json"],
      ["timezone", points, "--format", "table", "--lon-col", "x"],
      ["timezone", "--lat", "1"],
    ]) {
      const js = console(root, args),
        rust = spawnSync(
          path.join(ROOT, ".venv/bin/thereabouts"),
          ["--data-dir", root, ...args],
          { encoding: "utf8", timeout: 30_000 },
        );
      assert.deepEqual(
        // Node names its own command in install advice.
        [js.status, js.stdout, js.stderr.replaceAll("npx ", "")],
        [rust.status, rust.stdout, rust.stderr],
        `${name}: ${args.join(" ")}`,
      );
    }
  }
});
