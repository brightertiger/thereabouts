import test from "node:test";
import assert from "node:assert/strict";
import { Geocoder } from "../runtime/index.js";
import { run } from "../runtime/cli.js";
import { selection, temporary, fixtureStore } from "./helpers.js";

test("standardize: text, parts, a parser function, batches and the command line", async (t) => {
  const packs = selection("packs/core-sample");
  const geo = await Geocoder.open({ packs });
  const point = await geo.standardize("48.8566, 2.3522", { level: "state" });
  assert.equal(point.status, "matched");
  assert.equal(point.standard.level, "state");
  assert.equal(point.standard.country.alpha2, "FR");
  assert.equal(point.standard.country.alpha3, "FRA");
  assert.equal(point.standard.city, null);
  assert.ok(Object.isFrozen(point.standard));

  const free = await geo.standardize("Paris, France", { parser: null });
  const seen = [];
  const parser = async (text) => {
    seen.push(text);
    return [
      ["city", "Paris"],
      ["country", "France"],
    ];
  };
  const parsed = await geo.standardize("Paris, France", { parser });
  assert.deepEqual(seen, ["Paris, France"]);
  assert.equal(parsed.standard.country.alpha2, "FR");
  assert.equal(free.standard.country.alpha2, "FR");
  const parts = await geo.standardize(null, { city: "Paris", country: "FR" });
  assert.equal(parts.standard.country.alpha2, "FR");

  const many = [];
  for await (const s of geo.standardizeMany(
    ["Paris, France", null, "  ", "48.8566, 2.3522", "x".repeat(257)],
    { parser },
  ))
    many.push(s);
  assert.deepEqual(
    many.map((s) => s.status),
    [
      parsed.status,
      "invalid_input",
      "invalid_input",
      "matched",
      "invalid_input",
    ],
  );
  assert.deepEqual(many[0], parsed);
  await assert.rejects(
    geo.standardize("Paris", { resolution: 9, parser: null }),
    RangeError,
  );
  await assert.rejects(geo.standardize("Paris", { town: "x" }), TypeError);
  await assert.rejects(
    geo.standardize("Paris", { parser: () => [["city", "Paris", "x"]] }),
    TypeError,
  );
  assert.equal(
    (await geo.standardize("x".repeat(257), { parser: null })).status,
    "invalid_input",
  );
  const drain = async (texts) => {
    const out = [];
    for await (const s of geo.standardizeMany(texts, { parser })) out.push(s);
    return out;
  };
  const [short, long] = await Promise.all([
    drain(Array(10).fill("Paris, France")),
    drain(Array(600).fill("Paris, France")),
  ]);
  assert.deepEqual([short.length, long.length], [10, 600]);
  assert.deepEqual(long.at(-1), parsed);
  await geo.close();

  const root = temporary(t);
  fixtureStore(root, packs);
  let stdout = "";
  const io = {
    stdout: (s) => (stdout += s),
    stderr: () => {},
    env: { THEREABOUTS_DATA: root },
    stdinTTY: false,
    stdoutTTY: false,
  };
  const code = await run(
    ["standardize", "48.8566, 2.3522", "--level", "state", "--json"],
    io,
  );
  assert.equal(code, 0);
  assert.deepEqual(JSON.parse(stdout), JSON.parse(JSON.stringify(point)));
  const noParser = ["standardize", "Paris", "--parser", "./no-such-model"];
  assert.equal(await run(noParser, io), 2); // repostal is not installed here
});
