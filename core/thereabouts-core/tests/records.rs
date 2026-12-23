//! Forward answers name what was looked up, from the same rows as their evidence.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod support;
use serde_json::{Value, json};
use std::path::PathBuf;
use thereabouts_core::{
    format::Pack,
    result::{LookupResult, Status},
};
fn sample(family: &str) -> Pack {
    support::pack(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../../tests/fixtures/packs/{family}-sample")),
        false,
    )
}
/// The record, after checking that asking for evidence does not change it.
fn record(plain: &LookupResult, audited: &LookupResult) -> Value {
    assert_eq!(plain.status, Status::Matched);
    assert!(plain.evidence.is_none() && audited.evidence.is_some());
    assert_eq!(plain.record, audited.record);
    serde_json::to_value(plain.record.as_ref().unwrap()).unwrap()
}
#[test]
fn each_code_lookup_returns_the_thing_it_names() {
    let pack = sample("airports");
    let get = |e| pack.airport("CDG", None, None, e).unwrap();
    let airport = record(&get(false), &get(true));
    assert_eq!(airport["code"], "CDG");
    assert_eq!(airport["scheme"], "iata");
    assert!(
        airport["name"]
            .as_str()
            .unwrap()
            .contains("Charles de Gaulle")
    );

    let pack = sample("ip");
    let get = |e| pack.ip("1.6.0.9", e).unwrap();
    assert_eq!(
        record(&get(false), &get(true)),
        json!({"ip_start": "1.6.0.0", "ip_end": "1.6.68.127", "country": "IN",
            "region": "Maharashtra", "city": "Navi Mumbai (Gavate Wadi)"})
    );
}
#[test]
fn merged_rows_return_the_primary_and_say_how_it_was_chosen() {
    // Four languages describe this Belgian prefix; the German row comes first.
    let phone = sample("phone").phone("+3212123456", false).unwrap();
    let phone = serde_json::to_value(phone.record.unwrap()).unwrap();
    assert_eq!(phone["description"], "Tongeren");
    assert_eq!(phone["language"], "en");
    assert_eq!(phone["source_rows"], 4);
    assert_eq!(phone["chosen_by"], "english");

    // Dozens of neighbourhoods share this Turkish code; the first row gives the point too.
    let postal = sample("postal")
        .postal("33400", Some("TR"), None, true)
        .unwrap();
    let mut merged = 0;
    for place in &postal.candidates {
        let rows = place.evidence.as_ref().unwrap().source_ids.clone().unwrap();
        let count = rows.as_array().unwrap().len();
        let record = serde_json::to_value(place.record.as_ref().unwrap()).unwrap();
        assert_eq!(record["country"], "TR");
        assert_eq!(record["place_name"], rows[0]["name"]);
        assert_eq!(record["source_rows"], count);
        let rule = if count > 1 {
            json!("source_order")
        } else {
            Value::Null
        };
        assert_eq!(record["chosen_by"], rule);
        merged = merged.max(count);
    }
    assert!(merged > 50, "{merged}");
}
