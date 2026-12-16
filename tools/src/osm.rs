//! Reads an OpenStreetMap extract (`.osm.pbf`) and keeps what the street data needs: the named
//! streets, their speed limit and their line. Everything else in the file is ignored.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use needle_core::maxspeed::{SpeedLimit, parse_maxspeed};
use osmpbf::{BlobDecode, BlobReader, PrimitiveBlock};
use rayon::prelude::*;

use crate::Failure;
use crate::geometry::{Point, quantize7, split_at_antimeridian};

/// The `highway=*` values kept: what a vehicle or a bicycle travels on. Footpaths, steps and
/// hiking paths are left out, because a driver must not be told the name of the path that runs
/// along the road; so is everything that is not a road yet or any more.
const KEPT_HIGHWAYS: [&str; 19] = [
    "motorway",
    "motorway_link",
    "trunk",
    "trunk_link",
    "primary",
    "primary_link",
    "secondary",
    "secondary_link",
    "tertiary",
    "tertiary_link",
    "unclassified",
    "residential",
    "living_street",
    "service",
    "pedestrian",
    "track",
    "cycleway",
    "busway",
    "road",
];

/// The roads that are known by their number when they have no name ("A 6", "B 27").
const NUMBERED_HIGHWAYS: [&str; 5] = ["motorway", "trunk", "primary", "secondary", "tertiary"];

/// One street line, in quanta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Street {
    /// Identifier of the OpenStreetMap way.
    pub id: i64,
    /// Number of this piece of the way; a way is cut where its line is interrupted.
    pub part: u16,
    /// The name shown to the user.
    pub name: String,
    /// The speed limit as the data files store it; 0 when unknown.
    pub limit: u8,
    /// The line.
    pub points: Vec<Point>,
}

/// What reading an extract found.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    /// Ways tagged `highway=*`.
    pub highways: u64,
    /// Streets kept.
    pub kept: u64,
    /// Streets kept that have a usable speed limit.
    pub with_limit: u64,
    /// Points of kept streets whose position the extract does not hold.
    pub missing_points: u64,
}

/// Decides from its tags whether a way is a street to keep. Returns the name to show and the
/// speed limit code.
pub fn street_of<'a>(tags: impl Iterator<Item = (&'a str, &'a str)>) -> Option<(&'a str, u8)> {
    let (mut highway, mut name, mut number, mut maxspeed) = (None, None, None, None);
    let (mut area, mut unnamed) = (false, false);
    for (key, value) in tags {
        match key {
            "highway" => highway = Some(value),
            "name" => name = Some(value.trim()),
            // A road with several numbers is shown under the first.
            "ref" => number = value.split(';').next().map(str::trim),
            "maxspeed" => maxspeed = Some(value),
            "area" => area = value == "yes",
            "noname" => unnamed = value == "yes",
            _ => {}
        }
    }
    let highway = highway.filter(|highway| KEPT_HIGHWAYS.contains(highway))?;
    // A square drawn as an outline is not a line to follow.
    if area {
        return None;
    }
    let numbered = !unnamed && NUMBERED_HIGHWAYS.contains(&highway);
    let label = name
        .filter(|name| !name.is_empty())
        .or_else(|| number.filter(|number| numbered && !number.is_empty()))?;
    let limit = maxspeed.and_then(parse_maxspeed);
    Some((label, limit.map_or(0, SpeedLimit::to_code)))
}

/// A kept way before its points are known.
struct Way {
    id: i64,
    name: String,
    limit: u8,
    nodes: Vec<i64>,
}

/// Runs `visit` on every data block of the file, on all processor cores, and merges the
/// results. The blocks come in no particular order.
fn for_blocks<T: Send>(
    path: &Path,
    visit: impl Fn(&PrimitiveBlock) -> T + Sync,
    empty: impl Fn() -> T + Sync + Send,
    merge: impl Fn(T, T) -> T + Sync,
) -> Result<T, Failure> {
    let merged = BlobReader::from_path(path)?
        .par_bridge()
        .map(|blob| match blob?.decode()? {
            BlobDecode::OsmData(block) => Ok(visit(&block)),
            BlobDecode::OsmHeader(_) | BlobDecode::Unknown(_) => Ok(empty()),
        })
        .try_reduce(&empty, |first, second| Ok(merge(first, second)));
    merged.map_err(|error: osmpbf::Error| error.into())
}

/// A position not found (yet) in the extract.
const MISSING: u64 = u64::MAX;

/// Reads the streets of an extract. The result does not depend on the order in which the file
/// is read: streets come sorted by way.
pub fn read_streets(path: &Path) -> Result<(Vec<Street>, Stats), Failure> {
    // First pass: the ways worth keeping, with the nodes they go through.
    let (mut ways, highways) = for_blocks(
        path,
        |block| {
            let mut ways = Vec::new();
            let mut highways = 0;
            for way in block.groups().flat_map(|group| group.ways()) {
                highways += u64::from(way.tags().any(|(key, _)| key == "highway"));
                if let Some((name, limit)) = street_of(way.tags()) {
                    ways.push(Way {
                        id: way.id(),
                        name: name.to_owned(),
                        limit,
                        nodes: way.refs().collect(),
                    });
                }
            }
            (ways, highways)
        },
        || (Vec::new(), 0),
        |(mut ways, highways), (mut more, more_highways)| {
            ways.append(&mut more);
            (ways, highways + more_highways)
        },
    )?;
    ways.sort_unstable_by_key(|way| way.id);

    // Second pass: the positions of those nodes only.
    let mut wanted: Vec<i64> = ways.iter().flat_map(|way| &way.nodes).copied().collect();
    wanted.sort_unstable();
    wanted.dedup();
    let positions: Vec<AtomicU64> = wanted.iter().map(|_| AtomicU64::new(MISSING)).collect();
    let store = |slot: usize, latitude7: i32, longitude7: i32| {
        let packed = u64::from(latitude7 as u32) << 32 | u64::from(longitude7 as u32);
        positions[slot].store(packed, Ordering::Relaxed);
    };
    for_blocks(
        path,
        |block| {
            for group in block.groups() {
                // Nodes are stored by increasing identifier: only a small window of the wanted
                // ones can be in a group.
                let ids = group.dense_nodes().map(|node| node.id());
                let (low, high) = ids.fold((i64::MAX, i64::MIN), |(low, high), id| {
                    (low.min(id), high.max(id))
                });
                let start = wanted.partition_point(|id| *id < low);
                let window = &wanted[start..wanted.partition_point(|id| *id <= high).max(start)];
                if !window.is_empty() {
                    for node in group.dense_nodes() {
                        if let Ok(slot) = window.binary_search(&node.id()) {
                            store(start + slot, node.decimicro_lat(), node.decimicro_lon());
                        }
                    }
                }
                for node in group.nodes() {
                    if let Ok(slot) = wanted.binary_search(&node.id()) {
                        store(slot, node.decimicro_lat(), node.decimicro_lon());
                    }
                }
            }
        },
        || (),
        |(), ()| (),
    )?;

    let position = |node: i64| {
        let slot = wanted.binary_search(&node).ok()?;
        let packed = positions[slot].load(Ordering::Relaxed);
        (packed != MISSING).then(|| quantize7((packed >> 32) as u32 as i32, packed as u32 as i32))
    };
    let mut stats = Stats {
        highways,
        ..Stats::default()
    };
    let mut streets = Vec::new();
    for way in ways {
        // A way is cut where a node is missing: joining its neighbours would invent a line.
        let mut runs: Vec<Vec<Point>> = vec![Vec::new()];
        for node in &way.nodes {
            match position(*node) {
                Some(point) => {
                    if let Some(run) = runs.last_mut()
                        && run.last() != Some(&point)
                    {
                        run.push(point);
                    }
                }
                None => {
                    stats.missing_points += 1;
                    runs.push(Vec::new());
                }
            }
        }
        let pieces = runs.iter().flat_map(|run| split_at_antimeridian(run));
        let before = streets.len();
        for (part, points) in pieces.enumerate() {
            streets.push(Street {
                id: way.id,
                part: u16::try_from(part).unwrap_or(u16::MAX),
                name: way.name.clone(),
                limit: way.limit,
                points,
            });
        }
        if streets.len() > before {
            stats.kept += 1;
            stats.with_limit += u64::from(way.limit != 0);
        }
    }
    Ok((streets, stats))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn street(tags: &[(&'static str, &'static str)]) -> Option<(&'static str, u8)> {
        street_of(tags.iter().copied())
    }

    #[test]
    fn named_roads_are_kept_with_their_limit() {
        let kept = street(&[
            ("highway", "residential"),
            ("name", " Mill Lane "),
            ("maxspeed", "30"),
        ]);
        let limit = SpeedLimit::Kmh(30).to_code();
        assert_eq!(kept, Some(("Mill Lane", limit)));
        let miles = street(&[
            ("highway", "primary"),
            ("name", "High Street"),
            ("maxspeed", "30 mph"),
        ]);
        assert_eq!(miles, Some(("High Street", SpeedLimit::Mph(30).to_code())));
        // A limit that is not a number is no limit.
        let walk = street(&[
            ("highway", "living_street"),
            ("name", "Row"),
            ("maxspeed", "walk"),
        ]);
        assert_eq!(walk, Some(("Row", 0)));
    }

    #[test]
    fn unnamed_and_unsuitable_ways_are_dropped() {
        assert_eq!(street(&[("highway", "residential")]), None);
        assert_eq!(street(&[("highway", "residential"), ("name", "  ")]), None);
        assert_eq!(street(&[("name", "River")]), None);
        assert_eq!(
            street(&[("highway", "footway"), ("name", "Promenade")]),
            None
        );
        assert_eq!(street(&[("highway", "proposed"), ("name", "Bypass")]), None);
        let square = [
            ("highway", "pedestrian"),
            ("name", "Square"),
            ("area", "yes"),
        ];
        assert_eq!(street(&square), None);
    }

    #[test]
    fn major_roads_fall_back_to_their_number() {
        let motorway = [("highway", "motorway"), ("ref", "A 6;A 10")];
        assert_eq!(street(&motorway), Some(("A 6", 0)));
        let named = [
            ("highway", "motorway"),
            ("ref", "A 6"),
            ("name", "Ring Road"),
        ];
        assert_eq!(street(&named), Some(("Ring Road", 0)));
        // A small street is not known by a number, and "no name" is respected.
        assert_eq!(street(&[("highway", "residential"), ("ref", "C 12")]), None);
        let unnamed = [("highway", "primary"), ("ref", "D 9"), ("noname", "yes")];
        assert_eq!(street(&unnamed), None);
    }
}
