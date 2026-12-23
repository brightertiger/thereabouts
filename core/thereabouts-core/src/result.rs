//! The language-independent, flat public result. No precision is invented.
use serde::{Deserialize, Serialize};

/// Lookup outcome; ordinary misses are not errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Published geography or one resolved place.
    Matched,
    /// Several ranked places; flat fields retain only candidate consensus.
    Ambiguous,
    /// No stored answer for the query.
    NotFound,
    /// The query cannot be interpreted in this domain.
    InvalidInput,
    /// The input requests detail finer than the dataset supports.
    UnsupportedGranularity,
}
impl Status {
    /// Stable JSON spelling, also used by column dictionaries.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Matched => "matched",
            Self::Ambiguous => "ambiguous",
            Self::NotFound => "not_found",
            Self::InvalidInput => "invalid_input",
            Self::UnsupportedGranularity => "unsupported_granularity",
        }
    }
}
/// The domain of the returned lookup answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A canonical city or rural settlement.
    City,
    /// A spatial cell, including country-only reverse context.
    Cell,
    /// A postal code with a published anchor.
    Postal,
    /// An airport identified by a supported code.
    Airport,
    /// A port or other transport location.
    TradeLocation,
    /// A published IP address interval.
    IpRange,
    /// A published calling-code or telephone prefix.
    PhonePrefix,
    /// A vehicle registration format or series.
    Plate,
}
impl Kind {
    /// Stable JSON spelling, also used by column dictionaries.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::City => "city",
            Self::Cell => "cell",
            Self::Postal => "postal",
            Self::Airport => "airport",
            Self::TradeLocation => "trade_location",
            Self::IpRange => "ip_range",
            Self::PhonePrefix => "phone_prefix",
            Self::Plate => "plate",
        }
    }
}
/// Spatial method published by the dataset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Match {
    /// An exact normalized identifier or primary name.
    Exact,
    /// A published English or alternate name.
    AlternateName,
    /// A fuzzy name-index match.
    Fuzzy,
    /// The dataset publishes polygon or area containment.
    Contained,
    /// The published nearest-distance band below the distant threshold.
    Nearest,
    /// The published nearest-distance band above the distant threshold.
    NearestDistant,
}
impl Match {
    /// Stable JSON spelling, also used by column dictionaries.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::AlternateName => "alternate_name",
            Self::Fuzzy => "fuzzy",
            Self::Contained => "contained",
            Self::Nearest => "nearest",
            Self::NearestDistant => "nearest_distant",
        }
    }
}
/// JSON writes a non-finite degree as null; read it back as NaN, not as an error.
fn degree<'de, D: serde::Deserializer<'de>>(input: D) -> Result<f64, D::Error> {
    Ok(Option::<f64>::deserialize(input)?.unwrap_or(f64::NAN))
}
/// A query coordinate as given, which may be out of range or not finite.
///
/// # Errors
/// The input is not a point.
pub(crate) fn given<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Point, D::Error> {
    #[derive(Deserialize)]
    struct Given {
        #[serde(deserialize_with = "degree")]
        lat: f64,
        #[serde(deserialize_with = "degree")]
        lon: f64,
    }
    Given::deserialize(input).map(|Given { lat, lon }| Point { lat, lon })
}
/// Geographic degrees, rounded only when stored as a catalogue microdegree point.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    /// Latitude in geographic degrees.
    pub lat: f64,
    /// Longitude in geographic degrees.
    pub lon: f64,
}
/// Country metadata from the dataset, with nullable alpha-3.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Country {
    /// Published two-letter country code.
    pub code: String,
    /// Published alpha-3 code, or null when unavailable.
    pub code3: Option<String>,
    /// Country display name from the place catalogue.
    pub name: String,
}
/// Published subdivision code and name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// Published subdivision code, falling back to the place code only if no row exists.
    pub code: Option<String>,
    /// Subdivision table name, falling back only when the row is absent.
    pub name: String,
}
/// Final canonical city or rural settlement; zero population becomes null.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct City {
    /// Stable canonical city or final rural-settlement identity.
    pub id: String,
    /// Published canonical display name; never reconstructed by the client.
    pub name: String,
    /// English name when the dataset supplies one.
    pub name_en: Option<String>,
    /// Published settlement class such as city, town or village.
    pub kind: String,
    /// Published population, with unknown zero represented as null.
    pub population: Option<u32>,
    /// Published catalogue anchor, independent of the query cell centre.
    pub point: Option<Point>,
}
/// Published nearest-distance interval; no exact distance is inferred.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DistanceBand {
    /// Exclusive lower policy bound in kilometres.
    pub greater_than_km: f64,
    /// Inclusive upper policy bound in kilometres.
    pub at_most_km: f64,
}
/// Audit details are omitted unless explicitly requested.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    /// Stored pack ancestor, possibly split by a timezone boundary.
    pub stored_cell: Option<String>,
    /// Country catalogue identity behind the spatial label.
    pub country_id: Option<String>,
    /// Subdivision catalogue identity behind the spatial label.
    pub state_id: Option<String>,
    /// Final city or settlement identity behind the spatial label.
    pub city_id: Option<String>,
    /// Original golden assignment method, when a city is assigned.
    pub city_method: Option<String>,
    /// Published land or offshore eligibility marker.
    pub land_method: Option<String>,
    /// Detailed matched or not-found reason without changing public status.
    pub reason: Option<String>,
    /// Unresolved zone survivors after country narrowing; empty for a unique zone.
    pub timezones: Vec<String>,
    /// Source identifiers published in the city catalogue evidence.
    pub source_ids: Option<serde_json::Value>,
}
/// The airport a code resolved to, as `OurAirports` publishes it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AirportRecord {
    /// The matched code, normalized.
    pub code: String,
    /// The code scheme that matched: iata, icao, gps, local or ident.
    pub scheme: String,
    /// Airport name.
    pub name: Option<String>,
    /// `OurAirports` type, such as `large_airport` or heliport.
    pub r#type: Option<String>,
    /// Municipality text; it can differ from the canonical city.
    pub municipality: Option<String>,
    /// Source region code, such as FR-IDF.
    pub region: Option<String>,
}
/// The UN/LOCODE entry a code resolved to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocodeRecord {
    /// The full five-character code.
    pub code: String,
    /// Location name.
    pub name: Option<String>,
    /// Location name without diacritics.
    pub name_ascii: Option<String>,
    /// Function flags as published.
    pub function: Option<String>,
    /// The flags in words: port, `rail_terminal`, `road_terminal`, airport, `postal_exchange_office`, `inland_clearance_depot`, `fixed_transport` or `border_crossing`; empty when unknown.
    pub functions: Vec<String>,
    /// Source subdivision code, without the country.
    pub region: Option<String>,
    /// IATA code, published only when it differs from the location part.
    pub iata: Option<String>,
    /// UN/LOCODE entry status code.
    pub status: Option<String>,
}
/// The source place behind a postal answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostalRecord {
    /// Two-letter country whose postal system holds the code.
    pub country: String,
    /// The matched code, normalized: upper case, without spaces.
    pub code: String,
    /// Source place name.
    pub place_name: Option<String>,
    /// The source's accuracy category, not metres.
    pub accuracy: Option<String>,
    /// First-level administrative name in the source.
    pub admin1_name: Option<String>,
    /// First-level administrative code in the source.
    pub admin1_code: Option<String>,
    /// Second-level administrative name in the source.
    pub admin2_name: Option<String>,
    /// Second-level administrative code in the source.
    pub admin2_code: Option<String>,
    /// Third-level administrative name in the source.
    pub admin3_name: Option<String>,
    /// Third-level administrative code in the source.
    pub admin3_code: Option<String>,
    /// Source rows merged into this answer; this record is the primary one.
    pub source_rows: u32,
    /// How the primary was chosen when several rows merged: `source_order`, the first row by source and `source_id`, which also gives the point; null for one row.
    pub chosen_by: Option<String>,
}
/// The published prefix a phone number matched.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhoneRecord {
    /// The matched digits, without the plus.
    pub prefix: String,
    /// prefix for a geographic prefix, `calling_code` for a country's calling code.
    pub scheme: Option<String>,
    /// Published description of the prefix, usually a place name.
    pub description: Option<String>,
    /// Language of the description.
    pub language: Option<String>,
    /// Country calling code.
    pub calling_code: Option<String>,
    /// Source rows merged into this answer; this record is the primary one.
    pub source_rows: u32,
    /// How the primary was chosen when several rows merged: english, the first English description, or `source_order`, the first described row by source and `source_id`; null for one row.
    pub chosen_by: Option<String>,
}
/// The published interval that contains an IP address.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IpRecord {
    /// First address of the interval.
    pub ip_start: String,
    /// Last address of the interval, inclusive.
    pub ip_end: String,
    /// Two-letter country code from the provider.
    pub country: Option<String>,
    /// Region text from the provider.
    pub region: Option<String>,
    /// City text from the provider.
    pub city: Option<String>,
}
/// The source record behind a forward answer; the answer's kind says which shape it has.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Record {
    /// kind airport.
    Airport(AirportRecord),
    /// kind `trade_location`.
    Locode(LocodeRecord),
    /// kind postal.
    Postal(PostalRecord),
    /// kind `phone_prefix`.
    Phone(PhoneRecord),
    /// kind `ip_range`.
    Ip(IpRecord),
}
/// How much of the source a forward lookup reads. `false` is `Record`, `true` is `Evidence`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Detail {
    /// Geography only, for batch columns and internal callers that drop the record.
    Place,
    /// Geography and the typed source record.
    Record,
    /// The record and audit evidence.
    Evidence,
}
impl From<bool> for Detail {
    fn from(evidence: bool) -> Self {
        if evidence {
            Self::Evidence
        } else {
            Self::Record
        }
    }
}
/// One detached lookup answer, serialized identically by every binding.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LookupResult {
    /// Typed outcome; misses and invalid query values are ordinary results.
    pub status: Status,
    /// Domain of the answer; reverse uses cell.
    pub kind: Kind,
    /// Published spatial method, absent for misses and invalid inputs.
    pub r#match: Option<Match>,
    /// Matched country or the country shared by every ambiguous candidate.
    pub country: Option<Country>,
    /// Flat subdivision context, using indexed metadata.
    pub state: Option<State>,
    /// Final published canonical city or rural settlement.
    pub city: Option<City>,
    /// Single country-valid zone; null when several zones overlap here.
    pub timezone: Option<String>,
    /// Reverse only: every zone in force here after country narrowing, sorted. One
    /// entry when `timezone` is set, several where zones overlap; omitted when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub timezones: Vec<String>,
    /// Representative query-cell centre for reverse lookups.
    pub point: Option<Point>,
    /// Canonical query H3 cell; coarse inputs retain their own resolution.
    pub cell: Option<String>,
    /// Published nearest-policy interval, absent for contained results.
    pub distance_band: Option<DistanceBand>,
    /// Ranked forward candidates; reverse always leaves this empty.
    pub candidates: Vec<Self>,
    /// Forward ranking rule, absent for reverse lookups.
    pub rank_basis: Option<String>,
    /// What was looked up, as its source publishes it: the airport, LOCODE entry, postal place, phone prefix or IP interval. Omitted from JSON when there is none, as for reverse, geocode and plate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<Record>,
    /// Actionable input guidance, emitted only when a query needs correction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    /// Opt-in audit fields, omitted from JSON when not requested.
    pub evidence: Option<Evidence>,
}
impl LookupResult {
    /// Retain exactly the flat fields shared by all candidates, before any limit.
    /// Callers retain their family and ranking policy; audit evidence stays per candidate.
    pub(crate) fn inherit_consensus(&mut self) {
        let Some(first) = self.candidates.first() else {
            return;
        };
        macro_rules! shared {
            ($field:ident) => {
                self.$field = if self.candidates.iter().all(|c| c.$field == first.$field) {
                    first.$field.clone()
                } else {
                    None
                };
            };
        }
        shared!(country);
        shared!(state);
        shared!(city);
        shared!(timezone);
        shared!(point);
        shared!(cell);
        shared!(distance_band);
        shared!(hint);
        shared!(record);
        self.r#match = self
            .candidates
            .iter()
            .all(|c| c.r#match == first.r#match)
            .then_some(first.r#match)
            .flatten();
    }
    /// Empty answer for an invalid input or an ordinary miss.
    #[must_use]
    pub fn empty(status: Status) -> Self {
        Self {
            status,
            kind: Kind::Cell,
            r#match: None,
            country: None,
            state: None,
            city: None,
            timezone: None,
            timezones: vec![],
            point: None,
            cell: None,
            distance_band: None,
            candidates: vec![],
            rank_basis: None,
            record: None,
            hint: None,
            evidence: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ambiguity_serializes_without_selection_or_invented_distance() {
        let mut result = LookupResult::empty(crate::result::Status::Ambiguous);
        result
            .candidates
            .push(LookupResult::empty(crate::result::Status::Matched));
        let encoded = serde_json::to_value(&result).unwrap();
        assert!(encoded.get("selected").is_none());
        assert!(encoded["distance_band"].is_null());
        assert_eq!(
            serde_json::from_value::<LookupResult>(encoded).unwrap(),
            result
        );
    }
}
