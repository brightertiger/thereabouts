//! Derive the small `reverse` pack from a finished core pack: the same cells and labels,
//! only the places those cells name, and no evidence or name index. Labels are copied,
//! never recomputed, so its answers are the core pack's answers.
use crate::{
    Error, Result, add,
    emission::{self, Catalogue},
    error::ensure,
    shared_catalogue, staging,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{fs, path::Path};
use thereabouts_core::format::{
    self,
    catalogue::Place,
    container::Container,
    manifest::{self, Manifest},
    metadata::Metadata,
    spatial::{self, Blocks, Label},
};

/// Reverse-pack encoding revision; part of the pack's identity.
pub const REVERSE_REVISION: &str = "0.1.0";
/// `TEXT_FIELDS` that reverse answers read, plus `role`, which every record must have.
const KEPT_TEXT: [usize; 7] = [0, 1, 2, 4, 5, 6, 7];

/// Write the reverse pack of `core_pack` atomically. Repeating a request verifies the
/// existing pack and returns it; a pack from another core is never overwritten.
pub fn write_reverse_pack(core_pack: &Path, output: &Path) -> Result<Manifest> {
    let core = manifest::read(core_pack)?;
    ensure(
        core.family == "core",
        "A reverse pack is derived from a core pack",
    )?;
    let identity = json!({
        "family": "reverse",
        "writer": REVERSE_REVISION,
        "core": {
            "input_digest": core.input_digest,
            "manifest_sha256": manifest::digest(&core_pack.join("manifest.json"))?,
        },
    });
    let input_digest = format!("{:x}", Sha256::digest(serde_json::to_vec(&identity)?));
    crate::publish(
        output,
        None,
        &input_digest,
        |stage| staging::reserve(stage, core.files.iter().map(|f| f.size).sum()),
        |stage| {
            manifest::verify(core_pack, &core)?;
            let mut slim = Manifest {
                family: "reverse".into(),
                input_digest: input_digest.clone(),
                inputs: identity,
                files: vec![],
                name_normalization: None,
                storage: None,
                ..core.clone()
            };
            derive(core_pack, &core, stage, &mut slim)?;
            crate::seal(stage, &slim)?;
            Ok(slim)
        },
    )
}
fn derive(root: &Path, core: &Manifest, stage: &Path, slim: &mut Manifest) -> Result<()> {
    let read = |kind: &'static str| {
        core.files
            .iter()
            .filter(move |f| f.kind == kind)
            .map(|f| -> Result<Vec<u8>> { Ok(fs::read(manifest::artifact_path(root, &f.path)?)?) })
    };
    let places = shared_catalogue::pin(root, &core.data_version)?.place_count as usize;
    let table = read("metadata")
        .next()
        .ok_or_else(|| Error::Input("Core pack has no metadata".into()))??;
    let metadata: Metadata =
        serde_json::from_slice(Container::decode(table.clone(), 3, &[1])?.section(0))?;
    let zones = metadata.timezone_sets.len();

    // One entry per core ordinal: first a mark, then the ordinal in the slim catalogue.
    let mut ordinals = vec![0_u32; places + 1];
    for bytes in read("cells") {
        for block in spatial::decode(bytes?, places, zones)?.values() {
            for label in &block.labels {
                for reference in label.0.iter().take(3) {
                    *entry(&mut ordinals, *reference)? = 1;
                }
            }
        }
    }
    let mut next = 0;
    for ordinal in ordinals.iter_mut().skip(1).filter(|o| **o != 0) {
        next += 1;
        *ordinal = next;
    }
    // Reference zero means "no place" in both catalogues.
    *entry(&mut ordinals, 0)? = 0;

    let mut shard = Blocks::default();
    let mut count = 0;
    for bytes in read("cells") {
        for (id, block) in spatial::decode(bytes?, places, zones)? {
            let mut rows = Vec::with_capacity(block.keys.len());
            for (key, Label([country, state, city, flags, timezone])) in
                block.keys.into_iter().zip(block.labels)
            {
                let label = Label([
                    *entry(&mut ordinals, country)?,
                    *entry(&mut ordinals, state)?,
                    *entry(&mut ordinals, city)?,
                    flags,
                    timezone,
                ]);
                rows.push((key, label));
            }
            emission::push_block(stage, slim, &mut count, &mut shard, (id, &rows), TARGET)?;
        }
    }
    emission::emit_cells(stage, slim, &mut count, &shard)?;

    let mut catalogue = Catalogue::new(stage, TARGET);
    let mut reference = 0;
    for bytes in read("catalogue") {
        for place in format::catalogue::decode(bytes?)? {
            reference += 1;
            if *entry(&mut ordinals, reference)? != 0 {
                catalogue.push(slim, trim(place))?;
            }
        }
    }
    catalogue.finish(slim)?;

    add(stage, slim, "metadata.bin", "metadata", &table)?;
    for file in core.files.iter().filter(|f| f.kind == "notice") {
        let text = fs::read(manifest::artifact_path(root, &file.path)?)?;
        add(stage, slim, &file.path, "notice", &text)?;
    }
    Ok(())
}
#[allow(clippy::cast_possible_truncation)] // 32 MiB fits every supported usize.
const TARGET: usize = crate::SHARD_TARGET_BYTES as usize;

fn entry(ordinals: &mut [u32], reference: u32) -> Result<&mut u32> {
    ordinals
        .get_mut(reference as usize)
        .ok_or_else(|| Error::Input("Dangling core place reference".into()))
}
/// Drop what reverse never reads: provenance, relationships and the anchor's timezone.
fn trim(mut place: Place) -> Place {
    for (field, value) in place.text.iter_mut().enumerate() {
        if !KEPT_TEXT.contains(&field) {
            *value = None;
        }
    }
    place.refs = [0; 4];
    place.timezone = None;
    place
}
