//! The IANA timezone at a coordinate, from the standalone timezone pack or from core.
//!
//! The timezone pack covers land and sea with the published zone cells. A core pack
//! answers on land from its reverse labels, where the cell's country also narrows an overlap.
use crate::{
    Result,
    format::{Pack, address},
    result::{Point, Status},
    reverse,
};
use h3o::Resolution;
use serde::{Deserialize, Serialize};

/// Sent when a core pack has no zone for the point, as in open water.
pub const CORE_HINT: &str = "The core pack covers land only; the timezone pack also covers open water: thereabouts data install timezone";

/// The answer: one zone, or every zone where several overlap.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TimezoneResult {
    /// `matched`, `ambiguous` (zones overlap here), `not_found` or `invalid_input`.
    pub status: Status,
    /// The IANA zone name; null unless exactly one zone applies.
    pub timezone: Option<String>,
    /// Every zone in force here, sorted; one entry when `timezone` is set.
    pub timezones: Vec<String>,
    /// The query coordinate as given.
    #[serde(deserialize_with = "crate::result::given")]
    pub origin: Point,
    /// What to fix, or which pack would cover more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

impl Pack {
    /// Zones of the resolution-eight cell that holds the point. Needs a timezone or core pack.
    pub fn timezone(&self, lat: f64, lon: f64) -> Result<TimezoneResult> {
        let core = self.manifest.family == "core";
        if !core {
            self.require_family("timezone")?;
        }
        let mut answer = TimezoneResult {
            status: Status::InvalidInput,
            timezone: None,
            timezones: vec![],
            origin: Point { lat, lon },
            hint: None,
        };
        let Some(point) = reverse::coordinate(lat, lon) else {
            answer.hint = Some(reverse::COORDINATE_HINT.into());
            return Ok(answer);
        };
        let cell = point.to_cell(Resolution::Eight);
        if core {
            answer.timezones = self.lookup(cell, false)?.timezones;
            if answer.timezones.is_empty() {
                answer.hint = Some(CORE_HINT.into());
            }
        } else if let Some((_, label)) = self
            .block(address::address(cell).0)?
            .and_then(|block| block.lookup(cell))
        {
            answer.timezones =
                self.metadata
                    .narrow_timezones(&self.metadata_index, label.0[4], None)?;
        }
        answer.status = match answer.timezones.as_slice() {
            [] => Status::NotFound,
            [zone] => {
                answer.timezone = Some(zone.clone());
                Status::Matched
            }
            _ => Status::Ambiguous,
        };
        Ok(answer)
    }
}
