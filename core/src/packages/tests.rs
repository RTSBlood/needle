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

/// A manifest whose block `changed` (if any) has new content. Blocks 0 and 1 have limits.
fn manifest_json(changed: Option<usize>) -> String {
    let blocks: Vec<String> = BLOCKS
        .iter()
        .enumerate()
        .map(|(position, id)| {
            let revision = u32::from(changed == Some(position));
            let limits = if position < 2 {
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
        blocks.join(", ")
    )
}

fn manifest() -> Manifest {
    Manifest::parse(manifest_json(None).as_bytes()).unwrap()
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
        let mut files = HashMap::new();
        files.insert(source::manifest_url(), manifest_json(changed).into_bytes());
        for (position, id) in BLOCKS.iter().enumerate() {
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
        let manifest = manifest();
        let plan = install_plan(
            &manifest,
            &self.store.load_installed(),
            area(&manifest, area_id),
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
    let plan = removal_plan(&installed, "eu/fr/north");
    assert_eq!(plan.delete_files, ["4-225-113.streets"]);
    assert_eq!(plan.kept_blocks, ["4-226-113"]);
    assert_eq!(plan.freed_bytes, 1160);
    let installed = remove(&scratch.store, "eu/fr/north").unwrap();
    assert_eq!(
        scratch.block_files(),
        ["4-225-114.streets", "4-226-113.streets"]
    );
    assert!(!installed.areas.contains_key("eu/fr/north"));

    // Removing the last user deletes everything.
    let installed = remove(&scratch.store, "eu/fr/south").unwrap();
    assert!(scratch.block_files().is_empty());
    assert_eq!(installed, Installed::default());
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
