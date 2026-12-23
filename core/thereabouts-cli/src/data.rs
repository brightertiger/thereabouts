//! Explicit data commands are the only path from CLI policy to transfer sources.
use crate::{
    args::{Data, Global},
    error::{Error, Result},
    http::{Http, Token},
    install::{self, Cost},
    io::Io,
    progress::Progress,
    prune, store,
    transfer::{Directory, Source},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use thereabouts_cli_core::{
    lifecycle::{Event, UPDATE_AVAILABLE_EXIT, Unused, age_months},
    transport::{DEFAULT_RELEASE_URL, GITHUB_API_URL, GITHUB_API_VARIABLE, TOKEN_VARIABLES},
};
use thereabouts_core::format::{manifest, verify};

pub(crate) fn source(explicit: Option<&str>, io: &dyn Io) -> Result<Box<dyn Source>> {
    let configured = io.env("THEREABOUTS_RELEASE_URL");
    let value = explicit
        .or(configured.as_deref())
        .unwrap_or(DEFAULT_RELEASE_URL);
    if value.starts_with("http://") || value.starts_with("https://") {
        // A token reads private GitHub releases through the API; it goes nowhere else.
        let token = TOKEN_VARIABLES.iter().find_map(|variable| {
            io.env(variable)
                .filter(|v| !v.is_empty())
                .map(|value| Token { variable, value })
        });
        let api = io
            .env(GITHUB_API_VARIABLE)
            .unwrap_or_else(|| GITHUB_API_URL.into());
        Ok(Box::new(Http::new(value, token, &api)?))
    } else {
        Ok(Box::new(Directory::new(Path::new(value))))
    }
}
/// Every installed version of every known family, active or not.
pub(crate) fn paths(root: &Path) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for family in store::FAMILIES {
        let base = manifest::artifact_path(root, &format!("packs/{family}"))?;
        if !base.exists() {
            continue;
        }
        for item in fs::read_dir(&base)? {
            let item = item?;
            if item.file_type()?.is_symlink() {
                return Err(Error::Integrity("Symlink installation directory".into()));
            }
            if !item.file_type()?.is_dir() {
                continue;
            }
            let path = item.path();
            if path.join("manifest.json").exists() {
                paths.push(path);
            } else {
                // Existing installations have v-<version>/<manifest-digest>/.
                for nested in fs::read_dir(path)? {
                    let nested = nested?;
                    if nested.file_type()?.is_symlink() {
                        return Err(Error::Integrity("Symlink installation directory".into()));
                    }
                    if nested.file_type()?.is_dir() && nested.path().join("manifest.json").exists()
                    {
                        paths.push(nested.path());
                    }
                }
            }
        }
    }
    paths.sort();
    Ok(paths)
}
/// Version directories of known families that hold no manifest, as an interrupted removal
/// leaves behind. Nothing reads them. `paths` must accept the store first.
pub(crate) fn incomplete(root: &Path) -> Result<Vec<PathBuf>> {
    let directories = |base: &Path| -> Result<Vec<PathBuf>> {
        let mut found = Vec::new();
        for item in fs::read_dir(base)? {
            let item = item?;
            if item.file_type()?.is_dir() {
                found.push(item.path());
            }
        }
        Ok(found)
    };
    let whole = |path: &PathBuf| path.join("manifest.json").exists();
    let mut paths = Vec::new();
    for family in store::FAMILIES {
        let base = manifest::artifact_path(root, &format!("packs/{family}"))?;
        if !base.exists() {
            continue;
        }
        for path in directories(&base)?.into_iter().filter(|path| !whole(path)) {
            let nested = directories(&path)?;
            if nested.iter().any(whole) {
                paths.extend(nested.into_iter().filter(|path| !whole(path)));
            } else {
                paths.push(path);
            }
        }
    }
    paths.sort();
    Ok(paths)
}
pub(crate) fn list(root: &Path) -> Result<Value> {
    let mut packs = Vec::new();
    for path in paths(root)? {
        let info = inspect(root, &path, false)?;
        let active = match store::installed(root, &info.family) {
            Ok(selected) => selected == path,
            Err(Error::Missing(_)) => false,
            Err(e) => return Err(e),
        };
        packs.push(
            json!({"family":info.family,"data_version":info.data_version,
            "path":path,"active":active,"format_minor":info.format_minor}),
        );
    }
    Ok(json!({"packs":packs}))
}
pub(crate) fn info(root: &Path) -> Result<Value> {
    let packs = store::inventory(root)?;
    if packs.is_empty() {
        return Err(Error::Missing("core".into()));
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .unwrap_or_default();
    let packs = packs
        .into_iter()
        .map(|(_, info)| {
            let age = age_months(&info.data_version, now);
            let mut pack = serde_json::to_value(info)?;
            if let Some(fields) = pack.as_object_mut() {
                fields.insert("age_months".into(), age.into());
            }
            Ok(pack)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({"client_version":env!("CARGO_PKG_VERSION"), "packs":packs}))
}
/// Refuse before any work when a deletion could not be confirmed.
fn consent(command: &str, global: &Global, io: &dyn Io) -> Result<()> {
    if global.no_input || !io.stdin_tty() {
        return Err(Error::Usage(format!(
            "{command} requires --yes when input is disabled or not a TTY"
        )));
    }
    Ok(())
}
fn confirm(question: &str, io: &mut dyn Io) -> Result<bool> {
    io.stderr(&format!("{question} [y/N] "))?;
    let mut answer = String::new();
    io.read_line(&mut answer)?;
    Ok(matches!(
        answer.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}
/// List what is unused, then delete it once confirmed. None when the user declines.
fn prune(
    root: &Path,
    command: &str,
    yes: bool,
    global: &Global,
    io: &mut dyn Io,
) -> Result<Option<Vec<Unused>>> {
    let items = prune::list(root)?;
    if items.is_empty() {
        return Ok(Some(items));
    }
    let event = Event::Unused {
        items: items.clone(),
    };
    if yes {
        Progress::new(io, global.quiet).say(&event);
    } else {
        Progress::new(io, false).say(&event);
        consent(command, global, io)?;
        if !confirm("Delete these?", io)? {
            return Ok(None);
        }
    }
    prune::delete(root, &items).map(Some)
}
fn pruned(items: &[Unused]) -> Value {
    items
        .iter()
        .map(|i| json!({"kind":i.kind,"path":i.path,"bytes":i.bytes}))
        .collect()
}
fn freed(items: &[Unused]) -> u64 {
    items.iter().map(|i| i.bytes).sum()
}
/// Move every active family to the newest release that holds them all.
fn update(
    root: &Path,
    (check, exit_code): (bool, bool),
    (and_prune, yes): (bool, bool),
    global: &Global,
    io: &mut dyn Io,
) -> Result<(Value, i32)> {
    if and_prune && !yes {
        consent("data update --prune", global, io)?;
    }
    let installed = store::inventory(root)?;
    if installed.is_empty() && !check {
        return Err(Error::Missing("core".into()));
    }
    let current = store::active(root)?
        .map(|p| p.data_version)
        .or_else(|| installed.first().map(|(_, m)| m.data_version.clone()));
    let families: Vec<String> = if installed.is_empty() {
        vec!["core".into()]
    } else {
        installed.into_iter().map(|(_, m)| m.family).collect()
    };
    let source = source(None, io)?;
    let mut progress = Progress::new(io, global.quiet);
    let index = install::load(source.as_ref(), &mut progress)?;
    let above = |a: &str, b: &str| crate::index::compare_versions(a, b).is_gt();
    let chosen = index.select(&families, None);
    let release = chosen
        .as_ref()
        .ok()
        .filter(|(version, _)| current.as_deref().is_none_or(|v| above(version, v)));
    let newer = release.is_some();
    // What the store holds after an update.
    let target = release.map(|(version, _)| *version).or(current.as_deref());
    let skipped = target.and_then(|target| {
        index
            .newest_lacking(&families)
            .filter(|(version, _)| above(version, target))
    });
    if let (Some((version, missing)), Some(target)) = (&skipped, target) {
        progress.warn(&Event::Skipped {
            version: (*version).into(),
            missing: missing.clone(),
            target: target.into(),
            moves: newer,
        });
    }
    let skipped = skipped.map(|(version, missing)| json!({"version":version,"missing":missing}));
    let available = match &chosen {
        Ok((version, _)) => Some(*version),
        // Only the newer, incomplete release is offered: the store is as new as it can be.
        Err(_) if skipped.is_some() => current.as_deref(),
        Err(_) => None,
    };
    let Some(available) = available else {
        return Err(chosen
            .err()
            .unwrap_or_else(|| Error::Integrity("No compatible dataset release".into())));
    };
    if check {
        let cost = match release {
            Some((version, dataset)) => install::cost(root, version, dataset, &families)?,
            None => Cost::default(),
        };
        let value = json!({"active_version":current,"available_version":available,
            "update_available":newer,"download_bytes":cost.download,
            "disk_bytes":cost.unpacked,"skipped":skipped});
        return Ok((
            value,
            if newer && exit_code {
                UPDATE_AVAILABLE_EXIT
            } else {
                0
            },
        ));
    }
    if let Some((version, dataset)) = release {
        install::transaction(
            root,
            source.as_ref(),
            &families,
            (*version, *dataset),
            current.as_deref(),
            &mut progress,
        )?;
    }
    let mut value = json!({"updated":newer,"previous_version":current,
        "active_version":target,"families":families,"skipped":skipped});
    if and_prune {
        // The update stands even when the prompt is declined.
        let items = prune(root, "data update --prune", yes, global, io)?.unwrap_or_default();
        if let Some(fields) = value.as_object_mut() {
            fields.insert("pruned".into(), pruned(&items));
            fields.insert("freed_bytes".into(), freed(&items).into());
        }
    }
    Ok((value, 0))
}
pub(crate) fn run(
    command: &Data,
    root: &Path,
    global: &Global,
    io: &mut dyn Io,
) -> Result<(Value, i32)> {
    if let Data::Update {
        check,
        exit_code,
        prune,
        yes,
    } = command
    {
        return update(root, (*check, *exit_code), (*prune, *yes), global, io);
    }
    let value = match command {
        Data::Path => Ok(json!({"path":root})),
        Data::List { remote: false } => list(root),
        Data::List { remote: true } => {
            let source = source(None, io)?;
            Ok(serde_json::to_value(install::load(
                source.as_ref(),
                &mut Progress::new(io, global.quiet),
            )?)?)
        }
        Data::Install {
            packs,
            version,
            source: origin,
            yes: _,
        } if packs.iter().any(|name| name == "dataset") => {
            if packs.len() != 1 {
                return Err(Error::Usage(
                    "Install the dataset on its own: thereabouts data install dataset".into(),
                ));
            }
            let source = source(origin.as_deref(), io)?;
            crate::dataset::install(
                root,
                source.as_ref(),
                version.as_deref(),
                &mut Progress::new(io, global.quiet),
            )
        }
        Data::Install {
            packs,
            version,
            source: origin,
            yes: _,
        } => {
            let source = source(origin.as_deref(), io)?;
            let pin = install::install(
                root,
                source.as_ref(),
                packs,
                version.as_deref(),
                &mut Progress::new(io, global.quiet),
            )?;
            Ok(json!({"installed":pin}))
        }
        Data::Verify { full } => {
            let paths = paths(root)?;
            if paths.is_empty() {
                return Err(Error::Missing("core".into()));
            }
            for path in &paths {
                inspect(root, path, *full)?;
            }
            // Also check pointer integrity; orphan directories need not be active.
            store::inventory(root)?;
            Ok(json!({"verified":if *full {"full"} else {"inventory"},"packs":paths.len()}))
        }
        Data::Remove { pack, yes } => {
            store::family(pack)?;
            if !*yes {
                consent("data remove", global, io)?;
                if !confirm(&format!("Remove all installed {pack} packs?"), io)? {
                    return Err(Error::Usage("Removal cancelled".into()));
                }
            }
            store::remove(root, pack)?;
            Ok(json!({"removed":pack}))
        }
        Data::Prune { yes } => {
            let items = prune(root, "data prune", *yes, global, io)?
                .ok_or_else(|| Error::Usage("Prune cancelled".into()))?;
            Ok(json!({"pruned":pruned(&items),"freed_bytes":freed(&items)}))
        }
        Data::Update { .. } => Err(Error::Usage("Unknown management command".into())),
    };
    value.map(|value| (value, 0))
}

fn inspect(root: &Path, path: &Path, full: bool) -> Result<manifest::Manifest> {
    let family = path
        .strip_prefix(root)
        .ok()
        .and_then(|p| p.components().nth(1))
        .and_then(|c| c.as_os_str().to_str())
        .unwrap_or("core");
    (if full {
        verify::verify(path)
    } else {
        manifest::read(path)
    })
    .map_err(Error::from)
    .map_err(|e| e.at_pack(path, family))
}
