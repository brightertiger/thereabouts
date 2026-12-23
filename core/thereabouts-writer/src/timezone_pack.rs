//! Standalone timezone pack: the published zone cells, land and sea, without geography.
//! It reuses the core pack's spatial blocks; a label carries only a timezone-set reference.
use crate::{Error, Result, emission, error::ensure, format::address, source::Dataset};
use h3o::{CellIndex, Resolution};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use thereabouts_core::format::{
    manifest::Manifest,
    metadata::Metadata,
    spatial::{Blocks, Label, block_bytes},
};

/// Input table; nothing else is read.
pub(crate) const TABLES: [&str; 1] = ["timezone_cells"];
/// Staged rows held in memory; the 2026.10 table has 4.6 million, 8 bytes each.
const MAX_ROWS: usize = crate::MEMORY_BUDGET_BYTES / 8 / size_of::<Row>();

/// Block, key inside the block, zone number.
type Row = (u32, u16, u16);
/// Zone numbers in force over one cell.
type Zones = BTreeSet<u16>;

/// Zone names by number, and every row addressed to its resolution-three block.
fn load(data: &Dataset) -> Result<(Vec<String>, Vec<Row>)> {
    let mut numbers = BTreeMap::<String, u16>::new();
    let mut rows = Vec::<Row>::new();
    for table in data.tables("timezone_cells") {
        data.scan(table, |row| {
            let cell = row
                .required("h3")?
                .parse::<CellIndex>()
                .map_err(|_| Error::Input("Invalid timezone H3 cell".into()))?;
            ensure(
                cell.resolution() <= Resolution::Eight,
                "Timezone resolution exceeds eight",
            )?;
            let name = row.required("tzid")?;
            let zone = if let Some(zone) = numbers.get(name) {
                *zone
            } else {
                let zone = u16::try_from(numbers.len())
                    .map_err(|_| Error::Input("Too many timezones".into()))?;
                numbers.insert(name.into(), zone);
                zone
            };
            if cell.resolution() < Resolution::Three {
                rows.extend(
                    cell.children(Resolution::Three)
                        .map(|child| (address::address(child).0, 0, zone)),
                );
            } else {
                let (block, key) = address::address(cell);
                rows.push((block, key, zone));
            }
            ensure(rows.len() <= MAX_ROWS, "Timezone rows exceed the budget")
        })?;
    }
    ensure(!rows.is_empty(), "No timezone cells")?;
    rows.sort_unstable();
    let mut names = vec![String::new(); numbers.len()];
    for (name, zone) in numbers {
        if let Some(slot) = names.get_mut(usize::from(zone)) {
            *slot = name;
        }
    }
    Ok((names, rows))
}

/// One block's published rows. Zones overlap, so a cell and its ancestor can both be rows.
struct Block {
    zones: BTreeMap<u16, Zones>,
    /// Keys with a row somewhere below them; only these cells are split.
    split: BTreeSet<u16>,
    stored: Vec<(u16, Zones)>,
}
impl Block {
    fn new(number: u32, rows: &[Row]) -> Result<Self> {
        let mut block = Self {
            zones: BTreeMap::new(),
            split: BTreeSet::new(),
            stored: vec![],
        };
        for &(_, key, zone) in rows {
            if block.zones.entry(key).or_default().insert(zone) {
                let cell = address::cell_at(number, key)?;
                block
                    .split
                    .extend(address::ancestors(cell).into_iter().skip(1));
            }
        }
        Ok(block)
    }
    /// Store disjoint cells below `cell`, or return its zones when they are uniform.
    fn cover(&mut self, cell: CellIndex, inherited: &Zones) -> Option<Zones> {
        let key = address::address(cell).1;
        let mut zones = inherited.clone();
        zones.extend(self.zones.get(&key).into_iter().flatten());
        if !self.split.contains(&key) {
            return Some(zones);
        }
        let below = Resolution::try_from(u8::from(cell.resolution()) + 1).ok()?;
        let children: Vec<_> = cell
            .children(below)
            .map(|child| (child, self.cover(child, &zones)))
            .collect();
        let first = children.first().and_then(|(_, zones)| zones.clone());
        if first.is_some() && children.iter().all(|(_, zones)| *zones == first) {
            return first;
        }
        for (child, zones) in children {
            self.store(child, zones);
        }
        None
    }
    fn store(&mut self, cell: CellIndex, zones: Option<Zones>) {
        if let Some(zones) = zones.filter(|zones| !zones.is_empty()) {
            self.stored.push((address::address(cell).1, zones));
        }
    }
}

/// Write the cells shards and fill `metadata.timezone_sets`.
pub(crate) fn emit(
    data: &Dataset,
    stage: &Path,
    manifest: &mut Manifest,
    metadata: &mut Metadata,
    target: usize,
) -> Result<()> {
    let (names, rows) = load(data)?;
    let mut sets = BTreeMap::<Zones, u32>::new();
    let mut shard = Blocks::default();
    let mut count = 0;
    for chunk in rows.chunk_by(|a, b| a.0 == b.0) {
        let Some(&(number, _, _)) = chunk.first() else {
            continue;
        };
        let root = address::cell_at(number, 0)?;
        let mut block = Block::new(number, chunk)?;
        let uniform = block.cover(root, &Zones::new());
        block.store(root, uniform);
        let mut labels = Vec::with_capacity(block.stored.len());
        for (key, zones) in block.stored {
            let reference = if let Some(reference) = sets.get(&zones) {
                *reference
            } else {
                let mut set: Vec<String> = zones
                    .iter()
                    .filter_map(|zone| names.get(usize::from(*zone)).cloned())
                    .collect();
                set.sort_unstable();
                let reference = u32::try_from(metadata.timezone_sets.len())
                    .map_err(|_| Error::Input("Too many timezone sets".into()))?;
                metadata.timezone_sets.push(set);
                sets.insert(zones, reference);
                reference
            };
            labels.push((key, Label([0, 0, 0, 0, reference])));
        }
        labels.sort_unstable();
        if !shard.is_empty() && shard.len() + block_bytes(&labels) > target {
            emission::emit_cells(stage, manifest, &mut count, &shard)?;
            shard = Blocks::default();
        }
        shard.push(number, &labels)?;
    }
    emission::emit_cells(stage, manifest, &mut count, &shard)
}
