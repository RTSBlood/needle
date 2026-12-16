//! Builds the data blocks of one root tile: joins and simplifies the streets, cuts the root
//! into tiles of a bounded weight, encodes each tile and reads it back the way the app does.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use needle_core::maxspeed::SpeedLimit;
use needle_core::streets::{BlockBuilder, BuiltBlock, CellId, LimitBlock, StreetBlock, Tile};

use crate::Failure;
use crate::chains::{self, Line};
use crate::geometry::{simplify, touched_cells};
use crate::osm::Street;

/// How blocks are made.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    /// A tile heavier than this is cut in four. The weight of a tile is about the number of
    /// points of its streets; 400 000 points make a file of about one megabyte.
    pub max_weight: u64,
    /// Points closer than this to the simplified line are dropped, in metres.
    pub tolerance_m: f64,
    /// Level of the zstd compression.
    pub compression: i32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            max_weight: 400_000,
            tolerance_m: 5.0,
            compression: 19,
        }
    }
}

/// One finished block.
#[derive(Debug)]
pub struct Built {
    /// The tile the block covers.
    pub tile: Tile,
    /// Content of the `.streets` file.
    pub streets: Vec<u8>,
    /// Content of the `.limits` file, when a street of the block has a limit.
    pub limits: Option<Vec<u8>>,
    /// The areas that have streets in the block, as given with the input.
    pub areas: BTreeSet<usize>,
}

/// Position of a cell in the square grid of a root tile, row by row.
fn slot(root: Tile, cell: CellId) -> Option<usize> {
    let (column, row) = root.offset_of(cell)?;
    Some((usize::from(row) << root.level) + usize::from(column))
}

/// The four tiles a tile is cut into.
fn quarters(tile: Tile) -> [Tile; 4] {
    let quarter = |x: u32, y: u32| Tile {
        level: tile.level - 1,
        x: tile.x * 2 + x,
        y: tile.y * 2 + y,
    };
    [quarter(0, 0), quarter(1, 0), quarter(0, 1), quarter(1, 1)]
}

/// The cells of a tile that lie in the root's grid, as positions in `weights`.
fn slots(root: Tile, tile: Tile) -> impl Iterator<Item = usize> {
    let side = 1u16 << tile.level;
    let cells = (0..side).flat_map(move |row| (0..side).map(move |column| (column, row)));
    cells.filter_map(move |(column, row)| slot(root, tile.cell_at(column, row)?))
}

/// Cuts a tile until no part is heavier than `max_weight`, down to single cells. Parts without
/// streets are left out.
fn cut(root: Tile, tile: Tile, weights: &[u64], max_weight: u64, leaves: &mut Vec<Tile>) {
    let weight: u64 = slots(root, tile).map(|slot| weights[slot]).sum();
    if weight == 0 {
        return;
    }
    if weight <= max_weight || tile.level == 0 {
        leaves.push(tile);
        return;
    }
    for quarter in quarters(tile) {
        cut(root, quarter, weights, max_weight, leaves);
    }
}

/// Builds the blocks of a root tile from the streets of every area that touches it. `inputs`
/// pairs each area with its streets; a street present in several areas is used once.
pub fn build_root(
    root: Tile,
    inputs: Vec<(usize, Vec<Street>)>,
    settings: &Settings,
) -> Result<Vec<Built>, Failure> {
    // One copy of each street, and the areas that have streets in each cell.
    let mut streets: BTreeMap<(i64, u16), Street> = BTreeMap::new();
    let mut cell_areas: HashMap<CellId, BTreeSet<usize>> = HashMap::new();
    for (area, area_streets) in inputs {
        for street in area_streets {
            for cell in touched_cells(&street.points) {
                cell_areas.entry(cell).or_default().insert(area);
            }
            streets.entry((street.id, street.part)).or_insert(street);
        }
    }

    let lines = streets.into_values().map(|street| Line {
        name: street.name,
        limit: street.limit,
        points: street.points,
    });
    let mut lines = chains::join(lines.collect());
    for line in &mut lines {
        line.points = simplify(&line.points, settings.tolerance_m);
    }

    // The weight of each cell: the points of the streets in it, and one for every street that
    // only passes through.
    let mut weights = vec![0u64; 1 << (2 * root.level)];
    let mut line_slots: Vec<Vec<usize>> = Vec::with_capacity(lines.len());
    for line in &lines {
        let cells = touched_cells(&line.points);
        let slots: Vec<usize> = cells.iter().filter_map(|cell| slot(root, *cell)).collect();
        for slot in &slots {
            weights[*slot] += 1;
        }
        let points = line.points.iter();
        for slot in points.filter_map(|point| slot(root, CellId::containing(point.0, point.1))) {
            weights[slot] += 1;
        }
        line_slots.push(slots);
    }

    let mut leaves = Vec::new();
    cut(root, root, &weights, settings.max_weight, &mut leaves);
    let mut leaf_of_slot = vec![usize::MAX; weights.len()];
    for (leaf, tile) in leaves.iter().enumerate() {
        for slot in slots(root, *tile) {
            leaf_of_slot[slot] = leaf;
        }
    }
    let mut builders: Vec<BlockBuilder> =
        leaves.iter().map(|tile| BlockBuilder::new(*tile)).collect();
    for (line, slots) in lines.iter().zip(&line_slots) {
        let touched: BTreeSet<usize> = slots.iter().map(|slot| leaf_of_slot[*slot]).collect();
        for leaf in touched {
            // The builder keeps the part of the line that lies in its tile.
            builders[leaf].add_street(&line.name, SpeedLimit::from_code(line.limit), &line.points);
        }
    }

    let mut compressor = zstd::bulk::Compressor::new(settings.compression)?;
    let mut blocks = Vec::new();
    for (tile, builder) in leaves.into_iter().zip(builders) {
        // A tile that streets only seemed to touch stays empty.
        if builder.is_empty() {
            continue;
        }
        let mut failure = None;
        let block = builder.finish(&mut |blob| {
            compressor.compress(blob).unwrap_or_else(|error| {
                failure.get_or_insert(error);
                Vec::new()
            })
        })?;
        if let Some(failure) = failure {
            return Err(failure.into());
        }
        let cells = read_back(tile, &block)?;
        let areas = cells.iter().filter_map(|cell| cell_areas.get(cell));
        blocks.push(Built {
            tile,
            areas: areas.flatten().copied().collect(),
            streets: block.streets,
            limits: block.limits,
        });
    }
    Ok(blocks)
}

/// Reads a block with the app's own reader, which decompresses with another implementation of
/// zstd than the one that wrote it, and checks that everything written is found. Returns the
/// cells of the block.
fn read_back(tile: Tile, block: &BuiltBlock) -> Result<Vec<CellId>, Failure> {
    let wrong = |what: &str| format!("block {}: {what} when read back", tile.id());
    let streets = StreetBlock::from_bytes(block.streets.clone())?;
    let limits = match &block.limits {
        Some(limits) => Some(LimitBlock::from_bytes(limits.clone())?),
        None => None,
    };
    if streets.tile() != tile || streets.name_count() != block.names {
        return Err(wrong("another tile or number of names").into());
    }
    if limits
        .as_ref()
        .is_some_and(|limits| limits.tile() != tile || limits.pairing_id() != streets.pairing_id())
    {
        return Err(wrong("limits that do not belong to the streets").into());
    }
    let cells: Vec<CellId> = streets.cells().collect();
    let mut segments = 0;
    for cell in &cells {
        let data = streets
            .load_cell(*cell)?
            .ok_or_else(|| wrong("a missing cell"))?;
        if data
            .segments
            .iter()
            .any(|segment| segment.name_id >= block.names)
        {
            return Err(wrong("a street without a name").into());
        }
        if let Some(limits) = &limits {
            limits.load_cell(*cell, data.segments.len())?;
        }
        segments += data.segments.len();
    }
    for chunk in 0..block.names.div_ceil(streets.names_per_chunk().max(1)) {
        streets.name_chunk(chunk)?;
    }
    if cells.len() != block.cells as usize || segments != block.segments as usize {
        return Err(wrong("another number of cells or segments").into());
    }
    Ok(cells)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: Tile = Tile {
        level: 6,
        x: 56,
        y: 28,
    };

    /// A street of `points` points going east from a position given in quanta from the
    /// south-west corner of the root tile.
    fn street(id: i64, name: &str, from: (i32, i32), points: i32) -> Street {
        let origin = (56 * 64 * 5_000, 28 * 64 * 5_000);
        // A zigzag that simplification keeps.
        let zigzag = (0..points).map(|step| (from.0 + step * 40, from.1 + (step % 2) * 40));
        Street {
            id,
            part: 0,
            name: name.to_owned(),
            limit: SpeedLimit::Kmh(50).to_code(),
            points: zigzag.map(|(x, y)| (origin.0 + x, origin.1 + y)).collect(),
        }
    }

    #[test]
    fn a_light_root_makes_one_block_and_a_heavy_one_is_cut() {
        let streets = vec![
            street(1, "Mill Lane", (1_000, 1_000), 50),
            street(2, "Harbour Road", (200_000, 200_000), 50),
        ];
        let settings = Settings::default();
        let whole = build_root(ROOT, vec![(0, streets.clone())], &settings).unwrap();
        assert_eq!(whole.len(), 1);
        assert_eq!(whole[0].tile, ROOT);
        assert!(whole[0].limits.is_some());

        // With a tiny limit every street gets a tile of its own, as small as needed.
        let tight = Settings {
            max_weight: 60,
            ..settings
        };
        let cut = build_root(ROOT, vec![(0, streets)], &tight).unwrap();
        assert_eq!(cut.len(), 2);
        assert!(cut.iter().all(|block| block.tile.level < ROOT.level));
        assert!(
            cut.iter()
                .all(|block| ROOT.contains(first_cell(block.tile)))
        );
        assert_ne!(cut[0].tile, cut[1].tile);
    }

    fn first_cell(tile: Tile) -> CellId {
        tile.cell_at(0, 0).unwrap()
    }

    #[test]
    fn a_street_in_two_areas_is_stored_once_and_counts_for_both() {
        let shared = street(7, "Border Street", (1_000, 1_000), 20);
        let own = street(8, "Inner Street", (300_000, 300_000), 20);
        let tight = Settings {
            max_weight: 30,
            ..Settings::default()
        };
        let inputs = vec![(3, vec![shared.clone(), own]), (5, vec![shared])];
        let blocks = build_root(ROOT, inputs, &tight).unwrap();
        assert_eq!(blocks.len(), 2);
        let areas: Vec<Vec<usize>> = blocks
            .iter()
            .map(|block| block.areas.iter().copied().collect())
            .collect();
        assert!(areas.contains(&vec![3, 5]) && areas.contains(&vec![3]));
        // The shared street was not doubled.
        let border = blocks.iter().find(|block| block.areas.len() == 2).unwrap();
        let block = StreetBlock::from_bytes(border.streets.clone()).unwrap();
        assert_eq!(block.segment_count(), 1);
    }

    #[test]
    fn the_same_streets_give_the_same_bytes() {
        let streets = vec![
            street(1, "Mill Lane", (1_000, 1_000), 50),
            street(2, "Harbour Road", (1_000, 3_000), 50),
            street(3, "Mill Lane", (1_000 + 49 * 40, 1_040), 30),
        ];
        let mut reversed = streets.clone();
        reversed.reverse();
        let settings = Settings::default();
        let first = build_root(ROOT, vec![(0, streets)], &settings).unwrap();
        let second = build_root(ROOT, vec![(0, reversed)], &settings).unwrap();
        assert_eq!(first[0].streets, second[0].streets);
        assert_eq!(first[0].limits, second[0].limits);
        // The two pieces of Mill Lane were joined: one segment less than there were ways.
        let block = StreetBlock::from_bytes(first[0].streets.clone()).unwrap();
        assert_eq!(block.name_count(), 2);
        assert_eq!(block.segment_count(), 2);
    }

    #[test]
    fn streets_outside_the_root_are_ignored() {
        let mut far = street(1, "Far Away", (1_000, 1_000), 10);
        for point in &mut far.points {
            point.0 += 64 * 5_000 * 3;
        }
        assert!(
            build_root(ROOT, vec![(0, vec![far])], &Settings::default())
                .unwrap()
                .is_empty()
        );
        assert!(
            build_root(ROOT, Vec::new(), &Settings::default())
                .unwrap()
                .is_empty()
        );
    }
}
