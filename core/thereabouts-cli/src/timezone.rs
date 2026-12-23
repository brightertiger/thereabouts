//! `timezone`: one coordinate against the timezone pack, or core when that is absent.
use crate::{
    args::{Format, Global},
    error::{Error, Result},
    io::Io,
    store,
};
use std::path::{Path, PathBuf};
use thereabouts_core::format::Pack;

/// The timezone pack, else core; with neither, the missing family is `timezone`.
fn source(root: &Path) -> Result<(&'static str, PathBuf)> {
    for family in ["timezone", "core"] {
        match store::installed(root, family) {
            Err(Error::Missing(_)) => (),
            path => return Ok((family, path?)),
        }
    }
    Err(Error::Missing("timezone".into()))
}
pub(crate) fn run(
    lat: f64,
    lon: f64,
    root: &Path,
    global: &Global,
    format: Format,
    io: &mut dyn Io,
) -> Result<i32> {
    let (family, path) = source(root)?;
    let result = Pack::open(&path, false)
        .and_then(|pack| pack.timezone(lat, lon))
        .map_err(Error::from)
        .map_err(|e| e.at_pack(&path, family))?;
    thereabouts_cli_core::render::timezone(
        &serde_json::to_value(result)?,
        format,
        global.fields.as_deref(),
        global.strict,
        io,
    )
}
