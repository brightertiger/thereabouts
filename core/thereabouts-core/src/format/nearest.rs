//! Nearest-pack wire layout: latitude bands of longitude-sorted point rows.
//! Coordinates and filters are integer columns; display strings are read only for winners.
use super::{
    manifest::Manifest,
    reader::Reader,
    table::{self, Data, Table},
};
use crate::{Error, Result, error::ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

/// Band height in microdegrees (0.25 degrees).
pub const BAND_MICRODEGREES: i64 = 250_000;
/// Bands from the south pole to the north pole; the north pole joins the last band.
pub const BANDS: usize = 720;
/// Layer names in wire order; the layer number is the position here.
pub const LAYERS: [&str; 3] = ["airports", "cities", "postal"];
/// Artifact roles of a nearest pack.
pub const ROLES: &[&str] = &[
    "nearest_bands",
    "airports_points",
    "airports_names",
    "cities_points",
    "cities_names",
    "postal_points",
    "postal_names",
];
/// Point columns: latitude + 90e6, longitude + 180e6, key rank, country, filter.
pub const POINT_COLUMNS: usize = 5;
/// Band directory columns: layer, band, first row, row count.
pub const BAND_COLUMNS: usize = 4;

/// Nearest layout and build policy, recorded in the manifest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schema {
    /// Band height; this reader accepts 250,000 only.
    pub band_microdegrees: u32,
    /// Rows per layer.
    pub rows: BTreeMap<String, u64>,
    /// Airport type names; the airports filter column holds an index into this list.
    pub airport_types: Vec<String>,
    /// Smallest known population admitted to the cities layer.
    pub city_min_population: u64,
    /// How postal rows are chosen per code and grouped per point.
    pub postal_primary: String,
    /// Distinct postal codes; `rows.postal` counts their points.
    pub postal_codes: u64,
}

/// One decoded point row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PointRow {
    /// Latitude in microdegrees.
    pub lat: i32,
    /// Longitude in microdegrees.
    pub lon: i32,
    /// Position of the row's key in the layer's byte-ordered keys.
    pub rank: u64,
    /// Two ASCII letters as `(first << 8) | second`.
    pub country: u64,
    /// Airport type index or city population (0 when unknown); 0 for postal.
    pub filter: u64,
}
impl PointRow {
    /// Wire columns of this row.
    #[must_use]
    pub fn encode(&self) -> Vec<u64> {
        vec![
            (i64::from(self.lat) + 90_000_000).cast_unsigned(),
            (i64::from(self.lon) + 180_000_000).cast_unsigned(),
            self.rank,
            self.country,
            self.filter,
        ]
    }
    fn decode(columns: &[u64]) -> Result<Self> {
        let [lat, lon, rank, country, filter] = columns else {
            return Err(Error::Corrupt("Invalid nearest point width".into()));
        };
        let coordinate = |value: u64, offset: i64, limit: i64| {
            i64::try_from(value)
                .ok()
                .map(|v| v - offset)
                .filter(|v| v.abs() <= limit)
                .and_then(|v| i32::try_from(v).ok())
                .ok_or_else(|| Error::Corrupt("Invalid nearest coordinate".into()))
        };
        Ok(Self {
            lat: coordinate(*lat, 90_000_000, 90_000_000)?,
            lon: coordinate(*lon, 180_000_000, 180_000_000)?,
            rank: *rank,
            country: *country,
            filter: *filter,
        })
    }
}
/// The band holding a latitude in microdegrees.
#[must_use]
pub fn band(lat: i32) -> usize {
    let band = ((i64::from(lat) + 90_000_000) / BAND_MICRODEGREES).clamp(0, 719);
    usize::try_from(band).unwrap_or(0)
}
/// Encode a two-letter country code for the filter column.
#[must_use]
pub fn country_code(country: &str) -> Option<u64> {
    let &[a, b] = country.as_bytes() else {
        return None;
    };
    (a.is_ascii_uppercase() && b.is_ascii_uppercase()).then(|| (u64::from(a) << 8) | u64::from(b))
}

/// One layer: point rows, display rows and the band directory.
#[derive(Debug)]
pub(crate) struct Layer {
    pub(crate) points: Table,
    pub(crate) names: Table,
    /// `(first row, row count)` per band.
    pub(crate) bands: Vec<(usize, usize)>,
}
/// Reads consecutive rows without taking the cache lock per row.
pub(crate) struct Cursor<'a> {
    table: &'a Table,
    block: Option<(Arc<Data>, usize)>,
}
impl<'a> Cursor<'a> {
    pub(crate) fn new(table: &'a Table) -> Self {
        Self { table, block: None }
    }
    pub(crate) fn get(&mut self, row: usize) -> Result<PointRow> {
        if let Some((data, first)) = &self.block
            && let Data::Integers(rows) = data.as_ref()
            && let Some(columns) = row.checked_sub(*first).and_then(|i| rows.get(i))
        {
            return PointRow::decode(columns);
        }
        let (data, offset) = self.table.locate(row)?;
        let Data::Integers(rows) = data.as_ref() else {
            return Err(Error::Corrupt("Expected nearest point block".into()));
        };
        let point = PointRow::decode(
            rows.get(offset)
                .ok_or_else(|| Error::Corrupt("Missing nearest point".into()))?,
        )?;
        self.block = Some((Arc::clone(&data), row - offset));
        Ok(point)
    }
}
/// Every layer of an admitted nearest pack.
#[derive(Debug)]
pub(crate) struct Index {
    pub(crate) schema: Schema,
    pub(crate) layers: Vec<Layer>,
}
impl Index {
    pub(crate) fn open(root: &Reader, manifest: &Manifest) -> Result<Self> {
        let schema = manifest
            .nearest
            .clone()
            .ok_or_else(|| Error::Corrupt("Missing nearest schema".into()))?;
        ensure(
            i64::from(schema.band_microdegrees) == BAND_MICRODEGREES
                && schema.rows.keys().map(String::as_str).eq(sorted_layers())
                && schema.airport_types.len() <= 64
                && schema
                    .airport_types
                    .windows(2)
                    .all(|w| w.first() < w.get(1)),
            "Unsupported nearest schema",
        )?;
        let cache = table::block_cache();
        let directory = Table::open(
            root,
            manifest,
            "nearest_bands",
            table::INTEGER_KIND,
            Arc::clone(&cache),
            0,
        )?;
        let mut bands = vec![vec![(0_usize, 0_usize); BANDS]; LAYERS.len()];
        let mut ends = [0_usize; LAYERS.len()];
        let mut previous = None;
        for row in 0..directory.rows {
            let columns = directory.row(row)?;
            let [layer, band, first, count] = columns.as_slice() else {
                return Err(Error::Corrupt("Invalid nearest band width".into()));
            };
            let (layer, band, first, count) = (
                to_index(*layer)?,
                to_index(*band)?,
                to_index(*first)?,
                to_index(*count)?,
            );
            ensure(
                previous.is_none_or(|p| p < (layer, band))
                    && band < BANDS
                    && count > 0
                    && ends.get(layer) == Some(&first),
                "Invalid nearest band directory",
            )?;
            previous = Some((layer, band));
            if let (Some(end), Some(slot)) = (
                ends.get_mut(layer),
                bands.get_mut(layer).and_then(|b| b.get_mut(band)),
            ) {
                *end = band_end(first, count)?;
                *slot = (first, count);
            }
        }
        let mut layers = Vec::new();
        for ((number, name), (bands, end)) in
            LAYERS.iter().enumerate().zip(bands.into_iter().zip(ends))
        {
            let points = Table::open(
                root,
                manifest,
                &format!("{name}_points"),
                table::INTEGER_KIND,
                Arc::clone(&cache),
                1 + 2 * number,
            )?;
            let names = Table::open(
                root,
                manifest,
                &format!("{name}_names"),
                table::STRING_KIND,
                Arc::clone(&cache),
                2 + 2 * number,
            )?;
            ensure(
                points.rows == end
                    && names.rows == end
                    && schema.rows.get(*name).copied() == Some(end as u64),
                "Nearest row counts disagree",
            )?;
            layers.push(Layer {
                points,
                names,
                bands,
            });
        }
        Ok(Self { schema, layers })
    }
    /// Decode every block and check band membership, order and key ranks.
    pub(crate) fn verify(&self) -> Result<()> {
        for (number, layer) in self.layers.iter().enumerate() {
            layer.names.verify()?;
            let mut seen = vec![false; layer.points.rows];
            let mut cursor = Cursor::new(&layer.points);
            for (band_number, &(first, count)) in layer.bands.iter().enumerate() {
                let mut previous: Option<(i32, u64)> = None;
                for row in first..band_end(first, count)? {
                    let point = cursor.get(row)?;
                    let rank = to_index(point.rank)?;
                    ensure(
                        band(point.lat) == band_number
                            && previous.is_none_or(|p| p < (point.lon, point.rank))
                            && seen.get(rank) == Some(&false)
                            && country_text(point.country).is_some()
                            && (number != 0
                                || to_index(point.filter)? < self.schema.airport_types.len())
                            && (number != 2 || point.filter == 0),
                        "Invalid nearest point row",
                    )?;
                    if let Some(slot) = seen.get_mut(rank) {
                        *slot = true;
                    }
                    previous = Some((point.lon, point.rank));
                }
            }
        }
        Ok(())
    }
}
/// Decode the country filter column.
pub(crate) fn country_text(code: u64) -> Option<String> {
    let bytes = [
        u8::try_from(code >> 8).ok()?,
        u8::try_from(code & 0xff).ok()?,
    ];
    bytes
        .iter()
        .all(u8::is_ascii_uppercase)
        .then(|| String::from_utf8_lossy(&bytes).into_owned())
}
fn sorted_layers() -> impl Iterator<Item = &'static str> {
    let mut layers = LAYERS;
    layers.sort_unstable();
    layers.into_iter()
}
/// End row of a band read from disk; overflow means a corrupt directory.
pub(crate) fn band_end(first: usize, count: usize) -> Result<usize> {
    first
        .checked_add(count)
        .ok_or_else(|| Error::Corrupt("Invalid nearest band directory".into()))
}
fn to_index(value: u64) -> Result<usize> {
    usize::try_from(value).map_err(|_| Error::Corrupt("Oversized nearest index".into()))
}
