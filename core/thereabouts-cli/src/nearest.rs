//! `nearest`: one coordinate or a file of them against the standalone nearest pack; no core.
use crate::{
    args::{Command, Format, Global},
    batch,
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
        ..
    } = command
    else {
        return Err(Error::Usage("Expected nearest arguments".into()));
    };
    let kind = NearestKind::parse(kind)
        .ok_or_else(|| Error::Usage("Use --kind airport|city|postal".into()))?;
    let at = |lat, lon| NearestQuery {
        k: *k,
        max_km: *max_km,
        country: country.clone(),
        airport_types: (!airport_type.is_empty()).then(|| airport_type.clone()),
        min_population: *min_population,
        ..NearestQuery::new(lat, lon, kind)
    };
    let path = store::installed(root, "nearest")?;
    let located = |e: Error| e.at_pack(&path, "nearest");
    let pack = Pack::open(&path, false).map_err(|e| located(e.into()))?;
    if let Some(source) = command.batch() {
        let mut lookup = |row: &batch::Query| {
            let batch::Query::Point(lat, lon) = row else {
                return Err(Error::Usage("nearest reads coordinates".into()));
            };
            Ok(batch::Answer::Nearest(pack.nearest(&at(*lat, *lon))?))
        };
        return batch::run(source, &mut lookup, global, format, io).map_err(located);
    }
    // The grammar requires both coordinates without a file.
    let (Some(lat), Some(lon)) = (*lat, *lon) else {
        return Err(Error::Usage("Expected nearest arguments".into()));
    };
    let result = pack.nearest(&at(lat, lon)).map_err(|e| located(e.into()))?;
    thereabouts_cli_core::render::nearest(
        &serde_json::to_value(result)?,
        format,
        global.fields.as_deref(),
        global.strict,
        io,
    )
}
