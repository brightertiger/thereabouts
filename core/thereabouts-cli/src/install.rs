//! Resumable archive transfer and all-or-nothing dataset activation.
use crate::{
    archive,
    error::{Error, Result},
    index::{Dataset, Index, ReleasePack},
    progress::Progress,
    store::{self, Active, Pointer},
    transfer::{Locator, Source},
};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use thereabouts_cli_core::{
    archive::Summary,
    lifecycle::{Event, RETRY_DELAYS_MS, RETRY_RESET_BYTES},
};
use thereabouts_core::format::{
    manifest::{self, Manifest},
    verify,
};

/// Allow for filesystem bookkeeping beyond the download and expanded archive.
pub const DISK_MARGIN_BYTES: u64 = 64 * 1024 * 1024;

/// Reject an install before downloading when its conservative peak does not fit:
/// every compressed download plus its expanded tar stream, which bounds the files.
pub fn precheck(root: &Path, bytes: u64) -> Result<()> {
    admit(fs2::available_space(root)?, bytes)
}
fn admit(available: u64, bytes: u64) -> Result<()> {
    let needed = bytes
        .checked_add(DISK_MARGIN_BYTES)
        .ok_or_else(|| Error::Usage("Install size overflow".into()))?;
    if available < needed {
        return Err(Error::Usage(format!(
            "Not enough disk space: need {needed} bytes, available {available} bytes"
        )));
    }
    Ok(())
}
/// Load the explicit source index, bounded by the source implementation.
pub fn index(source: &dyn Source) -> Result<Index> {
    let bytes = source.index()?;
    if bytes.len() > 16 * 1024 * 1024 {
        return Err(Error::Integrity("Oversized release index".into()));
    }
    let index: Index = serde_json::from_slice(&bytes)?;
    index.validate()?;
    Ok(index)
}
/// Load the index and show any warning the source has, on success and on failure.
pub(crate) fn load(source: &dyn Source, progress: &mut Progress<'_>) -> Result<Index> {
    let index = index(source);
    if let Some(notice) = source.notice() {
        progress.warn(&notice);
    }
    index
}
/// What an install still has to transfer and store.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Cost {
    pub download: u64,
    pub unpacked: u64,
}
/// Installed versions cost nothing; a partial download costs its remainder.
pub(crate) fn cost(
    root: &Path,
    version: &str,
    dataset: &Dataset,
    families: &[String],
) -> Result<Cost> {
    let overflow = || Error::Integrity("Install size overflow".into());
    let mut cost = Cost::default();
    for name in families {
        let pack = release_pack(dataset, name)?;
        if manifest::artifact_path(root, &format!("packs/{name}/{version}"))?.exists() {
            continue;
        }
        let left = pack.size.saturating_sub(partial(root, &pack.sha256)?);
        cost.download = cost.download.checked_add(left).ok_or_else(overflow)?;
        cost.unpacked = cost
            .unpacked
            .checked_add(pack.unpacked_size)
            .ok_or_else(overflow)?;
    }
    Ok(cost)
}
fn release_pack<'a>(dataset: &'a Dataset, name: &str) -> Result<&'a ReleasePack> {
    dataset
        .packs
        .get(name)
        .ok_or_else(|| Error::Integrity("Missing release family".into()))
}
/// Install selected family archives and atomically activate their shared dataset.
pub fn install(
    root: &Path,
    source: &dyn Source,
    requested: &[String],
    version: Option<&str>,
    progress: &mut Progress<'_>,
) -> Result<Active> {
    if requested.is_empty() {
        return Err(Error::Usage("Name at least one pack to install".into()));
    }
    let index = load(source, progress)?;
    let (version, dataset) = index.select(requested, version)?;
    transaction(root, source, requested, (version, dataset), None, progress)
}
/// Install one selected release; `from` names the active version an update replaces.
pub(crate) fn transaction(
    root: &Path,
    source: &dyn Source,
    requested: &[String],
    (version, dataset): (&str, &Dataset),
    from: Option<&str>,
    progress: &mut Progress<'_>,
) -> Result<Active> {
    let _lock = store::lock(root)?;
    let mut pin = selection(root, version, requested, source)?;
    let cost = cost(root, version, dataset, requested)?;
    progress.say(&Event::Plan {
        names: requested.to_vec(),
        version: version.into(),
        from: from.map(str::to_owned),
        download: cost.download,
        unpacked: cost.unpacked,
    });
    precheck(root, cost.download.saturating_add(cost.unpacked))?;
    for name in requested {
        let pack = release_pack(dataset, name)?;
        let pointer = install_one(root, source, version, name, pack, progress)?;
        pin.packs.insert(name.clone(), pointer);
    }
    store::activate(root, &pin)?;
    Ok(pin)
}
fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}
fn selection(
    root: &Path,
    version: &str,
    requested: &[String],
    source: &dyn Source,
) -> Result<Active> {
    if let Some(pin) = store::active(root)? {
        if pin.data_version == version {
            return Ok(pin);
        }
        if pin.packs.keys().any(|name| !requested.contains(name)) {
            let all = store::FAMILIES
                .iter()
                .filter(|name| {
                    pin.packs.contains_key(**name) || requested.iter().any(|v| v == **name)
                })
                .copied()
                .collect::<Vec<_>>()
                .join(" ");
            let origin = source
                .origin()
                .map_or_else(String::new, |s| format!(" --from {}", quote(&s)));
            let directory = quote(&root.to_string_lossy());
            let current = &pin.data_version;
            let requested = requested.join(" ");
            return Err(Error::Usage(format!(
                "Changing dataset version requires every active family. Run:\nthereabouts data install {all} --version {version}{origin} --data-dir {directory}\nTo keep the active version:\nthereabouts data install {requested} --version {current}{origin} --data-dir {directory}"
            )));
        }
        return Ok(Active {
            data_version: version.into(),
            packs: BTreeMap::new(),
        });
    }
    let mut pin = Active {
        data_version: version.into(),
        packs: BTreeMap::new(),
    };
    for name in store::FAMILIES {
        let current = manifest::artifact_path(root, &format!("packs/{name}/current.json"))?;
        if current.exists() && !requested.iter().any(|v| v == name) {
            let path = store::installed(root, name)?;
            if manifest::read(&path)?.data_version == version {
                pin.packs.insert(name.into(), pointer(root, &path)?);
            }
        }
    }
    Ok(pin)
}
fn pointer(root: &Path, path: &Path) -> Result<Pointer> {
    Ok(Pointer {
        path: path
            .strip_prefix(root)
            .map_err(|_| Error::Integrity("Install escaped store".into()))?
            .to_string_lossy()
            .replace('\\', "/"),
        manifest_sha256: manifest::digest(&manifest::artifact_path(path, "manifest.json")?)?,
    })
}
fn identity(path: &Path, version: &str, name: &str, pack: &ReleasePack) -> Result<Manifest> {
    let info = verify::verify(path)?;
    if info.data_version != version || info.family != name || info.format_minor != pack.format_minor
    {
        return Err(Error::Integrity(
            "Downloaded pack differs from release index identity".into(),
        ));
    }
    Ok(info)
}
/// The archive holds exactly the verified inventory: no stray file is installed.
fn inventory(summary: &Summary, info: &Manifest) -> Result<()> {
    let mut expected = info
        .files
        .iter()
        .map(|f| f.path.as_str())
        .chain(std::iter::once("manifest.json"))
        .collect::<Vec<_>>();
    expected.sort_unstable();
    let mut found = summary
        .entries
        .iter()
        .map(|e| e.path.as_str())
        .collect::<Vec<_>>();
    found.sort_unstable();
    if found != expected {
        return Err(Error::Integrity(
            "Archive files differ from the pack manifest".into(),
        ));
    }
    Ok(())
}
fn install_one(
    root: &Path,
    source: &dyn Source,
    version: &str,
    name: &str,
    pack: &ReleasePack,
    progress: &mut Progress<'_>,
) -> Result<Pointer> {
    let destination = manifest::artifact_path(root, &format!("packs/{name}/{version}"))?;
    let check = Event::Check { name: name.into() };
    if destination.exists() {
        progress.say(&check);
        identity(&destination, version, name, pack)?;
        let receipt: ReleasePack =
            store::read_json(&manifest::artifact_path(&destination, ".archive.json")?)?;
        if receipt.sha256 != pack.sha256 || receipt.size != pack.size {
            return Err(Error::Integrity(
                "Installed release archive identity changed".into(),
            ));
        }
        return pointer(root, &destination);
    }
    let archive = download(
        root,
        source,
        &Remote {
            url: &pack.url,
            api_url: pack.api_url.as_deref(),
            size: pack.size,
            sha256: &pack.sha256,
        },
        Some(name),
        progress,
    )?;
    let staging = manifest::artifact_path(root, &format!(".staging/{}", pack.sha256))?;
    // The lock protects this exact staging path; failed extraction is disposable.
    if staging.exists() {
        fs::remove_dir_all(&staging)?;
    }
    fs::create_dir_all(&staging)?;
    let result = (|| {
        progress.say(&Event::Unpack {
            name: name.into(),
            bytes: pack.unpacked_size,
        });
        let summary = archive::extract(&archive, &staging, pack.unpacked_size)?;
        progress.say(&check);
        inventory(&summary, &identity(&staging, version, name, pack)?)?;
        let receipt = manifest::artifact_path(&staging, ".archive.json")?;
        fs::write(receipt, serde_json::to_vec(pack)?)?;
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(&staging, &destination)?;
        pointer(root, &destination)
    })();
    if staging.exists() {
        fs::remove_dir_all(&staging)?;
    }
    if result.is_ok() {
        fs::remove_file(archive)?;
    }
    result
}
/// One file to download: where, how large and its digest.
pub(crate) struct Remote<'a> {
    pub url: &'a str,
    pub api_url: Option<&'a str>,
    pub size: u64,
    pub sha256: &'a str,
}
fn partial_path(root: &Path, sha256: &str) -> Result<PathBuf> {
    Ok(manifest::artifact_path(
        root,
        &format!(".downloads/{sha256}.part"),
    )?)
}
/// Bytes already kept from an earlier attempt.
fn partial(root: &Path, sha256: &str) -> Result<u64> {
    match fs::metadata(partial_path(root, sha256)?) {
        Ok(meta) => Ok(meta.len()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(e.into()),
    }
}
/// Download (or resume) one release file into `.downloads/`, checked by size and digest.
/// A dropped transfer resumes a few times with growing waits. An unnamed file is small
/// and reports no phases.
pub(crate) fn download(
    root: &Path,
    source: &dyn Source,
    pack: &Remote<'_>,
    name: Option<&str>,
    progress: &mut Progress<'_>,
) -> Result<PathBuf> {
    let path = partial_path(root, pack.sha256)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut delays = RETRY_DELAYS_MS.iter();
    let mut held = partial(root, pack.sha256)?;
    loop {
        let result = transfer(&path, source, pack, name, progress);
        progress.end();
        if let Some(notice) = source.notice() {
            progress.warn(&notice);
        }
        let detail = match result {
            Err(Error::Interrupted(detail)) => detail,
            // Start this file again. The next request sends no range, so this cannot loop.
            Err(Error::RangeIgnored) => {
                fs::File::create(&path)?;
                continue;
            }
            other => {
                other?;
                break;
            }
        };
        let now = partial(root, pack.sha256)?;
        if now.saturating_sub(held) >= RETRY_RESET_BYTES {
            delays = RETRY_DELAYS_MS.iter();
        }
        // The furthest point reached: a server without ranges must not earn endless retries.
        held = held.max(now);
        let Some(delay_ms) = delays.next().copied() else {
            return Err(Error::Interrupted(if now > 0 {
                format!("{detail}\nTo delete the partial download instead: thereabouts data prune")
            } else {
                detail
            }));
        };
        progress.say(&Event::Retry {
            name: name.unwrap_or("release file").into(),
            detail,
            delay_ms,
        });
        progress.pause(Duration::from_millis(delay_ms));
    }
    if let Some(name) = name {
        progress.say(&Event::Verify { name: name.into() });
    }
    if manifest::digest(&path)? != pack.sha256 {
        fs::remove_file(&path)?;
        return Err(Error::Integrity(
            "Downloaded archive checksum mismatch".into(),
        ));
    }
    Ok(path)
}
/// One attempt: append from the end of the partial file until the size is reached.
fn transfer(
    path: &Path,
    source: &dyn Source,
    pack: &Remote<'_>,
    name: Option<&str>,
    progress: &mut Progress<'_>,
) -> Result<()> {
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .append(true)
        .open(path)?;
    let mut done = file.metadata()?.len();
    if done > pack.size {
        drop(file);
        fs::remove_file(path)?;
        return Err(Error::Integrity(
            "Partial download exceeds advertised size".into(),
        ));
    }
    if done == pack.size {
        return Ok(());
    }
    let remote = Locator {
        url: pack.url,
        api_url: pack.api_url,
    };
    let mut input = source.open_file(remote, done, pack.size)?;
    if let Some(name) = name {
        progress.begin(name, done, pack.size);
    }
    let mut buffer = vec![0; 65536];
    loop {
        let count = input
            .read(&mut buffer)
            .map_err(Error::download_interrupted)?;
        if count == 0 {
            break;
        }
        let bytes = buffer
            .get(..count)
            .ok_or_else(|| Error::Integrity("Invalid transfer count".into()))?;
        if bytes.len() as u64 > pack.size - done {
            return Err(Error::Integrity("Download exceeds advertised size".into()));
        }
        file.write_all(bytes)?;
        done += bytes.len() as u64;
        progress.advance(done);
    }
    file.sync_all()?;
    if done != pack.size {
        return Err(Error::download_interrupted("incomplete response"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn admission_needs_archive_expansion_and_small_margin_only() {
        assert!(admit(128 * 1024 * 1024, 2048).is_ok());
        let needed = DISK_MARGIN_BYTES + 2048;
        assert!(admit(needed, 2048).is_ok());
        let error = admit(needed - 1, 2048).unwrap_err();
        assert_eq!(error.exit_code(), 2);
        assert!(error.to_string().contains("Not enough disk"));
    }
}
