//! Filesystem adapter for the shared streaming batch policy.
use crate::{
    args::{Columns, Format, Global},
    error::{Error, Result},
    io::Io,
};
use std::{
    fs::File,
    io::{BufRead, BufReader},
};
pub(crate) use thereabouts_cli_core::batch::{Answer, Lookup, Query};

pub(crate) fn run<'a>(
    (verb, file, columns): (&str, &str, Columns),
    lookup: &'a mut Lookup<'a>,
    options: &Global,
    format: Format,
    io: &mut dyn Io,
) -> Result<i32> {
    let input: Option<Box<dyn BufRead>> = if file == "-" {
        None
    } else {
        Some(Box::new(BufReader::new(File::open(file).map_err(|e| {
            Error::Usage(format!("Cannot read input file {file}: {e}"))
        })?)))
    };
    let options = thereabouts_cli_core::batch::Options {
        filename: file.into(),
        verb: verb.into(),
        columns,
        evidence: options.evidence,
        strict: options.strict,
        fields: options.fields.clone(),
        format,
    };
    thereabouts_cli_core::batch::run(lookup, &options, input, io)
}
