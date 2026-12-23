import { VERSION } from "./version.js";
import { inventory, active } from "./store.js";
import {
  source,
  select,
  compareVersions,
  newestLacking,
  UPDATE_AVAILABLE_EXIT,
} from "./transport.js";
import {
  install,
  installDataset,
  remove,
  load,
  cost,
  transaction,
} from "./install.js";
import { unused, prune } from "./prune.js";
import { Progress } from "./progress.js";
import { wasm } from "./wasm.js";
import { DataNotInstalledError, usage, atPack } from "./errors.js";
// Refuse before any work when a deletion could not be confirmed.
function consent(command, options, io) {
  if (options["no-input"] || !io.stdinTTY)
    throw usage(
      `${command} requires --yes when input is disabled or not a TTY`,
    );
}
function confirm(question, io) {
  io.stderr(`${question} [y/N] `);
  return ["y", "yes"].includes(io.readLine().trim().toLowerCase());
}
// List what is unused, then delete it once confirmed. Null when the user declines.
async function clean(command, options, root, io) {
  const items = await unused(root);
  if (!items.length) return items;
  new Progress(io, !!options.yes && !!options.quiet).say("unused", { items });
  if (!options.yes) {
    consent(command, options, io);
    if (!confirm("Delete these?", io)) return null;
  }
  return prune(root, items);
}
const pruned = (items) => ({
  pruned: items,
  freed_bytes: items.reduce((sum, item) => sum + item.bytes, 0),
});
// Move every active family to the newest release that holds them all.
async function update(options, root, io) {
  if (options.prune && !options.yes)
    consent("data update --prune", options, io);
  const entries = await inventory(root);
  if (!entries.length && !options.check) throw new DataNotInstalledError();
  const families = entries.length
      ? entries.map((entry) => entry.info.family)
      : ["core"],
    current =
      active(root)?.data_version ?? entries[0]?.info.data_version ?? null,
    progress = new Progress(io, !!options.quiet),
    origin = source(undefined, io.env),
    offered = await load(origin, progress),
    lacking = newestLacking(offered, families);
  let newest, dataset;
  try {
    [newest, dataset] = select(offered, families);
  } catch (e) {
    // Only a newer, incomplete release is offered: the store is as new as it can be.
    if (!current || !lacking || compareVersions(lacking.version, current) <= 0)
      throw e;
    newest = current;
  }
  const newer = current === null || compareVersions(newest, current) > 0,
    target = newer ? newest : current,
    skipped =
      lacking && compareVersions(lacking.version, target) > 0 ? lacking : null;
  if (skipped) progress.warn("skipped", { ...skipped, target, moves: newer });
  if (options.check) {
    const needed = newer
      ? cost(root, newest, dataset, families)
      : { download: 0, unpacked: 0 };
    return {
      value: {
        active_version: current,
        available_version: newest,
        update_available: newer,
        download_bytes: needed.download,
        disk_bytes: needed.unpacked,
        skipped,
      },
      exit: newer && options["exit-code"] ? UPDATE_AVAILABLE_EXIT : 0,
    };
  }
  if (newer)
    await transaction(
      root,
      origin,
      families,
      [newest, dataset],
      current,
      progress,
    );
  const value = {
    updated: newer,
    previous_version: current,
    active_version: target,
    families,
    skipped,
  };
  // The update stands even when the prompt is declined.
  if (options.prune)
    Object.assign(
      value,
      pruned((await clean("data update --prune", options, root, io)) ?? []),
    );
  return { value };
}
// The result object and, when it is not 0, the exit status.
export async function manage(command, values, options, root, io) {
  if (command === "data update") return update(options, root, io);
  return { value: await run(command, values, options, root, io) };
}
async function run(command, values, options, root, io) {
  const progress = new Progress(io, !!options.quiet);
  switch (command) {
    case "data path":
      return { path: root };
    case "data install":
      if (values.includes("dataset")) {
        if (values.length !== 1)
          throw usage(
            "Install the dataset on its own: thereabouts data install dataset",
          );
        return installDataset(
          root,
          source(options.from, io.env),
          options.version,
          progress,
        );
      }
      return {
        installed: await install(
          root,
          source(options.from, io.env),
          values,
          options.version,
          progress,
        ),
      };
    case "data list":
      if (options.remote) return load(source(undefined, io.env), progress);
      return {
        packs: (await inventory(root, true)).map(({ path, active, info }) => ({
          path,
          active,
          family: info.family,
          data_version: info.data_version,
          format_minor: info.format_minor,
        })),
      };
    case "info": {
      const entries = await inventory(root),
        module = await wasm();
      if (!entries.length) throw new DataNotInstalledError();
      return {
        client_version: VERSION,
        packs: entries.map(({ info }) => ({
          ...info,
          age_months: module.ageMonths(info.data_version, Date.now()) ?? null,
        })),
      };
    }
    case "data verify": {
      const entries = await inventory(root, true),
        module = await wasm();
      if (!entries.length) throw new DataNotInstalledError();
      for (const entry of entries)
        try {
          module.packInfo(entry.path, !!options.full);
        } catch (e) {
          throw atPack(e, entry.path, entry.info.family);
        }
      return {
        verified: options.full ? "full" : "inventory",
        packs: entries.length,
      };
    }
    case "data remove":
      if (!options.yes) {
        consent("data remove", options, io);
        if (!confirm(`Remove all installed ${values[0]} packs?`, io))
          throw usage("Removal cancelled");
      }
      await remove(root, values[0]);
      return { removed: values[0] };
    case "data prune": {
      const items = await clean("data prune", options, root, io);
      if (!items) throw usage("Prune cancelled");
      return pruned(items);
    }
    default:
      throw usage("Unknown management command");
  }
}
