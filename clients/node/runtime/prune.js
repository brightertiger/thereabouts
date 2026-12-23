// Find and delete what the active packs do not use. Lookups may hold an old version
// open, so this runs only when asked.
import fs from "node:fs";
import path from "node:path";
import { safePath } from "./host.js";
import { lock } from "./lease.js";
import { FAMILIES, incomplete, installed, versions } from "./store.js";
import { DataNotInstalledError } from "./errors.js";
// Bytes below a path, never following a link.
function held(filename) {
  const meta = fs.lstatSync(filename);
  if (!meta.isDirectory()) return meta.size;
  return fs
    .readdirSync(filename)
    .reduce((sum, name) => sum + held(path.join(filename, name)), 0);
}
// Inactive and incomplete versions of known families, partial downloads and staging.
// An unreadable pointer is an error: nothing counts as unused without one.
export async function unused(root) {
  const active = new Set();
  for (const name of FAMILIES)
    try {
      active.add(await installed(root, name));
    } catch (e) {
      if (!(e instanceof DataNotInstalledError)) throw e;
    }
  const item = (kind, filename) => ({
    kind,
    path: path.relative(root, filename).split(path.sep).join("/"),
    bytes: held(filename),
  });
  const found = versions(root)
    .filter((filename) => !active.has(filename))
    .sort()
    .map((filename) => item("version", filename));
  for (const filename of incomplete(root))
    found.push(item("incomplete", filename));
  for (const [kind, name] of [
    ["download", ".downloads"],
    ["staging", ".staging"],
  ]) {
    const folder = safePath(root, name);
    if (fs.existsSync(folder))
      for (const entry of fs.readdirSync(folder).sort())
        found.push(item(kind, path.join(folder, entry)));
  }
  return found;
}
// Delete the listed items that are still unused once the store lock is held.
export async function prune(root, listed) {
  const release = await lock(root),
    remove = (filename) =>
      fs.rmSync(filename, { recursive: true, force: true });
  try {
    const deleted = [];
    for (const item of await unused(root)) {
      if (!listed.some((l) => l.path === item.path)) continue;
      const filename = path.join(root, item.path);
      if (!fs.lstatSync(filename, { throwIfNoEntry: false })) continue;
      if (item.kind === "version" || item.kind === "incomplete") {
        // Leave the pack tree in one step: an interrupted delete must not leave a
        // damaged version that a later install would find.
        const doomed = safePath(
          root,
          `.staging/pruned-${item.path.replaceAll("/", "-")}`,
        );
        fs.mkdirSync(path.dirname(doomed), { recursive: true });
        remove(doomed);
        fs.renameSync(filename, doomed);
        remove(doomed);
        // The legacy layout nests a digest below the version; drop an empty parent.
        try {
          fs.rmdirSync(path.dirname(filename));
        } catch {}
      } else remove(filename);
      deleted.push(item);
    }
    return deleted;
  } finally {
    await release();
  }
}
