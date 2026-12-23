import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { FIXTURES, ROOT, fixtureStore, temporary } from "./helpers.js";

// The published quick starts run as written with only the packs they install.
for (const page of ["README.md", "docs/index.md", "clients/node/README.md"])
  test(`${page} quick start`, (t) => {
    const text = fs.readFileSync(path.join(ROOT, page), "utf8");
    const store = temporary(t);
    const families = text
      .match(/^(?:npx )?thereabouts data install (.+)$/m)[1]
      .split(/\s+/);
    fixtureStore(
      store,
      Object.fromEntries(
        families.map((f) => [f, path.join(FIXTURES, `packs/${f}-sample`)]),
      ),
      "2026.10",
    );
    const example = text.match(/~~~js\n(.*?)~~~/s)[1];
    const result = spawnSync(
      process.execPath,
      ["--input-type=module", "-e", example],
      {
        // Here "thereabouts" resolves to this package by its own name.
        cwd: fileURLToPath(new URL("..", import.meta.url)),
        env: { ...process.env, THEREABOUTS_DATA: store },
        encoding: "utf8",
      },
    );
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stdout, /Paris/);
  });
