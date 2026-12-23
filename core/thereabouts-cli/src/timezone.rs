//! `timezone`: one coordinate or a file of them against the timezone pack, or core when that is absent.
use crate::{
    args::{Command, Format, Global},
    batch,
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
    command: &Command,
    root: &Path,
    global: &Global,
    format: Format,
    io: &mut dyn Io,
) -> Result<i32> {
    let (family, path) = source(root)?;
    let located = |e: Error| e.at_pack(&path, family);
    let pack = Pack::open(&path, false).map_err(|e| located(e.into()))?;
    if let Some(source) = command.batch() {
        let mut lookup = |row: &batch::Query| {
            let batch::Query::Point(lat, lon) = row else {
                return Err(Error::Usage("timezone reads coordinates".into()));
            };
            Ok(batch::Answer::Timezone(pack.timezone(*lat, *lon)?))
        };
        return batch::run(source, &mut lookup, global, format, io).map_err(located);
    }
    // The grammar requires both coordinates without a file.
    let Command::Timezone {
        lat: Some(lat),
        lon: Some(lon),
        ..
    } = command
    else {
        return Err(Error::Usage("Expected timezone arguments".into()));
    };
    let result = pack.timezone(*lat, *lon).map_err(|e| located(e.into()))?;
    thereabouts_cli_core::render::timezone(
        &serde_json::to_value(result)?,
        format,
        global.fields.as_deref(),
        global.strict,
        io,
    )
}
