//! Country and subdivision names and codes from the one ISO table (`iso_data`),
//! read the way pycountry reads its own data files.
use super::iso_data::{COUNTRIES, Country, LOOKUP_FIELDS, SUBDIVISIONS};
use super::text::{before_dash, len, n, strip};
use std::collections::{BTreeSet, HashMap};
use std::sync::LazyLock;

/// A set of country (alpha-2) and subdivision (ISO 3166-2) codes.
pub(crate) type Codes = BTreeSet<String>;

/// Country words people write that ISO does not list.
const ALIASES: &[(&str, &str)] = &[
    ("great britain", "GB"),
    ("britain", "GB"),
    ("england", "GB"),
    ("scotland", "GB"),
    ("wales", "GB"),
    ("northern ireland", "GB"),
    ("america", "US"),
    ("united states", "US"),
    ("united states of america", "US"),
    ("russia", "RU"),
    ("россия", "RU"),
    ("rossiya", "RU"),
    ("south korea", "KR"),
    ("korea", "KR"),
    ("한국", "KR"),
    ("대한민국", "KR"),
    ("holland", "NL"),
    ("the netherlands", "NL"),
    ("netherlands", "NL"),
    ("nederland", "NL"),
    ("deutschland", "DE"),
    ("espana", "ES"),
    ("italia", "IT"),
    ("brasil", "BR"),
    ("mexico", "MX"),
    ("turkiye", "TR"),
    ("turkey", "TR"),
    ("saudi", "SA"),
    ("ivory coast", "CI"),
    ("czechia", "CZ"),
    ("viet nam", "VN"),
    ("vietnam", "VN"),
    ("日本", "JP"),
    ("中国", "CN"),
    ("taiwan", "TW"),
    ("台灣", "TW"),
    ("台湾", "TW"),
    ("polska", "PL"),
    ("bharat", "IN"),
]; // fmt: skip
/// Short forms people write for a country: codes (a whole part), never weak.
pub(crate) const CODE_ALIASES: &[(&str, &str)] = &[
    ("uk", "GB"),
    ("usa", "US"),
    ("uae", "AE"),
    ("ksa", "SA"),
    ("nz", "NZ"),
];

pub(crate) struct Iso {
    /// Normalised country names and aliases to alpha-2.
    pub country_names: HashMap<String, &'static str>,
    /// Lower-case alpha-2, alpha-3 and short forms to alpha-2.
    pub country_codes: HashMap<String, &'static str>,
    /// Top-level subdivisions by normalised name (not those named like their country).
    pub state_names: HashMap<String, Codes>,
    /// Top-level subdivisions by lower-case code suffix (NSW, KA, TX).
    pub state_suffixes: HashMap<String, Codes>,
    lookup: HashMap<String, usize>,
    by_alpha2: HashMap<String, usize>,
    sub_by_code: HashMap<String, usize>,
    subs_by_country: HashMap<String, Vec<usize>>,
}

fn field(c: &Country, name: &str) -> Option<&'static str> {
    match name {
        "alpha_2" => Some(c.alpha_2),
        "alpha_3" => Some(c.alpha_3),
        "numeric" => Some(c.numeric),
        "name" => Some(c.name),
        "official_name" => c.official_name,
        "common_name" => c.common_name,
        "flag" => c.flag,
        _ => None,
    }
}

pub(crate) static ISO: LazyLock<Iso> = LazyLock::new(|| {
    let mut country_names = HashMap::new();
    for c in COUNTRIES {
        for value in [Some(c.name), c.official_name, c.common_name]
            .into_iter()
            .flatten()
        {
            country_names.insert(n(value), c.alpha_2);
        }
    }
    for (alias, code) in ALIASES {
        country_names.insert((*alias).to_owned(), *code);
    }
    let mut country_codes = HashMap::new();
    for c in COUNTRIES {
        country_codes.insert(c.alpha_2.to_lowercase(), c.alpha_2);
    }
    for c in COUNTRIES {
        country_codes.insert(c.alpha_3.to_lowercase(), c.alpha_2);
    }
    for (alias, code) in CODE_ALIASES {
        country_codes.insert((*alias).to_owned(), *code);
    }
    let mut state_names: HashMap<String, Codes> = HashMap::new();
    let mut state_suffixes: HashMap<String, Codes> = HashMap::new();
    for (code, name, parent) in SUBDIVISIONS {
        if parent.is_none() {
            let key = n(name);
            if country_names.get(&key).copied() != Some(before_dash(code)) {
                state_names
                    .entry(key)
                    .or_default()
                    .insert((*code).to_owned());
            }
            let suffix = code.split_once('-').map_or("", |(_, s)| s).to_lowercase();
            state_suffixes
                .entry(suffix)
                .or_default()
                .insert((*code).to_owned());
        }
    }
    // pycountry's lookup: one index per field (the last row with a value wins),
    // tried in field order.
    let mut lookup = HashMap::new();
    for name in LOOKUP_FIELDS {
        let mut index = HashMap::new();
        for (i, c) in COUNTRIES.iter().enumerate() {
            if let Some(value) = field(c, name) {
                index.insert(value.to_lowercase(), i);
            }
        }
        for (key, i) in index {
            lookup.entry(key).or_insert(i);
        }
    }
    let by_alpha2 = COUNTRIES
        .iter()
        .enumerate()
        .map(|(i, c)| (c.alpha_2.to_lowercase(), i))
        .collect();
    let sub_by_code = SUBDIVISIONS
        .iter()
        .enumerate()
        .map(|(i, s)| (s.0.to_lowercase(), i))
        .collect();
    let mut subs_by_country: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, s) in SUBDIVISIONS.iter().enumerate() {
        subs_by_country
            .entry(before_dash(s.0).to_lowercase())
            .or_default()
            .push(i);
    }
    Iso {
        country_names,
        country_codes,
        state_names,
        state_suffixes,
        lookup,
        by_alpha2,
        sub_by_code,
        subs_by_country,
    }
});

/// ISO alpha-2 for a country name, alias or code, or None.
pub(crate) fn country_code(text: Option<&str>) -> Option<String> {
    let key = super::text::norm(text);
    let text = text?;
    if key.is_empty() {
        return None;
    }
    let iso = &*ISO;
    if let Some(code) = iso
        .country_names
        .get(&key)
        .or_else(|| iso.country_codes.get(&key.replace(' ', "")))
    {
        return Some((*code).to_owned());
    }
    iso.lookup
        .get(&strip(text).to_lowercase())
        .and_then(|i| COUNTRIES.get(*i))
        .map(|c| c.alpha_2.to_owned())
}
/// The subdivision codes among `keys`, inside country `cc` when given.
pub(crate) fn inside<'a>(keys: impl IntoIterator<Item = &'a String>, cc: Option<&str>) -> Codes {
    keys.into_iter()
        .filter(|k| {
            k.contains('-') && cc.is_none_or(|cc| cc.is_empty() || k.starts_with(&format!("{cc}-")))
        })
        .cloned()
        .collect()
}
/// ISO 3166-2 codes a subdivision name or code suffix may mean.
pub(crate) fn state_codes(text: &str, country: Option<&str>) -> Codes {
    let key = n(text);
    let iso = &*ISO;
    let mut codes = iso.state_names.get(&key).cloned().unwrap_or_default();
    if let Some(more) = iso.state_suffixes.get(&key.replace(' ', "")) {
        codes.extend(more.iter().cloned());
    }
    inside(&codes, country)
}
/// The countries and top-level subdivisions a name may mean.
pub(crate) fn readings(text: &str) -> Codes {
    let key = n(text);
    let iso = &*ISO;
    let mut out = iso.state_names.get(&key).cloned().unwrap_or_default();
    if let Some(code) = iso.country_names.get(&key) {
        out.insert((*code).to_owned());
    }
    out
}
/// The country and state codes a bare ISO code of two or three letters may mean;
/// empty for a country name or a short form such as "UK" or "USA".
pub(crate) fn code_hint(text: Option<&str>) -> Codes {
    let key = super::text::norm(text);
    let compact = key.replace(' ', "");
    let iso = &*ISO;
    if key.is_empty()
        || iso.country_names.contains_key(&key)
        || CODE_ALIASES.iter().any(|(a, _)| *a == compact)
        || len(&compact) > 3
    {
        return Codes::new();
    }
    let Some(code) = iso.country_codes.get(&compact) else {
        return Codes::new();
    };
    let mut out = state_codes(&compact, None);
    out.insert((*code).to_owned());
    out
}
/// pycountry's `subdivisions.get(code=...)` name.
pub(crate) fn state_name(code: &str) -> Option<String> {
    ISO.sub_by_code
        .get(&code.to_lowercase())
        .and_then(|i| SUBDIVISIONS.get(*i))
        .map(|s| s.1.to_owned())
}
/// The ISO 3166-2 code of a subdivision: the data's code when ISO lists it, else
/// the ISO subdivision of that country with the same name. When several share the
/// name, the single top-level one (no parent); else no code.
pub(crate) fn iso_3166_2(code: &str, name: Option<&str>, cc: Option<&str>) -> Option<String> {
    let iso = &*ISO;
    if iso.sub_by_code.contains_key(&code.to_lowercase()) {
        return Some(code.to_owned());
    }
    let key = super::text::norm(name);
    let cc = cc
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| before_dash(code));
    let same: Vec<_> = iso
        .subs_by_country
        .get(&cc.to_lowercase())?
        .iter()
        .filter_map(|i| SUBDIVISIONS.get(*i))
        .filter(|s| n(s.1) == key)
        .collect();
    let one = |c: &[&(&str, &str, Option<&str>)]| match c {
        [s] => Some(s.0.to_owned()),
        _ => None,
    };
    let top: Vec<_> = same.iter().copied().filter(|s| s.2.is_none()).collect();
    one(&same).or_else(|| one(&top))
}
/// alpha-3, numeric and display name (common name, else name) of an alpha-2 code.
pub(crate) fn country(cc: &str) -> Option<(&'static str, &'static str, &'static str)> {
    let c = COUNTRIES.get(*ISO.by_alpha2.get(&cc.to_lowercase())?)?;
    Some((c.alpha_3, c.numeric, c.common_name.unwrap_or(c.name)))
}
