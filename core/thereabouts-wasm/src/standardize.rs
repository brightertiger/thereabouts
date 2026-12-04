//! `standardize` for Node: the host parses (it may await a model) and passes parts in.
use crate::{core_error, error, json};
use serde::Deserialize;
use std::sync::Arc;
use thereabouts_core::{Error, format::Pack, standardize as rules};
use wasm_bindgen::prelude::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    text: Option<String>,
    #[serde(default)]
    parts: Vec<(String, String)>,
    parsed: Option<Vec<(String, String)>>,
    level: String,
    resolution: i64,
    country: Option<String>,
    prefer: Option<String>,
}
fn options(
    level: &str,
    resolution: i64,
    country: Option<&str>,
    prefer: Option<&str>,
) -> Result<rules::Options, JsValue> {
    rules::Options::new(level, resolution, country, prefer)
        .map_err(|e| error("invalid_option", &e.to_string(), 2))
}
pub(crate) fn run(
    core: &Arc<Pack>,
    postal: Option<&Arc<Pack>>,
    request: &str,
) -> Result<String, JsValue> {
    let request: Request = serde_json::from_str(request)
        .map_err(|e| core_error(Error::Input(format!("Invalid standardize request: {e}"))))?;
    let opts = options(
        &request.level,
        request.resolution,
        request.country.as_deref(),
        request.prefer.as_deref(),
    )?;
    let parsed = request.parsed;
    let mut call = |_: &str| Ok(parsed.clone().unwrap_or_default());
    let parse: Option<rules::Parse<'_>> = if parsed.is_some() {
        Some(&mut call)
    } else {
        None
    };
    let record = rules::standardize(
        &rules::Packs {
            core,
            postal: postal.map(AsRef::as_ref),
        },
        &rules::Request {
            text: request.text.as_deref(),
            parts: &request.parts,
        },
        parse,
        &opts,
    )
    .map_err(|e| match e {
        Error::Input(message) if !rules::is_limit(&message) => {
            error("invalid_argument", &message, 2)
        }
        e => core_error(e),
    })?;
    json(&record)
}
/// Check the public options; throws `invalid_option` as a call would.
#[wasm_bindgen(js_name = standardizeOptions)]
#[allow(clippy::needless_pass_by_value)] // wasm-bindgen accepts owned optional strings.
pub fn standardize_options(
    level: &str,
    resolution: f64,
    country: Option<String>,
    prefer: Option<String>,
) -> Result<(), JsValue> {
    #[allow(clippy::cast_possible_truncation)]
    let resolution = if resolution.fract() == 0.0 && (0.0..=8.0).contains(&resolution) {
        resolution as i64
    } else {
        -1
    };
    options(level, resolution, country.as_deref(), prefer.as_deref()).map(|_| ())
}
/// Whether a call would hand this text to the parser.
#[wasm_bindgen(js_name = standardizeNeedsParser)]
#[must_use]
#[allow(clippy::needless_pass_by_value)] // wasm-bindgen accepts owned optional strings.
pub fn standardize_needs_parser(text: Option<String>) -> bool {
    rules::needs_parser(text.as_deref())
}
/// Render one `standardize` record and return its exit status.
#[wasm_bindgen(js_name = renderStandard)]
#[allow(clippy::needless_pass_by_value)] // wasm-bindgen accepts owned optional strings.
pub fn render_standard(
    value: &str,
    format: &str,
    fields: Option<String>,
    strict: bool,
) -> Result<i32, JsValue> {
    let value: serde_json::Value =
        serde_json::from_str(value).map_err(|e| crate::cli_error(e.into()))?;
    let format = format.parse().map_err(crate::cli_error)?;
    thereabouts_cli_core::render::standard(
        &value,
        format,
        fields.as_deref(),
        strict,
        &mut crate::host::Host,
    )
    .map_err(crate::cli_error)
}
