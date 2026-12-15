//! Every nearest vector, answered by brute force in Python, against the sample pack.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use serde_json::Value;
use std::{fs, path::PathBuf};
use thereabouts_core::{format::Pack, nearest::NearestQuery};

#[test]
fn nearest_vectors() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    let bundle: Value =
        serde_json::from_slice(&fs::read(root.join("nearest-vectors.json")).unwrap()).unwrap();
    let pack = Pack::open(&root.join(bundle["pack"].as_str().unwrap()), true).unwrap();
    let cases = bundle["cases"].as_array().unwrap();
    assert!(cases.len() >= 40);
    for case in cases {
        let id = &case["id"];
        let query: NearestQuery = serde_json::from_value(case["request"].clone()).unwrap();
        let mut actual = serde_json::to_value(pack.nearest(&query).unwrap()).unwrap();
        let mut expected = case["result"].clone();
        let actual_items = actual["items"].as_array_mut().unwrap();
        let expected_items = expected["items"].as_array_mut().unwrap();
        assert_eq!(actual_items.len(), expected_items.len(), "{id}");
        for (a, e) in actual_items.iter_mut().zip(expected_items.iter_mut()) {
            let (a_km, e_km) = (
                a["distance_km"].take().as_f64().unwrap(),
                e["distance_km"].take().as_f64().unwrap(),
            );
            // The pack rounds to 0.001 km; the oracle keeps full precision.
            assert!((a_km - e_km).abs() <= 0.000_500_1, "{id}: {a_km} vs {e_km}");
        }
        assert_eq!(actual, expected, "{id}");
    }
    // Missing family: the existing not-installed path is the caller's; a wrong pack is refused.
    let airports = Pack::open(&root.join("packs/airports-sample"), false).unwrap();
    let query = NearestQuery::new(0.0, 0.0, thereabouts_core::nearest::NearestKind::City);
    assert_eq!(
        airports.nearest(&query).unwrap_err().code(),
        "incompatible_data"
    );
}
