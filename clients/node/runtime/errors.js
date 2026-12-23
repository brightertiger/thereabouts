export class ThereaboutsError extends Error {
  constructor(message, code, options) {
    super(message, options);
    this.name = new.target.name;
    this.code = code;
  }
}
// `timezone` has two ways forward; the native command prints the same text without npx.
const TIMEZONE_MISSING = `timezone data is not installed. Install one of:
npx thereabouts data install core      # answers on land, in every release
npx thereabouts data install timezone  # small, also covers open water`;
export class DataNotInstalledError extends ThereaboutsError {
  constructor(family = "core") {
    super(
      family === "timezone"
        ? TIMEZONE_MISSING
        : `${family} data is not installed. Install it once with: npx thereabouts data install ${family}`,
      "data_not_installed",
    );
    this.family = family;
    this.exitCode = 3;
  }
}
export class IncompatibleDataError extends ThereaboutsError {
  constructor(message, options) {
    super(message, "incompatible_data", options);
    this.exitCode = 4;
  }
}
export class CorruptPackError extends ThereaboutsError {
  constructor(message, options) {
    super(message, "corrupt_pack", options);
    this.exitCode = 4;
  }
}
export class ResourceLimitError extends ThereaboutsError {
  constructor(message, options) {
    super(message, "resource_limit", options);
    this.exitCode = 6;
  }
}
export class ClosedGeocoderError extends ThereaboutsError {
  constructor() {
    super("Geocoder is closed", "closed_geocoder");
    this.exitCode = 4;
  }
}
export class InvalidInputError extends ThereaboutsError {
  constructor(message, options) {
    super(message, "invalid_input", options);
    this.exitCode = 2;
  }
}
// A library invariant failed (a poisoned lock): a bug, never pack damage.
export class InternalError extends ThereaboutsError {
  constructor(message, options) {
    super(message, "internal_error", options);
    this.exitCode = 70;
  }
}
export class PackNotFoundError extends ThereaboutsError {
  constructor(message, options) {
    super(message, "pack_not_found", options);
    this.exitCode = 4;
  }
}
// Classes by core failure code; a test checks this against the Rust kind table.
export const CLASSES = {
  data_not_installed: DataNotInstalledError,
  pack_not_found: PackNotFoundError,
  incompatible_data: IncompatibleDataError,
  corrupt_pack: CorruptPackError,
  closed_geocoder: ClosedGeocoderError,
  invalid_input: InvalidInputError,
  resource_limit: ResourceLimitError,
  internal_error: InternalError,
};
export function convert(error) {
  if (error instanceof ThereaboutsError) return error;
  if (error.code === "data_not_installed") return new DataNotInstalledError();
  const Type = CLASSES[error.code] ?? CorruptPackError;
  return new Type(error.message, { cause: error });
}
export function usage(message) {
  return Object.assign(new Error(message), { exitCode: 2 });
}
export function integrity(message) {
  return Object.assign(new CorruptPackError(message), { exitCode: 4 });
}
export function atPack(error, filename, family) {
  const converted = convert(error);
  // Descriptor exhaustion is an environment limit; repair advice would mislead.
  if (converted instanceof ResourceLimitError) return converted;
  converted.message = `Unusable ${family} pack at ${filename}: ${converted.message}\nthereabouts data verify --full\nthereabouts data remove ${family} --yes && thereabouts data install ${family}`;
  return converted;
}
