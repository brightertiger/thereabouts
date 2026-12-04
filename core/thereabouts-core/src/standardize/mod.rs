//! `standardize`: free text, structured parts, a coordinate pair or an H3 cell to one
//! standard place record (country, subdivision and city with ISO codes, and an H3
//! cell).
//!
//! Text goes through a parser in the host (text in, labelled parts out) and then
//! through rule-based linking over the core's own `geocode`, `postal` and
//! `reverse`. Without a parser, a parser-free path reads the text against the
//! names index directly. The core never loads a model: hosts pass a parse function.
mod iso;
#[rustfmt::skip]
mod iso_data;
mod rules;
mod text;
#[rustfmt::skip]
mod unicode_data;

pub use rules::Packs;

use crate::{Error, Result, result::LookupResult};
use h3o::{CellIndex, LatLng, Resolution};
use regex::Regex;
use rules::Answer;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

/// Levels a record may be resolved to, coarse to fine.
pub const LEVELS: [&str; 3] = ["country", "state", "city"];
/// Structured parts a caller may give instead of text.
pub const STRUCTURED: [&str; 3] = ["city", "state", "postal"];
/// Parser labels that name street detail; never looked up.
pub const STREET: [&str; 10] = [
    "house",
    "category",
    "near",
    "house_number",
    "road",
    "unit",
    "level",
    "staircase",
    "entrance",
    "po_box",
];
/// Texts a host parses at a time in a batch.
pub const BATCH: usize = 256;
/// The longest text (or structured part) one call reads, in characters; longer
/// input is an `invalid_input` record.
pub const MAX_TEXT: usize = 256;
/// The most parts a parser may return for one text.
pub const MAX_PARTS: usize = 64;

const TOO_LONG: &str = "text is longer than";
const TOO_MANY: &str = "the parser returned more than";
/// Whether an [`Error::Input`] message is a per-call limit (an `invalid_input`
/// failure) rather than a misuse of the call (a type error).
#[must_use]
pub fn is_limit(message: &str) -> bool {
    message.starts_with(TOO_LONG) || message.starts_with(TOO_MANY)
}
fn over(text: &str) -> bool {
    text.chars().count() > MAX_TEXT
}
fn too_long(text: &str) -> Result<()> {
    if over(text) {
        return Err(Error::Input(format!("{TOO_LONG} {MAX_TEXT} characters")));
    }
    Ok(())
}

/// A parser's labelled part: `(label, value)` with libpostal's labels.
pub type Part = (String, String);

/// Checked options of one call.
#[derive(Clone, Debug)]
pub struct Options {
    level: &'static str,
    resolution: Resolution,
    country: Option<String>,
    prefer_population: bool,
    /// The parser's parts give no city: try the parser-free rules (default true).
    pub fallback: bool,
}
impl Options {
    /// Check the public arguments: `level` (country, state, city), `resolution`
    /// (0 to 8), `country` (a hard filter: name, alias or code) and `prefer`
    /// (None or "population").
    pub fn new(
        level: &str,
        resolution: i64,
        country: Option<&str>,
        prefer: Option<&str>,
    ) -> Result<Self> {
        let Some(level) = LEVELS.iter().copied().find(|l| *l == level) else {
            return Err(Error::Input(format!(
                "level must be one of {}",
                LEVELS.join(", ")
            )));
        };
        let resolution = u8::try_from(resolution)
            .ok()
            .filter(|r| *r <= 8)
            .and_then(|r| Resolution::try_from(r).ok())
            .ok_or_else(|| Error::Input("resolution must be an integer from 0 to 8".into()))?;
        if prefer.is_some_and(|p| p != "population") {
            return Err(Error::Input("prefer must be None or \"population\"".into()));
        }
        let country = match country {
            None => None,
            Some(c) => Some(
                iso::country_code(Some(c))
                    .ok_or_else(|| Error::Input(format!("unknown country '{c}'")))?,
            ),
        };
        Ok(Self {
            level,
            resolution,
            country,
            prefer_population: prefer.is_some(),
            fallback: true,
        })
    }
    fn rank(&self) -> usize {
        level_rank(self.level)
    }
}
fn level_rank(level: &str) -> usize {
    LEVELS.iter().position(|l| *l == level).unwrap_or(2)
}

/// Country of a standard record: ISO 3166-1 codes and a display name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandardCountry {
    /// ISO alpha-2.
    pub alpha2: String,
    /// ISO alpha-3.
    pub alpha3: Option<String>,
    /// ISO numeric, as text with leading zeros.
    pub numeric: Option<String>,
    /// The data's country name for a place, else the ISO common or short name.
    pub name: String,
}
/// Subdivision of a standard record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandardSubdivision {
    /// ISO 3166-2, null when the name does not match ISO 3166-2.
    pub iso_3166_2: Option<String>,
    /// Name.
    pub name: Option<String>,
    /// The code the data uses.
    pub source_code: String,
}
/// City of a standard record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandardCity {
    /// Stable city id of the dataset.
    pub id: String,
    /// Display name.
    pub name: String,
    /// English name, when the dataset has one.
    pub name_en: Option<String>,
}
/// A piece of the input text that was used, the level it named and how it matched.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandardComponent {
    /// The text.
    pub text: String,
    /// The level it named (country, state, city, postal).
    pub level: String,
    /// How it matched (exact, `alternate_name`).
    #[serde(rename = "match")]
    pub r#match: String,
}
/// The fields of a standard record (and of each ranked candidate).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StandardFields {
    /// The finest level resolved, capped by the level asked for.
    pub level: Option<String>,
    /// Country.
    pub country: Option<StandardCountry>,
    /// Subdivision.
    pub subdivision: Option<StandardSubdivision>,
    /// City.
    pub city: Option<StandardCity>,
    /// IANA timezone, set when the answer has a point.
    pub timezone: Option<String>,
    /// H3 cell at the resolution asked for, set when the answer has a point.
    pub h3: Option<String>,
    /// City, subdivision and country names joined.
    pub formatted: Option<String>,
    /// The pieces of the input that were used.
    pub components: Vec<StandardComponent>,
    /// The pieces of the input that were not.
    pub unparsed: Vec<String>,
    /// Ranked readings of an ambiguous answer (at most ten).
    pub candidates: Vec<StandardFields>,
}
/// The standard record: `{"status": ..., "standard": {...}}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Standard {
    /// matched, ambiguous, `not_found` or `invalid_input`.
    pub status: String,
    /// The record.
    pub standard: StandardFields,
}
impl Standard {
    fn invalid() -> Self {
        Self {
            status: "invalid_input".into(),
            standard: StandardFields::default(),
        }
    }
}

#[allow(clippy::unwrap_used)] // Constant patterns, checked by the tests.
static COORDINATES: LazyLock<Regex> = LazyLock::new(|| {
    let s = r"[\s\x1C-\x1F]";
    Regex::new(&format!(
        r"^{s}*([-+]?\d{{1,2}}\.\d+){s}*[,;\s\x1C-\x1F]{s}*([-+]?\d{{1,3}}\.\d+){s}*$"
    ))
    .unwrap()
});
#[allow(clippy::unwrap_used)]
static H3_CELL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[\s\x1C-\x1F]*(8[0-9a-fA-F]{14})[\s\x1C-\x1F]*$").unwrap());

/// Python's `float` of a matched coordinate (decimal digits of any script).
fn float(s: &str) -> Option<f64> {
    s.chars()
        .map(|c| match text::decimal(c) {
            Some(d) => char::from_digit(d, 10),
            None => Some(c),
        })
        .collect::<Option<String>>()?
        .parse()
        .ok()
}

enum FrontDoor {
    Point(f64, f64),
    Cell(CellIndex),
}
fn front_door(text: &str) -> Option<FrontDoor> {
    if let Some(m) = COORDINATES.captures(text)
        && let (Some(lat), Some(lon)) = (
            m.get(1).and_then(|x| float(x.as_str())),
            m.get(2).and_then(|x| float(x.as_str())),
        )
        && (-90.0..=90.0).contains(&lat)
        && (-180.0..=180.0).contains(&lon)
    {
        return Some(FrontDoor::Point(lat, lon));
    }
    let m = H3_CELL.captures(text)?;
    let cell = u64::from_str_radix(m.get(1)?.as_str(), 16).ok()?;
    CellIndex::try_from(cell).ok().map(FrontDoor::Cell)
}
fn usable(text: Option<&str>) -> Option<&str> {
    text.filter(|t| !text::strip(t).is_empty())
}
/// The ISO 3166-2 code of a subdivision: the data's code when ISO lists it, else
/// the ISO subdivision of that country with the same name.
#[must_use]
pub fn iso_3166_2(code: &str, name: Option<&str>, country: Option<&str>) -> Option<String> {
    iso::iso_3166_2(code, name, country)
}
/// Whether `standardize` would ask the parser to read this text: usable text that
/// is neither a coordinate pair nor an H3 cell. Hosts that parse in batches parse
/// only these.
#[must_use]
pub fn needs_parser(text: Option<&str>) -> bool {
    usable(text).is_some_and(|t| t.chars().count() <= MAX_TEXT && front_door(t).is_none())
}

/// One call: free text, or structured parts (`city`, `state`, `postal` pairs in
/// the caller's order; `country` is the option), plus the host's parser. `parse`
/// is None for the parser-free path.
pub struct Request<'a> {
    /// The text, if any.
    pub text: Option<&'a str>,
    /// Structured parts, keys from [`STRUCTURED`].
    pub parts: &'a [(String, String)],
}
/// A host's parser: text in, labelled parts out.
pub type Parse<'p> = &'p mut dyn FnMut(&str) -> Result<Vec<Part>>;

/// The standard record for one request. Errors: [`Error::Input`] when text and
/// structured parts are both given, a part key is unknown, or the parser returns
/// more than [`MAX_PARTS`] parts or a part longer than [`MAX_TEXT`]; pack errors.
/// Text or a structured part longer than [`MAX_TEXT`] is an `invalid_input`
/// record, as unusable text is.
pub fn standardize(
    g: &Packs<'_>,
    request: &Request<'_>,
    parse: Option<Parse<'_>>,
    opts: &Options,
) -> Result<Standard> {
    standardize_explained(g, request, parse, opts).map(|(s, _)| s)
}

/// As [`standardize`], with the rules' own answer for text and structured input
/// (status, level of the decision, country and state codes, city and its point,
/// and the rule that decided), for measuring the rules.
pub fn standardize_explained(
    g: &Packs<'_>,
    request: &Request<'_>,
    parse: Option<Parse<'_>>,
    opts: &Options,
) -> Result<(Standard, serde_json::Value)> {
    let unknown: std::collections::BTreeSet<&str> = request
        .parts
        .iter()
        .map(|(k, _)| k.as_str())
        .filter(|k| !STRUCTURED.contains(k))
        .collect();
    if !unknown.is_empty() {
        let keys = unknown.into_iter().collect::<Vec<_>>().join(", ");
        return Err(Error::Input(format!(
            "unexpected keyword arguments: {keys}"
        )));
    }
    if request.parts.iter().any(|(_, v)| over(v)) {
        return Ok((Standard::invalid(), serde_json::Value::Null));
    }
    let given: Vec<(&str, &str)> = request
        .parts
        .iter()
        .map(|(k, v)| (k.as_str(), text::strip_chars(v, " ,;")))
        .filter(|(_, v)| !v.is_empty())
        .collect();
    if !given.is_empty() || (request.text.is_none() && opts.country.is_some()) {
        if request.text.is_some_and(|t| !t.is_empty()) {
            return Err(Error::Input(
                "give text or structured parts, not both".into(),
            ));
        }
        let labelled: Vec<Part> = given
            .iter()
            .map(|(k, v)| {
                let label = if *k == "postal" { "postcode" } else { k };
                (label.to_owned(), (*v).to_owned())
            })
            .collect();
        let mut answer = rules::link(&labelled, g, opts.country.as_deref())?;
        let unused: Vec<String> = given
            .iter()
            .filter(|(_, v)| !answer.used.iter().any(|u| u.0 == *v))
            .map(|(_, v)| (*v).to_owned())
            .collect();
        if !unused.is_empty() && answer.status == "matched" {
            answer.status = "ambiguous";
            answer.level = Some("city");
        }
        let flat = flat(&answer);
        return Ok((from_answer(&answer, opts, unused), flat));
    }
    let Some(text) = usable(request.text) else {
        return Ok((Standard::invalid(), serde_json::Value::Null));
    };
    if over(text) {
        return Ok((Standard::invalid(), serde_json::Value::Null));
    }
    match front_door(text) {
        Some(FrontDoor::Point(lat, lon)) => {
            let r = g.core.reverse(lat, lon, false)?;
            let cell = LatLng::new(lat, lon)
                .map_err(|e| Error::Input(e.to_string()))?
                .to_cell(opts.resolution);
            Ok((from_point(&r, cell, opts), serde_json::Value::Null))
        }
        Some(FrontDoor::Cell(cell)) => {
            let res = cell.resolution();
            let out = if opts.resolution <= res {
                cell.parent(opts.resolution)
            } else {
                cell.center_child(opts.resolution)
            }
            .ok_or_else(|| Error::Internal("H3 resolution".into()))?;
            let core = cell
                .parent(Resolution::Eight)
                .filter(|_| res > Resolution::Eight)
                .unwrap_or(cell); // from_h3: 0-8
            let r = g.core.from_h3(&core.to_string(), false)?;
            Ok((from_point(&r, out, opts), serde_json::Value::Null))
        }
        None => {
            let (answer, unparsed) = link_text(g, text, parse, opts)?;
            let flat = flat(&answer);
            Ok((from_answer(&answer, opts, unparsed), flat))
        }
    }
}

/// The linking rules for one text: the parser's parts, falling back to the
/// parser-free path over the non-street text when the parts give no city; with no
/// parser, the parser-free path, routed by script.
fn link_text(
    g: &Packs<'_>,
    text: &str,
    parse: Option<Parse<'_>>,
    opts: &Options,
) -> Result<(Answer, Vec<String>)> {
    let (mut answer, unparsed) = if let Some(parse) = parse {
        let parts = parse(text)?;
        if parts.len() > MAX_PARTS {
            return Err(Error::Input(format!("{TOO_MANY} {MAX_PARTS} parts")));
        }
        for (_, v) in &parts {
            too_long(v)?;
        }
        let mut answer = rules::link(&parts, g, opts.country.as_deref())?;
        let street: Vec<&str> = parts
            .iter()
            .filter(|(l, _)| STREET.contains(&l.as_str()))
            .map(|(_, v)| v.as_str())
            .collect();
        if opts.fallback && !(answer.status == "matched" && answer.level == Some("city")) {
            let mut rest = text.to_owned();
            for v in &street {
                rest = rest.replacen(v, " ", 1);
            }
            if !text::strip_chars(&rest, " ,;").is_empty() {
                let alt = segments(g, &rest, opts)?;
                if alt.status == "matched"
                    && (alt.level == Some("city") || answer.status == "not_found")
                    && (answer.country.is_none() || answer.country == alt.country)
                {
                    answer = alt;
                    answer.rule = format!("fallback:{}", answer.rule);
                }
            }
        }
        if answer.status == "not_found" {
            answer.used = vec![];
        }
        let mut unparsed: Vec<String> = street.iter().map(|v| (*v).to_owned()).collect();
        unparsed.extend(
            parts
                .iter()
                .filter(|(l, v)| {
                    !STREET.contains(&l.as_str()) && !answer.used.iter().any(|u| &u.0 == v)
                })
                .map(|(_, v)| v.clone()),
        );
        (answer, unparsed)
    } else {
        let answer = segments(g, text, opts)?;
        let unparsed = unused(text, &answer);
        (answer, unparsed)
    };
    if opts.prefer_population {
        answer = rules::most_populous(answer);
    }
    Ok((answer, unparsed))
}

fn segments(g: &Packs<'_>, text: &str, opts: &Options) -> Result<Answer> {
    rules::segments(
        text,
        g,
        opts.country.as_deref(),
        !rules::ranked_script(text),
    )
}

fn unused(text: &str, answer: &Answer) -> Vec<String> {
    let mut rest = text.to_owned();
    for (used, _, _) in &answer.used {
        rest = rest.replacen(used.as_str(), "\n", 1);
    }
    rules::SEP
        .split(&rest)
        .map(|s| text::strip_chars(s, " ,;-"))
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

// ---- projection to the standard record ----------------------------------------------

fn country_record(cc: &str) -> StandardCountry {
    match iso::country(cc) {
        Some((alpha3, numeric, name)) => StandardCountry {
            alpha2: cc.to_owned(),
            alpha3: Some(alpha3.to_owned()),
            numeric: Some(numeric.to_owned()),
            name: name.to_owned(),
        },
        None => StandardCountry {
            alpha2: cc.to_owned(),
            alpha3: None,
            numeric: None,
            name: cc.to_owned(),
        },
    }
}

type Fields = (
    Option<StandardCountry>,
    Option<StandardSubdivision>,
    Option<StandardCity>,
);

/// Country, subdivision and city of an answer, down to `rank`.
fn fields(answer: &Answer, rank: usize) -> Fields {
    let mut country = answer
        .country
        .as_deref()
        .filter(|c| !c.is_empty())
        .map(country_record);
    if let (Some(place_country), Some(c)) = (
        answer.place.as_ref().and_then(|p| p.country.as_ref()),
        country.as_mut(),
    ) {
        c.name.clone_from(&place_country.name);
    }
    let sub = answer
        .state
        .as_deref()
        .filter(|s| !s.is_empty() && rank >= 1)
        .map(|state| StandardSubdivision {
            iso_3166_2: iso::iso_3166_2(
                state,
                answer.state_name.as_deref(),
                answer.country.as_deref(),
            ),
            name: answer.state_name.clone(),
            source_code: state.to_owned(),
        });
    let city = answer
        .place
        .as_ref()
        .and_then(|p| p.city.as_ref())
        .filter(|_| rank >= 2)
        .map(|c| StandardCity {
            id: c.id.clone(),
            name: c.name.clone(),
            name_en: c.name_en.clone(),
        });
    (country, sub, city)
}

fn level_of(f: &Fields) -> Option<&'static str> {
    if f.2.is_some() {
        Some("city")
    } else if f.1.is_some() {
        Some("state")
    } else if f.0.is_some() {
        Some("country")
    } else {
        None
    }
}

/// Status and level as seen from the level asked for: an ambiguity finer than
/// that level is a match when the coarser field is shared.
fn project(answer: &Answer, opts: &Options) -> (&'static str, Option<&'static str>, Fields) {
    let f = fields(answer, opts.rank());
    let got = level_of(&f);
    let mut status = answer.status;
    if status == "ambiguous"
        && got == Some(opts.level)
        && level_rank(answer.level.unwrap_or("city")) > opts.rank()
    {
        status = "matched";
    }
    if status == "not_found" {
        return (status, None, (None, None, None));
    }
    (status, got, f)
}

fn formatted(f: &Fields) -> Option<String> {
    let mut names: Vec<&str> = vec![];
    let all = [
        f.2.as_ref().map(|c| c.name.as_str()),
        f.1.as_ref().and_then(|s| s.name.as_deref()),
        f.0.as_ref().map(|c| c.name.as_str()),
    ];
    for name in all.into_iter().flatten() {
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    (!names.is_empty()).then(|| names.join(", "))
}

fn cell_of(point: (f64, f64), resolution: Resolution) -> Option<String> {
    LatLng::new(point.0, point.1)
        .ok()
        .map(|p| p.to_cell(resolution).to_string())
}

fn fields_of(answer: &Answer, opts: &Options, unparsed: Vec<String>) -> (String, StandardFields) {
    let (status, level, f) = project(answer, opts);
    let (mut tz, mut cell) = (None, None);
    if f.2.is_some()
        && let Some(place) = &answer.place
        && let Some(point) = rules::point_of(place)
    {
        tz.clone_from(&place.timezone);
        cell = cell_of(point, opts.resolution);
    }
    let mut candidates = vec![];
    if status == "ambiguous" {
        let readings = answer.readings.iter().map(|k| rules::reading(k));
        let cities = answer.candidates.iter().map(|c| rules::city(c.clone(), ""));
        candidates = readings
            .chain(cities)
            .take(10)
            .map(|a| fields_of(&a, opts, vec![]).1)
            .collect();
    }
    let formatted = formatted(&f);
    let (country, subdivision, city) = f;
    (
        status.to_owned(),
        StandardFields {
            level: level.map(str::to_owned),
            country,
            subdivision,
            city,
            timezone: tz,
            h3: cell,
            formatted,
            components: answer
                .used
                .iter()
                .map(|(text, level, how)| StandardComponent {
                    text: text.clone(),
                    level: (*level).to_owned(),
                    r#match: (*how).to_owned(),
                })
                .collect(),
            unparsed,
            candidates,
        },
    )
}

fn from_answer(answer: &Answer, opts: &Options, unparsed: Vec<String>) -> Standard {
    let (status, standard) = fields_of(answer, opts, unparsed);
    Standard { status, standard }
}

/// A coordinate pair or a cell: `reverse` answers; the cell is the input's.
fn from_point(r: &LookupResult, cell: CellIndex, opts: &Options) -> Standard {
    use crate::result::Status;
    if r.status == Status::InvalidInput {
        return Standard::invalid();
    }
    let answer = Answer {
        status: match r.status {
            Status::Matched => "matched",
            Status::Ambiguous => "ambiguous",
            _ => "not_found",
        },
        level: Some(if r.city.is_some() {
            "city"
        } else if r.state.is_some() {
            "state"
        } else {
            "country"
        }),
        country: r.country.as_ref().map(|c| c.code.clone()),
        state: r.state.as_ref().and_then(|s| s.code.clone()),
        state_name: r.state.as_ref().map(|s| s.name.clone()),
        place: r.city.is_some().then(|| r.clone()),
        rule: "reverse".into(),
        ..Answer::default()
    };
    let (status, level, f) = project(&answer, opts);
    let formatted = formatted(&f);
    let (country, subdivision, city) = f;
    Standard {
        status: status.to_owned(),
        standard: StandardFields {
            level: level.map(str::to_owned),
            country,
            subdivision,
            city,
            timezone: r.timezone.clone(),
            h3: Some(cell.to_string()),
            formatted,
            ..StandardFields::default()
        },
    }
}

/// The rules' answer in the measuring scripts' shape.
fn flat(a: &Answer) -> serde_json::Value {
    let city = a
        .place
        .as_ref()
        .filter(|_| a.status == "matched")
        .and_then(|p| p.city.as_ref());
    let point = city
        .and(a.place.as_ref())
        .and_then(rules::point_of)
        .map(|(lat, lon)| vec![lat, lon]);
    serde_json::json!({
        "status": a.status,
        "level": a.level,
        "cc": a.country,
        "state_code": a.state,
        "city_id": city.map(|c| &c.id),
        "city_name": city.map(|c| &c.name),
        "city_point": point,
        "rule": a.rule,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn front_doors_and_options() {
        assert!(!needs_parser(Some("48.8566, 2.3522")));
        assert!(!needs_parser(Some(" 8a2a1072b59ffff ")));
        assert!(!needs_parser(Some("  ")));
        assert!(needs_parser(Some("91.0, 2.0")));
        assert!(needs_parser(Some("Paris")));
        assert!(front_door("٤٨٫٨, 2.3").is_none());
        assert!(
            matches!(front_door("٤٨.٨, 2.3"), Some(FrontDoor::Point(lat, _)) if (lat - 48.8).abs() < 1e-9)
        );
        assert!(Options::new("town", 8, None, None).is_err());
        assert!(Options::new("city", 9, None, None).is_err());
        assert!(Options::new("city", 8, Some("Narnia"), None).is_err());
        let o = Options::new("city", 8, Some("Deutschland"), Some("population"));
        assert_eq!(o.ok().and_then(|o| o.country), Some("DE".into()));
        assert!(rules::SEP.is_match(" - "));
    }
}
