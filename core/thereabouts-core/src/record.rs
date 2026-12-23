//! Typed source records of forward answers, built from the same rows as evidence.
use crate::{
    format::observation::Observation,
    result::{AirportRecord, IpRecord, Kind, LocodeRecord, PhoneRecord, PostalRecord, Record},
};
use serde_json::{Map, Value};

/// UN/LOCODE function flags in words; `0` and unlisted flags stay in `function` only.
const FUNCTIONS: [(char, &str); 8] = [
    ('1', "port"),
    ('2', "rail_terminal"),
    ('3', "road_terminal"),
    ('4', "airport"),
    ('5', "postal_exchange_office"),
    ('6', "inland_clearance_depot"),
    ('7', "fixed_transport"),
    ('B', "border_crossing"),
];

/// The record of one source row, or none for kinds without one.
pub(crate) fn build(kind: Kind, row: &Observation) -> Option<Record> {
    let details = row
        .text
        .get(5)
        .and_then(Option::as_deref)
        .and_then(|json| serde_json::from_str::<Map<String, Value>>(json).ok())
        .unwrap_or_default();
    let get = |field: &str| {
        details
            .get(field)
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    let text = |field: usize| row.text.get(field).cloned().flatten();
    let (name, code, scheme) = (text(2), text(3)?, text(4));
    Some(match kind {
        Kind::Airport => Record::Airport(AirportRecord {
            code,
            scheme: scheme?,
            name,
            r#type: get("type"),
            municipality: get("municipality"),
            region: get("region_code"),
        }),
        Kind::TradeLocation => {
            let function = get("function");
            Record::Locode(LocodeRecord {
                code,
                name,
                name_ascii: get("name_ascii"),
                functions: FUNCTIONS
                    .iter()
                    .filter(|(flag, _)| function.as_ref().is_some_and(|f| f.contains(*flag)))
                    .map(|(_, word)| (*word).to_owned())
                    .collect(),
                function,
                region: get("subdivision_code"),
                iata: get("iata_code"),
                status: get("status"),
            })
        }
        Kind::Postal => Record::Postal(PostalRecord {
            // The key's country; `Pack::postal` fills it in.
            country: String::new(),
            code,
            place_name: name,
            accuracy: get("accuracy"),
            admin1_name: get("admin1_name"),
            admin1_code: get("admin1_code"),
            admin2_name: get("admin2_name"),
            admin2_code: get("admin2_code"),
            admin3_name: get("admin3_name"),
            admin3_code: get("admin3_code"),
            source_rows: 1,
            chosen_by: None,
        }),
        Kind::PhonePrefix => Record::Phone(PhoneRecord {
            prefix: code,
            scheme,
            description: get("description"),
            language: get("language"),
            calling_code: get("calling_code"),
            source_rows: 1,
            chosen_by: None,
        }),
        Kind::IpRange => {
            let (start, end) = code.split_once('–')?;
            Record::Ip(IpRecord {
                ip_start: start.into(),
                ip_end: end.into(),
                country: get("country_code"),
                region: get("region"),
                city: get("city"),
            })
        }
        Kind::City | Kind::Cell | Kind::Plate => return None,
    })
}
/// Merge a later source row of the same answer: keep the primary, count the row.
pub(crate) fn merge(primary: &mut Option<Record>, next: Option<Record>) {
    match (primary, next) {
        (Some(Record::Postal(kept)), Some(Record::Postal(_))) => {
            kept.source_rows += 1;
            kept.chosen_by = Some("source_order".into());
        }
        (Some(Record::Phone(kept)), Some(Record::Phone(next))) => {
            let rows = kept.source_rows + 1;
            if preference(&next) < preference(kept) {
                *kept = next;
            }
            kept.source_rows = rows;
            kept.chosen_by = Some(
                if preference(kept) == 0 {
                    "english"
                } else {
                    "source_order"
                }
                .into(),
            );
        }
        _ => {}
    }
}
/// English descriptions first, then any description; ties keep source order.
fn preference(record: &PhoneRecord) -> u8 {
    match (&record.description, record.language.as_deref()) {
        (Some(_), Some("en")) => 0,
        (Some(_), _) => 1,
        (None, _) => 2,
    }
}
