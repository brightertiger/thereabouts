//! The reverse pack derived from the sample core gives that core's answers, and no others.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::{path::PathBuf, sync::Arc};
use thereabouts_core::{
    format::{Pack, manifest::Manifest},
    geocode,
};

fn bytes(manifest: &Manifest) -> u64 {
    manifest.files.iter().map(|f| f.size).sum()
}
#[test]
fn reverse_pack_matches_its_core_and_is_smaller() {
    let packs = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/packs");
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("reverse");
    let written =
        thereabouts_writer::write_reverse_pack(&packs.join("core-sample"), &output).unwrap();
    let core = Pack::open(&packs.join("core-sample"), false).unwrap();
    let slim = Pack::open(&output, true).unwrap();

    // A grid over the sample's Benelux block set: land, sea and uncovered points.
    let mut matched = 0;
    for row in 0..160 {
        for column in 0..160 {
            let (lat, lon) = (
                48.8 + f64::from(row) / 160.0 * 5.3,
                1.7 + f64::from(column) / 160.0 * 6.3,
            );
            let expected = core.reverse(lat, lon, false).unwrap();
            assert_eq!(slim.reverse(lat, lon, false).unwrap(), expected);
            matched += usize::from(expected.city.is_some());
        }
    }
    assert!(matched > 5_000, "{matched} points had a city");
    // Evidence keeps its identifiers; only the city's source list needs core.
    let mut expected = core.reverse(48.8566, 2.3522, true).unwrap();
    expected.evidence.as_mut().unwrap().source_ids = None;
    assert_eq!(slim.reverse(48.8566, 2.3522, true).unwrap(), expected);

    let smaller = bytes(&core.manifest) / bytes(&written);
    assert!(smaller >= 4, "only {smaller} times smaller");

    // Names and forward city detail still need core, and the errors say so.
    let error = slim
        .geocode("Paris", geocode::Options::default())
        .unwrap_err();
    assert!(error.to_string().contains("Requires a core pack"));
    let error = Pack::open(&packs.join("postal-sample"), false)
        .unwrap()
        .with_core(Arc::new(slim))
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("a reverse pack cannot replace it")
    );
}
