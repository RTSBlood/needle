//! Tests of the package manager on a tiny fictional data set. No network is involved: files
//! come from an in-memory transport.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fs;
use std::sync::atomic::AtomicBool;

use sha2::{Digest, Sha256};

use super::*;
use crate::source;

const RELEASE: &str = "data-1";
/// Block ids: north has 0 and 1, south has 1 and 2 (block 1 is shared), the country adds 3.
const BLOCKS: [&str; 4] = ["4-225-113", "4-226-113", "4-225-114", "4-226-114"];

fn content(file_name: &str, revision: u32) -> Vec<u8> {
    format!("{file_name} revision {revision} ")
        .repeat(40)
        .into_bytes()
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn file_json(file_name: &str, revision: u32) -> String {
    let bytes = content(file_name, revision);
    format!(
        r#"{{"size": {}, "sha256": "{}"}}"#,
        bytes.len(),
        sha256(&bytes)
    )
}

/// The manifest entries of some blocks, of which `changed` (if any) has new content and
/// those chosen by `with_limits` have limits.
fn blocks_json(ids: &[&str], changed: Option<usize>, with_limits: fn(usize) -> bool) -> String {
    let blocks: Vec<String> = ids
        .iter()
        .enumerate()
        .map(|(position, id)| {
            let revision = u32::from(changed == Some(position));
            let limits = if with_limits(position) {
                format!(
                    r#", "limits": {}"#,
                    file_json(&format!("{id}.limits"), revision)
                )
            } else {
                String::new()
            };
            let streets = file_json(&format!("{id}.streets"), revision);
            format!(r#"{{"id": "{id}", "release": 0, "streets": {streets}{limits}}}"#)
        })
        .collect();
    blocks.join(", ")
}

/// A manifest whose block `changed` (if any) has new content. Blocks 0 and 1 have limits.
fn manifest_json(changed: Option<usize>) -> String {
    format!(
        r#"{{
  "manifest_version": 1, "data_format": 1, "dataset": "2026-12-01",
  "attribution": "fictional", "releases": ["{RELEASE}"], "future_field": true,
  "blocks": [{}],
  "areas": [
    {{"id": "eu", "name": "Europe", "kind": "continent"}},
    {{"id": "eu/fr", "parent": "eu", "name": "France", "names": {{"de": "Frankreich"}},
      "kind": "country", "blocks": [3]}},
    {{"id": "eu/fr/north", "parent": "eu/fr", "name": "Nord-Côté", "kind": "district",
      "blocks": [0, 1]}},
    {{"id": "eu/fr/south", "parent": "eu/fr", "name": "Sud", "kind": "district",
      "blocks": [1, 2]}}
  ]
}}"#,
        blocks_json(&BLOCKS, changed, |position| position < 2)
    )
}

fn manifest() -> Manifest {
    Manifest::parse(manifest_json(None).as_bytes()).unwrap()
}

/// Blocks of a second data set, shaped like the published ones: areas that contain others have
/// no blocks of their own, except the island. Hills and plain share block 1, plain and the
/// eastern country share block 2.
const LAND_BLOCKS: [&str; 7] = [
    "4-225-113",
    "4-225-114",
    "4-226-113",
    "4-226-114",
    "4-227-113",
    "4-227-114",
    "4-228-113",
];

/// The manifest of the second data set, whose block `changed` (if any) has new content. Block
/// 4 has limits.
fn land_json(changed: Option<usize>) -> String {
    format!(
        r#"{{
  "manifest_version": 1, "data_format": 1, "dataset": "2026-12-02",
  "attribution": "fictional", "releases": ["{RELEASE}"],
  "blocks": [{}],
  "areas": [
    {{"id": "land", "name": "Land", "kind": "continent"}},
    {{"id": "land/west", "parent": "land", "name": "Westland", "kind": "country"}},
    {{"id": "land/west/hills", "parent": "land/west", "name": "Hills", "kind": "region",
      "blocks": [0, 1]}},
    {{"id": "land/west/plain", "parent": "land/west", "name": "Plain", "kind": "region",
      "blocks": [1, 2]}},
    {{"id": "land/west/coast", "parent": "land/west", "name": "Coast", "kind": "region",
      "blocks": [3]}},
    {{"id": "land/east", "parent": "land", "name": "Eastland", "kind": "country",
      "blocks": [2, 4]}},
    {{"id": "land/isle", "parent": "land", "name": "Isle", "kind": "country", "blocks": [5]}},
    {{"id": "land/isle/port", "parent": "land/isle", "name": "Port", "kind": "district",
      "blocks": [6]}}
  ]
}}"#,
        blocks_json(&LAND_BLOCKS, changed, |position| position == 4)
    )
}

fn land() -> Manifest {
    Manifest::parse(land_json(None).as_bytes()).unwrap()
}

/// The ids of the installed areas.
fn installed_ids(installed: &Installed) -> Vec<&str> {
    installed.areas.keys().map(String::as_str).collect()
}

fn area(manifest: &Manifest, id: &str) -> usize {
    manifest.area_index(id).unwrap()
}

/// Serves the files of a manifest from memory, and misbehaves on request.
struct FakeTransport {
    files: HashMap<String, Vec<u8>>,
    honour_ranges: bool,
    /// Fails with a network error after this many bytes of the next transfer.
    fail_after: Cell<Option<usize>>,
    /// Sets this flag after this many bytes, as a user tapping "cancel" would.
    cancel_after: Cell<Option<usize>>,
    cancel: AtomicBool,
    requests: RefCell<Vec<(String, u64)>>,
}

impl FakeTransport {
    fn serving(changed: Option<usize>) -> Self {
        Self::with(manifest_json(changed), &BLOCKS, changed)
    }

    /// Serves the second data set.
    fn land() -> Self {
        Self::with(land_json(None), &LAND_BLOCKS, None)
    }

    /// Serves a manifest and both files of each of its blocks.
    fn with(manifest: String, blocks: &[&str], changed: Option<usize>) -> Self {
        let mut files = HashMap::new();
        files.insert(source::manifest_url(), manifest.into_bytes());
        for (position, id) in blocks.iter().enumerate() {
            let revision = u32::from(changed == Some(position));
            for extension in ["streets", "limits"] {
                let name = format!("{id}.{extension}");
                files.insert(source::asset_url(RELEASE, &name), content(&name, revision));
            }
        }
        Self {
            files,
            honour_ranges: true,
            fail_after: Cell::new(None),
            cancel_after: Cell::new(None),
            cancel: AtomicBool::new(false),
            requests: RefCell::new(Vec::new()),
        }
    }
}

impl Transport for FakeTransport {
    fn get(
        &self,
        url: &str,
        offset: u64,
        sink: &mut dyn FnMut(Piece<'_>) -> bool,
    ) -> Result<(), NetError> {
        self.requests.borrow_mut().push((url.to_owned(), offset));
        let body = self.files.get(url).ok_or(NetError::NotFound)?;
        let start = if self.honour_ranges {
            offset as usize
        } else {
            0
        };
        if start > body.len() {
            return Err(NetError::Status(416));
        }
        if !sink(Piece::Start {
            resumed: start as u64 == offset,
        }) {
            return Ok(());
        }
        let mut sent = 0;
        for chunk in body[start..].chunks(64) {
            if self.fail_after.get().is_some_and(|limit| sent >= limit) {
                self.fail_after.set(None);
                return Err(NetError::Interrupted);
            }
            if self.cancel_after.get().is_some_and(|limit| sent >= limit) {
                self.cancel
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }
            if !sink(Piece::Data(chunk)) {
                return Ok(());
            }
            sent += chunk.len();
        }
        Ok(())
    }
}

/// A store in a scratch directory removed when dropped.
struct Scratch {
    directory: std::path::PathBuf,
    store: Store,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let directory =
            std::env::temp_dir().join(format!("needle-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        let store = Store::open(&directory).unwrap();
        Self { directory, store }
    }

    fn block_files(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.store.blocks_dir())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    fn partial_files(&self) -> usize {
        fs::read_dir(self.directory.join("partial"))
            .unwrap()
            .count()
    }

    /// Installs an area and returns the outcome with the number of bytes reported.
    fn install(
        &self,
        transport: &FakeTransport,
        area_id: &str,
        with_limits: bool,
        free_bytes: Option<u64>,
    ) -> (Result<Installed, DataError>, u64) {
        self.install_from(transport, &manifest(), area_id, with_limits, free_bytes)
    }

    /// Installs areas of the second data set, without the limits, one after the other.
    fn install_land(&self, area_ids: &[&str]) -> Installed {
        let (transport, manifest) = (FakeTransport::land(), land());
        for area_id in area_ids {
            self.install_from(&transport, &manifest, area_id, false, None)
                .0
                .unwrap();
        }
        self.store.load_installed()
    }

    /// Installs an area of the given manifest.
    fn install_from(
        &self,
        transport: &FakeTransport,
        manifest: &Manifest,
        area_id: &str,
        with_limits: bool,
        free_bytes: Option<u64>,
    ) -> (Result<Installed, DataError>, u64) {
        let plan = install_plan(
            manifest,
            &self.store.load_installed(),
            area(manifest, area_id),
            with_limits,
        );
        let mut reported = 0;
        let mut job = Job {
            transport,
            store: &self.store,
            free_bytes,
            progress: &mut |progress| reported = progress.done_bytes,
            cancel: &transport.cancel,
        };
        let outcome = install(&mut job, &plan, &manifest.dataset);
        (outcome, reported)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

#[test]
fn a_manifest_describes_a_tree_of_areas() {
    let manifest = manifest();
    assert_eq!(manifest.dataset, "2026-12-01");
    assert_eq!(manifest.roots(), [area(&manifest, "eu")]);
    let france = area(&manifest, "eu/fr");
    assert_eq!(manifest.children(france).len(), 2);
    // A country is the union of its districts, plus its own blocks; a shared block counts once.
    assert_eq!(manifest.area_blocks(area(&manifest, "eu/fr/north")), [0, 1]);
    assert_eq!(manifest.area_blocks(france), [0, 1, 2, 3]);
    assert_eq!(manifest.area_blocks(area(&manifest, "eu")), [0, 1, 2, 3]);
    assert_eq!(manifest.display_name(france, "de"), "Frankreich");
    assert_eq!(manifest.display_name(france, "ja"), "France");
    assert_eq!(area_bytes(&manifest, france, false), 4 * 1160);

    // The way up, and everything below.
    let (europe, north) = (area(&manifest, "eu"), area(&manifest, "eu/fr/north"));
    assert_eq!(
        manifest.ancestors(north).collect::<Vec<_>>(),
        [france, europe]
    );
    assert_eq!(manifest.ancestors(europe).count(), 0);
    let mut inside = manifest.subtree(france);
    inside.sort_unstable();
    assert_eq!(inside, [france, north, area(&manifest, "eu/fr/south")]);
    assert_eq!(manifest.subtree(north), [north]);
}

#[test]
fn search_ignores_case_and_accents() {
    let manifest = manifest();
    assert_eq!(
        manifest.search("nord-cote"),
        [area(&manifest, "eu/fr/north")]
    );
    assert_eq!(manifest.search("FRANK"), [area(&manifest, "eu/fr")]);
    assert_eq!(manifest.search("u").len(), 2);
    assert!(manifest.search("  ").is_empty());
    assert!(manifest.search("atlantis").is_empty());
}

#[test]
fn search_finds_a_name_typed_without_its_accents() {
    let text = format!(
        r#"{{
  "manifest_version": 1, "data_format": 1, "dataset": "2026-12-03",
  "attribution": "fictional", "releases": ["{RELEASE}"], "blocks": [],
  "areas": [
    {{"id": "east", "name": "İstanbul", "kind": "region"}},
    {{"id": "west", "name": "Timiș", "names": {{"pl": "Łódź"}}, "kind": "region"}}
  ]
}}"#
    );
    let manifest = Manifest::parse(text.as_bytes()).unwrap();
    // The capital "İ" and the dotless "ı" of Turkish are both found by typing "i".
    assert_eq!(manifest.search("istanbul"), [0]);
    assert_eq!(manifest.search("ISTANBUL"), [0]);
    assert_eq!(manifest.search("ıstanbul"), [0]);
    assert_eq!(manifest.search("timis"), [1]);
    assert_eq!(manifest.search("lodz"), [1]);
}

#[test]
fn unusable_manifests_are_refused_for_the_right_reason() {
    let good = manifest_json(None);
    let parse = |text: String| Manifest::parse(text.as_bytes());
    assert!(matches!(
        parse("not json".to_owned()),
        Err(ManifestError::Syntax(_))
    ));
    assert_eq!(
        parse(good.replace(r#""manifest_version": 1"#, r#""manifest_version": 2"#)),
        Err(ManifestError::UnsupportedManifestVersion(2))
    );
    assert_eq!(
        parse(good.replace(r#""data_format": 1"#, r#""data_format": 9"#)),
        Err(ManifestError::UnsupportedDataFormat(9))
    );
    let invalid = [
        (r#""id": "4-225-113""#, r#""id": "99-0-0""#),
        (r#""id": "4-226-113""#, r#""id": "4-225-113""#),
        (r#""release": 0"#, r#""release": 5"#),
        (r#""blocks": [3]"#, r#""blocks": [40]"#),
        (
            r#""parent": "eu/fr", "name": "Sud""#,
            r#""parent": "nowhere", "name": "Sud""#,
        ),
        (r#""id": "eu/fr/south""#, r#""id": "eu/fr/north""#),
        (
            r#"{"id": "eu", "name""#,
            r#"{"id": "eu", "parent": "eu/fr/south", "name""#,
        ),
    ];
    for (from, to) in invalid {
        assert!(good.contains(from), "{from}");
        let outcome = parse(good.replacen(from, to, 1));
        assert!(
            matches!(outcome, Err(ManifestError::Invalid(_))),
            "{to}: {outcome:?}"
        );
    }
    let bad_checksum = good.replacen(&sha256(&content("4-225-113.streets", 0)), "abc", 1);
    assert_eq!(parse(bad_checksum), Err(ManifestError::Invalid("checksum")));
}

#[test]
fn only_missing_blocks_are_downloaded() {
    let scratch = Scratch::new("missing");
    let transport = FakeTransport::serving(None);
    let manifest = manifest();
    let (north, france) = (area(&manifest, "eu/fr/north"), area(&manifest, "eu/fr"));

    let plan = install_plan(&manifest, &Installed::default(), north, false);
    assert_eq!(plan.downloads.len(), 2);
    assert_eq!((plan.download_bytes, plan.reused_bytes), (2 * 1160, 0));
    let (installed, reported) = scratch.install(&transport, "eu/fr/north", false, None);
    let installed = installed.unwrap();
    assert_eq!(reported, 2 * 1160);
    assert_eq!(
        scratch.block_files(),
        ["4-225-113.streets", "4-226-113.streets"]
    );
    assert_eq!(scratch.store.load_installed(), installed);
    assert_eq!(scratch.store.used_bytes(), 2 * 1160);

    // The whole country now only needs the two blocks the district did not bring.
    let plan = install_plan(&manifest, &installed, france, false);
    let names: Vec<&str> = plan
        .downloads
        .iter()
        .map(|file| file.file_name.as_str())
        .collect();
    assert_eq!(names, ["4-225-114.streets", "4-226-114.streets"]);
    assert_eq!(
        (plan.download_bytes, plan.reused_bytes),
        (2 * 1160, 2 * 1160)
    );
    assert_eq!(
        missing_bytes(&manifest, &installed, france, false),
        2 * 1160
    );
    assert_eq!(plan.blocks.len(), 4);
}

#[test]
fn shared_blocks_survive_until_their_last_user_is_removed() {
    let scratch = Scratch::new("references");
    let transport = FakeTransport::serving(None);
    scratch
        .install(&transport, "eu/fr/north", false, None)
        .0
        .unwrap();
    let installed = scratch
        .install(&transport, "eu/fr/south", false, None)
        .0
        .unwrap();
    assert_eq!(scratch.block_files().len(), 3);

    // Block 4-226-113 belongs to both districts: removing one keeps it.
    let manifest = manifest();
    let plan = removal_plan(Some(&manifest), &installed, "eu/fr/north");
    assert_eq!(plan.delete_files, ["4-225-113.streets"]);
    assert_eq!(plan.kept_blocks, ["4-226-113"]);
    assert_eq!(plan.freed_bytes, 1160);
    assert_eq!(
        installed_ids(&Installed {
            areas: plan.areas.clone(),
            ..Installed::default()
        }),
        ["eu/fr/south"]
    );
    // The list of areas changes nothing to it: neither district is inside an installed area.
    assert_eq!(removal_plan(None, &installed, "eu/fr/north"), plan);
    let installed = remove(&scratch.store, Some(&manifest), "eu/fr/north").unwrap();
    assert_eq!(
        scratch.block_files(),
        ["4-225-114.streets", "4-226-113.streets"]
    );
    assert!(!installed.areas.contains_key("eu/fr/north"));

    // Removing the last user deletes everything.
    let installed = remove(&scratch.store, None, "eu/fr/south").unwrap();
    assert!(scratch.block_files().is_empty());
    assert_eq!(installed, Installed::default());
}

#[test]
fn a_part_of_an_installed_area_is_removed_on_its_own() {
    let scratch = Scratch::new("part");
    let (transport, manifest) = (FakeTransport::land(), land());
    let installed = scratch
        .install_from(&transport, &manifest, "land", true, None)
        .0
        .unwrap();
    assert_eq!(installed_ids(&installed), ["land"]);
    assert_eq!(scratch.block_files().len(), 8);
    let can_go =
        |installed: &Installed, id: &str| removable(&manifest, installed, area(&manifest, id));
    // Whatever came with the continent can go, down to the regions.
    for id in [
        "land",
        "land/west",
        "land/west/hills",
        "land/east",
        "land/isle",
    ] {
        assert!(can_go(&installed, id), "{id}");
    }

    // The eastern country shares block 2 with a region of its neighbour: only block 4 goes,
    // with its limits.
    let plan = removal_plan(Some(&manifest), &installed, "land/east");
    assert_eq!(plan.delete_files, ["4-227-113.streets", "4-227-113.limits"]);
    assert_eq!(plan.kept_blocks, ["4-226-113"]);
    assert_eq!(plan.freed_bytes, 1160 + 1120);
    let installed = remove(&scratch.store, Some(&manifest), "land/east").unwrap();
    assert_eq!(scratch.store.load_installed(), installed);
    assert_eq!(scratch.block_files().len(), 6);
    assert!(!installed.files.contains_key("4-227-113.streets"));

    // The continent is no longer installed as a whole: its other countries are, in its place.
    assert_eq!(installed_ids(&installed), ["land/isle", "land/west"]);
    let west = &installed.areas["land/west"];
    assert_eq!(
        (west.name.as_str(), west.dataset.as_str()),
        ("Westland", "2026-12-02")
    );
    assert_eq!(west.blocks, LAND_BLOCKS[..4]);
    assert_eq!(installed.areas["land/isle"].blocks, LAND_BLOCKS[5..]);
    let status = |installed: &Installed, id: &str| {
        area_status(&manifest, installed, area(&manifest, id), true)
    };
    assert_eq!(status(&installed, "land/west"), AreaStatus::Complete);
    assert_eq!(status(&installed, "land/isle"), AreaStatus::Complete);
    assert_eq!(status(&installed, "land/east"), AreaStatus::Partial);
    assert_eq!(status(&installed, "land"), AreaStatus::Partial);
    for id in ["land/west", "land/west/plain", "land/isle"] {
        assert!(can_go(&installed, id), "{id}");
    }
    for id in ["land", "land/east"] {
        assert!(!can_go(&installed, id), "{id}");
    }

    // The same again one level down: the country gives way to its other regions.
    let installed = remove(&scratch.store, Some(&manifest), "land/west/hills").unwrap();
    assert_eq!(
        installed_ids(&installed),
        ["land/isle", "land/west/coast", "land/west/plain"]
    );
    // Block 1 is also the plain's.
    let mut left: Vec<&str> = LAND_BLOCKS[1..4].to_vec();
    left.extend(&LAND_BLOCKS[5..]);
    let left: Vec<String> = left.iter().map(|id| format!("{id}.streets")).collect();
    assert_eq!(scratch.block_files(), left);
    assert_eq!(status(&installed, "land/west/hills"), AreaStatus::Partial);
    assert!(!can_go(&installed, "land/west") && !can_go(&installed, "land/west/hills"));
}

#[test]
fn removing_a_region_divides_every_area_above_it() {
    let scratch = Scratch::new("deep");
    let manifest = land();
    let installed = scratch.install_land(&["land"]);
    let plan = removal_plan(Some(&manifest), &installed, "land/west/coast");
    assert_eq!(plan.delete_files, ["4-226-114.streets"]);
    assert!(plan.kept_blocks.is_empty());
    let installed = remove(&scratch.store, Some(&manifest), "land/west/coast").unwrap();
    assert_eq!(
        installed_ids(&installed),
        [
            "land/east",
            "land/isle",
            "land/west/hills",
            "land/west/plain"
        ]
    );
    assert_eq!(
        installed.areas["land/east"].blocks,
        ["4-226-113", "4-227-113"]
    );
    assert_eq!(installed.areas["land/west/hills"].blocks, LAND_BLOCKS[..2]);
    assert_eq!(scratch.block_files().len(), 6);

    // An update leaves what was removed alone, whatever changed in it.
    let coast_changed = Manifest::parse(land_json(Some(3)).as_bytes()).unwrap();
    assert!(
        update_plan(&coast_changed, &installed, false)
            .downloads
            .is_empty()
    );
    let hills_changed = Manifest::parse(land_json(Some(0)).as_bytes()).unwrap();
    let plan = update_plan(&hills_changed, &installed, false);
    assert_eq!(plan.downloads.len(), 1);
    assert_eq!(plan.downloads[0].file_name, "4-225-113.streets");
    assert!(plan.delete_files.is_empty());
}

#[test]
fn an_area_installed_apart_goes_with_the_larger_one_and_out_of_it() {
    let scratch = Scratch::new("nested");
    let manifest = land();
    // The country first, then the continent: both are recorded.
    let installed = scratch.install_land(&["land/east", "land"]);
    assert_eq!(installed_ids(&installed), ["land", "land/east"]);
    let inside = |installed: &Installed, id: &str| {
        within_installed(&manifest, installed, area(&manifest, id))
    };
    assert!(inside(&installed, "land/east") && inside(&installed, "land/west/coast"));
    assert!(!inside(&installed, "land"));

    // Removing the country takes it out of the continent too: its own block is freed.
    let plan = removal_plan(Some(&manifest), &installed, "land/east");
    assert_eq!(plan.delete_files, ["4-227-113.streets"]);
    assert_eq!(
        installed_ids(&Installed {
            areas: plan.areas,
            ..Installed::default()
        }),
        ["land/isle", "land/west"]
    );

    // Removing the continent takes everything inside it, the country included.
    let installed = remove(&scratch.store, Some(&manifest), "land").unwrap();
    assert_eq!(installed, Installed::default());
    assert!(scratch.block_files().is_empty());
}

#[test]
fn an_area_whose_parts_are_all_installed_goes_as_one() {
    let scratch = Scratch::new("parts");
    let manifest = land();
    let can_go =
        |installed: &Installed, id: &str| removable(&manifest, installed, area(&manifest, id));
    let installed = scratch.install_land(&["land/west/hills", "land/west/plain"]);
    // Block 3 is missing, and so is the third region.
    assert!(!can_go(&installed, "land/west"));
    assert!(!can_go(&installed, "land/west/coast"));

    let installed = scratch.install_land(&["land/west/coast"]);
    assert!(can_go(&installed, "land/west"));
    assert!(!can_go(&installed, "land"));
    // The country shares block 2 with the eastern one, which is not installed: all of it goes.
    let installed = remove(&scratch.store, Some(&manifest), "land/west").unwrap();
    assert_eq!(installed, Installed::default());
    assert!(scratch.block_files().is_empty());
}

#[test]
fn an_area_with_blocks_of_its_own_only_goes_as_a_whole() {
    let scratch = Scratch::new("whole");
    let manifest = land();
    let can_go =
        |installed: &Installed, id: &str| removable(&manifest, installed, area(&manifest, id));
    // Block 5 is the island's and not its port's: no area below the island could keep it.
    let installed = scratch.install_land(&["land"]);
    assert!(can_go(&installed, "land/isle"));
    assert!(!can_go(&installed, "land/isle/port"));
    let plan = removal_plan(Some(&manifest), &installed, "land/isle/port");
    assert_eq!(plan.areas, installed.areas);
    assert!(plan.delete_files.is_empty() && plan.kept_blocks.is_empty());
    let unchanged = remove(&scratch.store, Some(&manifest), "land/isle/port").unwrap();
    assert_eq!(unchanged, installed);
    assert_eq!(scratch.block_files().len(), 7);

    // The island itself goes, with its port.
    let installed = remove(&scratch.store, Some(&manifest), "land/isle").unwrap();
    assert_eq!(installed_ids(&installed), ["land/east", "land/west"]);
    assert_eq!(scratch.block_files().len(), 5);
}

#[test]
fn a_country_with_a_block_of_its_own_keeps_its_districts() {
    let scratch = Scratch::new("whole-country");
    let manifest = manifest();
    let installed = scratch
        .install(&FakeTransport::serving(None), "eu", false, None)
        .0
        .unwrap();
    let north = area(&manifest, "eu/fr/north");
    assert!(!removable(&manifest, &installed, north));
    assert!(removable(&manifest, &installed, area(&manifest, "eu/fr")));
    let installed = remove(&scratch.store, Some(&manifest), "eu/fr").unwrap();
    assert_eq!(installed, Installed::default());
    assert!(scratch.block_files().is_empty());
}

#[test]
fn an_area_that_left_the_list_goes_alone() {
    let scratch = Scratch::new("unlisted");
    let manifest = land();
    let mut installed = scratch.install_land(&["land"]);
    // An area of an earlier list: one of its blocks is also the continent's.
    let old = InstalledArea {
        name: "Old".to_owned(),
        dataset: "2026-11-01".to_owned(),
        blocks: vec!["4-225-113".to_owned(), "5-1-1".to_owned()],
    };
    installed.areas.insert("old/area".to_owned(), old);
    let stray = FileEntry {
        size: 5,
        sha256: "0".repeat(64),
    };
    installed.files.insert("5-1-1.streets".to_owned(), stray);
    fs::write(scratch.store.blocks_dir().join("5-1-1.streets"), "stray").unwrap();
    scratch.store.save_installed(&installed).unwrap();

    // Without the list of areas, nothing tells that the country is part of the continent.
    let plan = removal_plan(None, &installed, "land/east");
    assert_eq!(plan.areas, installed.areas);
    assert!(plan.delete_files.is_empty());

    let plan = removal_plan(Some(&manifest), &installed, "old/area");
    assert_eq!(plan.delete_files, ["5-1-1.streets"]);
    assert_eq!(plan.kept_blocks, ["4-225-113"]);
    assert_eq!(plan.freed_bytes, 5);
    let installed = remove(&scratch.store, Some(&manifest), "old/area").unwrap();
    assert_eq!(installed_ids(&installed), ["land"]);
    assert_eq!(scratch.block_files().len(), 7);

    // An installed area goes the same way with or without the list.
    let installed = remove(&scratch.store, None, "land").unwrap();
    assert_eq!(installed, Installed::default());
    assert!(scratch.block_files().is_empty());
}

#[test]
fn blocks_named_by_an_older_list_are_not_deleted_on_a_guess() {
    let scratch = Scratch::new("older");
    let manifest = land();
    let mut installed = scratch.install_land(&["land"]);
    // The continent was installed from a list that cut the east differently: block "5-1-1"
    // stood where block 4 is now, and block 4 never came.
    let stale = FileEntry {
        size: 5,
        sha256: "0".repeat(64),
    };
    installed.files.insert("5-1-1.streets".to_owned(), stale);
    installed.files.remove("4-227-113.streets");
    let continent = installed.areas.get_mut("land").unwrap();
    continent.blocks.retain(|block| block != "4-227-113");
    continent.blocks.push("5-1-1".to_owned());

    // Of the eastern country, only block 2 is known to be on the device, and the plain keeps
    // it. Nothing says whose streets the older block holds: it stays until the next update.
    let plan = removal_plan(Some(&manifest), &installed, "land/east");
    assert!(plan.delete_files.is_empty());
    assert_eq!(plan.kept_blocks, ["4-226-113"]);
    assert_eq!(plan.freed_bytes, 0);
    assert_eq!(
        installed_ids(&Installed {
            areas: plan.areas,
            ..Installed::default()
        }),
        ["land/isle", "land/west"]
    );
}

#[test]
fn statuses_follow_what_is_on_the_device() {
    let scratch = Scratch::new("status");
    let transport = FakeTransport::serving(None);
    let manifest = manifest();
    let status = |installed: &Installed, id: &str, limits: bool| {
        area_status(&manifest, installed, area(&manifest, id), limits)
    };
    assert_eq!(
        status(&Installed::default(), "eu/fr", false),
        AreaStatus::NotInstalled
    );

    let installed = scratch
        .install(&transport, "eu/fr/north", false, None)
        .0
        .unwrap();
    assert_eq!(
        status(&installed, "eu/fr/north", false),
        AreaStatus::Complete
    );
    // The other district shares one block; the country has half of its blocks.
    assert_eq!(
        status(&installed, "eu/fr/south", false),
        AreaStatus::Partial
    );
    assert_eq!(status(&installed, "eu/fr", false), AreaStatus::Partial);
    // With the limits module wanted, the limit files are missing.
    assert_eq!(status(&installed, "eu/fr/north", true), AreaStatus::Partial);

    // A new manifest in which a block changed.
    let newer = Manifest::parse(manifest_json(Some(0)).as_bytes()).unwrap();
    let north = area(&newer, "eu/fr/north");
    assert_eq!(
        area_status(&newer, &installed, north, false),
        AreaStatus::UpdateAvailable
    );

    // Installing every district completes the country.
    scratch
        .install(&transport, "eu/fr/south", false, None)
        .0
        .unwrap();
    let installed = scratch.install(&transport, "eu/fr", false, None).0.unwrap();
    assert_eq!(status(&installed, "eu", false), AreaStatus::Complete);
}

#[test]
fn an_update_fetches_what_changed_and_drops_what_is_obsolete() {
    let scratch = Scratch::new("update");
    scratch
        .install(&FakeTransport::serving(None), "eu/fr/north", false, None)
        .0
        .unwrap();
    // A file that no installed area refers to any more.
    let mut installed = scratch.store.load_installed();
    let stray = FileEntry {
        size: 5,
        sha256: "0".repeat(64),
    };
    installed
        .files
        .insert("4-225-114.streets".to_owned(), stray);
    fs::write(
        scratch.store.blocks_dir().join("4-225-114.streets"),
        "stray",
    )
    .unwrap();
    scratch.store.save_installed(&installed).unwrap();

    let transport = FakeTransport::serving(Some(0));
    let newer = Manifest::parse(manifest_json(Some(0)).as_bytes()).unwrap();
    let plan = update_plan(&newer, &installed, false);
    let names: Vec<&str> = plan
        .downloads
        .iter()
        .map(|file| file.file_name.as_str())
        .collect();
    assert_eq!(names, ["4-225-113.streets"]);
    assert_eq!(plan.delete_files, ["4-225-114.streets"]);

    let mut job = Job {
        transport: &transport,
        store: &scratch.store,
        free_bytes: None,
        progress: &mut |_| {},
        cancel: &transport.cancel,
    };
    let installed = update(&mut job, &plan, &newer.dataset).unwrap();
    assert_eq!(
        scratch.block_files(),
        ["4-225-113.streets", "4-226-113.streets"]
    );
    assert_eq!(
        fs::read(scratch.store.blocks_dir().join("4-225-113.streets")).unwrap(),
        content("4-225-113.streets", 1)
    );
    let north = area(&newer, "eu/fr/north");
    assert_eq!(
        area_status(&newer, &installed, north, false),
        AreaStatus::Complete
    );
}

#[test]
fn the_limits_module_is_optional_and_separate() {
    let scratch = Scratch::new("limits");
    let transport = FakeTransport::serving(None);
    let manifest = manifest();
    let installed = scratch
        .install(&transport, "eu/fr/south", false, None)
        .0
        .unwrap();
    // South holds blocks 1 and 2; only block 1 has limits.
    let plan = limits_plan(&manifest, &installed);
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].file_name, "4-226-113.limits");

    let mut job = Job {
        transport: &transport,
        store: &scratch.store,
        free_bytes: None,
        progress: &mut |_| {},
        cancel: &transport.cancel,
    };
    let installed = install_limits(&mut job, &manifest).unwrap();
    assert!(installed.files.contains_key("4-226-113.limits"));
    assert!(limits_plan(&manifest, &installed).is_empty());
    let south = area(&manifest, "eu/fr/south");
    assert_eq!(
        area_status(&manifest, &installed, south, true),
        AreaStatus::Complete
    );

    let installed = remove_limits(&scratch.store).unwrap();
    assert_eq!(
        scratch.block_files(),
        ["4-225-114.streets", "4-226-113.streets"]
    );
    assert!(!installed.files.contains_key("4-226-113.limits"));
    assert_eq!(installed.areas.len(), 1);
}

#[test]
fn an_interrupted_download_resumes_where_it_stopped() {
    let scratch = Scratch::new("resume");
    let transport = FakeTransport::serving(None);
    transport.fail_after.set(Some(300));
    let (outcome, _) = scratch.install(&transport, "eu/fr/north", false, None);
    assert!(matches!(
        outcome,
        Err(DataError::Net(NetError::Interrupted))
    ));
    assert_eq!(scratch.partial_files(), 1);
    assert!(scratch.block_files().is_empty());
    assert!(scratch.store.load_installed().areas.is_empty());

    let installed = scratch
        .install(&transport, "eu/fr/north", false, None)
        .0
        .unwrap();
    // The second attempt asked for the first file from where the first one stopped.
    let requests = transport.requests.borrow();
    assert_eq!(requests[1].0, requests[0].0);
    assert_eq!(requests[1].1, 320);
    assert_eq!(installed.files.len(), 2);
    assert_eq!(scratch.partial_files(), 0);
    assert_eq!(
        fs::read(scratch.store.blocks_dir().join("4-225-113.streets")).unwrap(),
        content("4-225-113.streets", 0)
    );
}

#[test]
fn a_server_that_ignores_the_offset_is_handled() {
    let scratch = Scratch::new("no-range");
    let mut transport = FakeTransport::serving(None);
    transport.honour_ranges = false;
    transport.fail_after.set(Some(300));
    assert!(
        scratch
            .install(&transport, "eu/fr/north", false, None)
            .0
            .is_err()
    );
    scratch
        .install(&transport, "eu/fr/north", false, None)
        .0
        .unwrap();
    assert_eq!(
        fs::read(scratch.store.blocks_dir().join("4-225-113.streets")).unwrap(),
        content("4-225-113.streets", 0)
    );
}

#[test]
fn a_damaged_download_is_discarded() {
    let scratch = Scratch::new("integrity");
    let mut transport = FakeTransport::serving(None);
    let url = source::asset_url(RELEASE, "4-225-113.streets");
    transport.files.get_mut(&url).unwrap()[10] ^= 0xFF;
    let (outcome, _) = scratch.install(&transport, "eu/fr/north", false, None);
    assert!(
        matches!(outcome, Err(DataError::Integrity { file_name }) if file_name == "4-225-113.streets")
    );
    assert_eq!(scratch.partial_files(), 0);
    assert!(scratch.block_files().is_empty());

    // Too long is wrong as well.
    transport
        .files
        .insert(url, content("4-225-113.streets", 0).repeat(2));
    let (outcome, _) = scratch.install(&transport, "eu/fr/north", false, None);
    assert!(matches!(outcome, Err(DataError::Integrity { .. })));
    assert!(scratch.block_files().is_empty());
}

#[test]
fn cancelling_keeps_the_partial_file_for_later() {
    let scratch = Scratch::new("cancel");
    let transport = FakeTransport::serving(None);
    transport.cancel_after.set(Some(200));
    let (outcome, _) = scratch.install(&transport, "eu/fr/north", false, None);
    assert!(matches!(outcome, Err(DataError::Cancelled)));
    assert_eq!(scratch.partial_files(), 1);
    assert!(scratch.store.load_installed().areas.is_empty());
}

#[test]
fn nothing_is_downloaded_without_enough_free_space() {
    let scratch = Scratch::new("space");
    let transport = FakeTransport::serving(None);
    let (outcome, _) = scratch.install(&transport, "eu/fr/north", false, Some(1 << 20));
    assert!(matches!(outcome, Err(DataError::NoSpace { free, .. }) if free == 1 << 20));
    assert!(transport.requests.borrow().is_empty());
    scratch
        .install(&transport, "eu/fr/north", false, Some(1 << 30))
        .0
        .unwrap();
}

#[test]
fn network_failures_are_reported_not_fatal() {
    let scratch = Scratch::new("offline");
    let mut transport = FakeTransport::serving(None);
    transport.files.clear();
    let (outcome, _) = scratch.install(&transport, "eu/fr/north", false, None);
    assert!(matches!(outcome, Err(DataError::Net(NetError::NotFound))));
    assert!(matches!(
        fetch_manifest(&transport, &scratch.store, &transport.cancel),
        Err(DataError::Net(NetError::NotFound))
    ));
}

#[test]
fn only_a_valid_manifest_is_stored() {
    let scratch = Scratch::new("manifest");
    assert!(scratch.store.load_manifest().is_none());
    let mut transport = FakeTransport::serving(None);
    let fetched = fetch_manifest(&transport, &scratch.store, &transport.cancel).unwrap();
    assert_eq!(scratch.store.load_manifest().unwrap().unwrap(), fetched);

    // A manifest for a newer app is refused and does not replace the stored one.
    let newer = manifest_json(None).replace(r#""manifest_version": 1"#, r#""manifest_version": 3"#);
    transport
        .files
        .insert(source::manifest_url(), newer.into_bytes());
    assert!(matches!(
        fetch_manifest(&transport, &scratch.store, &transport.cancel),
        Err(DataError::Manifest(
            ManifestError::UnsupportedManifestVersion(3)
        ))
    ));
    assert_eq!(scratch.store.load_manifest().unwrap().unwrap(), fetched);
}

#[test]
fn stale_partial_files_are_discarded_and_delete_all_empties_the_store() {
    let scratch = Scratch::new("cleanup");
    let transport = FakeTransport::serving(None);
    scratch
        .install(&transport, "eu/fr/north", false, None)
        .0
        .unwrap();
    // A block file the app did not download itself, and two unfinished downloads.
    fs::write(scratch.store.blocks_dir().join("5-1-1.streets"), "x").unwrap();
    let (wanted, stale) = ("a".repeat(64), "b".repeat(64));
    for checksum in [&wanted, &stale] {
        fs::write(scratch.store.partial_path(checksum), "partial").unwrap();
    }

    scratch.store.discard_partials(&[wanted]).unwrap();
    assert_eq!(scratch.partial_files(), 1);
    // Block files are never removed behind the user's back.
    assert_eq!(scratch.block_files().len(), 3);

    scratch.store.delete_all().unwrap();
    assert!(scratch.block_files().is_empty());
    assert_eq!(scratch.partial_files(), 0);
    assert_eq!(scratch.store.load_installed(), Installed::default());
    assert_eq!(scratch.store.used_bytes(), 0);
}

#[test]
fn a_partial_file_longer_than_the_servers_file_is_discarded() {
    let scratch = Scratch::new("too-long");
    let mut transport = FakeTransport::serving(None);
    transport.fail_after.set(Some(300));
    assert!(
        scratch
            .install(&transport, "eu/fr/north", false, None)
            .0
            .is_err()
    );
    assert_eq!(scratch.partial_files(), 1);
    // The published file turns out to be shorter than what already arrived.
    let url = source::asset_url(RELEASE, "4-225-113.streets");
    transport.files.get_mut(&url).unwrap().truncate(100);
    let (outcome, _) = scratch.install(&transport, "eu/fr/north", false, None);
    assert!(matches!(outcome, Err(DataError::Integrity { .. })));
    assert_eq!(scratch.partial_files(), 0);
}

#[test]
fn a_cancelled_list_download_changes_nothing() {
    let scratch = Scratch::new("list-cancel");
    let transport = FakeTransport::serving(None);
    transport.cancel_after.set(Some(0));
    assert!(matches!(
        fetch_manifest(&transport, &scratch.store, &transport.cancel),
        Err(DataError::Cancelled)
    ));
    assert!(scratch.store.load_manifest().is_none());
}

#[test]
fn names_follow_the_language_with_a_fallback() {
    let manifest = manifest();
    let france = area(&manifest, "eu/fr");
    assert_eq!(manifest.display_name(france, "de-AT"), "Frankreich");
    assert_eq!(manifest.display_name(france, "fr"), "France");
}

#[test]
fn the_demo_data_set_installs_and_names_its_streets() {
    use crate::streets::StreetIndex;

    let scratch = Scratch::new("demo");
    let mut transport = FakeTransport::serving(None);
    transport.files = crate::sim::demo_downloads().into_iter().collect();
    let manifest = fetch_manifest(&transport, &scratch.store, &transport.cancel).unwrap();
    assert_eq!(manifest.roots().len(), 1);
    let everything = manifest.roots()[0];
    let plan = install_plan(&manifest, &Installed::default(), everything, true);
    assert_eq!(plan.downloads.len(), 6);
    let mut job = Job {
        transport: &transport,
        store: &scratch.store,
        free_bytes: None,
        progress: &mut |_| {},
        cancel: &transport.cancel,
    };
    let installed = install(&mut job, &plan, &manifest.dataset).unwrap();
    assert_eq!(
        area_status(&manifest, &installed, everything, true),
        AreaStatus::Complete
    );

    let mut index = StreetIndex::open(&scratch.store.blocks_dir(), true).unwrap();
    assert!(index.problems().is_empty());
    let (latitude, longitude) = crate::sim::demo_streets()[0].points[0];
    assert!(!index.nearby(latitude, longitude, 30.0).is_empty());
    // Close the files before the scratch directory is removed.
    index.close();
}

#[test]
fn a_written_manifest_reads_back_the_same() {
    let original = manifest();
    let text = write_manifest(
        &original.dataset,
        &original.attribution,
        &original.releases,
        &original.blocks,
        &original.areas,
    );
    assert_eq!(Manifest::parse(text.as_bytes()).unwrap(), original);
    // Optional parts that are empty are left out.
    assert!(!text.contains("\"parent\":null") && !text.contains("\"names\":{}"));
}
