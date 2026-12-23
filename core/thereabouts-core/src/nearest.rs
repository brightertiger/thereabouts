//! Exact k nearest airports, cities or postal codes by great-circle distance.
//!
//! Bands are scanned outward from the origin, north and south in turn. A direction stops
//! once its next band's latitude gap alone exceeds the current bound, because the
//! great-circle distance is never less than R times the latitude difference.
use crate::{
    Error, Result,
    format::{
        Pack,
        nearest::{self, Cursor, Index, Layer, PointRow},
    },
    result::{Point, Status},
};
use serde::{Deserialize, Serialize};
use std::f64::consts::{FRAC_PI_2, PI};

/// Mean Earth radius in kilometres.
pub const EARTH_RADIUS_KM: f64 = 6371.0088;
/// A conservative lower bound of kilometres per degree of latitude (R times pi / 180).
const KM_PER_DEGREE: f64 = 111.195;
/// Longitude window margin in radians.
const WINDOW_MARGIN: f64 = 1e-6;
/// Default number of results.
pub const DEFAULT_K: usize = 3;
/// Largest admitted `k`.
pub const MAX_K: usize = 50;
/// Default city population floor.
pub const DEFAULT_MIN_POPULATION: u64 = 100_000;
/// Airport types searched when the caller names none.
pub const DEFAULT_AIRPORT_TYPES: [&str; 2] = ["large_airport", "medium_airport"];
/// `OurAirports` type names a caller may filter on; closed airports are not indexed.
pub const AIRPORT_TYPES: [&str; 6] = [
    "large_airport",
    "medium_airport",
    "small_airport",
    "heliport",
    "seaplane_base",
    "balloonport",
];

/// What to search for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NearestKind {
    /// Airports from `OurAirports`, excluding closed ones.
    Airport,
    /// Canonical cities and towns.
    City,
    /// One point per country and postal code.
    Postal,
}
impl NearestKind {
    /// Parse `airport`, `city` or `postal`.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "airport" => Some(Self::Airport),
            "city" => Some(Self::City),
            "postal" => Some(Self::Postal),
            _ => None,
        }
    }
    /// Stable JSON spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Airport => "airport",
            Self::City => "city",
            Self::Postal => "postal",
        }
    }
    const fn layer(self) -> usize {
        match self {
            Self::Airport => 0,
            Self::City => 1,
            Self::Postal => 2,
        }
    }
}
fn default_k() -> usize {
    DEFAULT_K
}
/// One nearest request. Optional filters left as `None` take the documented defaults.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NearestQuery {
    /// Origin latitude, WGS84 degrees.
    pub lat: f64,
    /// Origin longitude, WGS84 degrees.
    pub lon: f64,
    /// Layer to search.
    pub kind: NearestKind,
    /// How many results, 1 to 50.
    #[serde(default = "default_k")]
    pub k: usize,
    /// Drop anything farther than this many kilometres.
    #[serde(default)]
    pub max_km: Option<f64>,
    /// ISO alpha-2 country filter.
    #[serde(default)]
    pub country: Option<String>,
    /// Airport type names, or `["any"]`; airports only. Default large and medium.
    #[serde(default)]
    pub airport_types: Option<Vec<String>>,
    /// Smallest city population; cities only. Default 100,000; unknown counts as 0.
    #[serde(default)]
    pub min_population: Option<u64>,
}
impl NearestQuery {
    /// A query with every optional field at its default.
    #[must_use]
    pub fn new(lat: f64, lon: f64, kind: NearestKind) -> Self {
        Self {
            lat,
            lon,
            kind,
            k: DEFAULT_K,
            max_km: None,
            country: None,
            airport_types: None,
            min_population: None,
        }
    }
}
/// The answer: items ordered by distance, then by key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NearestResult {
    /// `matched`, `not_found` or `invalid_input`.
    pub status: Status,
    /// The searched layer.
    pub kind: NearestKind,
    /// The query coordinate as given.
    #[serde(deserialize_with = "crate::result::given")]
    pub origin: Point,
    /// Always `distance`.
    pub rank_basis: String,
    /// Nearest first.
    pub items: Vec<NearestItem>,
}
/// One result with its straight-line distance.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NearestItem {
    /// Great-circle distance, rounded to 0.001 km.
    pub distance_km: f64,
    /// The stored point (microdegree precision).
    pub point: Point,
    /// The matched record, keyed by its kind.
    #[serde(flatten)]
    pub place: NearestPlace,
}
/// The record of one item, serialised as `{"airport": {...}}` and so on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NearestPlace {
    /// An airport row.
    Airport(NearestAirport),
    /// A canonical city or town.
    City(NearestCity),
    /// A postal code's primary row.
    Postal(NearestPostal),
}
/// Airport fields as published by `OurAirports`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NearestAirport {
    /// `OurAirports` identifier.
    pub ident: Option<String>,
    /// IATA code.
    pub iata: Option<String>,
    /// ICAO code.
    pub icao: Option<String>,
    /// Display name.
    pub name: Option<String>,
    /// `OurAirports` type.
    #[serde(rename = "type")]
    pub airport_type: Option<String>,
    /// Municipality text.
    pub municipality: Option<String>,
    /// Two-letter country code.
    pub country: String,
    /// Source region code.
    pub region: Option<String>,
}
/// Canonical city fields.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NearestCity {
    /// The id `reverse` returns for this city.
    pub city_id: String,
    /// Preferred display name.
    pub name: String,
    /// English name when published.
    pub name_en: Option<String>,
    /// Two-letter country code.
    pub country: String,
    /// `city` or `town`.
    pub kind: String,
    /// Source population; null when unknown.
    pub population: Option<u64>,
}
/// Postal codes at one point. The point is a `GeoNames` place point, not an area centre.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NearestPostal {
    /// Two-letter country code.
    pub country: String,
    /// Primary code as published; primary is the shortest normalized code, then bytewise first.
    pub code: String,
    /// The primary's source place name.
    pub place_name: Option<String>,
    /// The primary's source accuracy category, not metres.
    pub accuracy: Option<String>,
    /// Distinct codes at this point, the primary included.
    pub codes_at_point: u64,
    /// The next codes in group order, as published, at most nine; empty when there are none.
    pub other_codes: Vec<String>,
}

/// Haversine distance in kilometres; `libm` keeps native and WASM bits identical.
#[must_use]
pub fn distance_km(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let radians = PI / 180.0;
    let half_lat = libm::sin((lat2 - lat1) * radians / 2.0);
    let half_lon = libm::sin((lon2 - lon1) * radians / 2.0);
    let a = half_lat * half_lat
        + libm::cos(lat1 * radians) * libm::cos(lat2 * radians) * half_lon * half_lon;
    2.0 * EARTH_RADIUS_KM * libm::asin(libm::sqrt(a.min(1.0)))
}

/// A validated query.
struct Search {
    lat: f64,
    lon: f64,
    k: usize,
    max_km: Option<f64>,
    country: Option<u64>,
    /// Bit mask of admitted airport type indexes.
    types: u64,
    min_population: u64,
}
#[derive(Clone, Copy)]
struct Candidate {
    distance: f64,
    rank: u64,
    row: usize,
}
impl Candidate {
    fn before(&self, other: &Self) -> bool {
        self.distance
            .total_cmp(&other.distance)
            .then(self.rank.cmp(&other.rank))
            .is_lt()
    }
}

impl Pack {
    /// Find the k nearest records of one kind. Invalid input is a result, not an error.
    pub fn nearest(&self, query: &NearestQuery) -> Result<NearestResult> {
        self.require_family("nearest")?;
        let index = self
            .nearest
            .as_ref()
            .ok_or_else(|| Error::Corrupt("Missing nearest index".into()))?;
        let mut result = NearestResult {
            status: Status::InvalidInput,
            kind: query.kind,
            origin: Point {
                lat: query.lat,
                lon: query.lon,
            },
            rank_basis: "distance".into(),
            items: vec![],
        };
        let Some(search) = validate(query, index) else {
            return Ok(result);
        };
        let layer = index
            .layers
            .get(query.kind.layer())
            .ok_or_else(|| Error::Corrupt("Missing nearest layer".into()))?;
        for candidate in search.run(layer, query.kind)? {
            let point = Cursor::new(&layer.points).get(candidate.row)?;
            result.items.push(NearestItem {
                distance_km: (candidate.distance * 1000.0).round() / 1000.0,
                point: Point {
                    lat: f64::from(point.lat) / 1e6,
                    lon: f64::from(point.lon) / 1e6,
                },
                place: place(query.kind, &layer.names.string(candidate.row)?)?,
            });
        }
        result.status = if result.items.is_empty() {
            Status::NotFound
        } else {
            Status::Matched
        };
        Ok(result)
    }
}

fn validate(query: &NearestQuery, index: &Index) -> Option<Search> {
    let NearestQuery {
        lat,
        lon,
        kind,
        k,
        max_km,
        ..
    } = *query;
    let origin = lat.is_finite() && lon.is_finite() && lat.abs() <= 90.0 && lon.abs() <= 180.0;
    if !origin
        || !(1..=MAX_K).contains(&k)
        || max_km.is_some_and(|m| !(m.is_finite() && m > 0.0))
        || (query.airport_types.is_some() && kind != NearestKind::Airport)
        || (query.min_population.is_some() && kind != NearestKind::City)
    {
        return None;
    }
    let country = match &query.country {
        None => None,
        Some(value) => Some(nearest::country_code(&crate::forward::country(value)?)?),
    };
    let types = if kind == NearestKind::Airport {
        airport_mask(query.airport_types.as_deref(), &index.schema.airport_types)?
    } else {
        0
    };
    Some(Search {
        lat,
        lon,
        k,
        max_km,
        country,
        types,
        min_population: if kind == NearestKind::City {
            query.min_population.unwrap_or(DEFAULT_MIN_POPULATION)
        } else {
            0
        },
    })
}
/// Bits of the pack's type indexes to admit; `any` sets every bit. `None` is invalid input.
fn airport_mask(names: Option<&[String]>, published: &[String]) -> Option<u64> {
    let requested: Vec<String> = match names {
        None => DEFAULT_AIRPORT_TYPES.iter().map(|s| (*s).into()).collect(),
        Some(names) => names
            .iter()
            .map(|n| n.trim().to_ascii_lowercase())
            .collect(),
    };
    // Every name must be known, `any` included, before `any` admits all types.
    if requested.is_empty()
        || requested
            .iter()
            .any(|n| n != "any" && !AIRPORT_TYPES.contains(&n.as_str()))
    {
        return None;
    }
    if requested.iter().any(|n| n == "any") {
        return Some(u64::MAX);
    }
    let mut mask = 0_u64;
    for name in &requested {
        if let Some(i) = published.iter().position(|p| p == name) {
            mask |= 1 << i;
        }
    }
    Some(mask)
}

impl Search {
    fn admits(&self, kind: NearestKind, point: &PointRow) -> bool {
        self.country.is_none_or(|c| c == point.country)
            && match kind {
                NearestKind::Airport => point.filter < 64 && self.types & (1 << point.filter) != 0,
                NearestKind::City => point.filter >= self.min_population,
                NearestKind::Postal => true,
            }
    }
    /// The k-th best distance so far, capped by `max_km`; infinite until k are held.
    fn bound(&self, best: &[Candidate]) -> f64 {
        let held = if best.len() == self.k {
            best.last().map_or(f64::INFINITY, |c| c.distance)
        } else {
            f64::INFINITY
        };
        self.max_km.map_or(held, |m| held.min(m))
    }
    fn run(&self, layer: &Layer, kind: NearestKind) -> Result<Vec<Candidate>> {
        let mut best = Vec::with_capacity(self.k + 1);
        let mut cursor = Cursor::new(&layer.points);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // Latitude is admitted to [-90, 90] first, so the band is in 0..=720.
        let origin = (((self.lat + 90.0) * 4.0).floor() as usize).min(nearest::BANDS - 1);
        self.scan(layer, &mut cursor, origin, kind, &mut best)?;
        let mut north = Some(origin + 1).filter(|b| *b < nearest::BANDS);
        let mut south = origin.checked_sub(1);
        while north.is_some() || south.is_some() {
            if let Some(band) = north {
                let edge = band_edge(band);
                if (edge - self.lat).max(0.0) * KM_PER_DEGREE > self.bound(&best) {
                    north = None;
                } else {
                    self.scan(layer, &mut cursor, band, kind, &mut best)?;
                    north = Some(band + 1).filter(|b| *b < nearest::BANDS);
                }
            }
            if let Some(band) = south {
                let edge = band_edge(band + 1);
                if (self.lat - edge).max(0.0) * KM_PER_DEGREE > self.bound(&best) {
                    south = None;
                } else {
                    self.scan(layer, &mut cursor, band, kind, &mut best)?;
                    south = band.checked_sub(1);
                }
            }
        }
        Ok(best)
    }
    fn scan(
        &self,
        layer: &Layer,
        cursor: &mut Cursor<'_>,
        band: usize,
        kind: NearestKind,
        best: &mut Vec<Candidate>,
    ) -> Result<()> {
        let &(first, count) = layer
            .bands
            .get(band)
            .ok_or_else(|| Error::Corrupt("Missing nearest band".into()))?;
        if count == 0 {
            return Ok(());
        }
        let end = nearest::band_end(first, count)?;
        let ranges = self.windows(self.bound(best));
        for (low, high) in ranges {
            // First row of the band whose longitude reaches the window.
            let (mut lo, mut hi) = (first, end);
            while lo < hi {
                let middle = lo + (hi - lo) / 2;
                if i64::from(cursor.get(middle)?.lon) < low {
                    lo = middle + 1;
                } else {
                    hi = middle;
                }
            }
            for row in lo..end {
                let point = cursor.get(row)?;
                if i64::from(point.lon) > high {
                    break;
                }
                if self.admits(kind, &point) {
                    self.offer(&point, row, best);
                }
            }
        }
        Ok(())
    }
    fn offer(&self, point: &PointRow, row: usize, best: &mut Vec<Candidate>) {
        let candidate = Candidate {
            distance: distance_km(
                self.lat,
                self.lon,
                f64::from(point.lat) / 1e6,
                f64::from(point.lon) / 1e6,
            ),
            rank: point.rank,
            row,
        };
        if self.max_km.is_some_and(|m| candidate.distance > m)
            || (best.len() == self.k && best.last().is_some_and(|w| !candidate.before(w)))
        {
            return;
        }
        let at = best.partition_point(|c| c.before(&candidate));
        best.insert(at, candidate);
        best.truncate(self.k);
    }
    /// Longitude ranges in microdegrees that can hold a point within `bound`.
    #[allow(clippy::cast_possible_truncation)] // Window ends are within +-540 degrees.
    fn windows(&self, bound: f64) -> Vec<(i64, i64)> {
        const WHOLE: (i64, i64) = (-180_000_000, 180_000_000);
        if !bound.is_finite() {
            return vec![WHOLE];
        }
        let angle = bound / EARTH_RADIUS_KM;
        let latitude = self.lat * (PI / 180.0);
        if angle >= FRAC_PI_2 - latitude.abs() {
            // The cap contains a pole.
            return vec![WHOLE];
        }
        let ratio = libm::sin(angle) / libm::cos(latitude);
        if ratio >= 1.0 {
            return vec![WHOLE];
        }
        let half = (libm::asin(ratio) + WINDOW_MARGIN) * (180.0 / PI);
        if half >= 180.0 {
            return vec![WHOLE];
        }
        let low = ((self.lon - half) * 1e6).floor() as i64;
        let high = ((self.lon + half) * 1e6).ceil() as i64;
        if low < WHOLE.0 {
            vec![(low + 360_000_000, WHOLE.1), (WHOLE.0, high)]
        } else if high > WHOLE.1 {
            vec![(low, WHOLE.1), (WHOLE.0, high - 360_000_000)]
        } else {
            vec![(low, high)]
        }
    }
}
/// Southern edge of a band in degrees; exact in binary.
#[allow(clippy::cast_precision_loss)] // Band numbers are at most 720.
fn band_edge(band: usize) -> f64 {
    band as f64 * 0.25 - 90.0
}
/// Decode one display row: a JSON array in the layer's field order.
fn place(kind: NearestKind, row: &str) -> Result<NearestPlace> {
    let corrupt = || Error::Corrupt("Invalid nearest display row".into());
    let values: Vec<serde_json::Value> = serde_json::from_str(row)?;
    let text = |i: usize| -> Option<String> {
        values
            .get(i)
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    };
    let required = |i: usize| text(i).ok_or_else(corrupt);
    Ok(match kind {
        NearestKind::Airport if values.len() == 8 => NearestPlace::Airport(NearestAirport {
            ident: text(0),
            iata: text(1),
            icao: text(2),
            name: text(3),
            airport_type: text(4),
            municipality: text(5),
            country: required(6)?,
            region: text(7),
        }),
        NearestKind::City if values.len() == 6 => NearestPlace::City(NearestCity {
            city_id: required(0)?,
            name: required(1)?,
            name_en: text(2),
            country: required(3)?,
            kind: required(4)?,
            population: values.get(5).and_then(serde_json::Value::as_u64),
        }),
        NearestKind::Postal if values.len() == 6 => NearestPlace::Postal(NearestPostal {
            country: required(0)?,
            code: required(1)?,
            place_name: text(2),
            accuracy: text(3),
            codes_at_point: values
                .get(4)
                .and_then(serde_json::Value::as_u64)
                .filter(|n| *n > 0)
                .ok_or_else(corrupt)?,
            other_codes: values
                .get(5)
                .and_then(serde_json::Value::as_array)
                .ok_or_else(corrupt)?
                .iter()
                .map(|v| v.as_str().map(str::to_owned).ok_or_else(corrupt))
                .collect::<Result<_>>()?,
        }),
        _ => return Err(corrupt()),
    })
}
