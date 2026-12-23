//! Rules that link address text, or a parser's labelled parts, to places.
//!
//! No training and no data of their own: country and subdivision names come from
//! the ISO table, city names from the core pack's names index through `geocode`,
//! and postcodes from `postal`. Two entry points:
//!
//! - [`link`]: labelled parts from a parser (city, state, country, postcode, with
//!   suburb and `city_district` as evidence). Street parts never reach a lookup.
//! - [`segments`]: no parser. Every short span of the text is a candidate name; a
//!   city is accepted only with support from elsewhere in the text.
use super::iso::{self, Codes, ISO, inside};
use super::text::{self, before_dash, head, n, norm};
use crate::{
    Result,
    format::Pack,
    result::{Detail, LookupResult, Match, State, Status},
};
use regex::Regex;
use std::{
    collections::{BTreeSet, HashMap},
    sync::LazyLock,
};

/// A city this size is a reading on a par with a state or country.
const BIG: u32 = 100_000;
const NEAR_KM: f64 = 25.0;
/// Parser labels tried as a city, with support.
const EVIDENCE: [&str; 2] = ["suburb", "city_district"];

/// The packs the rules read: core names and places, and postcodes when installed.
#[derive(Clone, Copy)]
pub struct Packs<'a> {
    /// The core pack.
    pub core: &'a Pack,
    /// The postal pack (opened with the core attached), when installed.
    pub postal: Option<&'a Pack>,
}
impl Packs<'_> {
    pub(crate) fn geocode(
        &self,
        name: &str,
        country: Option<&str>,
        limit: usize,
    ) -> Result<LookupResult> {
        self.core.geocode(
            name,
            crate::geocode::Options {
                country,
                limit,
                ..crate::geocode::Options::default()
            },
        )
    }
    /// As `geocode` with exact and alternate spellings only: the same `good_cands`,
    /// without the prefix and fuzzy scans.
    fn geocode_exact(
        &self,
        name: &str,
        country: Option<&str>,
        limit: usize,
    ) -> Result<LookupResult> {
        self.core.geocode_exact(
            name,
            crate::geocode::Options {
                country,
                limit,
                ..crate::geocode::Options::default()
            },
        )
    }
    fn postal_lookup(&self, code: &str, country: &str) -> Result<LookupResult> {
        self.postal
            .ok_or(crate::Error::Missing)?
            .postal(code, Some(country), None, Detail::Place)
    }
}

/// A piece of the text that was used: text, level, match.
pub(crate) type Used = (String, &'static str, &'static str);

/// What the rules decided, before projection to the standard record. `level` is
/// the level the answer is about: for `ambiguous` it is where the ambiguity lies,
/// and `country`/`state` hold what every candidate shares.
#[derive(Clone, Debug, Default)]
pub(crate) struct Answer {
    pub status: &'static str,
    pub level: Option<&'static str>,
    pub country: Option<String>,
    pub state: Option<String>,
    pub state_name: Option<String>,
    pub place: Option<LookupResult>,
    pub candidates: Vec<LookupResult>,
    pub used: Vec<Used>,
    pub rule: String,
    pub readings: Vec<String>,
}
impl Answer {
    fn new(status: &'static str, level: Option<&'static str>, country: Option<String>) -> Self {
        Self {
            status,
            level,
            country,
            ..Self::default()
        }
    }
    fn not_found(rule: &str) -> Self {
        Self {
            status: "not_found",
            rule: rule.to_owned(),
            ..Self::default()
        }
    }
}

/// Python truthiness of an optional string.
fn truthy(s: Option<&str>) -> bool {
    s.is_some_and(|s| !s.is_empty())
}
fn match_str(c: &LookupResult) -> &'static str {
    c.r#match.map_or("exact", Match::as_str)
}
fn exact(c: &LookupResult) -> bool {
    c.r#match == Some(Match::Exact)
}
fn country_of(c: &LookupResult) -> Option<&str> {
    c.country.as_ref().map(|x| x.code.as_str())
}
fn state_of(c: &LookupResult) -> Option<&str> {
    c.state.as_ref().and_then(|x| x.code.as_deref())
}
fn city_id(c: &LookupResult) -> Option<&str> {
    c.city.as_ref().map(|x| x.id.as_str())
}
fn population(c: &LookupResult) -> u32 {
    c.city.as_ref().and_then(|x| x.population).unwrap_or(0)
}
fn single(set: &BTreeSet<String>) -> Option<String> {
    (set.len() == 1).then(|| set.first().cloned()).flatten()
}

/// A country or subdivision code as a matched answer.
pub(crate) fn reading(code: &str) -> Answer {
    if !code.contains('-') {
        return Answer::new("matched", Some("country"), Some(code.to_owned()));
    }
    Answer {
        state: Some(code.to_owned()),
        state_name: iso::state_name(code),
        ..Answer::new("matched", Some("state"), Some(before_dash(code).to_owned()))
    }
}

/// A state or country read from one name alone stays matched only when the name
/// has no other reading of comparable rank: a country or subdivision of that name
/// in another country (Georgia), or a city of BIG people or more outside it
/// (Manchester, Washington, Lima). Otherwise ambiguous, with every reading.
fn settle(a: Answer, text: &str, country: Option<&str>, g: &Packs<'_>) -> Result<Answer> {
    if a.status != "matched" || !matches!(a.level, Some("state" | "country")) {
        return Ok(a);
    }
    let key = if a.level == Some("state") && truthy(a.state.as_deref()) {
        a.state.clone().unwrap_or_default()
    } else {
        a.country.clone().unwrap_or_default()
    };
    let key2 = head(&key, 2).to_owned();
    let mut all = iso::readings(text);
    all.extend(
        iso::code_hint(Some(text))
            .into_iter()
            .filter(|k| !k.contains('-')),
    );
    let others: Codes = all
        .into_iter()
        .filter(|k| head(k, 2) != key2 && (!truthy(country) || Some(head(k, 2)) == country))
        .collect();
    let only_key = Codes::from([key.clone()]);
    let cities: Vec<LookupResult> = good_cands(g.geocode_exact(text, country, 20)?)
        .into_iter()
        .filter(|c| exact(c) && c.city.is_some() && population(c) >= BIG && !agrees(c, &only_key))
        .collect();
    if others.is_empty() && cities.is_empty() {
        return Ok(a);
    }
    let mut ccs = BTreeSet::from([key2]);
    ccs.extend(others.iter().map(|k| head(k, 2).to_owned()));
    ccs.extend(cities.iter().filter_map(country_of).map(str::to_owned));
    let shared = single(&ccs);
    let mut readings = vec![key];
    readings.extend(others);
    Ok(Answer {
        status: "ambiguous",
        level: Some(if truthy(shared.as_deref()) {
            "state"
        } else {
            "country"
        }),
        country: shared,
        candidates: cities,
        used: a.used,
        rule: a.rule + "+contested",
        readings,
        ..Answer::default()
    })
}

pub(crate) fn city(c: LookupResult, rule: &str) -> Answer {
    Answer {
        status: "matched",
        level: Some("city"),
        country: country_of(&c).map(str::to_owned),
        state: state_of(&c).map(str::to_owned),
        state_name: c.state.as_ref().map(|s| s.name.clone()),
        place: Some(c),
        rule: rule.to_owned(),
        ..Answer::default()
    }
}

/// Ambiguous between cities: keep the country and state every one shares.
fn shared(cands: Vec<LookupResult>, rule: &str, cc: Option<&str>, code: Option<&str>) -> Answer {
    let ccs: BTreeSet<String> = cands
        .iter()
        .filter_map(country_of)
        .map(str::to_owned)
        .collect();
    let mut states: Vec<Option<&State>> = vec![];
    for c in &cands {
        if !states.contains(&c.state.as_ref()) {
            states.push(c.state.as_ref());
        }
    }
    let mut a = Answer::new("ambiguous", Some("city"), None);
    rule.clone_into(&mut a.rule);
    a.country = single(&ccs).or_else(|| cc.map(str::to_owned));
    if let [Some(st)] = states.as_slice() {
        a.state.clone_from(&st.code);
        a.state_name = Some(st.name.clone());
    } else if let Some(code) = code.filter(|c| !c.is_empty()) {
        a.state = Some(code.to_owned());
        a.state_name = iso::state_name(code);
    }
    a.candidates = cands;
    a
}

/// No city: answer at state level for one state code, else at country level.
fn coarse(cc: Option<&str>, codes: &Codes, rule: &str) -> Option<Answer> {
    if let Some(code) = single(codes) {
        return Some(Answer {
            state_name: iso::state_name(&code),
            rule: format!("{rule}>state"),
            country: Some(before_dash(&code).to_owned()),
            state: Some(code),
            ..Answer::new("matched", Some("state"), None)
        });
    }
    let mut cc = cc.map(str::to_owned);
    if !codes.is_empty()
        && !truthy(cc.as_deref())
        && codes
            .iter()
            .map(|c| before_dash(c))
            .collect::<BTreeSet<_>>()
            .len()
            == 1
    {
        cc = codes.first().map(|c| before_dash(c).to_owned());
    }
    truthy(cc.as_deref()).then(|| Answer {
        rule: format!("{rule}>country"),
        ..Answer::new("matched", Some("country"), cc)
    })
}
fn km(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (la1, lo1, la2, lo2) = (
        a.0.to_radians(),
        a.1.to_radians(),
        b.0.to_radians(),
        b.1.to_radians(),
    );
    let s1 = ((la2 - la1) / 2.0).sin();
    let s2 = ((lo2 - lo1) / 2.0).sin();
    let h = s1 * s1 + la1.cos() * la2.cos() * (s2 * s2);
    12742.0 * h.sqrt().asin()
}

/// The point of a result: its city's, else its own.
pub(crate) fn point_of(c: &LookupResult) -> Option<(f64, f64)> {
    c.city
        .as_ref()
        .and_then(|x| x.point.as_ref())
        .or(c.point.as_ref())
        .map(|p| (p.lat, p.lon))
}

fn near(a: &LookupResult, b: &LookupResult) -> Option<bool> {
    Some(km(point_of(a)?, point_of(b)?) <= NEAR_KM)
}

fn good(c: &LookupResult) -> bool {
    matches!(c.r#match, Some(Match::Exact | Match::AlternateName))
}
pub(crate) fn good_cands(r: LookupResult) -> Vec<LookupResult> {
    match r.status {
        Status::Matched if good(&r) => vec![r],
        Status::Ambiguous => r.candidates.into_iter().filter(good).collect(),
        _ => vec![],
    }
}

fn postal_city(pc: Option<&str>, cc: Option<&str>, g: &Packs<'_>) -> Result<Option<LookupResult>> {
    let (Some(pc), Some(cc)) = (pc.filter(|p| !p.is_empty()), cc.filter(|c| !c.is_empty())) else {
        return Ok(None);
    };
    let p = g.postal_lookup(pc, cc)?;
    Ok((p.status == Status::Matched && p.city.is_some()).then_some(p))
}

/// The postcode's city: in country `cc`, else in each country the state or
/// weak-code `keys` name (at most three), kept only inside those keys.
fn postal(
    pc: Option<&str>,
    cc: Option<&str>,
    keys: &Codes,
    g: &Packs<'_>,
) -> Result<Option<LookupResult>> {
    if !truthy(pc) {
        return Ok(None);
    }
    let countries: Vec<String> = if let Some(cc) = cc.filter(|c| !c.is_empty()) {
        vec![cc.to_owned()]
    } else {
        keys.iter()
            .map(|k| head(k, 2).to_owned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .take(3)
            .collect()
    };
    for k in countries {
        if let Some(p) = postal_city(pc, Some(&k), g)?
            && (keys.is_empty() || agrees(&p, keys))
        {
            return Ok(Some(p));
        }
    }
    Ok(None)
}

/// The postcode supplies or checks the city, never against a stated state;
/// failing a city, the state or country answers (rules d and c). With no country,
/// the postcode is read in the countries of the `weak` keys.
#[allow(clippy::too_many_arguments)]
fn resolve(
    mut cands: Vec<LookupResult>,
    cc: Option<&str>,
    codes: &Codes,
    pc: Option<&str>,
    g: &Packs<'_>,
    rule: &str,
    weak: Option<&Codes>,
) -> Result<Answer> {
    let mut rule = rule.to_owned();
    let ccs: BTreeSet<String> = cands
        .iter()
        .filter_map(country_of)
        .map(str::to_owned)
        .collect();
    let pcc = cc
        .filter(|c| !c.is_empty())
        .map(str::to_owned)
        .or_else(|| single(&ccs));
    let empty = Codes::new();
    let mut p = postal(pc, pcc.as_deref(), weak.unwrap_or(&empty), g)?;
    if p.as_ref()
        .is_some_and(|p| !codes.is_empty() && !agrees(p, codes))
    {
        p = None;
    }
    let pcu: Used = (pc.unwrap_or("").to_owned(), "postal", "exact");
    if cands.len() > 1
        && let Some(pp) = &p
        && let Some(pcity) = &pp.city
    {
        let pstate = state_of(pp);
        let mut keep: Vec<LookupResult> = cands
            .iter()
            .filter(|c| city_id(c) == Some(pcity.id.as_str()))
            .cloned()
            .collect();
        if keep.is_empty() {
            keep = cands
                .iter()
                .filter(|c| c.state.is_some() && truthy(pstate) && state_of(c) == pstate)
                .cloned()
                .collect();
        }
        if !keep.is_empty() && keep.len() < cands.len() {
            cands = keep;
            rule += "+postal";
        }
    }
    if cands.is_empty() {
        if let Some(p) = p {
            let mut a = city(p, &format!("{rule}>postal-city"));
            a.used = vec![pcu];
            return Ok(a);
        }
        return Ok(coarse(cc, codes, &rule).unwrap_or_else(|| Answer::not_found(&rule)));
    }
    let agreeing = p
        .as_ref()
        .is_some_and(|p| cands.iter().any(|c| postal_agrees(c, p)));
    let mut a = if let [c] = cands.as_slice() {
        if let Some(pp) = &p
            && let (Some(cc_), Some(pcity)) = (&c.city, &pp.city)
            && cc_.id != pcity.id
            && near(c, pp) == Some(false)
        {
            let pair = vec![c.clone(), pp.clone()];
            return Ok(shared(pair, &format!("{rule}+postal-conflict"), None, None));
        }
        city(c.clone(), &rule)
    } else {
        let code = single(codes);
        shared(cands, &rule, cc, code.as_deref())
    };
    if agreeing {
        a.used.push(pcu);
    }
    Ok(a)
}

fn postal_agrees(c: &LookupResult, p: &LookupResult) -> bool {
    let (Some(cc), Some(pc)) = (&c.city, &p.city) else {
        return false;
    };
    cc.id == pc.id
        || (c.state.is_some()
            && p.state.is_some()
            && c.state.as_ref().map(|s| &s.code) == p.state.as_ref().map(|s| &s.code))
        || near(c, p) == Some(true)
}

/// A city part that is really a country or state name. Kept as a city when an
/// exact city of that name lies inside that country, state or the parsed state
/// (Berlin, Tokyo, Singapore, Victoria BC).
fn is_admin_name(text: &str, g: &Packs<'_>, cc: Option<&str>, codes: &Codes) -> Result<bool> {
    let mut keys: Codes = iso::readings(text)
        .into_iter()
        .filter(|k| !truthy(cc) || Some(head(k, 2)) == cc)
        .collect();
    if keys.is_empty() {
        return Ok(false);
    }
    keys.extend(codes.iter().cloned());
    Ok(!good_cands(g.geocode_exact(text, cc, 20)?)
        .iter()
        .any(|c| exact(c) && agrees(c, &keys)))
}

/// Distinct values per label, in text order.
fn values(parts: &[(String, String)]) -> HashMap<&str, Vec<String>> {
    let mut out: HashMap<&str, Vec<String>> = HashMap::new();
    let mut seen: std::collections::HashSet<(&str, String)> = std::collections::HashSet::new();
    for (label, value) in parts {
        let v = text::strip_chars(value, " ,;");
        let kept = out.entry(label.as_str()).or_default();
        if !v.is_empty() && seen.insert((label.as_str(), n(v))) {
            kept.push(v.to_owned());
        }
    }
    out
}

/// Link a parser's labelled parts. `country` is a hard filter.
#[allow(clippy::too_many_lines)]
pub(crate) fn link(
    parts: &[(String, String)],
    g: &Packs<'_>,
    country: Option<&str>,
) -> Result<Answer> {
    let v = values(parts);
    let get = |label: &str| v.get(label).map_or(&[][..], Vec::as_slice);
    let ctext = Some(get("country").join(" ")).filter(|s| !s.is_empty());
    let stext = Some(get("state").join(" ")).filter(|s| !s.is_empty());
    let (ctext, stext) = (ctext.as_deref(), stext.as_deref());
    let pc = get("postcode").last().map(String::as_str);
    let alone = !(stext.is_some()
        || pc.is_some()
        || ["city", EVIDENCE[0], EVIDENCE[1]]
            .iter()
            .any(|x| !get(x).is_empty()));
    let (mut cc, weak, mut codes, mut used) = admin_parts(ctext, stext, country, alone);
    let mut rule = "parts".to_owned();
    let mut cities: Vec<&str> = vec![];
    for name in get("city") {
        if is_admin_name(name, g, cc.as_deref(), &codes)? {
            // rule a: promote, never a city
            let key = n(name);
            if key != norm(ctext) && key != norm(stext) {
                if !truthy(cc.as_deref())
                    && let Some(code) = ISO.country_names.get(&key)
                {
                    cc = Some((*code).to_owned());
                    used.push((name.clone(), "country", "exact"));
                } else if codes.is_empty() {
                    codes = iso::state_codes(name, cc.as_deref());
                    if !codes.is_empty() {
                        used.push((name.clone(), "state", "exact"));
                    }
                }
            }
            rule += "+admin-name";
        } else {
            cities.push(name);
        }
    }
    let cc = cc.as_deref();
    let mut fuzzy = false;
    let mut missed: Vec<&str> = vec![];
    let evidence_names = EVIDENCE.iter().flat_map(|label| get(label).iter());
    for name in cities
        .clone()
        .into_iter()
        .chain(evidence_names.map(String::as_str))
    {
        let evidence = !cities.contains(&name);
        let (mut cands, typo) = named(name, g, cc, &weak, &codes, stext)?;
        if !truthy(cc) && pc.is_some() && cands.len() > 1 {
            // no country: the postcode picks one
            let mut picked = vec![];
            for c in &cands {
                if postal_supports(c, pc, g)? {
                    picked.push(c.clone());
                }
            }
            if !picked.is_empty() {
                cands = picked;
            }
        }
        fuzzy = fuzzy || (typo && !evidence);
        if cands.is_empty() && !evidence {
            missed.push(name);
        }
        if evidence {
            let supported = (!codes.is_empty() && !cands.is_empty())
                || (cands.len() == 1
                    && match cands.first() {
                        Some(c) => postal_supports(c, pc, g)?,
                        None => false,
                    });
            if !supported {
                continue; // a suburb names the city only with a state or postcode behind it
            }
        }
        if let Some(first) = cands.first() {
            let kind = if evidence { "evidence" } else { "city" };
            let how = match_str(first);
            let mut a = resolve(
                cands,
                cc,
                &codes,
                pc,
                g,
                &format!("{rule}+{kind}"),
                Some(&weak),
            )?;
            let mut all = used.clone();
            all.push((name.to_owned(), "city", how));
            all.append(&mut a.used);
            a.used = all;
            if let Some(stext) = stext
                && codes.is_empty()
            {
                // the state named by the data's own name
                a.used.push((stext.to_owned(), "state", "exact"));
            }
            if !weak.is_empty()
                && let Some(ctext) = ctext
            {
                let in_country = a.country.as_ref().is_some_and(|c| weak.contains(c));
                let in_state = a.state.as_ref().is_some_and(|c| weak.contains(c));
                if in_country || in_state {
                    let level = if in_country { "country" } else { "state" };
                    a.used.insert(0, (ctext.to_owned(), level, "exact"));
                }
            }
            return Ok(a);
        }
    }
    if fuzzy {
        // rule b: a typo is never matched at city level
        let mut a = coarse(cc, &codes, &format!("{rule}+fuzzy"))
            .unwrap_or_else(|| Answer::new("ambiguous", Some("city"), cc.map(str::to_owned)));
        a.status = "ambiguous";
        a.level = Some("city");
        a.used = used;
        return Ok(a);
    }
    let mut a = resolve(vec![], cc, &codes, pc, g, &rule, Some(&weak))?;
    used.append(&mut a.used);
    a.used = used;
    no_name(a, &missed, country, g)
}

/// No named city: a postcode's city stands unless the city the text names lies
/// only in another country (Mumbai with a US postcode); one name alone is settled
/// against its other readings.
/// A postcode's city is not answered for a named city the index does not hold.
fn no_name(a: Answer, missed: &[&str], country: Option<&str>, g: &Packs<'_>) -> Result<Answer> {
    if let Some(place) = &a.place
        && !missed.is_empty()
    {
        let mut named_cities = vec![];
        for name in missed {
            named_cities.extend(
                good_cands(g.geocode_exact(name, None, 20)?)
                    .into_iter()
                    .filter(exact),
            );
        }
        if !named_cities.is_empty()
            && !named_cities
                .iter()
                .any(|c| c.country.is_some() && country_of(c) == a.country.as_deref())
        {
            let mut pool = vec![place.clone()];
            pool.extend(named_cities.into_iter().take(9));
            let mut out = shared(pool, &format!("{}+postal-vs-name", a.rule), None, None);
            out.used = vec![];
            return Ok(out);
        }
    }
    if a.status == "matched"
        && a.rule.ends_with(">postal-city")
        && let Some(place) = &a.place
        && !missed.is_empty()
    {
        let mut held = false;
        for name in missed {
            held = held
                || good_cands(g.geocode_exact(name, None, 20)?)
                    .iter()
                    .any(|c| c.r#match != Some(Match::Fuzzy));
        }
        if !held {
            // The text names a city the index lacks: the postcode's city is a
            // candidate, not the answer.
            let mut out = shared(
                vec![place.clone()],
                &format!("{}+postal-vs-unknown-name", a.rule),
                None,
                None,
            );
            out.used = a.used;
            return Ok(out);
        }
    }
    if let [(text, _, _)] = a.used.as_slice() {
        let text = text.clone();
        return settle(a, &text, country, g);
    }
    Ok(a)
}

/// The country, weak-code keys and state codes of the parsed parts. A bare ISO
/// code read as the country ("AE" of "1182 AE", "GP", "EC") may as well be a state
/// code or a postcode's letters: unless it is the only part, it is a hint that a
/// city or state inside it must confirm, never a filter.
fn admin_parts(
    ctext: Option<&str>,
    stext: Option<&str>,
    country: Option<&str>,
    alone: bool,
) -> (Option<String>, Codes, Codes, Vec<Used>) {
    let mut cc = country
        .filter(|c| !c.is_empty())
        .map(str::to_owned)
        .or_else(|| iso::country_code(ctext));
    let weak = if truthy(cc.as_deref()) && !truthy(country) && !alone {
        iso::code_hint(ctext)
    } else {
        Codes::new()
    };
    if !weak.is_empty() {
        cc = None;
    }
    let mut codes = stext.map_or_else(Codes::new, |s| iso::state_codes(s, cc.as_deref()));
    if !weak.is_empty() {
        let narrowed: Codes = codes
            .iter()
            .filter(|c| weak.contains(head(c, 2)))
            .cloned()
            .collect();
        if !narrowed.is_empty() {
            codes = narrowed;
        }
    }
    let mut used = vec![];
    if truthy(cc.as_deref())
        && let Some(ctext) = ctext
        && !truthy(country)
    {
        used.push((ctext.to_owned(), "country", "exact"));
    }
    if let Some(stext) = stext
        && !codes.is_empty()
    {
        used.push((stext.to_owned(), "state", "exact"));
    }
    (cc, weak, codes, used)
}

/// Exact cities of this name inside the country, agreeing with a weak code when
/// any does, inside the parsed state; and whether the name was a typo.
fn named(
    name: &str,
    g: &Packs<'_>,
    cc: Option<&str>,
    weak: &Codes,
    codes: &Codes,
    stext: Option<&str>,
) -> Result<(Vec<LookupResult>, bool)> {
    let r = g.geocode(name, cc, if weak.is_empty() { 20 } else { 100 })?;
    let answered = matches!(r.status, Status::Matched | Status::Ambiguous);
    let mut cands = good_cands(r);
    let typo = answered && cands.is_empty();
    if !weak.is_empty() {
        let agreeing: Vec<_> = cands.iter().filter(|c| agrees(c, weak)).cloned().collect();
        if !agreeing.is_empty() {
            cands = agreeing;
        }
    }
    if let Some(stext) = stext {
        let key = n(stext);
        cands.retain(|c| {
            c.state.as_ref().is_some_and(|s| {
                s.code.as_ref().is_some_and(|code| codes.contains(code)) || n(&s.name) == key
            })
        });
    }
    Ok((cands, typo))
}

/// The postcode, read in the city's country, places that city or one near.
fn postal_supports(c: &LookupResult, pc: Option<&str>, g: &Packs<'_>) -> Result<bool> {
    let p = postal_city(pc, country_of(c), g)?;
    Ok(match (&p, &c.city) {
        (Some(p), Some(city)) => {
            p.city.as_ref().is_some_and(|pcity| pcity.id == city.id) || near(c, p) == Some(true)
        }
        _ => false,
    })
}

fn agrees(c: &LookupResult, keys: &Codes) -> bool {
    state_of(c).is_some_and(|s| keys.contains(s)) || country_of(c).is_some_and(|s| keys.contains(s))
}

// ---- segments: no parser ---------------------------------------------------------

#[allow(clippy::unwrap_used)] // A constant pattern, checked by the tests.
pub(crate) static SEP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[,;/|()\[\]\n]+|[\s\x1C-\x1F][-\x{2013}][\s\x1C-\x1F]").unwrap());

/// `^(?=.*\d)[A-Za-z0-9][A-Za-z0-9 -]{1,9}$`
fn postcode_segment(s: &str) -> bool {
    let mut chars = s.chars();
    let count = text::len(s);
    (2..=10).contains(&count)
        && chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == ' ' || c == '-')
        && s.chars().any(|c| text::decimal(c).is_some())
}
/// `\d{4,}(-\d+)?`, the whole token.
fn postcode_token(t: &str) -> bool {
    let digit = |c: &char| text::decimal(*c).is_some();
    let head_len = t.chars().take_while(digit).count();
    if head_len < 4 {
        return false;
    }
    let mut rest = t.chars().skip(head_len);
    match rest.next() {
        None => true,
        Some('-') => {
            let tail: Vec<char> = rest.collect();
            !tail.is_empty() && tail.iter().all(digit)
        }
        Some(_) => false,
    }
}

/// Words start..end (exclusive) of segment `seg`; `whole` if that is the segment.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Span {
    seg: usize,
    start: usize,
    end: usize,
    text: String,
    whole: bool,
}
impl Span {
    fn disjoint(&self, o: &Self) -> bool {
        self.seg != o.seg || self.end <= o.start || o.end <= self.start
    }
    fn covers(&self, every: &BTreeSet<(usize, usize)>) -> bool {
        every
            .iter()
            .all(|&(s, t)| s == self.seg && (self.start..self.end).contains(&t))
    }
}

/// True when the text has a letter outside the Latin and Cyrillic scripts. Names
/// in such text (Japanese, Chinese, Korean, Arabic) rarely come with a state or
/// postcode the index can confirm, so ranking serves them better than support.
pub(crate) fn ranked_script(text: &str) -> bool {
    text::ranked_script(text)
}

/// A span that is a subdivision name names a city inside that subdivision
/// (Berlin, Tokyo). A same-name city elsewhere clashes unless it is exact and more
/// populous than every such city inside (Mérida MX over Mérida VE).
fn state_name_clash(key: &str, c: &LookupResult, cands: &[LookupResult]) -> bool {
    let Some(codes) = ISO.state_names.get(key).filter(|c| !c.is_empty()) else {
        return false;
    };
    let inside_state =
        |x: &LookupResult| exact(x) && state_of(x).is_some_and(|s| codes.contains(s));
    if inside_state(c) {
        return false;
    }
    let pops: Vec<u32> = cands
        .iter()
        .filter(|x| inside_state(x) && x.city.is_some())
        .map(population)
        .collect();
    pops.is_empty() || !exact(c) || population(c) <= pops.iter().copied().max().unwrap_or(0)
}

type Hint = (Span, Codes);

fn spans(text_in: &str) -> (Vec<String>, Vec<Span>, Option<String>) {
    let segs: Vec<String> = SEP
        .split(text_in)
        .filter(|s| !s.is_empty() && !text::strip(s).is_empty())
        .map(|s| text::strip(s).to_owned())
        .collect();
    let mut spans = vec![];
    let mut pcs: Vec<String> = vec![];
    for (si, s) in segs.iter().enumerate() {
        let toks = text::split(s);
        if postcode_segment(s)
            && toks.len() <= 2
            && s.chars().filter(|c| text::is_digit(*c)).count() >= 2
        {
            pcs.push(s.clone());
        }
        pcs.extend(
            toks.iter()
                .filter(|t| postcode_token(t))
                .map(|t| (*t).to_owned()),
        );
        for i in 0..toks.len() {
            for j in (i + 1)..=toks.len().min(i + 3) {
                let sp = toks.get(i..j).unwrap_or_default().join(" ");
                if !sp.chars().any(text::is_digit) {
                    spans.push(Span {
                        seg: si,
                        start: i,
                        end: j,
                        text: sp,
                        whole: i == 0 && j == toks.len(),
                    });
                }
            }
        }
    }
    (segs, spans, pcs.pop())
}

/// Country names (strong unless a state elsewhere has the name: Georgia) and every
/// span that may name a country or state. A one-word state name that starts a
/// longer segment is part of that segment ("North Rhine-Westphalia").
fn hints(segs: &[String], spans: &[Span], caps: bool) -> (Vec<(Span, String)>, Vec<Hint>) {
    let iso = &*ISO;
    let (mut strong, mut hints) = (vec![], vec![]);
    for sp in spans {
        let key = n(&sp.text);
        let compact = key.replace(' ', "");
        let mut keys = Codes::new();
        let states = iso.state_names.get(&key);
        if let Some(code) = iso.country_names.get(&key) {
            if states.is_none_or(BTreeSet::is_empty) {
                strong.push((sp.clone(), (*code).to_owned()));
            }
            keys.insert((*code).to_owned());
        }
        if sp.whole
            && text::len(&compact) <= 3
            && let Some(code) = iso.country_codes.get(&compact)
        {
            keys.insert((*code).to_owned());
        }
        if (sp.whole || sp.end - sp.start > 1 || sp.start > 0)
            && let Some(states) = states
        {
            keys.extend(states.iter().cloned());
        }
        let seg_words = segs.get(sp.seg).map_or(0, |s| text::split(s).len());
        if sp.end - sp.start == 1
            && (2..=3).contains(&text::len(&key))
            && (sp.whole
                || (sp.end == seg_words && seg_words == 2)
                || (caps && text::is_upper(&sp.text) && text::is_alpha(&sp.text)))
        {
            keys.extend(iso::state_codes(&key, None)); // code suffix: whole segment, "sf ca", or all caps
        }
        if !keys.is_empty() {
            hints.push((sp.clone(), keys));
        }
    }
    (strong, hints)
}

/// No city: answer from the state and country hints, or the postcode. A state or
/// country named by one span alone is settled against its other readings.
fn no_city(
    hints: &[Hint],
    cc: Option<&str>,
    pc: Option<&str>,
    g: &Packs<'_>,
    rule: &str,
) -> Result<Answer> {
    let given = cc;
    let mut cc = cc.map(str::to_owned);
    let mut codes = Codes::new();
    for (_, k) in hints {
        codes.extend(inside(k, cc.as_deref()));
    }
    if codes.len() > 1 {
        // several readings: keep codes some hint pins down alone,
        let pinned: Codes = codes
            .iter()
            .filter(|c| hints.iter().any(|(_, k)| k.len() == 1 && k.contains(*c)))
            .cloned()
            .collect();
        if !pinned.is_empty() {
            codes = pinned;
        }
    }
    if codes.len() > 1 {
        // then those a whole segment names ("Rose Bay, NSW")
        let whole: Codes = codes
            .iter()
            .filter(|c| hints.iter().any(|(hs, k)| hs.whole && k.contains(*c)))
            .cloned()
            .collect();
        if !whole.is_empty() {
            codes = whole;
        }
    }
    if !truthy(cc.as_deref()) && !hints.is_empty() {
        let ccs: BTreeSet<String> = hints
            .iter()
            .flat_map(|(_, k)| k.iter())
            .filter(|c| !c.contains('-'))
            .cloned()
            .collect();
        if ccs.len() == 1 && codes.is_empty() {
            cc = single(&ccs);
        } else if !codes.is_empty()
            && codes
                .iter()
                .map(|c| before_dash(c))
                .collect::<BTreeSet<_>>()
                .len()
                == 1
        {
            cc = codes.first().map(|c| before_dash(c).to_owned());
        }
    }
    let mut a = resolve(vec![], cc.as_deref(), &codes, pc, g, rule, Some(&codes))?;
    if matches!(a.level, Some("state" | "country")) && a.status == "matched" {
        let key = if a.level == Some("state") {
            a.state.clone()
        } else {
            a.country.clone()
        }
        .unwrap_or_default();
        let Some(last) = hints
            .iter()
            .filter(|(_, k)| k.contains(&key))
            .map(|(hs, _)| hs)
            .next_back()
        else {
            return Ok(a);
        };
        a.used = vec![(last.text.clone(), a.level.unwrap_or("country"), "exact")];
        let key2 = head(&key, 2);
        if !hints
            .iter()
            .any(|(hs, k)| hs.disjoint(last) && k.iter().any(|x| head(x, 2) == key2))
        {
            a = settle(a, &last.text, given, g)?;
        }
    }
    Ok(a)
}

/// Link text without a parser. With `support`, a city needs support from elsewhere
/// in the text (a state or country that contains it, a postcode that places it, or
/// nothing else in the text); without, candidates are ranked by how many hints
/// agree (the better rule for non-Latin scripts).
pub(crate) fn segments(
    text_in: &str,
    g: &Packs<'_>,
    country: Option<&str>,
    support: bool,
) -> Result<Answer> {
    let (segs, spans, pc) = spans(text_in);
    let (strong, mut hints) = hints(&segs, &spans, support);
    let cc = country
        .filter(|c| !c.is_empty())
        .map(str::to_owned)
        .or_else(|| strong.last().map(|(_, c)| c.clone()));
    let mut found: Vec<(Span, LookupResult, bool)> = vec![];
    for sp in &spans {
        let key = n(&sp.text);
        let mut cands = good_cands(g.geocode_exact(&sp.text, cc.as_deref(), 20)?);
        if strong.iter().any(|(s, _)| s == sp) {
            // a country name is a city only inside it (Singapore)
            let code = ISO.country_names.get(&key).copied();
            cands.retain(|c| exact(c) && c.country.is_some() && country_of(c) == code);
        }
        for c in &cands {
            let clash = state_name_clash(&key, c, &cands);
            found.push((sp.clone(), c.clone(), clash));
        }
    }
    // A span that is a candidate's state as the data names it ("Bavaria") is a hint
    // for that state, as an ISO name is. (Python kept these in a set; here they keep
    // the order in which they are found.)
    let mut by_text: HashMap<String, Vec<&Span>> = HashMap::new();
    for sp in &spans {
        by_text.entry(n(&sp.text)).or_default().push(sp);
    }
    let mut data_hints: Vec<(Span, String)> = vec![];
    for (sp, c, _) in &found {
        let (Some(state), Some(code)) = (&c.state, state_of(c).filter(|s| !s.is_empty())) else {
            continue;
        };
        for o in by_text.get(&n(&state.name)).into_iter().flatten() {
            let item = ((*o).clone(), code.to_owned());
            if o.disjoint(sp) && !data_hints.contains(&item) {
                data_hints.push(item);
            }
        }
    }
    hints.extend(
        data_hints
            .into_iter()
            .map(|(o, code)| (o, Codes::from([code]))),
    );
    let mut a = if support {
        supported(&found, &hints, cc.as_deref(), pc.as_deref(), &segs, g)?
    } else {
        ranked(&found, &hints, cc.as_deref(), pc.as_deref(), g)?
    };
    let named_spans: Vec<&Span> = if strong.is_empty() {
        hints
            .iter()
            .filter(|(hs, _)| {
                truthy(a.country.as_deref()) && iso::country_code(Some(&hs.text)) == a.country
            })
            .map(|(hs, _)| hs)
            .collect()
    } else {
        strong.iter().map(|(sp, _)| sp).collect()
    };
    if let Some(sp) = named_spans.last()
        && !truthy(country)
    {
        let u: Used = (sp.text.clone(), "country", "exact");
        if !a.used.contains(&u) {
            a.used.push(u);
        }
    }
    Ok(a)
}

/// The one state named elsewhere in the text than the city spans, if any.
fn hint_state(hints: &[Hint], cc: Option<&str>, spans: &[&Span]) -> Option<String> {
    let codes: Codes = hints
        .iter()
        .filter(|(hs, _)| spans.iter().all(|sp| hs.disjoint(sp)))
        .flat_map(|(_, k)| inside(k, cc))
        .collect();
    single(&codes)
}

/// The support rule (`segments_s`).
fn supported(
    found: &[(Span, LookupResult, bool)],
    hints: &[Hint],
    cc: Option<&str>,
    pc: Option<&str>,
    segs: &[String],
    g: &Packs<'_>,
) -> Result<Answer> {
    let every: BTreeSet<(usize, usize)> = segs
        .iter()
        .enumerate()
        .flat_map(|(si, s)| (0..text::split(s).len()).map(move |t| (si, t)))
        .collect();
    // span, city, postcode support
    let mut sup: Vec<(&Span, &LookupResult, bool)> = vec![];
    for (sp, c, clash) in found {
        let agree = hints.iter().any(|(hs, k)| hs.disjoint(sp) && agrees(c, k));
        if *clash && !agree {
            continue;
        }
        let alone = sp.covers(&every) && !clash;
        let pok = postal_supports(c, pc, g)?;
        if alone || agree || pok {
            sup.push((sp, c, pok));
        }
    }
    if sup.is_empty() {
        let mut a = no_city(hints, cc, pc, g, "seg_s")?;
        if !found.is_empty()
            && !found.iter().all(|(_, _, clash)| *clash)
            && (a.status != "matched" || a.level != Some("city"))
        {
            // named cities, none supported: never matched
            if a.status == "matched" {
                a.status = "ambiguous";
                a.level = Some("city");
            }
            a.rule = format!("seg_s(unsupported){}", a.rule);
        }
        return Ok(a);
    }
    let any_postal = sup.iter().any(|x| x.2);
    if any_postal {
        sup.retain(|x| x.2);
    }
    let ids: BTreeSet<&str> = sup.iter().filter_map(|x| city_id(x.1)).collect();
    if ids.len() > 1 {
        // then the latest span
        let last = sup.iter().map(|x| (x.0.seg, x.0.end)).max();
        sup.retain(|x| Some((x.0.seg, x.0.end)) == last);
    }
    let mut order: Vec<_> = sup.clone();
    order.sort_by_key(|x| x.0.start.cast_signed() - x.0.end.cast_signed()); // longest span first
    let mut sel: Vec<(&str, &Span, &LookupResult)> = vec![];
    for (sp, c, _) in order {
        if let Some(id) = city_id(c)
            && !sel.iter().any(|(i, _, _)| *i == id)
        {
            sel.push((id, sp, c));
        }
    }
    let cands: Vec<LookupResult> = sel.iter().map(|x| x.2.clone()).collect();
    let rule = format!("seg_s(n={})", cands.len());
    let sel_spans: Vec<&Span> = sel.iter().map(|x| x.1).collect();
    let how = cands.first().map_or("exact", match_str);
    let mut a = if let [only] = cands.as_slice() {
        city(only.clone(), &rule)
    } else {
        let state = hint_state(hints, cc, &sel_spans);
        shared(cands, &rule, cc, state.as_deref())
    };
    let Some(sp0) = sel_spans.first() else {
        return Ok(a);
    };
    a.used = vec![(sp0.text.clone(), "city", how)];
    if let Some((hs, _)) = hints.iter().find(|(hs, k)| {
        a.state.as_ref().is_some_and(|s| k.contains(s))
            && sel_spans.iter().all(|sp| hs.disjoint(sp))
    }) {
        a.used.push((hs.text.clone(), "state", "exact"));
    }
    if any_postal && let Some(pc) = pc.filter(|p| !p.is_empty()) {
        a.used.push((pc.to_owned(), "postal", "exact"));
    }
    Ok(a)
}

/// Rank by agreeing hints, then whole segment, then span length (`segments`).
fn ranked(
    found: &[(Span, LookupResult, bool)],
    hints: &[Hint],
    cc: Option<&str>,
    pc: Option<&str>,
    g: &Packs<'_>,
) -> Result<Answer> {
    let sat = |sp: &Span, c: &LookupResult| {
        hints
            .iter()
            .filter(|(hs, k)| hs.disjoint(sp) && agrees(c, k))
            .count()
    };
    let cands: Vec<(&Span, &LookupResult)> = found
        .iter()
        .filter(|(sp, c, clash)| !clash || sat(sp, c) > 0)
        .filter(|(sp, c, _)| sat(sp, c) > 0 || !hints.iter().any(|(hs, _)| hs.disjoint(sp)))
        .map(|(sp, c, _)| (sp, c))
        .collect();
    if cands.is_empty() {
        return no_city(hints, cc, pc, g, "seg");
    }
    let score = |x: &(&Span, &LookupResult)| (sat(x.0, x.1), x.0.whole, x.0.end - x.0.start);
    let Some(best) = cands.iter().map(score).max() else {
        return no_city(hints, cc, pc, g, "seg");
    };
    let top: Vec<_> = cands.iter().filter(|x| score(x) == best).collect();
    let mut sel: Vec<(&str, &LookupResult)> = vec![];
    for (_, c) in &top {
        if let Some(id) = city_id(c)
            && !sel.iter().any(|(i, _)| *i == id)
        {
            sel.push((id, c));
        }
    }
    let mut codes = Codes::new();
    for (hs, keys) in hints {
        if top.iter().any(|(sp, _)| hs.disjoint(sp)) {
            codes.extend(inside(keys, cc));
        }
    }
    let found_cc: BTreeSet<String> = sel
        .iter()
        .filter_map(|(_, c)| country_of(c))
        .map(str::to_owned)
        .collect();
    let cc = cc
        .filter(|c| !c.is_empty())
        .map(str::to_owned)
        .or_else(|| single(&found_cc));
    let codes = if codes.len() == 1 {
        codes
    } else {
        Codes::new()
    };
    let mut a = resolve(
        sel.iter().map(|(_, c)| (*c).clone()).collect(),
        cc.as_deref(),
        &codes,
        pc,
        g,
        &format!("seg(sat={})", best.0),
        None,
    )?;
    if let Some((sp, c)) = top.first() {
        a.used.insert(0, (sp.text.clone(), "city", match_str(c)));
    }
    Ok(a)
}

/// `prefer="population"`: an ambiguous city answer becomes its most populous city.
pub(crate) fn most_populous(a: Answer) -> Answer {
    if a.status != "ambiguous" {
        return a;
    }
    let mut best: Option<&LookupResult> = None;
    for c in a.candidates.iter().filter(|c| c.city.is_some()) {
        if best.is_none_or(|b| population(c) > population(b)) {
            best = Some(c);
        }
    }
    let Some(best) = best.cloned() else {
        return a;
    };
    let mut out = city(best, &format!("{}+population", a.rule));
    out.used = a.used;
    out
}
