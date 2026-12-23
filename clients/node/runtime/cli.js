import { VERSION } from "./version.js";
import fs from "node:fs";
import { byteReader } from "./input.js";
import { writeAll } from "./output.js";
import { spawn } from "node:child_process";
import { parse, help } from "./grammar.js";
import { directory, installed } from "./store.js";
import { wasm } from "./wasm.js";
import { Geocoder } from "./geocoder.js";
import { withIo, readLine } from "./host.js";
import { DataNotInstalledError, usage, atPack } from "./errors.js";
const verbs = {
  h3: "fromH3",
  airport: "airport",
  postal: "postal",
  locode: "locode",
  phone: "phone",
  ip: "ip",
  plate: "plate",
  geocode: "geocode",
};
export function systemIo() {
  return {
    stdout: (s) => writeAll(1, s),
    stderr: (s) => writeAll(2, s),
    readLine,
    env: process.env,
    stdinTTY: !!process.stdin.isTTY,
    stdoutTTY: !!process.stdout.isTTY,
    stderrTTY: !!process.stderr.isTTY,
    columns: process.stdout.columns ?? process.stderr.columns,
  };
}
export async function run(argv, io = systemIo()) {
  try {
    return await execute(await parse(argv), io);
  } catch (error) {
    if (error.code === "EPIPE") return 0;
    if (error.code === "ENOSPC") {
      io.stderr("Not enough disk space to finish the operation\n");
      return 2;
    }
    if (error instanceof DataNotInstalledError) {
      io.stderr(
        error.family === "timezone"
          ? `${error.message}\n`
          : `${error.family} data is not installed. Install it with:\nnpx thereabouts data install ${error.family}\n`,
      );
      return 3;
    }
    io.stderr(error.message + "\n");
    return error.exitCode ?? 4;
  }
}
/** The family a verb reads first; `timezone` falls back to core on land. */
async function source(root, command) {
  const family =
    {
      reverse: "core",
      h3: "core",
      geocode: "core",
      standardize: "core",
      airport: "airports",
      plate: "plates",
    }[command] ?? command;
  try {
    return [family, await installed(root, family)];
  } catch (e) {
    if (command !== "timezone" || !(e instanceof DataNotInstalledError))
      throw e;
    try {
      return ["core", await installed(root, "core")];
    } catch (missing) {
      throw missing instanceof DataNotInstalledError ? e : missing;
    }
  }
}
/** The verb's scalar options for every row of a batch, as the core reads them. */
function batchRequest(command, o) {
  const number = (key) => (o[key] === undefined ? undefined : Number(o[key]));
  if (command === "nearest")
    return {
      kind: o.kind,
      k: number("k"),
      country: o.country,
      airport_types: o["airport-type"],
      min_population: number("min-population"),
    };
  return {
    verb: command,
    country: o.country,
    scheme: o.scheme,
    subdivision: o.subdivision,
    series: o.series,
    prefer: o.prefer,
    limit: number("limit"),
    evidence: !!o.evidence,
  };
}
async function execute(parsed, io) {
  const { command, values, options: o } = parsed;
  if (parsed.help) {
    io.stdout(await help(command));
    return 0;
  }
  if (parsed.version) {
    io.stdout(`thereabouts ${VERSION}\n`);
    return 0;
  }
  const module = await wasm();
  if (o.fields === "") {
    io.stdout(module.fields() + "\n");
    return 0;
  }
  if (!command) {
    io.stderr(await help());
    return 2;
  }
  const root = await directory(o["data-dir"], io.env),
    format =
      o.format ??
      (o.json ? "json" : o.csv ? "csv" : io.stdoutTTY ? "table" : "ndjson");
  if (command === "mcp") {
    if (io !== undefined && !process.stdin)
      throw usage("MCP requires a process host");
    return new Promise((resolve, reject) => {
      const child = spawn(
        io.env.THEREABOUTS_PYTHON ?? "python3",
        ["-m", "thereabouts.mcp_service.server"],
        { stdio: "inherit", env: { ...io.env, THEREABOUTS_DATA: root } },
      );
      child.once("error", (error) =>
        reject(
          usage(
            `MCP requires the Python host with thereabouts[mcp] installed: ${error.message}`,
          ),
        ),
      );
      child.once("exit", (code) => resolve(code ?? 4));
    });
  }
  if (command === "info" || command.startsWith("data ")) {
    const { manage } = await import("./management.js");
    const { value, exit = 0 } = await manage(command, values, o, root, io);
    if (["table", "csv"].includes(format) && Array.isArray(value.packs)) {
      const rows =
        command === "info"
          ? value.packs.map((p) => ({
              family: p.family,
              data_version: p.data_version,
              age_months: p.age_months,
              format_minor: p.format_minor,
              client_version: VERSION,
              attribution: p.attribution,
            }))
          : value.packs;
      if (!rows.length && format === "table") io.stdout("No installed packs\n");
      else withIo(io, () => module.renderRows(JSON.stringify(rows), format));
      return 0;
    }
    // Standard error already says it, and the column would not fit 80 columns.
    if (format === "table") delete value.skipped;
    withIo(io, () =>
      module.render(JSON.stringify(value), format, undefined, false),
    );
    return exit;
  }
  const [selected, filename] = await source(root, command);
  const packs = { [selected]: filename };
  const extra = { standardize: ["postal"], nearest: [], timezone: [] }[
    command
  ] ?? ["core"];
  for (const family of extra)
    if (family !== selected)
      try {
        packs[family] = await installed(root, family);
      } catch (e) {
        if (!(e instanceof DataNotInstalledError)) throw e;
      }
  const geo = await Geocoder.open({ packs });
  try {
    // The point verbs take a file as their value; the others name it with --input.
    const filename = ["reverse", "nearest", "timezone"].includes(command)
      ? values[0]
      : o.input;
    if (filename !== undefined) {
      let fd;
      try {
        if (filename !== "-") {
          try {
            fd = fs.openSync(filename, "r");
            if (fs.fstatSync(fd).isDirectory())
              throw new Error("input is a directory");
          } catch (e) {
            throw usage(`Cannot open input file ${filename}: ${e.message}`);
          }
        }
        const batchIo =
          fd === undefined ? io : { ...io, readBytes: byteReader(fd) };
        return withIo(batchIo, () =>
          geo.handle(selected).batch(
            JSON.stringify({
              filename,
              verb: command,
              columns: Object.fromEntries(
                Object.entries(o)
                  .filter(([k]) => k.endsWith("-col"))
                  .map(([k, v]) => [k.slice(0, -"-col".length), v]),
              ),
              evidence: !!o.evidence,
              strict: !!o.strict,
              fields: o.fields ?? null,
              format,
            }),
            JSON.stringify(batchRequest(command, o)),
            o["max-km"] === undefined ? undefined : Number(o["max-km"]),
          ),
        );
      } finally {
        if (fd !== undefined) fs.closeSync(fd);
      }
    }
    if (command === "nearest") {
      const record = await geo.nearest({
        lat: Number(o.lat),
        lon: Number(o.lon),
        kind: o.kind,
        k: o.k === undefined ? 3 : Number(o.k),
        ...(o["max-km"] === undefined ? {} : { maxKm: Number(o["max-km"]) }),
        ...(o.country === undefined ? {} : { country: o.country }),
        ...(o["airport-type"] === undefined
          ? {}
          : { airportTypes: o["airport-type"] }),
        ...(o["min-population"] === undefined
          ? {}
          : { minPopulation: Number(o["min-population"]) }),
      });
      return withIo(io, () =>
        module.renderPoint(
          command,
          JSON.stringify(record),
          format,
          o.fields,
          !!o.strict,
        ),
      );
    }
    if (command === "timezone") {
      const record = await geo.timezone({
        lat: Number(o.lat),
        lon: Number(o.lon),
      });
      return withIo(io, () =>
        module.renderPoint(
          command,
          JSON.stringify(record),
          format,
          o.fields,
          !!o.strict,
        ),
      );
    }
    if (command === "standardize") {
      const parser = o.parser ?? "auto";
      const record = await geo
        .standardize(values[0], {
          level: o.level ?? "city",
          resolution: o.resolution === undefined ? 8 : Number(o.resolution),
          country: o.country ?? null,
          prefer: o.prefer ?? null,
          parser: parser === "none" ? null : parser,
        })
        .catch((e) => {
          throw e?.code === "parser_unavailable" ? usage(e.message) : e;
        });
      return withIo(io, () =>
        module.renderStandard(
          JSON.stringify(record),
          format,
          o.fields,
          !!o.strict,
        ),
      );
    }
    const result =
      command === "reverse"
        ? await geo.reverse({
            lat: Number(o.lat),
            lon: Number(o.lon),
            evidence: !!o.evidence,
          })
        : await geo[verbs[command]](values[0], {
            evidence: !!o.evidence,
            ...Object.fromEntries(
              ["country", "scheme", "subdivision", "series", "prefer"]
                .filter((k) => o[k] !== undefined)
                .map((k) => [k, o[k]]),
            ),
            ...(o.limit === undefined ? {} : { limit: Number(o.limit) }),
          });
    return withIo(io, () =>
      module.render(JSON.stringify(result), format, o.fields, !!o.strict),
    );
  } catch (e) {
    if (
      ["corrupt_pack", "incompatible_data", "pack_not_found"].includes(e.code)
    )
      throw atPack(e, packs[selected], selected);
    throw e;
  } finally {
    await geo.close();
  }
}
