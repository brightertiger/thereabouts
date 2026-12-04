//! `standardize`: the core's rules over core and, when installed, postal data. The
//! host may lend an address parser; without one the parser-free rules read the text.
use crate::{
    args::{Command, Format, Global},
    error::{Error, Result},
    io::Io,
    store,
};
use std::{path::Path, sync::Arc};
use thereabouts_core::{format::Pack, standardize as rules};

fn open(root: &Path, family: &str) -> Result<(Pack, std::path::PathBuf)> {
    let path = store::installed(root, family)?;
    let pack = Pack::open(&path, false)
        .map_err(Error::from)
        .map_err(|e| e.at_pack(&path, family))?;
    Ok((pack, path))
}

pub(crate) fn run(
    command: &Command,
    root: &Path,
    global: &Global,
    format: Format,
    io: &mut dyn Io,
) -> Result<i32> {
    let Command::Standardize {
        text,
        level,
        resolution,
        country,
        prefer,
        parser,
    } = command
    else {
        return Err(Error::Usage("Expected standardize arguments".into()));
    };
    let opts = rules::Options::new(
        level,
        i64::from(*resolution),
        country.as_deref(),
        prefer.as_deref(),
    )
    .map_err(|e| Error::Usage(e.to_string()))?;
    let (core, core_path) = open(root, "core")?;
    let core = Arc::new(core);
    let postal = match open(root, "postal") {
        Ok((pack, path)) => Some(
            pack.with_core(Arc::clone(&core))
                .map_err(Error::from)
                .map_err(|e| e.at_pack(&path, "postal"))?,
        ),
        Err(Error::Missing(_)) => None,
        Err(error) => return Err(error),
    };
    let mut lent = match parser.as_str() {
        "none" => None,
        _ if !rules::needs_parser(Some(text)) => None,
        "auto" => io.parser(None).transpose()?,
        model => Some(io.parser(Some(model)).ok_or_else(|| {
            Error::Usage("--parser PATH needs the Python client with repostal installed".into())
        })??),
    };
    let lending = lent.is_some();
    let mut failure = None;
    let record = {
        let mut call = |t: &str| -> thereabouts_core::Result<Vec<rules::Part>> {
            lent.as_mut()
                .map_or_else(|| Ok(vec![]), |p| p(t))
                .map_err(|e| {
                    failure = Some(e);
                    thereabouts_core::Error::Internal("parser failed".into())
                })
        };
        let parse: Option<rules::Parse<'_>> = if lending { Some(&mut call) } else { None };
        rules::standardize(
            &rules::Packs {
                core: &core,
                postal: postal.as_ref(),
            },
            &rules::Request {
                text: Some(text),
                parts: &[],
            },
            parse,
            &opts,
        )
    };
    if let Some(error) = failure {
        return Err(error);
    }
    let record = record.map_err(|e| match e {
        thereabouts_core::Error::Missing => Error::Missing("postal".into()),
        e => Error::from(e).at_pack(&core_path, "core"),
    })?;
    thereabouts_cli_core::render::standard(
        &serde_json::to_value(record)?,
        format,
        global.fields.as_deref(),
        global.strict,
        io,
    )
}
