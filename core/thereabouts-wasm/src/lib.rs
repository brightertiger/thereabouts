//! Node supplies positioned IO; WASM owns pack admission, lookups and CLI policy.
mod host;
mod nearest;
mod query;
mod standardize;
use std::sync::Arc;
use thereabouts_core::{
    Error,
    format::{Pack, manifest, reader::Reader},
};
use wasm_bindgen::prelude::*;

fn error(code: &str, message: &str, exit: i32) -> JsValue {
    let value = js_sys::Error::new(message);
    let _ = js_sys::Reflect::set(&value, &"code".into(), &code.into());
    let _ = js_sys::Reflect::set(&value, &"exitCode".into(), &exit.into());
    value.into()
}
#[allow(clippy::needless_pass_by_value)] // map_err consumes the core failure.
fn core_error(e: Error) -> JsValue {
    error(e.code(), &e.to_string(), e.exit_code())
}
#[allow(clippy::needless_pass_by_value)] // map_err consumes the CLI failure.
fn cli_error(e: thereabouts_cli_core::error::Error) -> JsValue {
    if matches!(&e, thereabouts_cli_core::error::Error::Io(io) if io.kind() == std::io::ErrorKind::BrokenPipe)
    {
        return error("EPIPE", &e.to_string(), 0);
    }
    error("cli_error", &e.to_string(), e.exit_code())
}
/// Archive refusals are pack integrity failures; descriptor exhaustion keeps its kind.
#[allow(clippy::needless_pass_by_value)] // map_err consumes the archive failure.
fn archive_error(e: thereabouts_cli_core::error::Error) -> JsValue {
    match e {
        thereabouts_cli_core::error::Error::Pack(e) => core_error(e),
        thereabouts_cli_core::error::Error::Integrity(message) => {
            error("corrupt_pack", &message, 4)
        }
        e => cli_error(e),
    }
}
fn json<T: serde::Serialize>(value: &T) -> Result<String, JsValue> {
    serde_json::to_string(value).map_err(|e| core_error(e.into()))
}
/// An explicitly closed handle releases shards and their host file descriptors.
#[wasm_bindgen]
pub struct Geocoder {
    pack: Option<Arc<Pack>>,
}
impl Geocoder {
    fn get(&self) -> Result<&Arc<Pack>, JsValue> {
        self.pack.as_ref().ok_or_else(|| core_error(Error::Closed))
    }
}
#[wasm_bindgen]
impl Geocoder {
    /// Open one family without loading payloads or implicitly fetching data.
    #[wasm_bindgen(js_name = open)]
    pub fn open(path: &str, verify: bool) -> Result<Self, JsValue> {
        let root = host::root(path).map_err(core_error)?;
        let pack = Pack::open_with(&Reader::new(&root, Arc::new(host::Host)), verify)
            .map_err(core_error)?;
        Ok(Self {
            pack: Some(Arc::new(pack)),
        })
    }
    /// Check the installed core namespace before enriching a forward pack.
    #[wasm_bindgen(js_name = openWithCore)]
    pub fn open_with_core(path: &str, verify: bool, core: &Self) -> Result<Self, JsValue> {
        let root = host::root(path).map_err(core_error)?;
        let pack = Pack::open_with(&Reader::new(&root, Arc::new(host::Host)), verify)
            .and_then(|p| p.with_core(Arc::clone(core.get().map_err(|_| Error::Closed)?)))
            .map_err(core_error)?;
        Ok(Self {
            pack: Some(Arc::new(pack)),
        })
    }
    /// Close is idempotent; future calls fail with `closed_geocoder`.
    pub fn close(&mut self) {
        self.pack = None;
    }
    /// Numeric coordinates retain IEEE invalid values for the core's validation.
    pub fn reverse(&self, lat: f64, lon: f64, evidence: bool) -> Result<String, JsValue> {
        json(
            &self
                .get()?
                .reverse(lat, lon, evidence)
                .map_err(core_error)?,
        )
    }
    /// Typed dispatch of one explicit forward verb or H3 cell.
    pub fn query(&self, request: &str) -> Result<String, JsValue> {
        let query: query::Query = serde_json::from_str(request)
            .map_err(|e| core_error(Error::Input(format!("Invalid query request: {e}"))))?;
        json(&query.run(self.get()?).map_err(core_error)?)
    }
    /// `standardize` over core data only; parsed parts come from the host.
    pub fn standardize(&self, request: &str) -> Result<String, JsValue> {
        standardize::run(self.get()?, None, request)
    }
    /// `standardize` over core and postal data.
    #[wasm_bindgen(js_name = standardizeWithPostal)]
    pub fn standardize_with_postal(&self, postal: &Self, request: &str) -> Result<String, JsValue> {
        standardize::run(self.get()?, Some(postal.get()?), request)
    }
    /// The k nearest records of one kind; `max_km` stays numeric for the core's checks.
    pub fn nearest(
        &self,
        lat: f64,
        lon: f64,
        max_km: Option<f64>,
        request: &str,
    ) -> Result<String, JsValue> {
        nearest::run(self.get()?, lat, lon, max_km, request)
    }
    /// The timezone at a coordinate, from a timezone or core pack.
    pub fn timezone(&self, lat: f64, lon: f64) -> Result<String, JsValue> {
        json(&self.get()?.timezone(lat, lon).map_err(core_error)?)
    }
    /// Stream CSV or NDJSON from the host's line reader through the portable parser and
    /// renderer. `request` holds the verb's scalar options, as `query` or `nearest` take
    /// them; `max_km` stays numeric for the core's checks.
    pub fn batch(&self, options: &str, request: &str, max_km: Option<f64>) -> Result<i32, JsValue> {
        use thereabouts_cli_core::batch::{Answer, Options, Query, run};
        let options: Options = serde_json::from_str(options).map_err(|e| cli_error(e.into()))?;
        let pack = self.get()?;
        if options.verb == "nearest" {
            let mut query = nearest::query(max_km, request)?;
            let mut lookup = |row: &Query| {
                if let Query::Point(lat, lon) = row {
                    (query.lat, query.lon) = (*lat, *lon);
                }
                Ok(Answer::Nearest(pack.nearest(&query)?))
            };
            return run(&mut lookup, &options, None, &mut host::Host).map_err(cli_error);
        }
        if options.verb == "timezone" {
            let mut lookup = |row: &Query| {
                let (lat, lon) = match row {
                    Query::Point(lat, lon) => (*lat, *lon),
                    Query::Text(..) => (f64::NAN, f64::NAN),
                };
                Ok(Answer::Timezone(pack.timezone(lat, lon)?))
            };
            return run(&mut lookup, &options, None, &mut host::Host).map_err(cli_error);
        }
        let query: query::Query = serde_json::from_str(request)
            .map_err(|e| core_error(Error::Input(format!("Invalid query request: {e}"))))?;
        let mut lookup = |row: &Query| {
            Ok(Answer::Place(Box::new(match row {
                Query::Point(lat, lon) => pack.reverse(*lat, *lon, options.evidence)?,
                Query::Text(text, context) => query.at(text, context).run(pack)?,
            })))
        };
        run(&mut lookup, &options, None, &mut host::Host).map_err(cli_error)
    }
}
/// Shared field registry; Node does not carry a second list.
#[wasm_bindgen(js_name = fields)]
#[must_use]
pub fn fields() -> String {
    thereabouts_cli_core::render::FIELDS.join("\n")
}
/// Portable scalar result rendering and exit status.
#[wasm_bindgen(js_name = render)]
#[allow(clippy::needless_pass_by_value)] // wasm-bindgen accepts owned optional strings.
pub fn render(
    value: &str,
    format: &str,
    fields: Option<String>,
    strict: bool,
) -> Result<i32, JsValue> {
    let value: serde_json::Value = serde_json::from_str(value).map_err(|e| cli_error(e.into()))?;
    let format = format.parse().map_err(cli_error)?;
    let selected = thereabouts_cli_core::render::fields(fields.as_deref()).map_err(cli_error)?;
    let mut renderer = thereabouts_cli_core::render::Renderer::new(format, false);
    if let Some(columns) = &selected {
        renderer.columns(columns.clone());
    }
    renderer
        .row(
            &thereabouts_cli_core::render::select(&value, selected.as_deref()),
            &mut host::Host,
        )
        .map_err(cli_error)?;
    renderer.finish(&mut host::Host).map_err(cli_error)?;
    let status = value
        .get("status")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(|e| cli_error(e.into()))?;
    Ok(status.map_or(0, |s| thereabouts_cli_core::exit(s, strict)))
}
/// Read and validate manifest and sizes, optionally all artifact hashes/structures.
#[wasm_bindgen(js_name = packInfo)]
pub fn pack_info(path: &str, full: bool) -> Result<String, JsValue> {
    let root = host::root(path).map_err(core_error)?;
    let reader = Reader::new(&root, Arc::new(host::Host));
    let info = if full {
        thereabouts_core::format::verify::verify_with(&reader)
    } else {
        manifest::read_with(&reader)
    };
    json(&info.map_err(core_error)?)
}

/// Render management records with one shared header; rows carry no lookup status.
#[wasm_bindgen(js_name = renderRows)]
pub fn render_rows(rows: &str, format: &str) -> Result<(), JsValue> {
    let rows: Vec<serde_json::Value> =
        serde_json::from_str(rows).map_err(|e| cli_error(e.into()))?;
    let mut renderer =
        thereabouts_cli_core::render::Renderer::new(format.parse().map_err(cli_error)?, false);
    for row in rows {
        renderer.row(&row, &mut host::Host).map_err(cli_error)?;
    }
    renderer.finish(&mut host::Host).map_err(cli_error)
}

/// A declared unpacked size from JavaScript: a positive safe integer.
fn declared_size(value: f64) -> Result<u64, JsValue> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    if value.is_finite() && (1.0..=9_007_199_254_740_991.0).contains(&value) && value.fract() == 0.0
    {
        Ok(value as u64)
    } else {
        Err(error("corrupt_pack", "Invalid unpacked archive size", 4))
    }
}
/// Every extracted file with its digest, as the installers compare them.
fn extracted(summary: &thereabouts_cli_core::archive::Summary) -> Result<String, JsValue> {
    let files = summary
        .entries
        .iter()
        .map(|e| serde_json::json!({"path": e.path, "size": e.size, "sha256": e.sha256}))
        .collect::<Vec<_>>();
    json(&serde_json::json!({"unpacked_size": summary.unpacked_size, "files": files}))
}
/// Expand a checksum-verified release archive into an empty staging directory through the
/// shared Rust reader; returns every extracted file with its digest.
#[wasm_bindgen(js_name = extractArchive)]
pub fn extract_archive(
    archive: &str,
    staging: &str,
    unpacked_size: f64,
) -> Result<String, JsValue> {
    use thereabouts_cli_core::archive;
    let declared = declared_size(unpacked_size)?;
    // The download lives in the store, whose own path may pass through a symlink.
    let input = host::File::open(&host::root(archive).map_err(core_error)?)
        .map_err(|e| archive_error(e.into()))?;
    let summary = archive::extract(
        std::io::BufReader::with_capacity(1 << 20, input),
        &mut host::Staging { root: staging },
        declared,
    )
    .map_err(archive_error)?;
    extracted(&summary)
}
/// Expand a checksum-verified dataset table zip into a staging directory through the
/// shared Rust reader; returns every extracted file with its digest.
#[wasm_bindgen(js_name = extractZip)]
pub fn extract_zip(zip: &str, staging: &str, unpacked_size: f64) -> Result<String, JsValue> {
    let declared = declared_size(unpacked_size)?;
    let input = host::File::open(&host::root(zip).map_err(core_error)?)
        .map_err(|e| archive_error(e.into()))?;
    let summary = thereabouts_cli_core::zip::extract(
        std::io::BufReader::with_capacity(1 << 20, input),
        &mut host::Staging { root: staging },
        declared,
    )
    .map_err(archive_error)?;
    extracted(&summary)
}

/// Transport caps and the default release URL, defined once in the shared CLI core.
#[wasm_bindgen(js_name = transport)]
pub fn transport() -> Result<String, JsValue> {
    use thereabouts_cli_core::{lifecycle, transport};
    json(&serde_json::json!({
        "max_archive_bytes": transport::MAX_ARCHIVE_BYTES,
        "max_unpacked_bytes": transport::MAX_UNPACKED_BYTES,
        "default_release_url": transport::DEFAULT_RELEASE_URL,
        "github_api_url": transport::GITHUB_API_URL,
        "github_api_variable": transport::GITHUB_API_VARIABLE,
        "github_api_version": transport::GITHUB_API_VERSION,
        "token_variables": transport::TOKEN_VARIABLES,
        "index_format": transport::INDEX_FORMAT,
        "archive_suffix": transport::ARCHIVE_SUFFIX,
        "retry_delays_ms": lifecycle::RETRY_DELAYS_MS,
        "retry_reset_bytes": lifecycle::RETRY_RESET_BYTES,
        "redraw_ms": lifecycle::REDRAW_MS,
        "update_available_exit": lifecycle::UPDATE_AVAILABLE_EXIT,
        "dataset_manifest": thereabouts_cli_core::zip::MANIFEST,
        "dataset_manifest_format": thereabouts_cli_core::zip::MANIFEST_FORMAT,
    }))
}

/// Wording of one install, update or prune event, the same in every host.
#[wasm_bindgen(js_name = lifecycleText)]
pub fn lifecycle_text(event: &str) -> Result<String, JsValue> {
    let event: thereabouts_cli_core::lifecycle::Event =
        serde_json::from_str(event).map_err(|e| cli_error(e.into()))?;
    Ok(event.to_string())
}
/// Whole months from a `YYYY.MM` data version to `now_ms`; undefined when it is no date.
#[wasm_bindgen(js_name = ageMonths)]
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn age_months(version: &str, now_ms: f64) -> Option<u32> {
    thereabouts_cli_core::lifecycle::age_months(version, now_ms as u64)
        .and_then(|months| months.try_into().ok())
}

/// The core's failure-kind table: code, exit status and the class Node raises.
#[wasm_bindgen(js_name = errorKinds)]
pub fn error_kinds() -> Result<String, JsValue> {
    json(
        &thereabouts_core::error::KINDS
            .iter()
            .map(|k| serde_json::json!({"code": k.code, "exit": k.exit, "class": k.class}))
            .collect::<Vec<_>>(),
    )
}

/// Shared lease bounds; host IO uses the same wire format and recovery algorithm.
#[wasm_bindgen(js_name = lockPolicy)]
pub fn lock_policy() -> Result<String, JsValue> {
    use thereabouts_cli_core::lease;
    json(&serde_json::json!({"max_bytes":lease::MAX_BYTES,"max_depth":lease::MAX_RECOVERY_DEPTH}))
}
/// Parse a bounded record without probing processes inside WASM.
#[wasm_bindgen(js_name = lockState)]
pub fn lock_state(contents: &str, modified_ms: f64, now_ms: f64) -> Result<String, JsValue> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    json(&thereabouts_cli_core::lease::state(
        contents,
        modified_ms as u64,
        now_ms as u64,
    ))
}
/// Coordinate reapers of the exact same record across native and Node.
#[wasm_bindgen(js_name = lockRecoveryName)]
#[must_use]
pub fn lock_recovery_name(name: &str, contents: &str) -> String {
    thereabouts_cli_core::lease::recovery_name(name, contents)
}

/// Export the normative command tree without a second JS description.
#[wasm_bindgen(js_name = grammar)]
#[must_use]
pub fn grammar() -> String {
    thereabouts_cli_core::grammar::description().into()
}
/// Shared argv validation and diagnostic wording; no data is opened.
#[wasm_bindgen(js_name = parseArgs)]
pub fn parse_args(argv: &str) -> Result<String, JsValue> {
    let argv = serde_json::from_str::<Vec<String>>(argv).map_err(|e| cli_error(e.into()))?;
    json(&thereabouts_cli_core::grammar::parse(&argv).map_err(cli_error)?)
}
/// Command help has the same first line, flags and formatting in every host.
#[wasm_bindgen(js_name = commandHelp)]
pub fn command_help(command: &str) -> Result<String, JsValue> {
    thereabouts_cli_core::grammar::help(command).map_err(cli_error)
}

/// Return shared store path components; Node owns native path resolution.
#[wasm_bindgen(js_name = storeDirectory)]
#[allow(clippy::needless_pass_by_value)]
pub fn store_directory(
    explicit: Option<String>,
    platform: &str,
    environment: &str,
) -> Result<String, JsValue> {
    let env: std::collections::BTreeMap<String, String> =
        serde_json::from_str(environment).map_err(|e| cli_error(e.into()))?;
    json(
        &thereabouts_cli_core::directory::components(explicit.as_deref(), platform, |key| {
            env.get(key).cloned()
        })
        .map_err(cli_error)?,
    )
}
