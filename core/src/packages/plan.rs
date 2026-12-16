//! What is installed, and what each user action would download or delete. No I/O here.
//!
//! Areas overlap: a district's blocks are also blocks of its region and of its country. A block
//! already on the device is therefore never downloaded twice, and a block is only deleted when
//! no installed area lists it any more.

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

/// One area the user installed.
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

/// What removing an area deletes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovalPlan {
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

/// Plans the removal of an installed area: a block listed by another installed area stays.
pub fn removal_plan(installed: &Installed, area_id: &str) -> RemovalPlan {
    let still_needed: BTreeSet<&String> = installed
        .areas
        .iter()
        .filter(|(id, _)| id.as_str() != area_id)
        .flat_map(|(_, area)| &area.blocks)
        .collect();
    let mut plan = RemovalPlan {
        delete_files: Vec::new(),
        kept_blocks: Vec::new(),
        freed_bytes: 0,
    };
    for block in installed
        .areas
        .get(area_id)
        .map_or(&[][..], |area| &area.blocks)
    {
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
