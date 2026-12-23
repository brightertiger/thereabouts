//! Find and delete what the active packs do not use. Lookups may hold an old version
//! open, so this runs only when asked.
use crate::{
    data,
    error::{Error, Result},
    store,
};
use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
};
use thereabouts_cli_core::lifecycle::Unused;
use thereabouts_core::format::manifest;

/// Bytes below `path`, never following a link.
fn held(path: &Path) -> io::Result<u64> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_dir() {
        return Ok(meta.len());
    }
    fs::read_dir(path)?.try_fold(0u64, |sum, item| {
        Ok(sum.saturating_add(held(&item?.path())?))
    })
}
fn unused(root: &Path, kind: &str, path: &Path) -> Result<Unused> {
    Ok(Unused {
        kind: kind.into(),
        path: path
            .strip_prefix(root)
            .map_err(|_| Error::Integrity("Store item escaped its root".into()))?
            .to_string_lossy()
            .replace('\\', "/"),
        bytes: held(path)?,
    })
}
/// Inactive and incomplete versions of known families, partial downloads and staging.
/// An unreadable pointer is an error: nothing counts as unused without one.
pub(crate) fn list(root: &Path) -> Result<Vec<Unused>> {
    let mut active = BTreeSet::new();
    for family in store::FAMILIES {
        match store::installed(root, family) {
            Ok(path) => {
                active.insert(path);
            }
            Err(Error::Missing(_)) => (),
            Err(error) => return Err(error),
        }
    }
    let mut found = Vec::new();
    for path in data::paths(root)? {
        if !active.contains(&path) {
            found.push(unused(root, "version", &path)?);
        }
    }
    for path in data::incomplete(root)? {
        found.push(unused(root, "incomplete", &path)?);
    }
    for (kind, name) in [("download", ".downloads"), ("staging", ".staging")] {
        let base = manifest::artifact_path(root, name)?;
        if !base.exists() {
            continue;
        }
        let mut paths = fs::read_dir(base)?
            .map(|item| item.map(|i| i.path()))
            .collect::<io::Result<Vec<PathBuf>>>()?;
        paths.sort();
        for path in paths {
            found.push(unused(root, kind, &path)?);
        }
    }
    Ok(found)
}
/// Delete the listed items that are still unused once the store lock is held.
pub(crate) fn delete(root: &Path, listed: &[Unused]) -> Result<Vec<Unused>> {
    let _lock = store::lock(root)?;
    let mut deleted = Vec::new();
    for item in list(root)? {
        if !listed.iter().any(|l| l.path == item.path) {
            continue;
        }
        let path = root.join(&item.path);
        if fs::symlink_metadata(&path).is_err() {
            continue;
        }
        if matches!(item.kind.as_str(), "version" | "incomplete") {
            // Leave the pack tree in one step: an interrupted delete must not leave
            // a damaged version that a later install would find.
            let name = format!(".staging/pruned-{}", item.path.replace('/', "-"));
            let doomed = manifest::artifact_path(root, &name)?;
            fs::create_dir_all(manifest::artifact_path(root, ".staging")?)?;
            if doomed.exists() {
                fs::remove_dir_all(&doomed)?;
            }
            fs::rename(&path, &doomed)?;
            fs::remove_dir_all(doomed)?;
            // The legacy layout nests a digest below the version; drop an empty parent.
            if let Some(parent) = path.parent() {
                let _ = fs::remove_dir(parent);
            }
        } else if fs::symlink_metadata(&path)?.is_dir() {
            fs::remove_dir_all(path)?;
        } else {
            fs::remove_file(path)?;
        }
        deleted.push(item);
    }
    Ok(deleted)
}
