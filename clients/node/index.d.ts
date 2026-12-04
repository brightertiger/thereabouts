/// <reference lib="esnext.disposable" />
export type Status =
  | "matched"
  | "ambiguous"
  | "not_found"
  | "invalid_input"
  | "unsupported_granularity";
export type Kind =
  | "cell"
  | "city"
  | "postal"
  | "airport"
  | "trade_location"
  | "ip_range"
  | "phone_prefix"
  | "plate";
export type Match =
  | "exact"
  | "alternate_name"
  | "fuzzy"
  | "contained"
  | "nearest"
  | "nearest_distant";
export type Family =
  | "core"
  | "postal"
  | "airports"
  | "locode"
  | "phone"
  | "ip"
  | "plates";
export interface Point {
  readonly lat: number;
  readonly lon: number;
}
export interface Country {
  readonly code: string;
  readonly code3: string | null;
  readonly name: string;
}
export interface State {
  readonly code: string | null;
  readonly name: string;
}
export interface City {
  readonly id: string;
  readonly name: string;
  readonly name_en: string | null;
  readonly kind: string;
  readonly population: number | null;
  readonly point: Point | null;
}
export type Json =
  | null
  | boolean
  | number
  | string
  | readonly Json[]
  | { readonly [key: string]: Json };
export interface Evidence {
  readonly stored_cell: string | null;
  readonly country_id: string | null;
  readonly state_id: string | null;
  readonly city_id: string | null;
  readonly city_method: string | null;
  readonly land_method: string | null;
  readonly reason: string | null;
  readonly timezones: readonly string[];
  readonly source_ids: Json;
}
export interface Result {
  readonly status: Status;
  readonly kind: Kind;
  readonly match: Match | null;
  readonly country: Country | null;
  readonly state: State | null;
  readonly city: City | null;
  readonly timezone: string | null;
  readonly point: Point | null;
  readonly cell: string | null;
  readonly distance_band: {
    readonly greater_than_km: number;
    readonly at_most_km: number;
  } | null;
  readonly candidates: readonly Result[];
  readonly rank_basis: string | null;
  readonly hint?: string;
  readonly evidence?: Evidence;
}
export interface Options {
  evidence?: boolean;
}
export interface CountryOptions extends Options {
  country?: string;
}
export interface OpenOptions {
  dataDir?: string;
  pack?: string;
  packs?: Partial<Record<Family, string>>;
  verify?: boolean;
}
export class Geocoder {
  private constructor();
  static open(options?: OpenOptions): Promise<Geocoder>;
  reverse(point: Point & Options): Promise<Result>;
  fromH3(cell: string, options?: Options): Promise<Result>;
  postal(code: string, options?: CountryOptions): Promise<Result>;
  airport(
    code: string,
    options?: CountryOptions & {
      scheme?: "iata" | "icao" | "gps" | "local" | "ident";
    },
  ): Promise<Result>;
  locode(code: string, options?: CountryOptions): Promise<Result>;
  phone(number: string, options?: CountryOptions): Promise<Result>;
  ip(address: string, options?: Options): Promise<Result>;
  plate(
    text: string,
    options?: CountryOptions & { series?: string },
  ): Promise<Result>;
  /** Finds towns and cities by name. Street addresses are not supported. */
  geocode(
    text: string,
    options?: CountryOptions & {
      subdivision?: string;
      limit?: number;
      prefer?: "population";
      scope?: "cities";
    },
  ): Promise<Result>;
  /** Free text, structured parts, a coordinate pair or an H3 cell to one standard
   * record: country, subdivision and city with ISO codes, and an H3 cell. */
  standardize(
    text: string | null,
    options?: StandardizeOptions & StructuredParts,
  ): Promise<Standard>;
  /** One record per input, in order; texts are parsed 256 at a time. */
  standardizeMany(
    texts: Iterable<string | null> | AsyncIterable<string | null>,
    options?: StandardizeOptions,
  ): AsyncIterable<Standard>;
  reverseMany(
    points: Iterable<Point> | AsyncIterable<Point>,
    options?: Options,
  ): AsyncIterable<Result>;
  close(): Promise<void>;
  [Symbol.asyncDispose](): Promise<void>;
}
export type StandardLevel = "country" | "state" | "city";
export type StandardStatus =
  | "matched"
  | "ambiguous"
  | "not_found"
  | "invalid_input";
/** Text in, labelled parts out: `[label, value]` pairs with libpostal's labels, or a
 * repostal result. May be async. */
export type Parser = (
  text: string,
) =>
  | readonly (readonly [string, string])[]
  | { readonly components: readonly { label: string; value: string }[] }
  | Promise<
      | readonly (readonly [string, string])[]
      | { readonly components: readonly { label: string; value: string }[] }
    >;
export interface StandardizeOptions {
  /** Finest level to resolve (default "city"). */
  level?: StandardLevel;
  /** H3 resolution of the answer's cell, 0 to 8 (default 8). */
  resolution?: number;
  /** A hard filter: country name, alias or ISO code. */
  country?: string | null;
  prefer?: "population" | null;
  /** "auto" (repostal when installed, the default), a repostal model, a function,
   * or null for the parser-free rules. */
  parser?: "auto" | string | Parser | null;
}
export interface StructuredParts {
  city?: string | null;
  state?: string | null;
  postal?: string | null;
}
export interface StandardFields {
  readonly level: StandardLevel | null;
  readonly country: {
    readonly alpha2: string;
    readonly alpha3: string | null;
    readonly numeric: string | null;
    readonly name: string;
  } | null;
  /** `iso_3166_2` is null when the name does not match ISO 3166-2; `source_code`
   * is the code the data uses. */
  readonly subdivision: {
    readonly iso_3166_2: string | null;
    readonly name: string | null;
    readonly source_code: string;
  } | null;
  readonly city: {
    readonly id: string;
    readonly name: string;
    readonly name_en: string | null;
  } | null;
  readonly timezone: string | null;
  readonly h3: string | null;
  readonly formatted: string | null;
  readonly components: readonly {
    readonly text: string;
    readonly level: StandardLevel | "postal";
    readonly match: string;
  }[];
  readonly unparsed: readonly string[];
  readonly candidates: readonly StandardFields[];
}
/** The standard record, the shape of Python's `Standard.to_dict()`. */
export interface Standard {
  readonly status: StandardStatus;
  readonly standard: StandardFields;
}
export function reverse(point: Point & Options): Promise<Result>;
export class ThereaboutsError extends Error {
  readonly code: string;
}
export class DataNotInstalledError extends ThereaboutsError {
  readonly family: Family;
}
export class IncompatibleDataError extends ThereaboutsError {}
export class CorruptPackError extends ThereaboutsError {}
export class ClosedGeocoderError extends ThereaboutsError {}
export class PackNotFoundError extends ThereaboutsError {}
/** The process ran out of file descriptors; raise the open-file limit. */
export class ResourceLimitError extends ThereaboutsError {}
/** A value could not be encoded or looked up; the pack itself is fine. */
export class InvalidInputError extends ThereaboutsError {}
/** A library invariant failed, such as a poisoned lock; please report it. */
export class InternalError extends ThereaboutsError {}
