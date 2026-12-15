//! Standalone nearest pack: airports, cities and postal points in latitude bands.
//! Rows are staged in SQLite so world-sized postal input stays disk-bounded.
use crate::{
    Error, Result, arrow::Row, blocks::Output, error::ensure, forward, inserts::Inserts,
    source::Dataset,
};
use rusqlite::{Connection, types::Value};
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use thereabouts_core::{
    format::{
        columns,
        manifest::Manifest,
        nearest::{self as wire, PointRow, Schema},
        table,
    },
    forward::normalize_code,
};

/// Smallest known population admitted to the cities layer.
pub(crate) const CITY_MIN_POPULATION: u64 = 5_000;
/// How postal rows become one layer row per point.
pub(crate) const POSTAL_PRIMARY: &str = "per country and normalized code, the first row with a point by source then source_id; codes grouped by country and microdegree point, ordered by normalized code, byte length then bytes; the first is the primary; codes are shown as published";
/// The postal lookup's code normalization, so both families agree on what one code is.
const POSTAL_NORMALIZATION: [&str; 3] = crate::postal::NORMALIZATION;

/// Input tables; nothing else is read.
pub(crate) const TABLES: [&str; 3] = ["airports", "canonical_cities", "postal_codes"];

pub(crate) fn load(db: &Connection, data: &Dataset) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE nearest(layer INTEGER,key BLOB,band INTEGER,lat INTEGER,lon INTEGER,country INTEGER,filter INTEGER,type TEXT,display TEXT);
         CREATE TABLE postal_rows(key BLOB,source BLOB,source_id BLOB,lat INTEGER,lon INTEGER,country INTEGER,cc TEXT,code BLOB,place_name TEXT,accuracy TEXT);",
    )?;
    let mut rows = Inserts::new(db, "INSERT INTO nearest", 9);
    airports(data, &mut rows)?;
    cities(data, &mut rows)?;
    rows.flush()?;
    postal(db, data)?;
    let duplicate: Option<i64> = db
        .prepare("SELECT layer FROM nearest GROUP BY layer,key HAVING COUNT(*)>1 LIMIT 1")?
        .query_map([], |r| r.get(0))?
        .next()
        .transpose()?;
    ensure(duplicate.is_none(), "Duplicate nearest key")
}
fn airports(data: &Dataset, rows: &mut Inserts<'_>) -> Result<()> {
    for table in data.tables("airports") {
        data.scan(table, |row| {
            let country = country(row)?;
            let Some((lat, lon)) = point(row)? else {
                return Ok(());
            };
            let kind = row.text("type")?;
            if kind == Some("closed") {
                return Ok(());
            }
            let display = json!([
                row.text("ident")?,
                row.text("iata_code")?,
                row.text("icao_code")?,
                row.text("name")?,
                kind,
                row.text("municipality")?,
                row.required("country_code")?,
                row.text("region_code")?,
            ]);
            let key = [
                row.required("source")?.as_bytes(),
                b"\0",
                row.required("source_id")?.as_bytes(),
            ]
            .concat();
            rows.push(stage(
                0,
                key,
                lat,
                lon,
                country,
                0,
                kind.unwrap_or(""),
                &display,
            ))
        })?;
    }
    Ok(())
}
fn cities(data: &Dataset, rows: &mut Inserts<'_>) -> Result<()> {
    for table in data.tables("canonical_cities") {
        data.scan(table, |row| {
            let country = country(row)?;
            let population = row.unsigned("population")?;
            let kind = row.required("kind")?;
            if !population.map_or(kind == "city", |p| p >= CITY_MIN_POPULATION) {
                return Ok(());
            }
            let (lat, lon) =
                point(row)?.ok_or_else(|| Error::Input("Canonical city without a point".into()))?;
            let id = row.required("city_id")?;
            let display = json!([
                id,
                row.required("name")?,
                row.text("name_en")?,
                row.required("country_code")?,
                kind,
                population,
            ]);
            let filter = population.unwrap_or(0);
            rows.push(stage(
                1,
                id.as_bytes().to_vec(),
                lat,
                lon,
                country,
                filter,
                "",
                &display,
            ))
        })?;
    }
    Ok(())
}
fn postal(db: &Connection, data: &Dataset) -> Result<()> {
    let rules: Vec<String> = POSTAL_NORMALIZATION.iter().map(|s| (*s).into()).collect();
    let mut postal = Inserts::new(db, "INSERT INTO postal_rows", 10);
    for table in data.tables("postal_codes") {
        data.scan(table, |row| {
            let country = country(row)?;
            let cc = row.required("country_code")?;
            let published = row.required("postal_code")?;
            let code = normalize_code(published, &rules)
                .ok_or_else(|| Error::Input("Invalid postal code".into()))?;
            let Some((lat, lon)) = point(row)? else {
                return Ok(());
            };
            postal.push([
                Value::Blob([cc, code.as_str()].concat().into_bytes()),
                Value::Blob(row.required("source")?.as_bytes().to_vec()),
                Value::Blob(row.required("source_id")?.as_bytes().to_vec()),
                Value::Integer(i64::from(lat)),
                Value::Integer(i64::from(lon)),
                integer(country)?,
                Value::Text(cc.into()),
                Value::Blob(published.as_bytes().to_vec()),
                row.sql_text("place_name")?,
                row.sql_text("accuracy")?,
            ])
        })?;
    }
    postal.flush()?;
    // One row per country and normalized code, then one layer row per shared point.
    db.execute_batch(
        "CREATE TABLE postal_codes_kept AS SELECT key,cc,code,lat,lon,country,place_name,accuracy FROM (
            SELECT *,ROW_NUMBER() OVER (PARTITION BY key ORDER BY source,source_id) AS n FROM postal_rows
         ) WHERE n=1;
         DROP TABLE postal_rows;",
    )?;
    let mut rows = Inserts::new(db, "INSERT INTO nearest", 9);
    let mut query = db.prepare(
        "SELECT cc,code,lat,lon,country,place_name,accuracy,key FROM postal_codes_kept
         ORDER BY cc,lat,lon,length(key),key",
    )?;
    let mut codes = query.query([])?;
    let mut group: Option<PostalPoint> = None;
    while let Some(row) = codes.next()? {
        let cc: String = row.get(0)?;
        let code = String::from_utf8(row.get(1)?)
            .map_err(|_| Error::Input("Invalid postal code text".into()))?;
        let (lat, lon): (i32, i32) = (row.get(2)?, row.get(3)?);
        if let Some(point) = group.as_mut()
            && point.cc == cc
            && point.lat == lat
            && point.lon == lon
        {
            point.count += 1;
            if point.others.len() < POSTAL_OTHER_CODES {
                point.others.push(code);
            }
            continue;
        }
        if let Some(point) = group.take() {
            rows.push(point.stage())?;
        }
        group = Some(PostalPoint {
            key: row.get(7)?,
            cc,
            code,
            lat,
            lon,
            country: unsigned(row.get(4)?)?,
            place_name: row.get(5)?,
            accuracy: row.get(6)?,
            count: 1,
            others: vec![],
        });
    }
    if let Some(point) = group.take() {
        rows.push(point.stage())?;
    }
    rows.flush()
}
/// Codes listed after the primary in a postal item.
const POSTAL_OTHER_CODES: usize = 9;
/// Postal codes at one point of one country, ordered by normalized code (byte length, then bytes).
struct PostalPoint {
    /// Country followed by the primary's normalized code.
    key: Vec<u8>,
    cc: String,
    code: String,
    lat: i32,
    lon: i32,
    country: u64,
    place_name: Option<String>,
    accuracy: Option<String>,
    count: u64,
    others: Vec<String>,
}
impl PostalPoint {
    fn stage(self) -> [Value; 9] {
        let display = json!([
            self.cc,
            self.code,
            self.place_name,
            self.accuracy,
            self.count,
            self.others,
        ]);
        stage(
            2,
            self.key,
            self.lat,
            self.lon,
            self.country,
            0,
            "",
            &display,
        )
    }
}

pub(crate) fn emit(
    db: &Connection,
    stage: &std::path::Path,
    manifest: &mut Manifest,
) -> Result<()> {
    let airport_types: Vec<String> = db
        .prepare("SELECT DISTINCT type FROM nearest WHERE layer=0 ORDER BY type")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    ensure(airport_types.len() <= 64, "Too many airport types")?;
    let type_index: BTreeMap<&str, u64> = airport_types
        .iter()
        .zip(0_u64..)
        .map(|(name, i)| (name.as_str(), i))
        .collect();
    let mut directory = Vec::new();
    let mut counts = BTreeMap::new();
    for (layer, name) in wire::LAYERS.iter().enumerate() {
        let mut points = Output::new(stage, &format!("{name}_points"), table::INTEGER_KIND);
        let mut names = Output::new(stage, &format!("{name}_names"), table::STRING_KIND);
        let mut point_rows: Vec<(u128, Vec<u64>)> = Vec::new();
        let mut name_rows: Vec<String> = Vec::new();
        let mut name_bytes = 0;
        let mut row_number = 0_u64;
        let mut query = db.prepare(
            "SELECT band,lat,lon,country,filter,type,display,ROW_NUMBER() OVER (ORDER BY key)-1 AS rank
             FROM nearest WHERE layer=? ORDER BY band,lon,key",
        )?;
        let mut rows =
            query.query([i64::try_from(layer).map_err(|_| Error::Input("layer".into()))?])?;
        while let Some(row) = rows.next()? {
            let band: i64 = row.get(0)?;
            let kind: String = row.get(5)?;
            let display: String = row.get(6)?;
            let point = PointRow {
                lat: row.get(1)?,
                lon: row.get(2)?,
                rank: unsigned(row.get(7)?)?,
                country: unsigned(row.get(3)?)?,
                filter: if layer == 0 {
                    *type_index
                        .get(kind.as_str())
                        .ok_or_else(|| Error::Input("Unknown airport type".into()))?
                } else {
                    unsigned(row.get(4)?)?
                },
            };
            match directory.last_mut() {
                Some((l, b, _, count)) if *l == layer as u64 && *b == unsigned(band)? => {
                    *count += 1;
                }
                _ => directory.push((layer as u64, unsigned(band)?, row_number, 1_u64)),
            }
            point_rows.push((u128::from(row_number), point.encode()));
            if point_rows.len() == columns::BLOCK_ROWS {
                points.integers(manifest, &point_rows)?;
                point_rows.clear();
            }
            // Offsets layout: one u32 per row plus one, then the text.
            if name_rows.len() == columns::BLOCK_ROWS
                || 4 * (name_rows.len() + 2) + name_bytes + display.len()
                    > columns::WRITER_BLOCK_BYTES
            {
                ensure(!name_rows.is_empty(), "Display row exceeds block admission")?;
                names.strings(manifest, &name_rows)?;
                name_rows.clear();
                name_bytes = 0;
            }
            name_bytes += display.len();
            name_rows.push(display);
            row_number += 1;
        }
        points.integers(manifest, &point_rows)?;
        names.strings(manifest, &name_rows)?;
        points.finish(manifest)?;
        names.finish(manifest)?;
        counts.insert((*name).to_owned(), row_number);
    }
    let mut bands = Output::new(stage, "nearest_bands", table::INTEGER_KIND);
    for chunk in directory.chunks(columns::BLOCK_ROWS) {
        let rows: Vec<(u128, Vec<u64>)> = chunk
            .iter()
            .map(|&(layer, band, first, count)| (0, vec![layer, band, first, count]))
            .collect();
        bands.integers(manifest, &rows)?;
    }
    bands.finish(manifest)?;
    manifest.nearest = Some(Schema {
        band_microdegrees: 250_000,
        rows: counts,
        airport_types,
        city_min_population: CITY_MIN_POPULATION,
        postal_primary: POSTAL_PRIMARY.into(),
        postal_codes: unsigned(db.query_row(
            "SELECT COUNT(*) FROM postal_codes_kept",
            [],
            |r| r.get(0),
        )?)?,
    });
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn stage(
    layer: i64,
    key: Vec<u8>,
    lat: i32,
    lon: i32,
    country: u64,
    filter: u64,
    kind: &str,
    display: &Json,
) -> [Value; 9] {
    [
        Value::Integer(layer),
        Value::Blob(key),
        Value::Integer(i64::try_from(wire::band(lat)).unwrap_or(0)),
        Value::Integer(i64::from(lat)),
        Value::Integer(i64::from(lon)),
        Value::Integer(i64::try_from(country).unwrap_or(0)),
        Value::Integer(i64::try_from(filter).unwrap_or(i64::MAX)),
        Value::Text(kind.into()),
        Value::Text(display.to_string()),
    ]
}
fn country(row: Row<'_>) -> Result<u64> {
    wire::country_code(row.required("country_code")?)
        .ok_or_else(|| Error::Input("Invalid nearest country".into()))
}
fn point(row: Row<'_>) -> Result<Option<(i32, i32)>> {
    let (lat, lon) = forward::point(row.number("latitude")?, row.number("longitude")?)?;
    Ok((lat != i32::MIN).then_some((lat, lon)))
}
fn integer(value: u64) -> Result<Value> {
    i64::try_from(value)
        .map(Value::Integer)
        .map_err(|_| Error::Input("Nearest integer overflow".into()))
}
fn unsigned(value: i64) -> Result<u64> {
    u64::try_from(value).map_err(|_| Error::Input("Negative nearest integer".into()))
}
