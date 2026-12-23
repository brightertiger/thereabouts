//! Batches consume one row at a time and preserve named input columns. The host answers
//! each row; this module owns which columns a verb reads and how its answers are laid out.
use crate::{
    Format,
    error::{Error, Result},
    io::Io,
    render::{self, Renderer},
};
use serde_json::{Map, Value};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    io::{self, BufRead, BufReader, Cursor, Read},
};
use thereabouts_core::{
    nearest::NearestResult,
    result::{LookupResult, Status},
    timezone::TimezoneResult,
};

/// What one row asks for.
#[derive(Debug)]
pub enum Query {
    /// A coordinate, for `reverse`, `nearest` and `timezone`.
    Point(f64, f64),
    /// The main input and the context cells that have a value, by role (`country`, ...).
    Text(String, BTreeMap<String, String>),
}
/// One row's answer, in the shape of its verb.
pub enum Answer {
    /// A lookup verb's result.
    Place(Box<LookupResult>),
    /// A `nearest` result, which has several items.
    Nearest(NearestResult),
    /// A `timezone` result.
    Timezone(TimezoneResult),
}
/// The host's lookup: the verb with its scalar options already applied.
pub type Lookup<'a> = dyn FnMut(&Query) -> Result<Answer> + 'a;

/// Input and output policy; paths are labels only and never opened here.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Options {
    /// Filename used for explicit NDJSON extension detection; "-" denotes stdin.
    pub filename: String,
    /// The verb each row is answered with.
    pub verb: String,
    /// Explicit CSV headers or NDJSON keys by role, one per `--ROLE-col` flag.
    pub columns: BTreeMap<String, String>,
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
    /// Set once the header has one column: an empty line is then a row whose cell is
    /// empty, although the CSV reader would skip it.
    single: &'a Cell<bool>,
    /// In a one-column file, whether the next line continues a quoted cell.
    quoted: bool,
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
            if self.single.get() {
                if !self.quoted && matches!(line.as_slice(), b"\n" | b"\r\n") {
                    line = b"\"\"\n".to_vec();
                }
                // A cell is quoted only if it starts with a quote; doubled quotes cancel.
                if self.quoted || line.starts_with(b"\"") {
                    self.quoted = line.iter().fold(self.quoted, |open, b| open ^ (*b == b'"'));
                }
            }
            self.pending = Cursor::new(line);
        }
        self.pending.read(buffer)
    }
}
/// The columns a verb reads: main inputs are required, context is only read when named.
struct Roles {
    main: Vec<(&'static str, Vec<&'static str>)>,
    context: Vec<(String, String)>,
    /// Whether the verb's matches carry the source record their code names.
    record: bool,
    /// Whether the verb's matches list every timezone at the point.
    timezones: bool,
}
impl Roles {
    fn new(options: &Options) -> Result<Self> {
        // Each main role has the names accepted without a flag.
        let main = match options.verb.as_str() {
            "reverse" | "nearest" | "timezone" => vec![
                ("lat", vec!["lat", "latitude"]),
                ("lon", vec!["lon", "longitude", "lng"]),
            ],
            "h3" => vec![("cell", vec!["cell", "h3"])],
            "geocode" => vec![("text", vec!["text"])],
            "postal" => vec![("code", vec!["code", "postal"])],
            "airport" => vec![("code", vec!["code", "airport"])],
            "locode" => vec![("code", vec!["code", "locode"])],
            "ip" => vec![("address", vec!["address", "ip"])],
            "phone" => vec![("number", vec!["number", "phone"])],
            "plate" => vec![("text", vec!["text", "plate"])],
            verb => return Err(Error::Usage(format!("{verb} has no batch form"))),
        };
        let context = options
            .columns
            .iter()
            .filter(|(role, _)| main.iter().all(|(name, _)| name != role))
            .map(|(role, column)| (role.clone(), column.clone()))
            .collect();
        let record =
            ["postal", "airport", "locode", "phone", "ip"].contains(&options.verb.as_str());
        Ok(Self {
            main,
            context,
            record,
            timezones: ["reverse", "h3"].contains(&options.verb.as_str()),
        })
    }
    fn is_point(&self) -> bool {
        self.main.len() == 2
    }
    /// The query that every verb answers with its own `invalid_input`.
    fn invalid(&self) -> Query {
        if self.is_point() {
            Query::Point(f64::NAN, f64::NAN)
        } else {
            Query::Text(String::new(), BTreeMap::new())
        }
    }
}
struct Output<'a> {
    lookup: &'a mut Lookup<'a>,
    options: &'a Options,
    roles: Roles,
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
        query: std::result::Result<Query, String>,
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
        let (query, why) = match query {
            Ok(query) => (query, None),
            Err(why) => (self.roles.invalid(), Some(why)),
        };
        let (status, columns, rows) = match (self.lookup)(&query)? {
            Answer::Place(mut answer) => {
                if why.is_some() {
                    answer.status = Status::InvalidInput;
                    answer.hint = why;
                }
                self.place(&answer)?
            }
            Answer::Nearest(answer) => render::nearest_rows(&answer, why, self.format)?,
            Answer::Timezone(answer) => render::timezone_rows(answer, why, self.format)?,
        };
        self.failed |= crate::exit(status, false) == 2;
        self.missed |= status == Status::NotFound;
        let mut names = if self.input_fields.is_empty() {
            input.keys().cloned().collect()
        } else {
            self.input_fields.clone()
        };
        names.extend(columns.into_iter().map(|k| format!("thereabouts_{k}")));
        self.renderer.columns(names);
        for row in rows {
            let mut output = input.clone();
            output.extend(
                row.into_iter()
                    .map(|(k, v)| (format!("thereabouts_{k}"), v)),
            );
            self.renderer.row(&Value::Object(output), io)?;
        }
        Ok(())
    }
    /// A lookup result is one row. Fields the core omits when empty stay as nulls, so a
    /// later row cannot add a column that the CSV header lacks.
    fn place(&self, answer: &LookupResult) -> Result<render::Rows> {
        let mut result = serde_json::to_value(answer)?;
        if let Some(object) = result.as_object_mut() {
            for field in render::FIELDS.iter().filter(|f| !f.contains('.')) {
                let filled = match *field {
                    "evidence" => self.options.evidence,
                    "record" => self.roles.record,
                    "timezones" => self.roles.timezones,
                    _ => true,
                };
                if filled {
                    object.entry(*field).or_insert(Value::Null);
                }
            }
        }
        let columns = self.fields.clone().unwrap_or_else(|| {
            if self.format == Format::Table {
                crate::table::columns(&result, true)
            } else {
                render::ordered(&result)
            }
        });
        let row = match render::select(&result, self.fields.as_deref()) {
            Value::Object(row) => row,
            _ => Map::new(),
        };
        Ok((answer.status, columns, vec![row]))
    }
}
const NO_POINT: &str = "Each row requires numeric lat and lon";
/// One NDJSON object's query. JSON types are not converted: a postal code written as a
/// number has already lost its leading zeros.
fn keyed(
    roles: &Roles,
    options: &Options,
    input: &Map<String, Value>,
) -> std::result::Result<Query, String> {
    if roles.is_point() {
        // Without a flag the keys are exactly lat and lon.
        let number = |role: &str| {
            input
                .get(options.columns.get(role).map_or(role, String::as_str))
                .and_then(Value::as_f64)
        };
        return number("lat")
            .zip(number("lon"))
            .map(|(lat, lon)| Query::Point(lat, lon))
            .ok_or_else(|| NO_POINT.into());
    }
    let string = |key: &str| match input.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(format!("Key {key} must be a JSON string")),
    };
    let mut text = None;
    for (role, accepted) in &roles.main {
        let keys = options
            .columns
            .get(*role)
            .map_or_else(|| accepted.clone(), |key| vec![key.as_str()]);
        for key in &keys {
            if let Some(value) = string(key)?
                && text.replace(value).is_some()
            {
                return Err(format!(
                    "The object has both {}; specify --{role}-col",
                    keys.join(" and ")
                ));
            }
        }
        if text.is_none() {
            return Err(format!(
                "Each object requires a {} string",
                keys.join(" or ")
            ));
        }
    }
    let mut context = BTreeMap::new();
    for (role, key) in &roles.context {
        if let Some(value) = string(key)?.filter(|v| !v.trim().is_empty()) {
            context.insert(role.clone(), value);
        }
    }
    Ok(Query::Text(text.unwrap_or_default(), context))
}
fn column(
    headers: &csv::StringRecord,
    role: &str,
    explicit: Option<&String>,
    accepted: &[&str],
) -> Result<usize> {
    let mut matches = headers
        .iter()
        .enumerate()
        .filter(|(_, v)| explicit.map_or_else(|| accepted.contains(v), |wanted| v == wanted))
        .map(|(i, _)| i);
    match (matches.next(), matches.next(), explicit) {
        (Some(index), None, _) => Ok(index),
        (_, _, Some(wanted)) => Err(Error::Usage(format!(
            "The CSV header has no column {wanted}, named by --{role}-col"
        ))),
        _ if role == "lat" || role == "lon" => Err(Error::Usage(
            "CSV coordinate headers are absent or ambiguous; specify --lat-col and --lon-col"
                .into(),
        )),
        _ => Err(Error::Usage(format!(
            "The CSV header needs exactly one column named {}; otherwise specify --{role}-col",
            accepted.join(" or ")
        ))),
    }
}
/// Consume a batch without owning the host's filesystem or process streams.
pub fn run<'a>(
    lookup: &'a mut Lookup<'a>,
    options: &'a Options,
    input: Option<Box<dyn BufRead>>,
    io: &mut dyn Io,
) -> Result<i32> {
    let file = &options.filename;
    let format = options.format;
    if options.fields.is_some() {
        match options.verb.as_str() {
            "nearest" => return Err(Error::Usage(render::NEAREST_FIELDS.into())),
            "timezone" => return Err(Error::Usage(render::TIMEZONE_FIELDS.into())),
            _ => (),
        }
    }
    let roles = Roles::new(options)?;
    let host = RefCell::new(io);
    let lines = Cell::new(0);
    let single = Cell::new(false);
    let mut source = Input {
        host: &host,
        file: input,
        pending: Cursor::new(Vec::new()),
        lines: &lines,
        single: &single,
        quoted: false,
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
        lookup,
        options,
        roles,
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
        csv(source, &mut output, &host)?;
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
                let query = keyed(&output.roles, output.options, &input);
                output.row(input, query, *host.borrow_mut())?;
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
                    Err(format!("Invalid NDJSON object on line {line}: {why}")),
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

fn csv(source: Input<'_, '_>, output: &mut Output<'_>, host: &RefCell<&mut dyn Io>) -> Result<()> {
    let (lines, single) = (source.lines, source.single);
    let mut csv = csv::ReaderBuilder::new().flexible(true).from_reader(source);
    let headers = csv
        .headers()
        .map_err(|e| Error::Usage(e.to_string()))?
        .clone();
    let unique: std::collections::BTreeSet<_> = headers.iter().collect();
    if output.roles.is_point() && headers.len() < 2 {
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
    single.set(headers.len() == 1);
    output.input_fields = headers.iter().map(str::to_owned).collect();
    let named = &output.options.columns;
    let main = output
        .roles
        .main
        .iter()
        .map(|(role, accepted)| column(&headers, role, named.get(*role), accepted))
        .collect::<Result<Vec<_>>>()?;
    let context = output
        .roles
        .context
        .iter()
        .map(|(role, name)| Ok((role.clone(), column(&headers, role, Some(name), &[])?)))
        .collect::<Result<Vec<_>>>()?;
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
        let cell = |i| {
            record
                .get(i)
                .and_then(|v| std::str::from_utf8(v).ok())
                .unwrap_or_default()
        };
        if record.len() != headers.len() {
            why.get_or_insert_with(|| {
                format!(
                    "Expected {} cells but found {} in the row ending on line {}",
                    headers.len(),
                    record.len(),
                    lines.get()
                )
            });
        }
        let query = match (why, main.as_slice()) {
            (Some(why), _) => Err(why),
            (None, [lat, lon]) => cell(*lat)
                .parse()
                .ok()
                .zip(cell(*lon).parse().ok())
                .map(|(lat, lon)| Query::Point(lat, lon))
                .ok_or_else(|| NO_POINT.into()),
            (None, [text]) if cell(*text).is_empty() => Err(format!(
                "Column {} is empty in the row ending on line {}",
                headers.get(*text).unwrap_or_default(),
                lines.get()
            )),
            (None, main) => Ok(Query::Text(
                main.first().map_or("", |i| cell(*i)).to_owned(),
                context
                    .iter()
                    .filter(|(_, i)| !cell(*i).trim().is_empty())
                    .map(|(role, i)| (role.clone(), cell(*i).to_owned()))
                    .collect(),
            )),
        };
        output.row(input, query, *host.borrow_mut())?;
    }
    Ok(())
}
