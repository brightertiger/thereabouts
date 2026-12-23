//! Every timezone vector, answered in Python from the source cells, against the sample pack.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use serde_json::Value;
use std::{fs, path::PathBuf};
use thereabouts_core::{format::Pack, result::Status, timezone::CORE_HINT};

#[test]
fn timezone_vectors_and_the_core_fallback() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    let bundle: Value =
        serde_json::from_slice(&fs::read(root.join("timezone-vectors.json")).unwrap()).unwrap();
    let pack = Pack::open(&root.join(bundle["pack"].as_str().unwrap()), true).unwrap();
    let cases = bundle["cases"].as_array().unwrap();
    assert!(cases.len() >= 100);
    for case in cases {
        let request = &case["request"];
        let answer = pack
            .timezone(
                request["lat"].as_f64().unwrap(),
                request["lon"].as_f64().unwrap(),
            )
            .unwrap();
        assert_eq!(
            serde_json::to_value(answer).unwrap(),
            case["result"],
            "{}",
            case["id"]
        );
    }
    // Core answers the same question on land, has nothing at sea and says which pack does.
    let core = Pack::open(&root.join("packs/core-sample"), false).unwrap();
    let land = core.timezone(48.8566, 2.3522).unwrap();
    assert_eq!(land.timezone.as_deref(), Some("Europe/Paris"));
    assert_eq!(land.hint.as_deref(), Some(CORE_HINT));
    let sea = core.timezone(0.0, -30.0).unwrap();
    assert_eq!(sea.status, Status::NotFound);
    assert_eq!(sea.hint.as_deref(), Some(CORE_HINT));
}
