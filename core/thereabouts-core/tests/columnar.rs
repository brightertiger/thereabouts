//! Evidence payloads are cold, while default lookups and explicit verification differ deliberately.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use std::{fs, path::PathBuf};
use thereabouts_core::{
    format::{Pack, manifest, verify},
    result::Detail,
};
#[test]
fn geography_alone_does_not_read_cold_source_strings() {
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/packs/postal-synthetic");
    let temp = tempfile::tempdir().unwrap();
    for entry in fs::read_dir(&source).unwrap() {
        let path = entry.unwrap().path();
        fs::copy(&path, temp.path().join(path.file_name().unwrap())).unwrap();
    }
    let path = temp.path().join("evidence_strings-00000.bin");
    let mut bytes = fs::read(&path).unwrap();
    let offset = usize::try_from(u64::from_le_bytes(bytes[72..80].try_into().unwrap())).unwrap();
    bytes[offset..].fill(0);
    fs::write(path, bytes).unwrap();
    let pack = Pack::open(temp.path(), false).unwrap();
    assert_eq!(
        pack.postal("00100", Some("AA"), None, Detail::Place)
            .unwrap()
            .status
            .as_str(),
        "matched"
    );
    // The record and evidence name the source row, so both need the damaged strings.
    for detail in [Detail::Record, Detail::Evidence] {
        assert!(pack.postal("00100", Some("AA"), None, detail).is_err());
    }
    assert!(verify::verify(temp.path()).is_err());
}
#[test]
fn old_core_and_forward_minors_are_explicitly_incompatible() {
    for family in ["postal", "core"] {
        for minor in [0, 1] {
            let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join(format!("../../tests/fixtures/packs/{family}-synthetic"));
            let temp = tempfile::tempdir().unwrap();
            let mut value: serde_json::Value =
                serde_json::from_slice(&fs::read(source.join("manifest.json")).unwrap()).unwrap();
            value["format_minor"] = minor.into();
            fs::write(
                temp.path().join("manifest.json"),
                serde_json::to_vec(&value).unwrap(),
            )
            .unwrap();
            assert!(matches!(
                manifest::read(temp.path()).unwrap_err(),
                thereabouts_core::Error::Incompatible(_)
            ));
        }
    }
}
