//! Postal codes preserve leading zeroes; without a country every postal system is tried.
use crate::{
    Error, Result,
    format::Pack,
    forward::{country, normalize_code, ranked},
    result::{Country, Detail, Kind, LookupResult, Record, Status},
};
/// Candidates returned for a code without a country, unless the caller sets a limit.
pub const DEFAULT_LIMIT: usize = 5;
impl Pack {
    /// Resolve a published postal association. Without a country, the code is tried in every
    /// country of the pack. `limit` (1 to 100) caps the candidates; its default is
    /// `DEFAULT_LIMIT` without a country and no cap with one.
    pub fn postal(
        &self,
        value: &str,
        hint: Option<&str>,
        limit: Option<usize>,
        detail: impl Into<Detail>,
    ) -> Result<LookupResult> {
        self.require_family("postal")?;
        let detail = detail.into();
        let country = hint.and_then(country);
        let code = normalize_code(value, &self.manifest.normalization);
        let (Some(code), true, true) = (
            code,
            hint.is_none() || country.is_some(),
            limit.is_none_or(|n| (1..=100).contains(&n)),
        ) else {
            let mut result = LookupResult::empty(Status::InvalidInput);
            result.kind = Kind::Postal;
            result.hint = Some(
                "Use postal(code, country=\"XX\", limit=1..100); omit country to try every country; preserve leading zeros."
                    .into(),
            );
            return Ok(result);
        };
        let (countries, limit) = match country {
            Some(country) => (vec![country], limit),
            None => (
                self.postal_countries()?,
                Some(limit.unwrap_or(DEFAULT_LIMIT)),
            ),
        };
        let mut answers = Vec::new();
        for country in countries {
            let rows = self.observations(&format!("{country}\0{code}"), detail)?;
            if rows.is_empty() {
                continue;
            }
            let mut found = self.forward_result(rows, Kind::Postal, detail)?;
            let mut places = std::mem::take(&mut found.candidates);
            if places.is_empty() {
                places.push(found);
            }
            for place in &mut places {
                self.postal_country(place, &country)?;
            }
            answers.append(&mut places);
        }
        let mut answer = ranked(answers, Kind::Postal)?;
        if let Some(limit) = limit {
            // The flat fields already hold what every candidate shares, listed or not.
            answer.candidates.truncate(limit);
        }
        Ok(answer)
    }
    /// The key's country fills the record, and the answer when its place has no country.
    fn postal_country(&self, answer: &mut LookupResult, country: &str) -> Result<()> {
        if let Some(Record::Postal(record)) = &mut answer.record {
            record.country = country.into();
        }
        if answer.country.is_some() {
            return Ok(());
        }
        let row = self
            .metadata_index
            .countries
            .get(country)
            .and_then(|i| self.metadata.countries.get(*i))
            .ok_or_else(|| Error::Corrupt("Postal key country missing from metadata".into()))?;
        answer.country = Some(Country {
            code: country.into(),
            code3: row["alpha3"].as_str().map(str::to_owned),
            name: row["name"]
                .as_str()
                .ok_or_else(|| Error::Corrupt("Missing postal country name".into()))?
                .into(),
        });
        if let Some(evidence) = &mut answer.evidence {
            evidence.reason = Some("country_from_key".into());
        }
        Ok(())
    }
}
