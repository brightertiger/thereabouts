//! One store through its life: install, check, update every family, then prune.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod support;
use serde_json::Value;
use std::{fs, io::Cursor};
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
