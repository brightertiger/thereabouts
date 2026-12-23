//! Structured formats stream; table pages spool rows while measuring their widths.
use crate::{
    Format,
    error::{Error, Result},
    io::Io,
};
use serde_json::{Map, Value};

/// Supported dotted paths, ordered by their public parent fields.
pub const FIELDS: &[&str] = &[
    "status",
    "kind",
    "match",
    "country",
    "country.code",
    "country.code3",
    "country.name",
    "state",
    "state.code",
    "state.name",
    "city",
    "city.id",
    "city.name",
    "city.name_en",
    "city.kind",
    "city.population",
    "city.point",
    "city.point.lat",
    "city.point.lon",
    "timezone",
    "point",
    "point.lat",
    "point.lon",
    "cell",
    "distance_band",
    "distance_band.greater_than_km",
    "distance_band.at_most_km",
    "candidates",
    "rank_basis",
    "record",
    "record.code",
    "record.scheme",
    "record.name",
    "record.type",
    "record.municipality",
    "record.region",
    "record.name_ascii",
    "record.function",
    "record.functions",
    "record.iata",
    "record.status",
    "record.country",
    "record.place_name",
    "record.accuracy",
    "record.admin1_name",
    "record.admin1_code",
    "record.admin2_name",
    "record.admin2_code",
    "record.admin3_name",
    "record.admin3_code",
    "record.prefix",
    "record.description",
    "record.language",
    "record.calling_code",
    "record.source_rows",
    "record.chosen_by",
    "record.ip_start",
    "record.ip_end",
    "record.city",
    "hint",
    "timezones",
    "evidence",
];
/// Validate an explicit ordered result-field selection.
pub fn fields(value: Option<&str>) -> Result<Option<Vec<String>>> {
    value
        .map(|s| {
            s.split(',')
                .map(|f| {
                    if FIELDS.contains(&f) {
                        Ok(f.to_owned())
                    } else {
                        Err(Error::Usage(format!("Unknown result field: {f}")))
                    }
                })
                .collect()
        })
        .transpose()
}
/// Project named paths without changing their values.
#[must_use]
pub fn select(value: &Value, fields: Option<&[String]>) -> Value {
    fields.map_or_else(
        || value.clone(),
        |fields| {
            Value::Object(
                fields
                    .iter()
                    .map(|f| {
                        let selected = f
                            .split('.')
                            .try_fold(value, |v, k| v.get(k))
                            .cloned()
                            .unwrap_or(Value::Null);
                        (f.clone(), selected)
                    })
                    .collect(),
            )
        },
    )
}
fn text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(v) => v.clone(),
        _ => value.to_string(),
    }
}
fn csv_line(values: &[String]) -> Result<String> {
    let mut writer = csv::WriterBuilder::new().from_writer(Vec::new());
    writer
        .write_record(values)
        .map_err(|e| Error::Integrity(e.to_string()))?;
    let bytes = writer
        .into_inner()
        .map_err(|e| Error::Integrity(e.to_string()))?;
    String::from_utf8(bytes).map_err(|e| Error::Integrity(e.to_string()))
}
/// Output with one header; tables retain only widths and a temporary row spool.
pub struct Renderer {
    format: Format,
    columns: Option<Vec<String>>,
    rows: usize,
    batch: bool,
    page: Option<crate::table_page::Page>,
}
impl Renderer {
    /// Start an output stream in the chosen encoding.
    #[must_use]
    pub const fn new(format: Format, batch: bool) -> Self {
        Self {
            format,
            columns: None,
            rows: 0,
            batch,
            page: None,
        }
    }
    /// Emit one detached public result or pass-through row.
    pub fn row(&mut self, value: &Value, io: &mut dyn Io) -> Result<()> {
        let keys = self.columns.clone().unwrap_or_else(|| ordered(value));
        let structured = crate::object::Ordered { value, keys: &keys };
        match self.format {
            Format::Ndjson => io.stdout(&format!("{}\n", serde_json::to_string(&structured)?))?,
            Format::Json if !self.batch => {
                io.stdout(&format!("{}\n", serde_json::to_string_pretty(&structured)?))?;
            }
            Format::Json => {
                io.stdout(if self.rows == 0 {
                    "{\n  \"results\": [\n"
                } else {
                    ",\n"
                })?;
                io.stdout(&serde_json::to_string_pretty(&structured)?)?;
            }
            Format::Csv | Format::Table => self.tabular(value, io)?,
        }
        self.rows += 1;
        Ok(())
    }
    /// Set output order; structured rows may have different input keys.
    pub fn columns(&mut self, columns: Vec<String>) {
        if self.columns.is_none() || matches!(self.format, Format::Json | Format::Ndjson) {
            self.columns = Some(columns);
        }
    }
    fn tabular(&mut self, value: &Value, io: &mut dyn Io) -> Result<()> {
        let singleton = Map::from_iter([("value".into(), value.clone())]);
        let object = value.as_object().unwrap_or(&singleton);
        let columns = self.columns.get_or_insert_with(|| {
            if self.format == Format::Table && object.contains_key("status") {
                crate::table::columns(value, self.batch)
            } else {
                ordered(value)
            }
        });
        if self.format == Format::Table {
            if self.page.is_none() {
                self.page = Some(crate::table_page::Page::new(columns.clone(), io)?);
            }
            return self
                .page
                .as_mut()
                .ok_or_else(|| Error::Integrity("Missing table page".into()))?
                .push(value);
        }
        if self.rows == 0 {
            io.stdout(&csv_line(columns)?)?;
        }
        if object.keys().any(|key| !columns.contains(key)) {
            return Err(Error::Usage(
                "CSV output requires consistent input columns; use NDJSON for varying objects"
                    .into(),
            ));
        }
        io.stdout(&csv_line(
            &columns
                .iter()
                .map(|key| text(object.get(key).unwrap_or(&Value::Null)))
                .collect::<Vec<_>>(),
        )?)?;
        Ok(())
    }
    /// Render the measured table page or close a streamed JSON batch.
    pub fn finish(&mut self, io: &mut dyn Io) -> Result<()> {
        if let Some(page) = self.page.take() {
            page.finish(io)?;
        }
        if self.format == Format::Json && self.batch {
            io.stdout(if self.rows == 0 {
                "{\"results\": []}\n"
            } else {
                "\n  ]\n}\n"
            })?;
        }
        Ok(())
    }
}

/// Table and CSV columns of a `standardize` record; JSON keeps the whole record.
pub const STANDARD_COLUMNS: &[&str] = &[
    "status",
    "level",
    "country",
    "subdivision",
    "city",
    "timezone",
    "h3",
    "formatted",
];
/// One table or CSV row of a `{"status", "standard"}` record.
fn standard_row(record: &Value) -> Value {
    let fields = record.get("standard");
    let get = |path: &[&str]| {
        path.iter()
            .try_fold(fields?, |v, k| v.get(*k))
            .filter(|v| !v.is_null())
            .cloned()
    };
    let subdivision =
        get(&["subdivision", "iso_3166_2"]).or_else(|| get(&["subdivision", "source_code"]));
    let row: Map<String, Value> = [
        ("status", record.get("status").cloned()),
        ("level", get(&["level"])),
        ("country", get(&["country", "alpha2"])),
        ("subdivision", subdivision),
        ("city", get(&["city", "name"])),
        ("timezone", get(&["timezone"])),
        ("h3", get(&["h3"])),
        ("formatted", get(&["formatted"])),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.unwrap_or(Value::Null)))
    .collect();
    Value::Object(row)
}
/// Render one `standardize` record and return its exit status.
pub fn standard(
    record: &Value,
    format: Format,
    fields: Option<&str>,
    strict: bool,
    io: &mut dyn Io,
) -> Result<i32> {
    if fields.is_some() {
        return Err(Error::Usage(
            "--fields applies to lookup verbs, not standardize".into(),
        ));
    }
    let mut renderer = Renderer::new(format, false);
    if matches!(format, Format::Table | Format::Csv) {
        renderer.columns(STANDARD_COLUMNS.iter().map(|c| (*c).to_owned()).collect());
        renderer.row(&standard_row(record), io)?;
    } else {
        renderer.columns(vec!["status".into(), "standard".into()]);
        renderer.row(record, io)?;
    }
    renderer.finish(io)?;
    let status = serde_json::from_value(record.get("status").cloned().unwrap_or(Value::Null))?;
    Ok(crate::exit(status, strict))
}

/// Table and CSV columns of a `nearest` result, one row per item.
pub const NEAREST_COLUMNS: &[&str] = &[
    "rank",
    "distance_km",
    "name",
    "code",
    "codes",
    "type",
    "country",
    "lat",
    "lon",
];
/// One table or CSV row of a nearest item; `code` is the identifier a person reads.
fn nearest_row(rank: usize, item: &thereabouts_core::nearest::NearestItem) -> Value {
    use thereabouts_core::nearest::NearestPlace;
    let codes = match &item.place {
        NearestPlace::Postal(p) => Some(p.codes_at_point),
        _ => None,
    };
    let (name, code, kind, country) = match &item.place {
        NearestPlace::Airport(a) => (
            a.name.clone(),
            a.iata
                .clone()
                .or_else(|| a.icao.clone())
                .or_else(|| a.ident.clone()),
            a.airport_type.clone(),
            a.country.clone(),
        ),
        NearestPlace::City(c) => (
            Some(c.name.clone()),
            Some(c.city_id.clone()),
            Some(c.kind.clone()),
            c.country.clone(),
        ),
        NearestPlace::Postal(p) => (
            p.place_name.clone(),
            Some(p.code.clone()),
            None,
            p.country.clone(),
        ),
    };
    serde_json::json!({
        "rank": rank,
        "distance_km": item.distance_km,
        "name": name,
        "code": code,
        "codes": codes,
        "type": kind,
        "country": country,
        "lat": item.point.lat,
        "lon": item.point.lon,
    })
}
pub(crate) const NEAREST_FIELDS: &str = "--fields applies to lookup verbs, not nearest";
/// One batch answer: its status, its ordered result columns and its output rows.
pub(crate) type Rows = (
    thereabouts_core::result::Status,
    Vec<String>,
    Vec<Map<String, Value>>,
);
/// The output rows of one `nearest` batch row. JSON keeps the whole result on one row; a
/// table or CSV has one row per item, or a single row with only the status when empty.
pub(crate) fn nearest_rows(
    result: &thereabouts_core::nearest::NearestResult,
    why: Option<String>,
    format: Format,
) -> Result<Rows> {
    let object = |value: Value| match value {
        Value::Object(object) => object,
        _ => Map::new(),
    };
    let hint = why.or_else(|| {
        (result.status == thereabouts_core::result::Status::InvalidInput).then(|| {
            "Use a coordinate in range, -k 1 to 50, --max-km above 0 and filters that belong to --kind"
                .into()
        })
    });
    let mut columns: Vec<String>;
    let mut rows: Vec<Map<String, Value>>;
    if matches!(format, Format::Json | Format::Ndjson) {
        columns = ["status", "kind", "origin", "rank_basis", "items"]
            .map(str::to_owned)
            .to_vec();
        rows = vec![object(serde_json::to_value(result)?)];
    } else {
        // The input columns also need room in a table, so it omits the item's extras.
        columns = std::iter::once("status")
            .chain(
                NEAREST_COLUMNS
                    .iter()
                    .copied()
                    .filter(|c| format == Format::Csv || !["codes", "lat", "lon"].contains(c)),
            )
            .map(str::to_owned)
            .collect();
        rows = (1..)
            .zip(&result.items)
            .map(|(rank, item)| object(nearest_row(rank, item)))
            .collect();
        if rows.is_empty() {
            rows.push(Map::new());
        }
    }
    for row in &mut rows {
        row.insert("status".into(), serde_json::to_value(result.status)?);
        row.insert("hint".into(), hint.clone().into());
    }
    if format != Format::Table {
        columns.push("hint".into());
    }
    Ok((result.status, columns, rows))
}
/// Render one `nearest` result and return its exit status. JSON keeps the core's
/// field order; a table or CSV has one row per item, or only the status when empty.
pub fn nearest(
    record: &Value,
    format: Format,
    fields: Option<&str>,
    strict: bool,
    io: &mut dyn Io,
) -> Result<i32> {
    if fields.is_some() {
        return Err(Error::Usage(NEAREST_FIELDS.into()));
    }
    let result: thereabouts_core::nearest::NearestResult = serde_json::from_value(record.clone())?;
    match format {
        Format::Json => io.stdout(&format!("{}\n", serde_json::to_string_pretty(&result)?))?,
        Format::Ndjson => io.stdout(&format!("{}\n", serde_json::to_string(&result)?))?,
        Format::Table | Format::Csv => {
            let mut renderer = Renderer::new(format, false);
            if result.items.is_empty() {
                renderer.columns(vec!["status".into()]);
                renderer.row(&serde_json::json!({"status": result.status}), io)?;
            } else {
                renderer.columns(NEAREST_COLUMNS.iter().map(|c| (*c).to_owned()).collect());
                for (index, item) in result.items.iter().enumerate() {
                    renderer.row(&nearest_row(index + 1, item), io)?;
                }
            }
            renderer.finish(io)?;
        }
    }
    Ok(crate::exit(result.status, strict))
}

pub(crate) const TIMEZONE_FIELDS: &str = "--fields applies to lookup verbs, not timezone";
/// The output row of one `timezone` batch row. A table omits the hint, as for `nearest`.
pub(crate) fn timezone_rows(
    mut result: thereabouts_core::timezone::TimezoneResult,
    why: Option<String>,
    format: Format,
) -> Result<Rows> {
    if why.is_some() {
        result.hint = why;
    }
    let mut columns: Vec<String> = TIMEZONE_COLUMNS.iter().map(|c| (*c).to_owned()).collect();
    if matches!(format, Format::Json | Format::Ndjson) {
        columns.push("origin".into());
    }
    if format != Format::Table {
        columns.push("hint".into());
    }
    let mut row = match serde_json::to_value(&result)? {
        Value::Object(row) => row,
        _ => Map::new(),
    };
    row.insert("hint".into(), result.hint.into());
    row.retain(|name, _| format == Format::Table || columns.contains(name));
    if format == Format::Table {
        row.insert("timezones".into(), result.timezones.join(", ").into());
    }
    Ok((result.status, columns, vec![row]))
}
/// Table and CSV columns of a `timezone` result; the origin is the caller's own input.
pub const TIMEZONE_COLUMNS: &[&str] = &["status", "timezone", "timezones"];
/// Render one `timezone` result and return its exit status. A table names the
/// overlapping zones in `timezones` and prints the hint below the row.
pub fn timezone(
    record: &Value,
    format: Format,
    fields: Option<&str>,
    strict: bool,
    io: &mut dyn Io,
) -> Result<i32> {
    if fields.is_some() {
        return Err(Error::Usage(TIMEZONE_FIELDS.into()));
    }
    let result: thereabouts_core::timezone::TimezoneResult =
        serde_json::from_value(record.clone())?;
    match format {
        Format::Json => io.stdout(&format!("{}\n", serde_json::to_string_pretty(&result)?))?,
        Format::Ndjson => io.stdout(&format!("{}\n", serde_json::to_string(&result)?))?,
        Format::Table | Format::Csv => {
            let row = if format == Format::Table {
                serde_json::json!({
                    "status": result.status,
                    "timezone": result.timezone,
                    "timezones": result.timezones.join(", "),
                    "hint": result.hint,
                })
            } else {
                serde_json::json!({
                    "status": result.status,
                    "timezone": result.timezone,
                    "timezones": result.timezones,
                })
            };
            let mut renderer = Renderer::new(format, false);
            renderer.columns(TIMEZONE_COLUMNS.iter().map(|c| (*c).to_owned()).collect());
            renderer.row(&row, io)?;
            renderer.finish(io)?;
        }
    }
    Ok(crate::exit(result.status, strict))
}

/// Public result order, independent of JSON object storage order.
pub(crate) fn ordered(value: &Value) -> Vec<String> {
    let Some(object) = value.as_object() else {
        return vec!["value".into()];
    };
    if object.contains_key("status") {
        FIELDS
            .iter()
            .filter(|f| !f.contains('.') && object.contains_key(**f))
            .map(|f| (*f).into())
            .collect()
    } else {
        object.keys().cloned().collect()
    }
}
