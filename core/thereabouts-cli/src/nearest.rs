//! `nearest`: one coordinate against the standalone nearest pack; no core, no batch.
use crate::{
    args::{Command, Format, Global},
    error::{Error, Result},
    io::Io,
    store,
};
use std::path::Path;
use thereabouts_core::{
    format::Pack,
    nearest::{NearestKind, NearestQuery},
};

pub(crate) fn run(
    command: &Command,
    root: &Path,
    global: &Global,
    format: Format,
    io: &mut dyn Io,
) -> Result<i32> {
    let Command::Nearest {
        lat,
        lon,
        kind,
        k,
        max_km,
        country,
        airport_type,
        min_population,
    } = command
    else {
        return Err(Error::Usage("Expected nearest arguments".into()));
    };
    let kind = NearestKind::parse(kind)
        .ok_or_else(|| Error::Usage("Use --kind airport|city|postal".into()))?;
    let query = NearestQuery {
        k: *k,
        max_km: *max_km,
        country: country.clone(),
        airport_types: (!airport_type.is_empty()).then(|| airport_type.clone()),
        min_population: *min_population,
        ..NearestQuery::new(*lat, *lon, kind)
    };
    let path = store::installed(root, "nearest")?;
    let result = Pack::open(&path, false)
        .and_then(|pack| pack.nearest(&query))
        .map_err(Error::from)
        .map_err(|e| e.at_pack(&path, "nearest"))?;
    thereabouts_cli_core::render::nearest(
        &serde_json::to_value(result)?,
        format,
        global.fields.as_deref(),
        global.strict,
        io,
    )
}
