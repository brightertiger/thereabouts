// standardize: the rules run in the shared core; this module chooses the parser.
// "auto" imports the optional repostal package when it is installed; null never does.
import { DataNotInstalledError } from "./errors.js";
export const BATCH = 256;
const STRUCTURED = ["city", "state", "postal"];
const OPTIONS = ["country", "level", "resolution", "prefer", "parser"];
function unavailable(message, cause) {
  return Object.assign(new Error(message, { cause }), {
    code: "parser_unavailable",
  });
}
async function repostal(model) {
  let module;
  try {
    module = await import("repostal");
  } catch (e) {
    const missing =
      e?.code === "ERR_MODULE_NOT_FOUND" &&
      String(e.message).includes("'repostal'");
    if (missing && model === undefined) return null;
    throw missing
      ? unavailable("A parser model needs repostal: npm install repostal", e)
      : unavailable(`Cannot load the parser: ${e?.message}`, e);
  }
  try {
    return await module.Parser.load(model);
  } catch (e) {
    const hint =
      e?.code === "UNSUPPORTED_PLATFORM"
        ? "; use parser: null (--parser none) for the parser-free path"
        : "";
    throw unavailable(`Cannot load the parser: ${e?.message}${hint}`, e);
  }
}
/** The parser for a choice: null, a function, or a repostal Parser loaded once
 * into `parsers` (the Geocoder's own cache, released by `closeParsers`). */
export function parserFor(choice, parsers) {
  if (choice === null || typeof choice === "function") return choice;
  if (typeof choice !== "string")
    throw new TypeError('parser must be "auto", a model, a function or null');
  const model = choice === "auto" ? undefined : choice;
  if (!parsers.has(model))
    parsers.set(
      model,
      repostal(model).catch((e) => {
        parsers.delete(model);
        throw e;
      }),
    );
  return parsers.get(model);
}
function pairs(value) {
  const list = Array.isArray(value) ? value : value?.components;
  if (!Array.isArray(list))
    throw new TypeError(
      "A parser returns [label, value] pairs or {components: [{label, value}]}",
    );
  return list.map((p) => {
    if (Array.isArray(p) && p.length !== 2)
      throw new TypeError("A parsed pair is [label, value]");
    const [label, text] = Array.isArray(p) ? p : [p?.label, p?.value];
    if (typeof label !== "string" || typeof text !== "string")
      throw new TypeError("Parsed labels and values must be strings");
    return [label, text];
  });
}
/** Parts for each text: one call per text for a function, one batch for repostal. */
export async function parseAll(parser, texts) {
  if (!texts.length) return [];
  if (typeof parser === "function") {
    const out = [];
    for (const text of texts) out.push(pairs(await parser(text)));
    return out;
  }
  return (await parser.parseBatch(texts)).map(pairs);
}
/** Checked request fields for the core, or a TypeError/RangeError as Python raises. */
export function request(module, text, options = {}) {
  if (!options || typeof options !== "object" || Array.isArray(options))
    throw new TypeError("Standardize options must be an object");
  const parts = [];
  for (const [key, value] of Object.entries(options)) {
    if (STRUCTURED.includes(key)) {
      if (value === undefined || value === null) continue;
      if (typeof value !== "string")
        throw new TypeError(`${key} must be a string`);
      parts.push([key, value]);
    } else if (!OPTIONS.includes(key))
      throw new TypeError(`Unknown standardize option: ${key}`);
  }
  const {
    level = "city",
    resolution = 8,
    country = null,
    prefer = null,
    parser = "auto",
  } = options;
  for (const [key, value] of Object.entries({ level, country, prefer }))
    if (value !== null && typeof value !== "string")
      throw new TypeError(`Invalid ${key} option type`);
  const whole =
    typeof resolution === "number" && Number.isInteger(resolution)
      ? resolution
      : -1;
  try {
    module.standardizeOptions(
      level,
      whole,
      country ?? undefined,
      prefer ?? undefined,
    );
  } catch (e) {
    throw new RangeError(e.message);
  }
  const t =
    typeof text === "string" || text === null || text === undefined
      ? (text ?? null)
      : text
        ? "   "
        : "";
  return {
    body: {
      text: t,
      parts,
      parsed: null,
      level,
      resolution: whole,
      country,
      prefer,
    },
    parser,
    given: parts.some(([, v]) => v.replace(/^[ ,;]+|[ ,;]+$/g, "")),
  };
}
/** Release every parser a Geocoder loaded. */
export async function closeParsers(parsers) {
  const loaded = await Promise.allSettled(parsers.values());
  parsers.clear();
  for (const p of loaded)
    if (p.status === "fulfilled") await p.value?.close?.();
}
export function missingPostal(e) {
  return e?.code === "data_not_installed"
    ? new DataNotInstalledError("postal")
    : e;
}
