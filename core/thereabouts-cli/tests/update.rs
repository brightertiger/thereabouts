//! One store through its life: install, check, update every family, then prune.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod support;
use serde_json::Value;
use std::{fs, io::Cursor, path::Path};
use support::{Host, releases};

#[test]
fn update_moves_every_family_and_prune_frees_the_old_version() {
    let temp = tempfile::tempdir().unwrap();
    let (release, root) = (temp.path().join("release"), temp.path().join("store"));
    let mut host = Host::new(&root);
    host.env.insert(
        "THEREABOUTS_RELEASE_URL".into(),
        release.to_str().unwrap().into(),
    );
    assert_eq!(host.run(&["data", "update"]), 3);
    releases(&release, &["phone-sample", "postal-sample"]);
    assert_eq!(host.run(&["data", "install", "phone", "postal"]), 0);
    assert!(host.err.contains("to download"), "{}", host.err);
    assert_eq!(host.run(&["info"]), 0);
    let info: Value = serde_json::from_str(&host.out).unwrap();
    assert!(info["packs"][0]["age_months"].as_u64().is_some());

    // "synthetic" sorts after "2026.10", so these fixtures are the newer release.
    releases(
        &release,
        &[
            "phone-sample",
            "postal-sample",
            "phone-synthetic",
            "postal-synthetic",
        ],
    );
    assert_eq!(host.run(&["data", "update", "--exit-code"]), 2);
    assert_eq!(host.run(&["data", "update", "--check"]), 0);
    assert_eq!(host.run(&["data", "update", "--check", "--exit-code"]), 10);
    let check: Value = serde_json::from_str(&host.out).unwrap();
    assert_eq!(check["available_version"], "synthetic");
    let sizes =
        ["phone", "postal"].map(|f| fs::metadata(release.join(format!("{f}-synthetic.tar.zst"))));
    let total: u64 = sizes.into_iter().map(|m| m.unwrap().len()).sum();
    assert_eq!(check["download_bytes"], total);
    assert_eq!(check["skipped"], Value::Null);
    // Without a terminal, a prune that cannot be confirmed stops before the update.
    assert_eq!(host.run(&["data", "update", "--prune"]), 2);
    assert!(root.join("packs/phone/2026.10").exists());
    assert!(!root.join("packs/phone/synthetic").exists());

    host.tty = true;
    assert_eq!(host.run(&["data", "update", "--json"]), 0, "{}", host.err);
    assert!(
        host.err.contains("from 2026.10 to synthetic"),
        "{}",
        host.err
    );
    assert!(host.err.contains("\rphone: ") && host.err.contains("(100%)"));
    let updated: Value = serde_json::from_str(&host.out).unwrap();
    assert_eq!(updated["families"], serde_json::json!(["postal", "phone"]));
    let active = thereabouts_cli::store::active(&root).unwrap().unwrap();
    assert_eq!(
        (active.data_version.as_str(), active.packs.len()),
        ("synthetic", 2)
    );

    fs::write(root.join(".downloads/abandoned.part"), b"12345").unwrap();
    host.input = Cursor::new(b"no\n".to_vec());
    assert_eq!(host.run(&["data", "prune"]), 2);
    assert!(host.err.contains("packs/phone/2026.10"), "{}", host.err);
    assert!(root.join("packs/phone/2026.10").exists());
    assert_eq!(
        host.run(&["data", "prune", "--yes", "--quiet", "--json"]),
        0
    );
    assert_eq!(host.err, "");
    let pruned: Value = serde_json::from_str(&host.out).unwrap();
    assert_eq!(pruned["pruned"].as_array().unwrap().len(), 3);
    assert!(pruned["freed_bytes"].as_u64().unwrap() > 5);
    assert!(!root.join("packs/phone/2026.10").exists());
    assert_eq!(fs::read_dir(root.join(".downloads")).unwrap().count(), 0);
    assert_eq!(fs::read_dir(root.join(".staging")).unwrap().count(), 0);
    assert_eq!(host.run(&["data", "verify", "--full"]), 0);
    host.tty = false;
    assert_eq!(host.run(&["data", "prune"]), 0);
    assert!(host.out.contains("\"freed_bytes\":0"), "{}", host.out);
}

#[test]
fn a_newer_release_without_an_installed_family_is_named_and_skipped() {
    let temp = tempfile::tempdir().unwrap();
    let (release, root) = (temp.path().join("release"), temp.path().join("store"));
    let mut host = Host::new(&root);
    host.env.insert(
        "THEREABOUTS_RELEASE_URL".into(),
        release.to_str().unwrap().into(),
    );
    releases(&release, &["phone-sample", "postal-sample"]);
    assert_eq!(host.run(&["data", "install", "phone", "postal"]), 0);
    // The old release may still be listed, or the index may hold only the new one.
    for packs in [
        &["phone-sample", "postal-sample", "phone-synthetic"][..],
        &["phone-synthetic"],
    ] {
        releases(&release, packs);
        for args in [
            &["data", "update", "--check", "--exit-code"][..],
            &["data", "update"],
        ] {
            assert_eq!(host.run(args), 0, "{}", host.err);
            assert!(host.err.contains("Release synthetic is newer"));
            assert!(host.err.contains("for: postal. Staying on 2026.10."));
            let value: Value = serde_json::from_str(&host.out).unwrap();
            assert_eq!(
                value["skipped"],
                serde_json::json!({"version":"synthetic","missing":["postal"]})
            );
            assert_eq!(value["active_version"], "2026.10");
        }
    }
    host.tty = true;
    assert_eq!(host.run(&["data", "update", "--check"]), 0, "{}", host.err);
}

#[test]
fn timezone_follows_the_life_of_every_other_family() {
    const LACKING: &str = "no pack this client can use for: timezone";
    let temp = tempfile::tempdir().unwrap();
    let (release, root) = (temp.path().join("release"), temp.path().join("store"));
    let mut host = Host::new(&root);
    host.env.insert(
        "THEREABOUTS_RELEASE_URL".into(),
        release.to_str().unwrap().into(),
    );
    // The first releases have no timezone pack, and the install says so.
    releases(&release, &["phone-sample"]);
    assert_eq!(host.run(&["data", "install", "phone"]), 0, "{}", host.err);
    assert_eq!(host.run(&["data", "install", "timezone"]), 4);
    assert!(host.err.contains(LACKING), "{}", host.err);
    assert!(
        host.err
            .contains("on land with core: thereabouts data install core")
    );

    // The timezone fixture is "synthetic"; an older copy stands for the first release.
    let older = temp.path().join("timezone-older");
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/packs/timezone-sample");
    fs::create_dir(&older).unwrap();
    for entry in fs::read_dir(fixture).unwrap() {
        let entry = entry.unwrap();
        fs::copy(entry.path(), older.join(entry.file_name())).unwrap();
    }
    let manifest = older.join("manifest.json");
    let mut value: Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    value["data_version"] = "2026.10".into();
    fs::write(&manifest, serde_json::to_vec(&value).unwrap()).unwrap();
    let older = older.to_str().unwrap();
    releases(&release, &["phone-sample", older]);
    assert_eq!(
        host.run(&["data", "install", "timezone"]),
        0,
        "{}",
        host.err
    );
    assert_eq!(host.run(&["info"]), 0);
    let info: Value = serde_json::from_str(&host.out).unwrap();
    assert_eq!(info["packs"][1]["family"], "timezone");
    assert!(info["packs"][1]["age_months"].as_u64().is_some());

    // A newer release without the pack is named and skipped.
    releases(&release, &["phone-sample", older, "phone-synthetic"]);
    for args in [&["data", "update", "--check"][..], &["data", "update"]] {
        assert_eq!(host.run(args), 0, "{}", host.err);
        assert!(
            host.err.contains("for: timezone. Staying on 2026.10."),
            "{}",
            host.err
        );
        let value: Value = serde_json::from_str(&host.out).unwrap();
        assert_eq!(value["skipped"]["missing"], serde_json::json!(["timezone"]));
    }

    // Once a release has it, both families move and the old copies can go.
    releases(&release, &["phone-synthetic", "timezone-sample"]);
    assert_eq!(host.run(&["data", "update"]), 0, "{}", host.err);
    let updated: Value = serde_json::from_str(&host.out).unwrap();
    assert_eq!(
        updated["families"],
        serde_json::json!(["phone", "timezone"])
    );
    assert!(root.join("packs/timezone/2026.10").exists());
    assert_eq!(host.run(&["data", "prune", "--yes"]), 0, "{}", host.err);
    assert!(!root.join("packs/timezone/2026.10").exists());
    assert_eq!(host.run(&["data", "verify", "--full"]), 0, "{}", host.err);
    assert_eq!(host.run(&["timezone", "--lat", "0", "--lon", "-30"]), 0);
    assert!(host.out.contains("Etc/GMT+2"), "{}", host.out);
}

#[test]
fn prune_removes_a_version_whose_manifest_is_gone() {
    let temp = tempfile::tempdir().unwrap();
    let (release, root) = (temp.path().join("release"), temp.path().join("store"));
    let mut host = Host::new(&root);
    host.env.insert(
        "THEREABOUTS_RELEASE_URL".into(),
        release.to_str().unwrap().into(),
    );
    releases(&release, &["phone-sample"]);
    assert_eq!(host.run(&["data", "install", "phone"]), 0, "{}", host.err);
    // An interrupted removal took the manifest first; also the older nested layout.
    for left in ["packs/core/2026.9", "packs/phone/v-2026.8/abc"] {
        fs::create_dir_all(root.join(left)).unwrap();
        fs::write(root.join(left).join("cells-00000.bin"), b"12345").unwrap();
    }
    assert_eq!(host.run(&["data", "prune", "--yes"]), 0, "{}", host.err);
    assert!(host.err.contains("incomplete version  packs/core/2026.9"));
    let pruned: Value = serde_json::from_str(&host.out).unwrap();
    assert_eq!(pruned["freed_bytes"], 10);
    assert_eq!(pruned["pruned"][0]["kind"], "incomplete");
    assert!(!root.join("packs/core/2026.9").exists());
    assert!(!root.join("packs/phone/v-2026.8").exists());
    // The active version stays; with its own manifest gone, nothing is deleted.
    assert_eq!(host.run(&["data", "verify", "--full"]), 0, "{}", host.err);
    let active = root.join("packs/phone/2026.10");
    fs::remove_file(active.join("manifest.json")).unwrap();
    assert_eq!(host.run(&["data", "prune", "--yes"]), 4);
    assert!(active.exists());
}
