import fs from "node:fs";
import path from "node:path";
import { wasm } from "./wasm.js";
import { directory, installed, FAMILIES, STANDALONE } from "./store.js";
import {
  atPack,
  ClosedGeocoderError,
  DataNotInstalledError,
  PackNotFoundError,
  IncompatibleDataError,
  convert,
} from "./errors.js";
import {
  BATCH,
  missingPostal,
  parseAll,
  parserFor,
  closeParsers,
  request as standardizeRequest,
} from "./standardize.js";
export function freeze(value) {
  if (value && typeof value === "object") {
    for (const child of Object.values(value)) freeze(child);
    Object.freeze(value);
  }
  return value;
}
const families = {
  h3: "core",
  geocode: "core",
  postal: "postal",
  airport: "airports",
  locode: "locode",
  phone: "phone",
  ip: "ip",
  plate: "plates",
};
export class Geocoder {
  #module;
  #paths;
  #handles = new Map();
  #closed = false;
  #parsers = new Map();
  #verify;
  constructor(module, paths, verify) {
    this.#module = module;
    this.#paths = paths;
    this.#verify = verify;
  }
  static async open({ dataDir, pack, packs, verify = false } = {}) {
    if (pack && packs) throw new TypeError("Use pack or packs");
    const module = await wasm(),
      paths = {};
    if (pack) {
      const filename = path.resolve(pack);
      if (!fs.existsSync(filename))
        throw new PackNotFoundError(`Pack not found: ${filename}`);
      try {
        const info = JSON.parse(module.packInfo(filename, false));
        paths[info.family] = filename;
      } catch (e) {
        throw atPack(e, filename, "core");
      }
    } else if (packs) {
      for (const [name, filename] of Object.entries(packs)) {
        if (!FAMILIES.includes(name))
          throw new TypeError(`Unknown pack family: ${name}`);
        paths[name] = path.resolve(filename);
      }
    } else {
      const root = await directory(dataDir);
      for (const name of FAMILIES) {
        try {
          paths[name] = await installed(root, name);
        } catch (e) {
          if (!(e instanceof DataNotInstalledError)) throw e;
        }
      }
    }
    if (!Object.keys(paths).length) throw new DataNotInstalledError();
    let version;
    for (const [name, filename] of Object.entries(paths)) {
      try {
        const info = JSON.parse(module.packInfo(filename, false));
        if (
          info.family !== name ||
          (version !== undefined && version !== info.data_version)
        )
          throw new IncompatibleDataError(
            "Selected pack family or dataset version differs",
          );
        version = info.data_version;
      } catch (e) {
        throw atPack(e, filename, name);
      }
    }
    const geo = new Geocoder(module, paths, verify);
    try {
      // Explicit pack selections retain handles from open. Store families stay lazy
      // unless the caller requested eager full verification of the entire selection.
      if (pack || packs || verify)
        for (const name of Object.keys(paths)) geo.handle(name);
      return geo;
    } catch (e) {
      await geo.close();
      throw e;
    }
  }
  handle(family) {
    if (this.#closed) throw new ClosedGeocoderError();
    if (!this.#paths[family]) throw new DataNotInstalledError(family);
    if (!this.#handles.has(family)) {
      const filename = this.#paths[family];
      try {
        if (!fs.existsSync(filename))
          throw new PackNotFoundError(`Pack not found: ${filename}`);
        const pack =
          !STANDALONE.includes(family) && this.#paths.core
            ? this.#module.Geocoder.openWithCore(
                filename,
                this.#verify,
                this.handle("core"),
              )
            : this.#module.Geocoder.open(filename, this.#verify);
        this.#handles.set(family, pack);
      } catch (e) {
        throw atPack(e, filename, family);
      }
    }
    return this.#handles.get(family);
  }
  async reverse(point) {
    if (!point || typeof point !== "object" || Array.isArray(point))
      throw new TypeError("Use a named {lat, lon} coordinate object");
    const { lat, lon, evidence = false } = point;
    if (typeof evidence !== "boolean")
      throw new TypeError("evidence must be boolean");
    try {
      return freeze(
        JSON.parse(
          this.handle("core").reverse(
            typeof lat === "number" ? lat : NaN,
            typeof lon === "number" ? lon : NaN,
            evidence,
          ),
        ),
      );
    } catch (e) {
      throw convert(e);
    }
  }
  #query(verb, text, options = {}) {
    if (!options || typeof options !== "object" || Array.isArray(options))
      throw new TypeError("Query options must be an object");
    const allowed = {
      h3: [],
      postal: ["country", "limit"],
      airport: ["country", "scheme"],
      locode: ["country"],
      phone: ["country"],
      ip: [],
      plate: ["country", "series"],
      geocode: ["country", "subdivision", "limit", "prefer", "scope"],
    }[verb];
    for (const [key, value] of Object.entries(options)) {
      if (key !== "evidence" && !allowed.includes(key))
        throw new TypeError(`Unknown ${verb} option: ${key}`);
      if (
        value !== undefined &&
        value !== null &&
        key !== "limit" &&
        typeof value !== (key === "evidence" ? "boolean" : "string")
      )
        throw new TypeError(`Invalid ${key} option type`);
    }
    const request = {
      verb,
      text: typeof text === "string" ? text : "",
      ...options,
    };
    // Zero is the core's invalid_input; an absent limit is the verb's default.
    if (
      request.limit != null &&
      (!Number.isInteger(request.limit) || request.limit < 0)
    )
      request.limit = 0;
    try {
      return freeze(
        JSON.parse(this.handle(families[verb]).query(JSON.stringify(request))),
      );
    } catch (e) {
      throw convert(e);
    }
  }
  async fromH3(cell, options) {
    return this.#query("h3", cell, options);
  }
  async postal(code, options) {
    return this.#query("postal", code, options);
  }
  async airport(code, options) {
    return this.#query("airport", code, options);
  }
  async locode(code, options) {
    return this.#query("locode", code, options);
  }
  async phone(number, options) {
    return this.#query("phone", number, options);
  }
  async ip(address, options) {
    return this.#query("ip", address, options);
  }
  async plate(text, options) {
    return this.#query("plate", text, options);
  }
  /** Finds towns and cities by name. Street addresses are not supported. */
  async geocode(text, options) {
    return this.#query("geocode", text, options);
  }
  /** The k nearest airports, cities or postal codes to a coordinate, nearest first. */
  async nearest(options) {
    if (!options || typeof options !== "object" || Array.isArray(options))
      throw new TypeError("Use a {lat, lon, kind} options object");
    const allowed = [
      "lat",
      "lon",
      "kind",
      "k",
      "maxKm",
      "country",
      "airportTypes",
      "minPopulation",
    ];
    for (const key of Object.keys(options))
      if (!allowed.includes(key))
        throw new TypeError(`Unknown nearest option: ${key}`);
    const { lat, lon, kind, k, maxKm, country, airportTypes, minPopulation } =
      options;
    if (!["airport", "city", "postal"].includes(kind))
      throw new RangeError("kind must be airport, city or postal");
    if (country != null && typeof country !== "string")
      throw new TypeError("Invalid country option type");
    if (maxKm != null && typeof maxKm !== "number")
      throw new TypeError("Invalid maxKm option type");
    const types =
      typeof airportTypes === "string" ? [airportTypes] : airportTypes;
    if (
      types != null &&
      (!Array.isArray(types) || types.some((t) => typeof t !== "string"))
    )
      throw new TypeError(
        "airportTypes must be a string or an array of strings",
      );
    if (
      minPopulation != null &&
      (!Number.isSafeInteger(minPopulation) || minPopulation < 0)
    )
      throw new RangeError("minPopulation must be a non-negative integer");
    const request = {
      kind,
      // A k that is not a whole number from 1 to 50 is the core's invalid_input.
      k: k == null ? 3 : Number.isSafeInteger(k) && k > 0 ? k : 0,
      country: country ?? null,
      airport_types: types ?? null,
      min_population: minPopulation ?? null,
    };
    try {
      return freeze(
        JSON.parse(
          this.handle("nearest").nearest(
            typeof lat === "number" ? lat : NaN,
            typeof lon === "number" ? lon : NaN,
            maxKm ?? undefined,
            JSON.stringify(request),
          ),
        ),
      );
    } catch (e) {
      if (e.code === "invalid_option") throw new RangeError(e.message);
      throw convert(e);
    }
  }
  /** The IANA timezone at a coordinate, on land or at sea; core answers on land
   * when the timezone pack is absent. */
  async timezone(point) {
    if (!point || typeof point !== "object" || Array.isArray(point))
      throw new TypeError("Use a named {lat, lon} coordinate object");
    const { lat, lon } = point;
    const family =
      !this.#paths.timezone && this.#paths.core ? "core" : "timezone";
    try {
      return freeze(
        JSON.parse(
          this.handle(family).timezone(
            typeof lat === "number" ? lat : NaN,
            typeof lon === "number" ? lon : NaN,
          ),
        ),
      );
    } catch (e) {
      throw convert(e);
    }
  }
  #standardize(body) {
    const core = this.handle("core");
    let postal;
    try {
      postal = this.handle("postal");
    } catch (e) {
      if (!(e instanceof DataNotInstalledError)) throw e;
    }
    const json = JSON.stringify(body);
    try {
      return freeze(
        JSON.parse(
          postal
            ? core.standardizeWithPostal(postal, json)
            : core.standardize(json),
        ),
      );
    } catch (e) {
      if (e.code === "invalid_argument") throw new TypeError(e.message);
      if (e.code === "invalid_option") throw new RangeError(e.message);
      throw convert(missingPostal(e));
    }
  }
  /** Free text, structured parts, a coordinate pair or an H3 cell to one standard
   * record: country, subdivision and city with ISO codes, and an H3 cell. */
  async standardize(text, options = {}) {
    if (this.#closed) throw new ClosedGeocoderError();
    const { body, parser, given } = standardizeRequest(
      this.#module,
      text,
      options,
    );
    if (!given && this.#module.standardizeNeedsParser(body.text ?? undefined)) {
      const chosen = await parserFor(parser, this.#parsers);
      if (chosen) [body.parsed] = await parseAll(chosen, [body.text]);
    }
    return this.#standardize(body);
  }
  /** One record per input, in order; anything that is not a non-empty string gives
   * invalid_input in its place. Texts are parsed 256 at a time. */
  async *standardizeMany(texts, options = {}) {
    if (this.#closed) throw new ClosedGeocoderError();
    const { body, parser } = standardizeRequest(this.#module, null, options);
    if (body.parts.length)
      throw new TypeError("standardizeMany takes texts, not structured parts");
    const chosen = await parserFor(parser, this.#parsers);
    const usable = (t) => typeof t === "string" && t.trim() !== "";
    let chunk = [];
    const flush = async function* (self) {
      const wanted = chunk.filter(
        (t) => usable(t) && chosen && self.#module.standardizeNeedsParser(t),
      );
      const parsed = await parseAll(chosen, wanted);
      const byText = new Map();
      wanted.forEach((t, i) => byText.set(t, parsed[i]));
      for (const t of chunk)
        yield self.#standardize({
          ...body,
          text: usable(t) ? t : "",
          parsed: usable(t) ? (byText.get(t) ?? null) : null,
        });
      chunk = [];
    };
    for await (const text of texts) {
      chunk.push(text);
      if (chunk.length === BATCH) yield* flush(this);
    }
    if (chunk.length) yield* flush(this);
  }
  async *reverseMany(points, options = {}) {
    if (this.#closed) throw new ClosedGeocoderError();
    for await (const point of points) {
      if (
        !point ||
        Array.isArray(point) ||
        !("lat" in point) ||
        !("lon" in point)
      )
        throw new TypeError("Each point must have named lat and lon fields");
      yield this.reverse({ lat: point.lat, lon: point.lon, ...options });
    }
  }
  async close() {
    if (this.#closed) return;
    this.#closed = true;
    // Pack handles are released synchronously; then the parsers' worker threads.
    for (const pack of this.#handles.values()) pack.free();
    this.#handles.clear();
    await closeParsers(this.#parsers);
  }
  [Symbol.asyncDispose]() {
    return this.close();
  }
}
