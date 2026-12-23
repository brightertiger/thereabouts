import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { FIXTURES, ROOT, temporary, fixtureStore, console } from "./helpers.js";

test("batch files for the one-value verbs match the native CLI", (t) => {
  const root = temporary(t);
  const families = "core postal airports locode phone ip plates".split(" ");
  fixtureStore(
    root,
    Object.fromEntries(
      families.map((f) => [f, path.join(FIXTURES, `packs/${f}-sample`)]),
    ),
  );
  const write = (name, bytes) => {
    const filename = path.join(root, name);
    fs.writeFileSync(filename, bytes);
    return filename;
  };
  // The third row is Latin-1: it must fail alone, not pass with a replaced character.
  const codes = write(
    "codes.csv",
    Buffer.from(
      "zip,cc,note\n75001,FR,a\n1000,,b\n75001,FR,S\xe3o\n",
      "latin1",
    ),
  );
  const flights = write(
    "flights.ndjson",
    '{"code":"CDG","by":"iata"}\n{"code":7}\n{"code":"CDG","by":"icao","x":1}\n',
  );
  const cells = write("cells.csv", "cell\n881fb46625fffff\nbad\n");
  const names = write("names.csv", "text,cc\nParis,FR\nParis,\n");
  const hosts = write("hosts.csv", "ip\n8.8.8.8\nx\n");
  const phones = write("phones.csv", "number,cc\n+3225551234,\n+32,US\n");
  const blanks = write("blanks.csv", "code\n75001\n\n1000\n");
  const ports = write("ports.csv", "code,cc\nBEANR,\nANR,BE\n");
  const plates = write("plates.csv", "plate,cc\nAB-123-CD,FR\n");
  const country = ["--country-col", "cc"];
  // H3 centres differ in their last digits between WASM and native: not compared.
  for (const [status, ...args] of [
    [
      5,
      "postal",
      "--input",
      codes,
      "--code-col=zip",
      ...country,
      "--country=BE",
    ],
    [5, "airport", "--input", flights, "--scheme-col", "by", "--csv"],
    [5, "h3", "--input", cells, "--json", "--fields", "status,city,cell"],
    [0, "geocode", "--input", names, ...country, "--limit", "2"],
    [5, "ip", "--input", hosts, "--format", "table"],
    [1, "phone", "--input", phones, ...country, "--strict", "--evidence"],
    [0, "locode", "--input", ports, ...country, "--fields", "status,city.name"],
    [5, "postal", "--input", blanks, "--csv"],
    [0, "plate", "--input", plates, ...country],
    [2, "ip", "8.8.8.8", "--input", hosts],
  ]) {
    const js = console(root, args),
      rust = spawnSync(
        path.join(ROOT, ".venv/bin/thereabouts"),
        ["--data-dir", root, ...args],
        { encoding: "utf8", timeout: 30_000 },
      );
    assert.equal(js.status, status, js.stderr);
    assert.deepEqual(
      [js.status, js.stdout, js.stderr],
      [rust.status, rust.stdout, rust.stderr],
      args.join(" "),
    );
  }
});
