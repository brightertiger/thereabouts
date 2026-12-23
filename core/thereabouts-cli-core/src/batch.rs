//! Reverse batches consume one row at a time and preserve named input columns.
use crate::{
    Format,
    error::{Error, Result},
    io::Io,
    render::{self, Renderer},
};
use serde_json::{Map, Value};
use std::{
    cell::{Cell, RefCell},
    io::{self, BufRead, BufReader, Cursor, Read},
};
use thereabouts_core::{
    format::Pack,
    result::{LookupResult, Status},
};

/// Input and output policy; paths are labels only and never opened here.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Options {
    /// Filename used for explicit NDJSON extension detection; "-" denotes stdin.
    pub filename: String,
    /// Explicit latitude header; automatic names are otherwise exact.
    pub lat_col: Option<String>,
    /// Explicit longitude header.
    pub lon_col: Option<String>,
    /// Include source details in structured output.
    pub evidence: bool,
    /// Exit one on any miss when no row failed.
    pub strict: bool,
    /// Comma-separated ordered public field paths.
    pub fields: Option<String>,
    /// Explicit output format after host TTY selection.
    pub format: Format,
}

struct Input<'a, 'host> {
    host: &'a RefCell<&'host mut dyn Io>,
    file: Option<Box<dyn BufRead>>,
    pending: Cursor<Vec<u8>>,
    /// Lines read so far; shared because the CSV reader owns the input.
    lines: &'a Cell<u64>,
}
impl Input<'_, '_> {
    /// Append one raw line. A failed read names its line and ends the batch.
    fn line(&mut self, line: &mut Vec<u8>) -> io::Result<usize> {
        let read = if let Some(file) = &mut self.file {
            file.read_until(b'\n', line)
        } else {
            self.host.borrow_mut().read_line_bytes(line)
        };
        let number = self.lines.get() + 1;
        let size = read.map_err(|e| {
            io::Error::other(format!(
                "Cannot read input line {number}: {e}; batch stopped"
            ))
        })?;
        if size > 0 {
            self.lines.set(number);
        }
        Ok(size)
    }
}
impl Read for Input<'_, '_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        if self.pending.position() == self.pending.get_ref().len() as u64 {
            let mut line = Vec::new();
            self.line(&mut line)?;
            self.pending = Cursor::new(line);
        }
        self.pending.read(buffer)
    }
}
struct Output<'a> {
    pack: &'a Pack,
    options: &'a Options,
    fields: Option<Vec<String>>,
    renderer: Renderer,
    format: Format,
    failed: bool,
    missed: bool,
    input_fields: Vec<String>,
}
impl Output<'_> {
    fn row(
        &mut self,
        mut input: Map<String, Value>,
        coords: Option<(f64, f64)>,
        why: Option<String>,
        io: &mut dyn Io,
    ) -> Result<()> {
        if input.keys().any(|k| k.starts_with("thereabouts_")) {
            return Err(Error::Usage(
                "Input columns beginning thereabouts_ are reserved for results".into(),
            ));
        }
        for name in &self.input_fields {
            input.entry(name.clone()).or_insert(Value::Null);
        }
        let answer = if let Some((lat, lon)) = coords {
            self.pack.reverse(lat, lon, self.options.evidence)?
        } else {
            let mut invalid = LookupResult::empty(Status::InvalidInput);
            invalid.hint =
                Some(why.unwrap_or_else(|| "Each row requires numeric lat and lon".into()));
            invalid
        };
        self.failed |= crate::exit(answer.status, false) == 2;
        self.missed |= answer.status == Status::NotFound;
        let mut result = serde_json::to_value(answer)?;
        if let Some(object) = result.as_object_mut() {
            object.entry("hint").or_insert(Value::Null);
            object.entry("timezones").or_insert(Value::Null);
            if self.options.evidence {
                object.entry("evidence").or_insert(Value::Null);
            }
        }
        let mut columns = if self.input_fields.is_empty() {
            input.keys().cloned().collect()
        } else {
            self.input_fields.clone()
        };
        let selected = self.fields.clone().unwrap_or_else(|| {
            if self.format == Format::Table {
                crate::table::columns(&result, true)
            } else {
                render::ordered(&result)
            }
        });
        columns.extend(selected.into_iter().map(|k| format!("thereabouts_{k}")));
        self.renderer.columns(columns);
        if let Value::Object(fields) = render::select(&result, self.fields.as_deref()) {
            input.extend(
                fields
                    .into_iter()
                    .map(|(k, v)| (format!("thereabouts_{k}"), v)),
            );
        }
        self.renderer.row(&Value::Object(input), io)
    }
}
fn numeric(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64)
}
fn column(headers: &csv::StringRecord, explicit: Option<&str>, accepted: &[&str]) -> Result<usize> {
    let matches: Vec<_> = headers
        .iter()
        .enumerate()
        .filter(|(_, v)| explicit.map_or_else(|| accepted.contains(v), |wanted| *v == wanted))
        .collect();
    if matches.len() != 1 {
        return Err(Error::Usage(
            "CSV coordinate headers are absent or ambiguous; specify --lat-col and --lon-col"
                .into(),
        ));
    }
    matches
        .first()
        .map(|(i, _)| *i)
        .ok_or_else(|| Error::Usage("Missing coordinate column".into()))
}
/// Consume a batch without owning the host's filesystem or process streams.
pub fn run(
    pack: &Pack,
    options: &Options,
    input: Option<Box<dyn BufRead>>,
    io: &mut dyn Io,
) -> Result<i32> {
    let file = &options.filename;
    let format = options.format;
    let lat_col = options.lat_col.as_deref();
    let lon_col = options.lon_col.as_deref();
    let host = RefCell::new(io);
    let lines = Cell::new(0);
    let mut source = Input {
        host: &host,
        file: input,
        pending: Cursor::new(Vec::new()),
        lines: &lines,
    };
    let mut first = Vec::new();
    while source.line(&mut first)? > 0
        && std::str::from_utf8(&first).is_ok_and(|s| s.trim().is_empty())
    {
        first.clear();
    }
    if first.is_empty() {
        Renderer::new(format, true).finish(*host.borrow_mut())?;
        return Ok(0);
    }
    let mut output = Output {
        pack,
        options,
        fields: render::fields(options.fields.as_deref())?,
        renderer: Renderer::new(format, true),
        format,
        failed: false,
        missed: false,
        input_fields: Vec::new(),
    };
    if std::path::Path::new(file)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("ndjson") || e.eq_ignore_ascii_case("jsonl"))
        || matches!(first.trim_ascii_start().first(), Some(b'{' | b'['))
    {
        if lat_col.is_some() || lon_col.is_some() {
            return Err(Error::Usage("Column flags apply only to CSV input".into()));
        }
        if matches!(format, Format::Csv | Format::Table) {
            let start = lines.get() - 1;
            let temporary = host.borrow_mut().temporary()?;
            let (file, fields) =
                crate::batch_spool::collect(&first, temporary, |line| source.line(line))?;
            output.input_fields = fields;
            source.file = Some(Box::new(BufReader::new(file)));
            lines.set(start);
            first.clear();
            source.line(&mut first)?;
        }
        ndjson(&mut source, first, &mut output, &host)?;
    } else if !first.is_empty() {
        source.pending = Cursor::new(first);
        csv(source, &mut output, lat_col, lon_col, &host)?;
    }
    output.renderer.finish(*host.borrow_mut())?;
    Ok(if output.failed {
        5
    } else {
        i32::from(options.strict && output.missed)
    })
}

fn ndjson(
    source: &mut Input<'_, '_>,
    mut first: Vec<u8>,
    output: &mut Output<'_>,
    host: &RefCell<&mut dyn Io>,
) -> Result<()> {
    loop {
        match serde_json::from_slice::<crate::object::Object>(&first) {
            Ok(object) => {
                if matches!(output.format, Format::Json | Format::Ndjson) {
                    output.input_fields = object.keys;
                }
                let input = object.values;
                let coords = numeric(input.get("lat")).zip(numeric(input.get("lon")));
                output.row(input, coords, None, *host.borrow_mut())?;
            }
            Err(error) => {
                if matches!(output.format, Format::Json | Format::Ndjson) {
                    output.input_fields = vec!["input".into()];
                }
                let line = source.lines.get();
                let (raw, why) = match std::str::from_utf8(&first) {
                    Ok(text) => {
                        let error = error.to_string();
                        // The parser sees one line at a time, so its own line is always 1.
                        let error = error.replace(" at line 1 column ", " at column ");
                        (Value::String(text.trim_end().into()), error)
                    }
                    Err(_) => (Value::Null, "not valid UTF-8".into()),
                };
                output.row(
                    Map::from_iter([("input".into(), raw)]),
                    None,
                    Some(format!("Invalid NDJSON object on line {line}: {why}")),
                    *host.borrow_mut(),
                )?;
            }
        }
        first.clear();
        if source.line(&mut first)? == 0 {
            break;
        }
    }
    Ok(())
}

fn csv(
    source: Input<'_, '_>,
    output: &mut Output<'_>,
    lat_col: Option<&str>,
    lon_col: Option<&str>,
    host: &RefCell<&mut dyn Io>,
) -> Result<()> {
    let lines = source.lines;
    let mut csv = csv::ReaderBuilder::new().flexible(true).from_reader(source);
    let headers = csv
        .headers()
        .map_err(|e| Error::Usage(e.to_string()))?
        .clone();
    let unique: std::collections::BTreeSet<_> = headers.iter().collect();
    if headers.len() < 2 {
        return Err(Error::Usage("Expected comma-separated CSV with lat/lon columns, or NDJSON objects with lat/lon keys".into()));
    }
    if unique.len() != headers.len()
        || headers
            .iter()
            .any(|v| v.is_empty() || v.starts_with("thereabouts_"))
    {
        return Err(Error::Usage(
            "CSV headers must be unique, nonempty and outside thereabouts_".into(),
        ));
    }
    output.input_fields = headers.iter().map(str::to_owned).collect();
    let lat = column(&headers, lat_col, &["lat", "latitude"])?;
    let lon = column(&headers, lon_col, &["lon", "longitude", "lng"])?;
    for record in csv.byte_records() {
        // Only a failed read can end up here: rows may have any width and encoding.
        // The CSV reader reports end of input after it, so the batch must stop.
        let record = record.map_err(|error| match error.into_kind() {
            csv::ErrorKind::Io(error) => Error::from(error),
            other => Error::Usage(format!("Cannot read CSV input: {other:?}")),
        })?;
        let mut why = None;
        let input = headers
            .iter()
            .enumerate()
            .map(|(i, header)| {
                let value = std::str::from_utf8(record.get(i).unwrap_or_default());
                if value.is_err() {
                    why.get_or_insert_with(|| {
                        format!(
                            "Column {header} is not valid UTF-8 in the row ending on line {}",
                            lines.get()
                        )
                    });
                }
                let value = value.map_or(Value::Null, |v| Value::String(v.into()));
                (header.to_owned(), value)
            })
            .collect();
        let number = |i| {
            std::str::from_utf8(record.get(i)?)
                .ok()?
                .parse::<f64>()
                .ok()
        };
        let coords = (why.is_none() && record.len() == headers.len())
            .then(|| number(lat).zip(number(lon)))
            .flatten();
        output.row(input, coords, why, *host.borrow_mut())?;
    }
    Ok(())
}
