//! Tests of the whole chain on a fictional map: from extracts written here, in OpenStreetMap's
//! own file format, to blocks that the app's code reads.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use needle_core::maxspeed::SpeedLimit;
use needle_core::packages::{
    AreaStatus, Installed, Job, Manifest, NetError, Piece, Store, Transport, area_status,
    fetch_manifest, install, install_plan,
};
use needle_core::streets::StreetIndex;

use crate::areas::Config;
use crate::blocks::Settings;
use crate::osm::read_streets;

fn put_number(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

/// A length-delimited field of a protocol buffer message.
fn put_field(out: &mut Vec<u8>, number: u64, content: &[u8]) {
    put_number(out, number << 3 | 2);
    put_number(out, content.len() as u64);
    out.extend_from_slice(content);
}

/// A plain integer field.
fn put_value(out: &mut Vec<u8>, number: u64, value: u64) {
    put_number(out, number << 3);
    put_number(out, value);
}

fn packed(values: impl IntoIterator<Item = u64>) -> Vec<u8> {
    let mut out = Vec::new();
    for value in values {
        put_number(&mut out, value);
    }
    out
}

/// Signed values stored as differences from one to the next.
fn differences(values: impl IntoIterator<Item = i64>) -> Vec<u8> {
    let mut last = 0;
    packed(values.into_iter().map(|value| {
        let difference = value - last;
        last = value;
        ((difference << 1) ^ (difference >> 63)) as u64
    }))
}

type Tags = &'static [(&'static str, &'static str)];

/// A fictional map: nodes as (identifier, latitude, longitude) and ways as (identifier, tags,
/// nodes).
#[derive(Clone, Default)]
struct Map {
    nodes: Vec<(i64, f64, f64)>,
    ways: Vec<(i64, Tags, Vec<i64>)>,
}

impl Map {
    /// The map as an `.osm.pbf` file: a header, then one block of nodes and ways.
    fn to_pbf(&self) -> Vec<u8> {
        let mut strings: Vec<&str> = vec![""];
        let mut string = |text: &'static str| {
            let known = strings.iter().position(|known| *known == text);
            known.unwrap_or_else(|| {
                strings.push(text);
                strings.len() - 1
            }) as u64
        };

        let mut ways = Vec::new();
        for (id, tags, nodes) in &self.ways {
            let mut way = Vec::new();
            put_value(&mut way, 1, *id as u64);
            put_field(
                &mut way,
                2,
                &packed(tags.iter().map(|(key, _)| string(key))),
            );
            put_field(
                &mut way,
                3,
                &packed(tags.iter().map(|(_, value)| string(value))),
            );
            put_field(&mut way, 8, &differences(nodes.iter().copied()));
            put_field(&mut ways, 3, &way);
        }

        // Positions in units of 100 nanodegrees, the default of the format.
        let unit = |degrees: f64| (degrees * 1e7).round() as i64;
        let mut dense = Vec::new();
        put_field(
            &mut dense,
            1,
            &differences(self.nodes.iter().map(|node| node.0)),
        );
        put_field(
            &mut dense,
            8,
            &differences(self.nodes.iter().map(|node| unit(node.1))),
        );
        put_field(
            &mut dense,
            9,
            &differences(self.nodes.iter().map(|node| unit(node.2))),
        );
        let mut nodes = Vec::new();
        put_field(&mut nodes, 2, &dense);

        let mut table = Vec::new();
        for text in &strings {
            put_field(&mut table, 1, text.as_bytes());
        }
        let mut data = Vec::new();
        put_field(&mut data, 1, &table);
        put_field(&mut data, 2, &nodes);
        put_field(&mut data, 2, &ways);

        let mut header = Vec::new();
        put_field(&mut header, 4, b"OsmSchema-V0.6");
        put_field(&mut header, 4, b"DenseNodes");

        let mut file = Vec::new();
        for (kind, content) in [("OSMHeader", header), ("OSMData", data)] {
            let mut blob = Vec::new();
            put_field(&mut blob, 1, &content);
            put_value(&mut blob, 2, content.len() as u64);
            let mut blob_header = Vec::new();
            put_field(&mut blob_header, 1, kind.as_bytes());
            put_value(&mut blob_header, 3, blob.len() as u64);
            file.extend_from_slice(&(blob_header.len() as u32).to_be_bytes());
            file.extend(blob_header);
            file.extend(blob);
        }
        file
    }
}

const RESIDENTIAL: Tags = &[("highway", "residential"), ("name", "Harbour Road")];
const MILL_LANE: Tags = &[
    ("highway", "tertiary"),
    ("name", "Mill Lane"),
    ("maxspeed", "30"),
];
const BORDER: Tags = &[("highway", "secondary"), ("name", "Border Street")];
const SUMMIT: Tags = &[
    ("highway", "primary"),
    ("name", "Summit Road"),
    ("maxspeed", "50 mph"),
];
const AVENUE: Tags = &[
    ("highway", "primary"),
    ("name", "Summit Avenue"),
    ("maxspeed", "50 mph"),
];

/// The west country. Its extract reaches a little beyond the border, as real ones do: Border
/// Street continues into the other country, and a root tile border runs at 2.4° E.
fn coast() -> Map {
    Map {
        nodes: vec![
            (1, 0.5000, 2.0000),
            (2, 0.5000, 2.0200),
            (3, 0.5200, 2.3800),
            (4, 0.5200, 2.4000),
            (5, 0.5200, 2.4200),
            (6, 0.6000, 2.0000),
            (7, 0.6000, 2.0100),
            (8, 0.6000, 2.0200),
            (9, 0.7000, 2.0000),
            (10, 0.7000, 2.0100),
            (11, 0.7000, 2.0300),
            (12, 0.7000, 2.0400),
        ],
        ways: vec![
            (10, RESIDENTIAL, vec![1, 2]),
            (20, BORDER, vec![3, 4, 5]),
            // One street drawn as two ways that meet at node 7.
            (12, MILL_LANE, vec![6, 7]),
            (13, MILL_LANE, vec![8, 7]),
            // Not streets to name: no name, and a footpath.
            (14, &[("highway", "residential")], vec![9, 10]),
            (
                15,
                &[("highway", "footway"), ("name", "Promenade")],
                vec![9, 10],
            ),
            // A way that leaves the extract: node 99 is not in the file.
            (
                16,
                &[("highway", "residential"), ("name", "Cut Street")],
                vec![9, 10, 99, 11, 12],
            ),
        ],
    }
}

/// The east country, whose extract holds Border Street too.
fn hills(summit: Tags) -> Map {
    Map {
        nodes: vec![
            (3, 0.5200, 2.3800),
            (4, 0.5200, 2.4000),
            (5, 0.5200, 2.4200),
            (30, 0.5500, 2.5000),
            (31, 0.5600, 2.5200),
        ],
        ways: vec![(20, BORDER, vec![3, 4, 5]), (30, summit, vec![30, 31])],
    }
}

const AREAS: &str = r#"{ "areas": [
    { "id": "north", "name": "Northland", "kind": "continent" },
    { "id": "north/coast", "parent": "north", "name": "Coastland", "kind": "country",
      "source": "https://example.org/coast.osm.pbf" },
    { "id": "north/hills", "parent": "north", "name": "Hillmark", "kind": "country",
      "source": "https://example.org/hills.osm.pbf" }
] }"#;

/// A directory of its own for one test, removed at the end.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let directory =
            std::env::temp_dir().join(format!("needle-data-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("areas.json"), AREAS).unwrap();
        Self(directory)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn extract(&self, area: &str, map: &Map) {
        let file = self.path("extract.osm.pbf");
        fs::write(&file, map.to_pbf()).unwrap();
        crate::extract(&self.path("areas.json"), area, &file, &self.path("work")).unwrap();
    }

    fn build(
        &self,
        output: &str,
        dataset: &str,
        previous: Option<&Path>,
    ) -> Result<Manifest, crate::Failure> {
        // Tiles of a few streets at most, so that this small map makes several blocks.
        let settings = Settings {
            max_weight: 4,
            ..Settings::default()
        };
        let output = self.path(output);
        crate::build(
            &self.path("areas.json"),
            &self.path("work"),
            &output,
            dataset,
            previous,
            &settings,
        )?;
        Ok(Manifest::parse(&fs::read(output.join("index.json"))?)?)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn names(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn an_extract_gives_its_named_streets() {
    let scratch = Scratch::new("read");
    let file = scratch.path("coast.osm.pbf");
    fs::write(&file, coast().to_pbf()).unwrap();
    let (streets, stats) = read_streets(&file).unwrap();

    assert_eq!((stats.highways, stats.kept, stats.with_limit), (7, 5, 2));
    assert_eq!(stats.missing_points, 1);
    let listed: Vec<(i64, u16, &str)> = streets
        .iter()
        .map(|street| (street.id, street.part, street.name.as_str()))
        .collect();
    assert_eq!(
        listed,
        [
            (10, 0, "Harbour Road"),
            (12, 0, "Mill Lane"),
            (13, 0, "Mill Lane"),
            // Cut where the extract ends, instead of jumping over the gap.
            (16, 0, "Cut Street"),
            (16, 1, "Cut Street"),
            (20, 0, "Border Street"),
        ]
    );
    // 0.5° N, 2° E in quanta: a hundred-thousandth of a degree from 90° S, 180° W.
    assert_eq!(
        streets[0].points,
        [(18_200_000, 9_050_000), (18_202_000, 9_050_000)]
    );
    assert_eq!(streets[1].limit, SpeedLimit::Kmh(30).to_code());
    assert_eq!(streets[0].limit, 0);
    assert_eq!(streets[5].points.len(), 3);
}

#[test]
fn extracts_become_blocks_that_the_app_reads() {
    let scratch = Scratch::new("chain");
    // Nothing can be built before every area was extracted.
    scratch.extract("north/coast", &coast());
    let early = scratch.build("early", "2026-12-01", None).unwrap_err();
    assert!(early.to_string().contains("north/hills"), "{early}");
    scratch.extract("north/hills", &hills(SUMMIT));
    let manifest = scratch.build("first", "2026-12-01", None).unwrap();

    // Border Street lies in both countries: its blocks belong to both, the others to one.
    let blocks = |id: &str| -> BTreeSet<usize> {
        let area = manifest.area_index(id).unwrap();
        manifest.area_blocks(area).into_iter().collect()
    };
    let (coast_blocks, hills_blocks) = (blocks("north/coast"), blocks("north/hills"));
    let shared: Vec<&usize> = coast_blocks.intersection(&hills_blocks).collect();
    assert_eq!(shared.len(), 2, "{manifest:?}");
    assert!(coast_blocks.len() > 2 && hills_blocks.len() > 2);
    let together: BTreeSet<usize> = coast_blocks.union(&hills_blocks).copied().collect();
    assert_eq!(blocks("north"), together);
    assert_eq!(together.len(), manifest.blocks.len());
    assert_eq!(manifest.releases, ["data-2026-12-01-000"]);

    // The files are where the manifest says, with the sizes it says.
    let release = scratch
        .path("first")
        .join("releases")
        .join("data-2026-12-01-000");
    for block in &manifest.blocks {
        let streets = fs::metadata(release.join(format!("{}.streets", block.id))).unwrap();
        assert_eq!(streets.len(), block.streets.size);
        let limits = release.join(format!("{}.limits", block.id));
        assert_eq!(limits.is_file(), block.limits.is_some());
    }
    let listed = fs::read_to_string(scratch.path("first").join("new-releases.txt")).unwrap();
    assert_eq!(listed, "data-2026-12-01-000\n");
    assert_eq!(names(&scratch.path("first")).len(), 4);

    // The app finds every street where it is, on both sides of the tile border, with its
    // limit. Unnamed streets and footpaths are not there.
    let mut index = StreetIndex::open(&release, true).unwrap();
    let mut nearest = |latitude: f64, longitude: f64| {
        let found = index.nearby(latitude, longitude, 40.0);
        found
            .first()
            .map(|street| (street.name.clone(), street.limit))
    };
    assert_eq!(
        nearest(0.5000, 2.0100),
        Some(("Harbour Road".to_owned(), None))
    );
    assert_eq!(
        nearest(0.5200, 2.3900),
        Some(("Border Street".to_owned(), None))
    );
    assert_eq!(
        nearest(0.5200, 2.4100),
        Some(("Border Street".to_owned(), None))
    );
    let slow = Some(SpeedLimit::Kmh(30));
    assert_eq!(
        nearest(0.6000, 2.0050),
        Some(("Mill Lane".to_owned(), slow))
    );
    assert_eq!(
        nearest(0.6000, 2.0150),
        Some(("Mill Lane".to_owned(), slow))
    );
    let fast = Some(SpeedLimit::Mph(50));
    assert_eq!(
        nearest(0.5550, 2.5100),
        Some(("Summit Road".to_owned(), fast))
    );
    assert_eq!(
        nearest(0.7000, 2.0050),
        Some(("Cut Street".to_owned(), None))
    );
    assert_eq!(nearest(0.6500, 2.2000), None);
    assert!(index.problems().is_empty());
    index.close();

    // The same extracts give the same data set, byte for byte.
    scratch.build("again", "2026-12-01", None).unwrap();
    let index_json = |output: &str| fs::read(scratch.path(output).join("index.json")).unwrap();
    assert_eq!(index_json("first"), index_json("again"));

    // An output directory is never mixed with an earlier one.
    assert!(scratch.build("first", "2026-12-02", None).is_err());
}

#[test]
fn a_new_data_set_uploads_only_what_changed() {
    let scratch = Scratch::new("update");
    scratch.extract("north/coast", &coast());
    scratch.extract("north/hills", &hills(SUMMIT));
    let before = scratch.build("first", "2026-12-01", None).unwrap();

    // One street of the east country gets another name.
    scratch.extract("north/hills", &hills(AVENUE));
    let previous = scratch.path("first").join("index.json");
    let after = scratch
        .build("second", "2027-01-01", Some(&previous))
        .unwrap();

    assert_eq!(
        after.releases,
        ["data-2026-12-01-000", "data-2027-01-01-000"]
    );
    let changed: Vec<&str> = after
        .blocks
        .iter()
        .filter(|block| after.releases[block.release] == "data-2027-01-01-000")
        .map(|block| block.id.as_str())
        .collect();
    assert_eq!(changed.len(), 1, "{changed:?}");
    assert_eq!(after.blocks.len(), before.blocks.len());
    // Only the changed block is laid out for upload; the others are set aside.
    let output = scratch.path("second");
    let upload = names(&output.join("releases").join("data-2027-01-01-000"));
    assert_eq!(
        upload,
        [
            format!("{}.limits", changed[0]),
            format!("{}.streets", changed[0])
        ]
    );
    let kept = names(&output.join("unchanged").join("data-2026-12-01-000"));
    assert!(kept.len() >= after.blocks.len() - 1);
    assert_eq!(
        fs::read_to_string(output.join("obsolete-releases.txt")).unwrap(),
        ""
    );

    // The app, with the first data set installed, would fetch that block and nothing else.
    let unchanged = before
        .blocks
        .iter()
        .filter(|block| after.blocks.contains(block));
    assert_eq!(unchanged.count(), before.blocks.len() - 1);
}

#[test]
fn the_examples_of_the_documentation_are_valid() {
    let config = Config::parse(include_str!("../examples/areas.json")).unwrap();
    assert_eq!(config.with_source().len(), 3);
    // The example list of areas was built from the example configuration.
    let manifest = Manifest::parse(include_bytes!("../examples/index.json")).unwrap();
    assert_eq!(manifest.attribution, config.attribution);
    assert_eq!(manifest.areas.len(), config.areas.len());
    for (listed, configured) in manifest.areas.iter().zip(&config.areas) {
        assert_eq!(listed.id, configured.id);
        assert_eq!(listed.names, configured.names);
        assert_eq!(listed.blocks.is_empty(), configured.source.is_none());
    }
}

/// Serves a data set from its output directory at the addresses the app asks GitHub for.
struct Published(PathBuf);

impl Transport for Published {
    fn get(
        &self,
        url: &str,
        offset: u64,
        sink: &mut dyn FnMut(Piece<'_>) -> bool,
    ) -> Result<(), NetError> {
        let (_, asset) = url
            .split_once("/releases/download/")
            .ok_or(NetError::NotFound)?;
        let (tag, name) = asset.split_once('/').ok_or(NetError::NotFound)?;
        let file = match tag {
            "data-index" => self.0.join(name),
            _ => self.0.join("releases").join(tag).join(name),
        };
        let content = fs::read(file).map_err(|_| NetError::NotFound)?;
        let rest = usize::try_from(offset)
            .ok()
            .and_then(|offset| content.get(offset..));
        let rest = rest.ok_or(NetError::Status(416))?;
        if sink(Piece::Start { resumed: true }) {
            sink(Piece::Data(rest));
        }
        Ok(())
    }
}

#[test]
fn the_app_installs_what_was_published() {
    let scratch = Scratch::new("install");
    scratch.extract("north/coast", &coast());
    scratch.extract("north/hills", &hills(SUMMIT));
    scratch.build("published", "2026-12-01", None).unwrap();

    // The app's side: its list of areas, its plan, its downloads, its storage.
    let transport = Published(scratch.path("published"));
    let store = Store::open(&scratch.path("phone")).unwrap();
    let cancel = AtomicBool::new(false);
    let manifest = fetch_manifest(&transport, &store, &cancel).unwrap();
    let hills = manifest.area_index("north/hills").unwrap();
    let plan = install_plan(&manifest, &Installed::default(), hills, true);
    let mut job = Job {
        transport: &transport,
        store: &store,
        free_bytes: None,
        progress: &mut |_| {},
        cancel: &cancel,
    };
    let installed = install(&mut job, &plan, &manifest.dataset).unwrap();
    assert_eq!(
        area_status(&manifest, &installed, hills, true),
        AreaStatus::Complete
    );
    // The blocks of the border are shared: the other country is partly there already.
    let coast = manifest.area_index("north/coast").unwrap();
    assert_eq!(
        area_status(&manifest, &installed, coast, true),
        AreaStatus::Partial
    );

    let mut index = StreetIndex::open(&store.blocks_dir(), true).unwrap();
    let found = index.nearby(0.5550, 2.5100, 40.0);
    assert_eq!(found[0].name, "Summit Road");
    assert_eq!(found[0].limit, Some(SpeedLimit::Mph(50)));
    assert_eq!(index.nearby(0.5200, 2.3900, 40.0)[0].name, "Border Street");
    // A street of the other country only was not downloaded.
    assert!(index.nearby(0.5000, 2.0100, 40.0).is_empty());
    assert!(index.problems().is_empty());
    index.close();
}
