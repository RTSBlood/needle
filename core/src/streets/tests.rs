//! Tests of the street data as a whole, on a tiny fictional town.

use std::fs;

use super::*;
use crate::dashboard::StreetSource;
use crate::fix::GpsFix;
use crate::maxspeed::SpeedLimit;

/// A street of the test town: name, limit, and both ends as (latitude, longitude).
type Street = (&'static str, Option<SpeedLimit>, [(f64, f64); 2]);

/// The town's streets: two parallel east–west streets about 61 m apart, a north–south street
/// crossing both, and a road that continues into the next cell.
const TOWN: [Street; 4] = [
    (
        "Harbour Road",
        Some(SpeedLimit::Kmh(50)),
        [(0.5200, 0.5100), (0.5200, 0.5300)],
    ),
    (
        "Mill Lane",
        Some(SpeedLimit::Mph(30)),
        [(0.52055, 0.5100), (0.52055, 0.5300)],
    ),
    ("Station Street", None, [(0.5150, 0.5200), (0.5250, 0.5200)]),
    (
        "Ring Road",
        Some(SpeedLimit::Kmh(90)),
        [(0.5300, 0.5400), (0.5300, 0.5700)],
    ),
];

const WEST_CELL: CellId = CellId { x: 3610, y: 1810 };
const EAST_CELL: CellId = CellId { x: 3611, y: 1810 };

fn town_tile() -> Tile {
    Tile::containing(WEST_CELL, 4)
}

fn build(streets: impl Iterator<Item = Street>) -> BuiltBlock {
    let mut builder = BlockBuilder::new(town_tile());
    for (name, limit, ends) in streets {
        let points = ends.map(|(latitude, longitude)| quantize(latitude, longitude));
        builder.add_street(name, limit, &points);
    }
    builder.finish(&mut |data| store_frame(data)).unwrap()
}

fn town() -> BuiltBlock {
    build(TOWN.into_iter())
}

fn town_index() -> StreetIndex {
    let town = town();
    StreetIndex::from_blocks(vec![(
        StreetBlock::from_bytes(town.streets).unwrap(),
        town.limits
            .map(|limits| LimitBlock::from_bytes(limits).unwrap()),
    )])
}

fn fix(latitude: f64, longitude: f64, bearing_deg: Option<f32>) -> GpsFix {
    GpsFix {
        monotonic_ms: 0,
        latitude,
        longitude,
        speed_mps: Some(10.0),
        bearing_deg,
        accuracy_m: Some(10.0),
    }
}

/// A scratch directory removed when dropped.
struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let directory =
            std::env::temp_dir().join(format!("needle-test-{}-{name}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        Self(directory)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_block_reads_back_what_was_written() {
    let town = town();
    assert_eq!((town.cells, town.segments, town.names), (2, 5, 4));
    let block = StreetBlock::from_bytes(town.streets).unwrap();
    assert_eq!(block.tile(), town_tile());
    assert_eq!(
        block.cells().collect::<Vec<_>>(),
        vec![WEST_CELL, EAST_CELL]
    );
    assert_eq!((block.segment_count(), block.name_count()), (5, 4));

    // Names are stored once, sorted; segments are sorted by name.
    let names: Vec<String> = (0..4).map(|id| block.name(id).unwrap()).collect();
    assert_eq!(
        names,
        ["Harbour Road", "Mill Lane", "Ring Road", "Station Street"]
    );
    let west = block.load_cell(WEST_CELL).unwrap().unwrap();
    assert_eq!(west.first_segment, 0);
    let ids: Vec<u32> = west
        .segments
        .iter()
        .map(|segment| segment.name_id)
        .collect();
    assert_eq!(ids, [0, 1, 2, 3]);
    assert_eq!(
        west.segments[0].points,
        vec![quantize(0.5200, 0.5100), quantize(0.5200, 0.5300)]
    );

    // The road crossing the cell border is cut exactly on it.
    let border = quantize(0.5300, 0.5500);
    assert_eq!(west.segments[2].points.last(), Some(&border));
    let east = block.load_cell(EAST_CELL).unwrap().unwrap();
    assert_eq!(east.first_segment, 4);
    assert_eq!(
        east.segments[0].points,
        vec![border, quantize(0.5300, 0.5700)]
    );

    assert_eq!(block.load_cell(CellId { x: 3612, y: 1810 }).unwrap(), None);
    assert_eq!(block.load_cell(CellId { x: 0, y: 0 }).unwrap(), None);
}

#[test]
fn limits_live_in_their_own_file_with_one_code_per_segment() {
    let town = town();
    let streets = StreetBlock::from_bytes(town.streets).unwrap();
    let limits = LimitBlock::from_bytes(town.limits.unwrap()).unwrap();
    assert_eq!(limits.pairing_id(), streets.pairing_id());
    assert_eq!(limits.tile(), streets.tile());
    let codes = limits.load_cell(WEST_CELL, 4).unwrap().unwrap();
    assert_eq!(codes, [50, 190, 90, 0]);
    assert!(limits.load_cell(WEST_CELL, 3).is_err());

    // Without any known limit there is no limits file at all.
    let unlimited = build(TOWN.into_iter().map(|(name, _, ends)| (name, None, ends)));
    assert_eq!(unlimited.limits, None);
}

#[test]
fn the_same_streets_always_give_the_same_bytes() {
    assert_eq!(build(TOWN.into_iter().rev()), town());
}

#[test]
fn nearby_streets_are_found_nearest_first() {
    let mut index = town_index();
    // About 2 m north of Harbour Road, 59 m south of Mill Lane.
    let close = index.nearby(0.52002, 0.5150, 40.0);
    assert_eq!(close.len(), 1);
    assert_eq!(close[0].name, "Harbour Road");
    assert!((close[0].distance_m - 2.2).abs() < 0.5);
    assert_eq!(close[0].limit, Some(SpeedLimit::Kmh(50)));
    assert!((close[0].direction_deg - 90.0).abs() < 0.1);

    let wider: Vec<String> = index
        .nearby(0.52002, 0.5150, 80.0)
        .into_iter()
        .map(|candidate| candidate.name)
        .collect();
    assert_eq!(wider, ["Harbour Road", "Mill Lane"]);

    assert!(index.nearby(0.5400, 0.5150, 80.0).is_empty());
    assert!(index.nearby(10.0, 20.0, 80.0).is_empty());
    // A street cut at a cell border is found from either side.
    assert_eq!(index.nearby(0.5300, 0.5502, 30.0)[0].name, "Ring Road");
}

#[test]
fn files_are_found_and_mapped_from_a_directory() {
    let scratch = Scratch::new("streets");
    let town = town();
    let stem = town_tile().id();
    fs::write(scratch.0.join(format!("{stem}.streets")), &town.streets).unwrap();
    fs::write(
        scratch.0.join(format!("{stem}.limits")),
        town.limits.unwrap(),
    )
    .unwrap();
    fs::write(scratch.0.join("notes.txt"), "ignored").unwrap();

    let mut index = StreetIndex::open(&scratch.0, true).unwrap();
    assert!(!index.is_empty());
    let found = index.nearby(0.52055, 0.5150, 30.0);
    assert_eq!(found[0].name, "Mill Lane");
    assert_eq!(found[0].limit, Some(SpeedLimit::Mph(30)));
    assert!(index.problems().is_empty());
    index.close();

    // The limits module is optional: without it the names still work.
    let mut index = StreetIndex::open(&scratch.0, false).unwrap();
    let found = index.nearby(0.52055, 0.5150, 30.0);
    assert_eq!(
        (found[0].name.as_str(), found[0].limit),
        ("Mill Lane", None)
    );
    index.close();
}

#[test]
fn limits_of_another_block_are_ignored() {
    let other = build(TOWN.into_iter().take(2));
    let mut index = StreetIndex::from_blocks(vec![(
        StreetBlock::from_bytes(town().streets).unwrap(),
        Some(LimitBlock::from_bytes(other.limits.unwrap()).unwrap()),
    )]);
    let found = index.nearby(0.5200, 0.5150, 30.0);
    assert_eq!(
        (found[0].name.as_str(), found[0].limit),
        ("Harbour Road", None)
    );
}

#[test]
fn the_current_street_does_not_flicker() {
    let mut matcher = StreetMatcher::new(town_index());
    let found = matcher.locate(&fix(0.5200, 0.5150, Some(90.0)));
    assert_eq!(found.unwrap().name, "Harbour Road");
    // Between the two streets, slightly nearer to the other one: not enough to switch.
    for _ in 0..5 {
        let found = matcher.locate(&fix(0.52030, 0.5150, Some(90.0)));
        assert_eq!(found.unwrap().name, "Harbour Road");
    }
    // Clearly on the other street, which has been the better candidate for a while: switch.
    let found = matcher.locate(&fix(0.52055, 0.5150, Some(90.0))).unwrap();
    assert_eq!(found.name, "Mill Lane");
    assert_eq!(found.limit, Some(SpeedLimit::Mph(30)));
}

#[test]
fn a_new_street_needs_two_fixes_in_a_row() {
    let mut matcher = StreetMatcher::new(town_index());
    matcher.locate(&fix(0.5200, 0.5150, Some(90.0)));
    // One stray fix on the other street changes nothing...
    let found = matcher.locate(&fix(0.52055, 0.5150, Some(90.0)));
    assert_eq!(found.unwrap().name, "Harbour Road");
    let found = matcher.locate(&fix(0.5200, 0.5150, Some(90.0)));
    assert_eq!(found.unwrap().name, "Harbour Road");
    // ...two in a row do.
    matcher.locate(&fix(0.52055, 0.5150, Some(90.0)));
    let found = matcher.locate(&fix(0.52055, 0.5150, Some(90.0)));
    assert_eq!(found.unwrap().name, "Mill Lane");
}

#[test]
fn the_direction_of_travel_settles_a_crossing() {
    let crossing = (0.5200, 0.5200);
    let mut northbound = StreetMatcher::new(town_index());
    let found = northbound.locate(&fix(crossing.0, crossing.1, Some(0.0)));
    assert_eq!(found.unwrap().name, "Station Street");
    let mut eastbound = StreetMatcher::new(town_index());
    let found = eastbound.locate(&fix(crossing.0, crossing.1, Some(90.0)));
    assert_eq!(found.unwrap().name, "Harbour Road");
}

#[test]
fn the_name_is_cleared_after_leaving_every_street() {
    let mut matcher = StreetMatcher::new(town_index());
    assert!(matcher.locate(&fix(0.5200, 0.5150, None)).is_some());
    assert!(matcher.locate(&fix(0.5400, 0.5150, None)).is_some());
    assert!(matcher.locate(&fix(0.5400, 0.5150, None)).is_some());
    assert_eq!(matcher.locate(&fix(0.5400, 0.5150, None)), None);
}

#[test]
fn an_unknown_format_version_is_refused_cleanly() {
    let town = town();
    let mut streets = town.streets.clone();
    streets[8] = 2;
    assert!(matches!(
        StreetBlock::from_bytes(streets.clone()),
        Err(FormatError::UnsupportedVersion { found: 2 })
    ));
    let mut limits = town.limits.unwrap();
    limits[8] = 7;
    assert!(matches!(
        LimitBlock::from_bytes(limits),
        Err(FormatError::UnsupportedVersion { found: 7 })
    ));

    // On disk, such a file is reported and skipped; it is neither used nor touched.
    let scratch = Scratch::new("version");
    let path = scratch.0.join(format!("{}.streets", town_tile().id()));
    fs::write(&path, &streets).unwrap();
    let mut index = StreetIndex::open(&scratch.0, true).unwrap();
    assert!(index.nearby(0.5200, 0.5150, 30.0).is_empty());
    assert!(matches!(
        index.problems(),
        [(_, FormatError::UnsupportedVersion { found: 2 })]
    ));
    index.close();
    assert_eq!(fs::read(&path).unwrap(), streets);
}

#[test]
fn damaged_files_give_errors_not_panics() {
    let good = town().streets;
    assert!(matches!(
        StreetBlock::from_bytes(Vec::new()),
        Err(FormatError::BadMagic)
    ));
    let mut other_file = good.clone();
    other_file[0] = b'X';
    assert!(matches!(
        StreetBlock::from_bytes(other_file),
        Err(FormatError::BadMagic)
    ));
    assert!(matches!(
        StreetBlock::from_bytes(good[..40].to_vec()),
        Err(FormatError::Corrupt(_))
    ));
    let mut bad_header = good.clone();
    bad_header[20] ^= 0xFF;
    assert!(matches!(
        StreetBlock::from_bytes(bad_header),
        Err(FormatError::Corrupt("header checksum"))
    ));

    // A flipped byte in a blob is caught by its checksum when the cell is loaded.
    let mut bad_blob = good.clone();
    let last = bad_blob.len() - 1;
    bad_blob[last] ^= 0xFF;
    let block = StreetBlock::from_bytes(bad_blob).unwrap();
    assert!(block.load_cell(WEST_CELL).is_ok());
    assert!(block.name(3).is_err());

    // A file cut short still opens (its header is intact) but its last blob is out of reach.
    let cut = StreetBlock::from_bytes(good[..good.len() - 5].to_vec()).unwrap();
    assert!(matches!(cut.name(0), Err(FormatError::Corrupt(_))));

    // Every possible truncation is survived.
    for length in 0..good.len() {
        if let Ok(block) = StreetBlock::from_bytes(good[..length].to_vec()) {
            let _ = block.load_cell(WEST_CELL);
            let _ = block.load_cell(EAST_CELL);
            let _ = block.name(0);
        }
    }
}

#[test]
fn compressed_blocks_read_like_stored_ones() {
    use ruzstd::encoding::{CompressionLevel, compress_to_vec};

    let mut builder = BlockBuilder::new(town_tile());
    for (name, limit, ends) in TOWN {
        let points = ends.map(|(latitude, longitude)| quantize(latitude, longitude));
        builder.add_street(name, limit, &points);
    }
    let compressed = builder
        .finish(&mut |blob| compress_to_vec(blob, CompressionLevel::Fastest))
        .unwrap();
    let stored = StreetBlock::from_bytes(town().streets).unwrap();
    let block = StreetBlock::from_bytes(compressed.streets).unwrap();
    // The pairing id covers the decoded content, so it does not depend on the compressor.
    assert_eq!(block.pairing_id(), stored.pairing_id());
    for cell in [WEST_CELL, EAST_CELL] {
        assert_eq!(
            block.load_cell(cell).unwrap(),
            stored.load_cell(cell).unwrap()
        );
    }
    assert_eq!(block.name(2).unwrap(), "Ring Road");
    let limits = LimitBlock::from_bytes(compressed.limits.unwrap()).unwrap();
    assert_eq!(
        limits.load_cell(WEST_CELL, 4).unwrap().unwrap(),
        [50, 190, 90, 0]
    );
}
