//! `nearest` for Node: the host passes the coordinate and `max_km` as numbers, so
//! non-finite values reach the core's validation, and the rest as JSON.
use crate::{core_error, error, json};
use serde::Deserialize;
use thereabouts_core::{
    Error,
    format::Pack,
    nearest::{DEFAULT_K, NearestKind, NearestQuery},
};
use wasm_bindgen::prelude::*;

const fn default_k() -> usize {
    DEFAULT_K
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    kind: String,
    #[serde(default = "default_k")]
    k: usize,
    country: Option<String>,
    airport_types: Option<Vec<String>>,
    min_population: Option<u64>,
}
/// The query with its options applied, at no coordinate yet.
pub(crate) fn query(max_km: Option<f64>, request: &str) -> Result<NearestQuery, JsValue> {
    let request: Request = serde_json::from_str(request)
        .map_err(|e| core_error(Error::Input(format!("Invalid nearest request: {e}"))))?;
    let kind = NearestKind::parse(&request.kind)
        .ok_or_else(|| error("invalid_option", "kind must be airport, city or postal", 2))?;
    Ok(NearestQuery {
        k: request.k,
        max_km,
        country: request.country,
        airport_types: request.airport_types,
        min_population: request.min_population,
        ..NearestQuery::new(f64::NAN, f64::NAN, kind)
    })
}
pub(crate) fn run(
    pack: &Pack,
    lat: f64,
    lon: f64,
    max_km: Option<f64>,
    request: &str,
) -> Result<String, JsValue> {
    let mut query = query(max_km, request)?;
    (query.lat, query.lon) = (lat, lon);
    json(&pack.nearest(&query).map_err(core_error)?)
}
/// Render one `nearest` or `timezone` result and return its exit status.
#[wasm_bindgen(js_name = renderPoint)]
#[allow(clippy::needless_pass_by_value)] // wasm-bindgen accepts owned optional strings.
pub fn render_point(
    verb: &str,
    value: &str,
    format: &str,
    fields: Option<String>,
    strict: bool,
) -> Result<i32, JsValue> {
    let value: serde_json::Value =
        serde_json::from_str(value).map_err(|e| crate::cli_error(e.into()))?;
    let format = format.parse().map_err(crate::cli_error)?;
    let render = if verb == "timezone" {
        thereabouts_cli_core::render::timezone
    } else {
        thereabouts_cli_core::render::nearest
    };
    render(
        &value,
        format,
        fields.as_deref(),
        strict,
        &mut crate::host::Host,
    )
    .map_err(crate::cli_error)
}
