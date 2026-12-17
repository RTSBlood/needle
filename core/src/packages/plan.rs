//! What is installed, and what each user action would download or delete. No I/O here.
//!
//! Areas overlap: a district's blocks are also blocks of its region and of its country. A block
//! already on the device is therefore never downloaded twice, and a block is only deleted when
//! no installed area lists it any more.
//!
//! Areas also nest: installing a country brings its regions, and each of them can be removed on
//! its own afterwards. The country then stops being installed as a whole: its other regions are
//! recorded in its place, so they stay on the device and can be removed one by one in turn.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::manifest::{BlockEntry, FileEntry, Manifest};
use crate::source;

/// What is on the device, as recorded in `installed.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Installed {
    /// The areas the user installed, by area id.
    pub areas: BTreeMap<String, InstalledArea>,
    /// The verified files present, by file name.
    pub files: BTreeMap<String, FileEntry>,
}

/// One installed area: the user installed it, or it is what is left of a larger area the user
/// installed and then removed a part of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledArea {
    /// Display name at the time of installation.
    pub name: String,
    /// Data set version it was installed from.
    pub dataset: String,
    /// Ids of the blocks it is made of.
    pub blocks: Vec<String>,
}

/// One file to download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Download {
    /// Name of the file on the device, such as `6-56-42.streets`.
    pub file_name: String,
    /// Where to get it.
    pub url: String,
    /// Expected size in bytes.
    pub size: u64,
    /// Expected SHA-256.
    pub sha256: String,
}

/// What installing an area takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallPlan {
    /// The area to install.
    pub area_id: String,
    /// Its display name.
    pub area_name: String,
    /// Ids of all its blocks.
    pub blocks: Vec<String>,
    /// The files that are missing or outdated.
    pub downloads: Vec<Download>,
    /// Total size of `downloads`.
    pub download_bytes: u64,
    /// Size of the files already on the device that the area reuses.
    pub reused_bytes: u64,
}

/// What removing an area takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovalPlan {
    /// The installed areas once it is removed.
    pub areas: BTreeMap<String, InstalledArea>,
    /// Files no other installed area needs.
    pub delete_files: Vec<String>,
    /// Blocks kept because another installed area still lists them.
    pub kept_blocks: Vec<String>,
    /// Total size of `delete_files`.
    pub freed_bytes: u64,
}

/// What bringing the installed areas up to date with a new manifest takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdatePlan {
    /// New block list of every installed area that the manifest still has.
    pub areas: Vec<(String, Vec<String>)>,
    /// The files that changed or are new.
    pub downloads: Vec<Download>,
    /// Files of blocks that no installed area lists any more.
    pub delete_files: Vec<String>,
    /// Total size of `downloads`.
    pub download_bytes: u64,
}

/// How much of an area is on the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AreaStatus {
    /// None of its files is present.
    NotInstalled,
    /// Some files are present, some are missing.
    Partial,
    /// Every file is present and current.
    Complete,
    /// Every file is present, but at least one changed in the manifest.
    UpdateAvailable,
}

fn file_names(block_id: &str) -> (String, String) {
    (format!("{block_id}.streets"), format!("{block_id}.limits"))
}

/// The files a block needs: its streets, and its limits when they are wanted and exist.
fn required(block: &BlockEntry, with_limits: bool) -> Vec<(String, &FileEntry)> {
    let (streets, limits) = file_names(&block.id);
    let mut files = vec![(streets, &block.streets)];
    if let Some(entry) = block.limits.as_ref().filter(|_| with_limits) {
        files.push((limits, entry));
    }
    files
}

fn is_current(installed: &Installed, file_name: &str, entry: &FileEntry) -> bool {
    installed
        .files
        .get(file_name)
        .is_some_and(|present| present.sha256 == entry.sha256)
}

fn download(
    manifest: &Manifest,
    block: &BlockEntry,
    file_name: String,
    entry: &FileEntry,
) -> Download {
    let release = manifest
        .releases
        .get(block.release)
        .map_or("", String::as_str);
    Download {
        url: source::asset_url(release, &file_name),
        file_name,
        size: entry.size,
        sha256: entry.sha256.clone(),
    }
}

/// Plans the installation of an area: only the files that are missing or outdated are fetched.
pub fn install_plan(
    manifest: &Manifest,
    installed: &Installed,
    area: usize,
    with_limits: bool,
) -> InstallPlan {
    let blocks = manifest.area_blocks(area);
    let mut plan = InstallPlan {
        area_id: manifest
            .areas
            .get(area)
            .map_or_else(String::new, |entry| entry.id.clone()),
        area_name: manifest
            .areas
            .get(area)
            .map_or_else(String::new, |entry| entry.name.clone()),
        blocks: blocks
            .iter()
            .map(|block| manifest.blocks[*block].id.clone())
            .collect(),
        downloads: Vec::new(),
        download_bytes: 0,
        reused_bytes: 0,
    };
    for block in blocks.iter().map(|block| &manifest.blocks[*block]) {
        for (file_name, entry) in required(block, with_limits) {
            if is_current(installed, &file_name, entry) {
                plan.reused_bytes += entry.size;
            } else {
                plan.download_bytes += entry.size;
                plan.downloads
                    .push(download(manifest, block, file_name, entry));
            }
        }
    }
    plan
}

/// Ids of all the blocks of an area.
fn block_ids(manifest: &Manifest, area: usize) -> Vec<String> {
    let blocks = manifest.area_blocks(area);
    let ids = blocks
        .iter()
        .map(|block| manifest.blocks[*block].id.clone());
    ids.collect()
}

/// What is left of the installed areas that contain an area once it is taken out of them.
#[derive(Default)]
struct Remainder<'a> {
    /// Ids of the installed areas that contain it: they stop being installed as a whole.
    divided: Vec<&'a str>,
    /// The areas beside it, and beside each area on the way up to the outermost of those: they
    /// stay installed. Each comes with the data set of the installed area it was part of.
    beside: Vec<(usize, &'a str)>,
}

/// Takes an area out of the installed areas that contain it. `None` when one of them cannot be
/// divided: it, or an area on the way down, has blocks of its own, which none of the areas
/// below could keep on the device.
fn remainder<'a>(
    manifest: &Manifest,
    installed: &'a Installed,
    area: usize,
) -> Option<Remainder<'a>> {
    let mut remainder = Remainder::default();
    // The areas beside the way up that no installed area was found above so far.
    let mut beside = Vec::new();
    let mut only_groups = true;
    let mut below = area;
    for above in manifest.ancestors(area) {
        let entry = &manifest.areas[above];
        only_groups &= entry.blocks.is_empty();
        let children = manifest.children(above).iter().copied();
        beside.extend(children.filter(|child| *child != below));
        if let Some((id, record)) = installed.areas.get_key_value(&entry.id) {
            if !only_groups {
                return None;
            }
            remainder.divided.push(id);
            let dataset = record.dataset.as_str();
            let kept = beside.drain(..).map(|child| (child, dataset));
            remainder.beside.extend(kept);
        }
        below = above;
    }
    Some(remainder)
}

/// Whether an area is installed, itself or as the sum of the areas it groups.
fn installed_whole(manifest: &Manifest, installed: &Installed, area: usize) -> bool {
    let mut pending = vec![area];
    while let Some(area) = pending.pop() {
        let Some(entry) = manifest.areas.get(area) else {
            return false;
        };
        if installed.areas.contains_key(&entry.id) {
            continue;
        }
        let children = manifest.children(area);
        if children.is_empty() || !entry.blocks.is_empty() {
            return false;
        }
        pending.extend(children);
    }
    true
}

/// Whether the user can remove an area: it is installed, it is part of a larger installed area
/// that can be divided, or it only groups areas that are all installed. An area that is on the
/// device merely because its neighbours need all its blocks is not: nothing would be deleted.
pub fn removable(manifest: &Manifest, installed: &Installed, area: usize) -> bool {
    remainder(manifest, installed, area).is_some_and(|remainder| {
        !remainder.divided.is_empty() || installed_whole(manifest, installed, area)
    })
}

/// A removal that removes nothing.
fn unchanged(installed: &Installed) -> RemovalPlan {
    RemovalPlan {
        areas: installed.areas.clone(),
        delete_files: Vec::new(),
        kept_blocks: Vec::new(),
        freed_bytes: 0,
    }
}

/// Whether a larger installed area contains an area: it is then not listed on its own.
pub fn within_installed(manifest: &Manifest, installed: &Installed, area: usize) -> bool {
    let mut above = manifest.ancestors(area);
    above.any(|above| installed.areas.contains_key(&manifest.areas[above].id))
}

/// Plans the removal of an area: a block listed by another installed area stays.
///
/// The area goes with every installed area inside it. An installed area that contains it is
/// replaced by the areas beside it, which stay on the device. Without a list of areas, or for
/// an area that left it, nothing tells what contains what: the area goes alone.
pub fn removal_plan(
    manifest: Option<&Manifest>,
    installed: &Installed,
    area_id: &str,
) -> RemovalPlan {
    let mut areas = installed.areas.clone();
    // The blocks that go unless an area that stays lists them.
    let mut given_up: BTreeSet<&String> = BTreeSet::new();
    let listed = manifest.and_then(|manifest| Some((manifest, manifest.area_index(area_id)?)));
    match listed {
        None => {
            areas.remove(area_id);
            given_up.extend(
                installed
                    .areas
                    .get(area_id)
                    .into_iter()
                    .flat_map(|area| &area.blocks),
            );
        }
        Some((manifest, area)) => {
            // An area held by one that cannot be divided stays on the device: nothing changes.
            let Some(remainder) = remainder(manifest, installed, area) else {
                return unchanged(installed);
            };
            let inside = manifest.subtree(area);
            for id in inside.iter().map(|inside| &manifest.areas[*inside].id) {
                areas.remove(id);
                given_up.extend(
                    installed
                        .areas
                        .get(id)
                        .into_iter()
                        .flat_map(|area| &area.blocks),
                );
            }
            // Of an area that is divided, only the blocks known to be those of the area that
            // goes are given up: an older list may have named the others differently.
            let own: BTreeSet<String> = block_ids(manifest, area).into_iter().collect();
            for id in remainder.divided {
                areas.remove(id);
                let blocks = installed
                    .areas
                    .get(id)
                    .into_iter()
                    .flat_map(|area| &area.blocks);
                given_up.extend(blocks.filter(|block| own.contains(*block)));
            }
            for (beside, dataset) in remainder.beside {
                let entry = &manifest.areas[beside];
                areas
                    .entry(entry.id.clone())
                    .or_insert_with(|| InstalledArea {
                        name: entry.name.clone(),
                        dataset: dataset.to_owned(),
                        blocks: block_ids(manifest, beside),
                    });
            }
        }
    }

    let mut plan = unchanged(installed);
    let still_needed: BTreeSet<&String> = areas.values().flat_map(|area| &area.blocks).collect();
    for block in given_up {
        if still_needed.contains(block) {
            plan.kept_blocks.push(block.clone());
            continue;
        }
        let (streets, limits) = file_names(block);
        for file_name in [streets, limits] {
            if let Some(entry) = installed.files.get(&file_name) {
                plan.freed_bytes += entry.size;
                plan.delete_files.push(file_name);
            }
        }
    }
    plan.areas = areas;
    plan
}

/// Plans the update of every installed area to a new manifest. Areas that the manifest no
/// longer has are left as they are.
pub fn update_plan(manifest: &Manifest, installed: &Installed, with_limits: bool) -> UpdatePlan {
    let mut plan = UpdatePlan {
        areas: Vec::new(),
        downloads: Vec::new(),
        delete_files: Vec::new(),
        download_bytes: 0,
    };
    let mut needed_blocks: BTreeSet<String> = BTreeSet::new();
    let mut planned: BTreeSet<String> = BTreeSet::new();
    for (area_id, area) in &installed.areas {
        let Some(position) = manifest.area_index(area_id) else {
            needed_blocks.extend(area.blocks.iter().cloned());
            continue;
        };
        let blocks = manifest.area_blocks(position);
        for block in blocks.iter().map(|block| &manifest.blocks[*block]) {
            needed_blocks.insert(block.id.clone());
            for (file_name, entry) in required(block, with_limits) {
                if !is_current(installed, &file_name, entry) && planned.insert(file_name.clone()) {
                    plan.download_bytes += entry.size;
                    plan.downloads
                        .push(download(manifest, block, file_name, entry));
                }
            }
        }
        let ids = blocks
            .iter()
            .map(|block| manifest.blocks[*block].id.clone());
        plan.areas.push((area_id.clone(), ids.collect()));
    }
    for file_name in installed.files.keys() {
        let block = file_name.split('.').next().unwrap_or_default();
        if !needed_blocks.contains(block) {
            plan.delete_files.push(file_name.clone());
        }
    }
    plan
}

/// The speed-limit files that the installed areas lack (when the user turns the module on).
pub fn limits_plan(manifest: &Manifest, installed: &Installed) -> Vec<Download> {
    let wanted: BTreeSet<&String> = installed
        .areas
        .values()
        .flat_map(|area| &area.blocks)
        .collect();
    let mut downloads = Vec::new();
    for block in manifest
        .blocks
        .iter()
        .filter(|block| wanted.contains(&block.id))
    {
        let (_, file_name) = file_names(&block.id);
        if let Some(entry) = &block.limits
            && !is_current(installed, &file_name, entry)
        {
            downloads.push(download(manifest, block, file_name, entry));
        }
    }
    downloads
}

/// How much of an area is on the device. An area whose sub-areas are all installed is complete.
pub fn area_status(
    manifest: &Manifest,
    installed: &Installed,
    area: usize,
    with_limits: bool,
) -> AreaStatus {
    let (mut current, mut stale, mut missing) = (0, 0, 0);
    for block in manifest.area_blocks(area) {
        for (file_name, entry) in required(&manifest.blocks[block], with_limits) {
            match installed.files.get(&file_name) {
                Some(present) if present.sha256 == entry.sha256 => current += 1,
                Some(_) => stale += 1,
                None => missing += 1,
            }
        }
    }
    match (current + stale, stale, missing) {
        (0, _, _) => AreaStatus::NotInstalled,
        (_, _, 1..) => AreaStatus::Partial,
        (_, 1.., 0) => AreaStatus::UpdateAvailable,
        _ => AreaStatus::Complete,
    }
}

/// Total size of an area's files.
pub fn area_bytes(manifest: &Manifest, area: usize, with_limits: bool) -> u64 {
    let blocks = manifest.area_blocks(area);
    let files = blocks
        .iter()
        .flat_map(|block| required(&manifest.blocks[*block], with_limits));
    files.map(|(_, entry)| entry.size).sum()
}

/// Size of what installing an area would download.
pub fn missing_bytes(
    manifest: &Manifest,
    installed: &Installed,
    area: usize,
    with_limits: bool,
) -> u64 {
    let blocks = manifest.area_blocks(area);
    let files = blocks
        .iter()
        .flat_map(|block| required(&manifest.blocks[*block], with_limits));
    files
        .filter(|(file_name, entry)| !is_current(installed, file_name, entry))
        .map(|(_, entry)| entry.size)
        .sum()
}
