//! A scripted, fictional drive used to run and demonstrate the app without a GPS receiver.

use std::collections::BTreeMap;

use sha2::{Digest, Sha256};

use crate::fix::GpsFix;
use crate::geo::{bearing_deg, haversine_m};
use crate::maxspeed::SpeedLimit;
use crate::packages::{AreaEntry, AreaKind, BlockEntry, FileEntry, write_manifest};
use crate::source;
use crate::streets::{
    BlockBuilder, BuiltBlock, CellId, LimitBlock, StreetBlock, StreetIndex, StreetMatcher, Tile,
    quantize, store_frame,
};

/// A fictional street of the demo world.
#[derive(Debug, Clone, Copy)]
pub struct DemoStreet {
    /// Invented street name.
    pub name: &'static str,
    /// Speed limit of the street.
    pub limit: SpeedLimit,
    /// The street's line as (latitude, longitude) pairs.
    pub points: &'static [(f64, f64)],
}

/// Connected fictional streets around 0.5° N, 0.5° E; the simulated drive follows them in order.
const DEMO_STREETS: [DemoStreet; 5] = [
    DemoStreet {
        name: "Harbour Road",
        limit: SpeedLimit::Kmh(50),
        points: &[(0.5000, 0.5000), (0.5000, 0.5040)],
    },
    DemoStreet {
        name: "Mill Lane",
        limit: SpeedLimit::Kmh(50),
        points: &[(0.5000, 0.5040), (0.5015, 0.5046), (0.5030, 0.5060)],
    },
    DemoStreet {
        name: "Old Quarry Road",
        limit: SpeedLimit::Kmh(90),
        points: &[(0.5030, 0.5060), (0.5060, 0.5120), (0.5070, 0.5180)],
    },
    DemoStreet {
        name: "Ring Road",
        limit: SpeedLimit::Kmh(130),
        points: &[(0.5070, 0.5180), (0.5070, 0.5400)],
    },
    DemoStreet {
        name: "Station Street",
        limit: SpeedLimit::Kmh(30),
        points: &[(0.5070, 0.5400), (0.5040, 0.5400), (0.5040, 0.5380)],
    },
];

/// Invented streets in two neighbouring tiles, so that the demo data set has several blocks.
const DEMO_OUTSKIRTS: [DemoStreet; 2] = [
    DemoStreet {
        name: "Coast Highway",
        limit: SpeedLimit::Kmh(110),
        points: &[(0.5000, 1.3000), (0.5100, 1.3200)],
    },
    DemoStreet {
        name: "Summit Road",
        limit: SpeedLimit::Kmh(70),
        points: &[(1.3000, 0.5000), (1.3200, 0.5100)],
    },
];

/// Release tag of the fictional data set.
const DEMO_RELEASE: &str = "data-demo";

/// Speed profile of the drive: (seconds, km/h) keyframes joined by straight lines.
/// Standstill, town, country road, motorway above 130 km/h, slow street, stop.
const SPEED_KEYFRAMES: [(f64, f64); 12] = [
    (0.0, 0.0),
    (3.0, 0.0),
    (10.0, 48.0),
    (60.0, 48.0),
    (72.0, 88.0),
    (118.0, 88.0),
    (132.0, 136.0),
    (175.0, 136.0),
    (195.0, 30.0),
    (260.0, 30.0),
    (268.0, 0.0),
    (275.0, 0.0),
];

/// The fictional streets used by the simulator and by tests.
pub fn demo_streets() -> &'static [DemoStreet] {
    &DEMO_STREETS
}

#[derive(Debug, Clone, Copy)]
struct RoutePoint {
    latitude: f64,
    longitude: f64,
    /// Distance from the start of the route.
    distance_m: f64,
}

#[derive(Debug, Clone, Copy)]
struct Keyframe {
    time_s: f64,
    speed_mps: f64,
    /// Distance travelled when this keyframe is reached.
    distance_m: f64,
}

/// A deterministic, looping drive along the demo streets.
#[derive(Debug, Clone)]
pub struct Simulation {
    route: Vec<RoutePoint>,
    keyframes: Vec<Keyframe>,
}

impl Simulation {
    /// The demo drive: about four and a half minutes, then it starts again.
    pub fn demo() -> Self {
        let mut route: Vec<RoutePoint> = Vec::new();
        for &(latitude, longitude) in DEMO_STREETS.iter().flat_map(|street| street.points) {
            let distance_m = match route.last() {
                // The junction between two streets appears in both.
                Some(last) if last.latitude == latitude && last.longitude == longitude => continue,
                Some(last) => {
                    last.distance_m
                        + haversine_m(last.latitude, last.longitude, latitude, longitude)
                }
                None => 0.0,
            };
            route.push(RoutePoint {
                latitude,
                longitude,
                distance_m,
            });
        }

        let mut keyframes: Vec<Keyframe> = Vec::with_capacity(SPEED_KEYFRAMES.len());
        for &(time_s, kmh) in &SPEED_KEYFRAMES {
            let speed_mps = kmh / 3.6;
            let distance_m = keyframes.last().map_or(0.0, |last| {
                last.distance_m + (last.speed_mps + speed_mps) / 2.0 * (time_s - last.time_s)
            });
            keyframes.push(Keyframe {
                time_s,
                speed_mps,
                distance_m,
            });
        }
        Self { route, keyframes }
    }

    /// Length of one loop in milliseconds.
    pub fn duration_ms(&self) -> u64 {
        self.keyframes
            .last()
            .map_or(1, |last| (last.time_s * 1000.0) as u64)
    }

    /// The fix at a given elapsed time: a pure function of time, so runs are reproducible.
    pub fn fix_at(&self, elapsed_ms: u64) -> GpsFix {
        let time_s = (elapsed_ms % self.duration_ms()) as f64 / 1000.0;
        let (speed_mps, travelled_m) = self.motion_at(time_s);
        let (latitude, longitude, bearing) = self.position_at(travelled_m);
        GpsFix {
            monotonic_ms: elapsed_ms,
            latitude,
            longitude,
            speed_mps: Some(speed_mps as f32),
            bearing_deg: Some(bearing as f32),
            accuracy_m: Some((4.5 + 1.5 * (time_s * 0.35).sin()) as f32),
        }
    }

    /// Speed and travelled distance at a time within the loop.
    fn motion_at(&self, time_s: f64) -> (f64, f64) {
        let next = self
            .keyframes
            .partition_point(|keyframe| keyframe.time_s <= time_s)
            .clamp(1, self.keyframes.len() - 1);
        let (from, to) = (self.keyframes[next - 1], self.keyframes[next]);
        let elapsed_s = (time_s - from.time_s).clamp(0.0, to.time_s - from.time_s);
        let acceleration = (to.speed_mps - from.speed_mps) / (to.time_s - from.time_s);
        (
            from.speed_mps + acceleration * elapsed_s,
            from.distance_m + from.speed_mps * elapsed_s + 0.5 * acceleration * elapsed_s.powi(2),
        )
    }

    /// Position and bearing at a distance from the start of the route.
    fn position_at(&self, travelled_m: f64) -> (f64, f64, f64) {
        let next = self
            .route
            .partition_point(|point| point.distance_m <= travelled_m)
            .clamp(1, self.route.len() - 1);
        let (from, to) = (self.route[next - 1], self.route[next]);
        let along =
            ((travelled_m - from.distance_m) / (to.distance_m - from.distance_m)).clamp(0.0, 1.0);
        (
            from.latitude + (to.latitude - from.latitude) * along,
            from.longitude + (to.longitude - from.longitude) * along,
            bearing_deg(from.latitude, from.longitude, to.latitude, to.longitude),
        )
    }
}

/// The demo streets as real street data, built in memory with the same format as the
/// downloadable files, behind the same matcher as on a phone.
pub fn demo_street_source() -> StreetMatcher {
    let block = demo_block(&DEMO_STREETS).and_then(|(_, built)| {
        let streets = StreetBlock::from_bytes(built.streets).ok()?;
        let limits = built
            .limits
            .and_then(|limits| LimitBlock::from_bytes(limits).ok());
        Some((streets, limits))
    });
    StreetMatcher::new(StreetIndex::from_blocks(block.into_iter().collect()))
}

/// Builds the block of the tile that holds the first of `streets`.
fn demo_block(streets: &[DemoStreet]) -> Option<(Tile, BuiltBlock)> {
    let (latitude, longitude) = *streets.first()?.points.first()?;
    let (x, y) = quantize(latitude, longitude);
    let tile = Tile::containing(CellId::containing(x, y), 4);
    let mut builder = BlockBuilder::new(tile);
    for street in streets {
        let line: Vec<(i32, i32)> = street
            .points
            .iter()
            .map(|&(latitude, longitude)| quantize(latitude, longitude))
            .collect();
        builder.add_street(street.name, Some(street.limit), &line);
    }
    let built = builder.finish(&mut |blob| store_frame(blob)).ok()?;
    Some((tile, built))
}

/// A fictional data set for the simulator: the address and the content of every file a
/// repository would publish, the list of areas first. Three blocks, shared between areas the
/// way real ones are.
pub fn demo_downloads() -> Vec<(String, Vec<u8>)> {
    let describe = |bytes: &[u8]| FileEntry {
        size: bytes.len() as u64,
        sha256: Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    };
    let groups: [&[DemoStreet]; 3] = [&DEMO_STREETS, &DEMO_OUTSKIRTS[..1], &DEMO_OUTSKIRTS[1..]];
    let mut files = Vec::new();
    let mut blocks = Vec::new();
    for (tile, built) in groups.iter().filter_map(|streets| demo_block(streets)) {
        blocks.push(BlockEntry {
            id: tile.id(),
            release: 0,
            streets: describe(&built.streets),
            limits: built.limits.as_deref().map(describe),
        });
        let name = format!("{}.streets", tile.id());
        files.push((source::asset_url(DEMO_RELEASE, &name), built.streets));
        if let Some(limits) = built.limits {
            let name = format!("{}.limits", tile.id());
            files.push((source::asset_url(DEMO_RELEASE, &name), limits));
        }
    }
    let area = |id: &str, parent: Option<&str>, name: &str, kind, blocks: &[usize]| AreaEntry {
        id: id.to_owned(),
        parent: parent.map(str::to_owned),
        name: name.to_owned(),
        names: BTreeMap::new(),
        kind,
        blocks: blocks.to_vec(),
    };
    let coast = Some("demo/coast");
    let mut areas = [
        area("demo", None, "Demoland", AreaKind::Continent, &[]),
        area(
            "demo/coast",
            Some("demo"),
            "Coastland",
            AreaKind::Country,
            &[],
        ),
        area(
            "demo/coast/harbour",
            coast,
            "Harbour County",
            AreaKind::Region,
            &[0],
        ),
        area(
            "demo/coast/quarry",
            coast,
            "Quarry County",
            AreaKind::Region,
            &[0, 1],
        ),
        area(
            "demo/hills",
            Some("demo"),
            "Hillmark",
            AreaKind::Country,
            &[1, 2],
        ),
    ];
    // Names in two other languages, as real lists have: a list is then sorted in the alphabet
    // of the language it is shown in.
    let translations = [
        ("demo/coast", "Littoral", "Çakıllı Kıyı"),
        ("demo/coast/harbour", "Port-Neuf", "Liman İlçesi"),
        ("demo/coast/quarry", "Grandes Carrières", "Taş Ocağı"),
        ("demo/hills", "Éperon", "Dağ Ülkesi"),
    ];
    for (id, french, turkish) in translations {
        for area in areas.iter_mut().filter(|area| area.id == id) {
            area.names.insert("fr".to_owned(), french.to_owned());
            area.names.insert("tr".to_owned(), turkish.to_owned());
        }
    }
    let manifest = write_manifest(
        "2026-01-01",
        "Fictional data for the simulator",
        &[DEMO_RELEASE.to_owned()],
        &blocks,
        &areas,
    );
    files.insert(0, (source::manifest_url(), manifest.into_bytes()));
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    fn street_at(simulation: &Simulation, seconds: u64) -> Option<String> {
        use crate::dashboard::StreetSource;
        demo_street_source()
            .locate(&simulation.fix_at(seconds * 1000))
            .map(|found| found.name)
    }

    #[test]
    fn the_drive_is_deterministic_and_loops() {
        let simulation = Simulation::demo();
        assert_eq!(simulation.duration_ms(), 275_000);
        assert_eq!(simulation.fix_at(42_500), Simulation::demo().fix_at(42_500));
        let (first, looped) = (
            simulation.fix_at(42_500),
            simulation.fix_at(275_000 + 42_500),
        );
        assert_eq!(
            (first.latitude, first.longitude),
            (looped.latitude, looped.longitude)
        );
        assert_eq!(first.speed_mps, looped.speed_mps);
    }

    #[test]
    fn the_speed_profile_goes_from_standstill_to_motorway() {
        let simulation = Simulation::demo();
        assert_eq!(simulation.fix_at(1_000).speed_mps, Some(0.0));
        let motorway = f64::from(simulation.fix_at(150_000).speed_mps.unwrap()) * 3.6;
        assert!((motorway - 136.0).abs() < 0.01);
        assert_eq!(simulation.fix_at(272_000).speed_mps, Some(0.0));
    }

    #[test]
    fn the_route_is_longer_than_the_drive() {
        let simulation = Simulation::demo();
        let driven = simulation.keyframes.last().unwrap().distance_m;
        let route = simulation.route.last().unwrap().distance_m;
        assert!((driven - 5160.6).abs() < 0.1);
        assert!(route > driven + 50.0);
    }

    #[test]
    fn street_names_change_along_the_drive() {
        let simulation = Simulation::demo();
        assert_eq!(street_at(&simulation, 5).as_deref(), Some("Harbour Road"));
        assert_eq!(street_at(&simulation, 50).as_deref(), Some("Mill Lane"));
        assert_eq!(
            street_at(&simulation, 100).as_deref(),
            Some("Old Quarry Road")
        );
        assert_eq!(street_at(&simulation, 150).as_deref(), Some("Ring Road"));
        assert_eq!(
            street_at(&simulation, 240).as_deref(),
            Some("Station Street")
        );
    }

    #[test]
    fn far_from_every_street_there_is_no_name() {
        use crate::dashboard::StreetSource;
        let away = GpsFix {
            latitude: 0.6,
            ..Simulation::demo().fix_at(0)
        };
        assert_eq!(demo_street_source().locate(&away), None);
    }
}
