//! Puts the blocks into releases and writes the manifest (`index.json`).
//!
//! A block whose files did not change since the previous manifest stays in the release that
//! already carries it: only what changed is uploaded, and only what changed is downloaded again
//! by the app.

use std::collections::{BTreeSet, HashMap};

use needle_core::packages::{AreaEntry, BlockEntry, FileEntry, Manifest, write_manifest};
use needle_core::streets::Tile;

use crate::Failure;
use crate::areas::Config;

/// GitHub accepts about a thousand files per release, and a block has up to two.
pub const BLOCKS_PER_RELEASE: usize = 450;

/// The files of one block, as built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockFiles {
    /// The tile the block covers.
    pub tile: Tile,
    /// Size and checksum of the `.streets` file.
    pub streets: FileEntry,
    /// Size and checksum of the `.limits` file, when there is one.
    pub limits: Option<FileEntry>,
    /// Positions, in the configuration, of the areas that have streets in the block.
    pub areas: BTreeSet<usize>,
}

/// Where the files of one block go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    /// The tile of the block.
    pub tile: Tile,
    /// Tag of the release that carries the files.
    pub release: String,
    /// The files are new or changed: they have to be uploaded.
    pub upload: bool,
}

/// Everything needed to publish a data set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Publication {
    /// Content of `index.json`.
    pub manifest: String,
    /// One placement per block.
    pub placements: Vec<Placement>,
    /// Tags of the releases to create.
    pub new_releases: Vec<String>,
    /// Tags of the previous manifest that the new one does not use any more.
    pub obsolete_releases: Vec<String>,
}

/// Tag of the release holding the blocks `number * BLOCKS_PER_RELEASE` and following of a
/// data set.
fn release_tag(dataset: &str, number: usize) -> String {
    format!("data-{dataset}-{number:03}")
}

/// Assigns every block to a release and writes the manifest. `dataset` names this version of
/// the data, usually by its date; it becomes part of the release tags.
pub fn publish(
    config: &Config,
    mut blocks: Vec<BlockFiles>,
    dataset: &str,
    previous: Option<&Manifest>,
) -> Result<Publication, Failure> {
    let plain =
        |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b".-".contains(&byte);
    if dataset.is_empty() || dataset.len() > 32 || !dataset.bytes().all(plain) {
        return Err(
            "the data set name must be 1 to 32 characters among a-z, 0-9, '.' and '-'".into(),
        );
    }
    blocks.sort_by_key(|block| block.tile);

    let mut published: HashMap<&str, (&BlockEntry, &str)> = HashMap::new();
    for entry in previous.iter().flat_map(|manifest| &manifest.blocks) {
        let tag = previous.and_then(|manifest| manifest.releases.get(entry.release));
        if let Some(tag) = tag {
            published.insert(&entry.id, (entry, tag));
        }
    }

    let mut placements = Vec::with_capacity(blocks.len());
    let mut changed = 0;
    for block in &blocks {
        let id = block.tile.id();
        let unchanged = published
            .get(id.as_str())
            .filter(|(entry, _)| entry.streets == block.streets && entry.limits == block.limits);
        let (release, upload) = match unchanged {
            Some((_, tag)) => ((*tag).to_owned(), false),
            None => {
                changed += 1;
                (
                    release_tag(dataset, (changed - 1) / BLOCKS_PER_RELEASE),
                    true,
                )
            }
        };
        placements.push(Placement {
            tile: block.tile,
            release,
            upload,
        });
    }

    let uploads = placements.iter().filter(|placement| placement.upload);
    let new_releases: BTreeSet<&str> = uploads
        .map(|placement| placement.release.as_str())
        .collect();
    let earlier: &[String] = previous.map_or(&[], |manifest| &manifest.releases);
    if let Some(taken) = earlier
        .iter()
        .find(|tag| new_releases.contains(tag.as_str()))
    {
        return Err(
            format!("release {taken} exists already: give this data set another name").into(),
        );
    }
    let used: BTreeSet<&str> = placements
        .iter()
        .map(|placement| placement.release.as_str())
        .collect();
    let releases: Vec<String> = used.iter().map(|tag| (*tag).to_owned()).collect();

    let entries: Vec<BlockEntry> = blocks
        .iter()
        .zip(&placements)
        .map(|(block, placement)| BlockEntry {
            id: block.tile.id(),
            release: releases
                .binary_search(&placement.release)
                .unwrap_or_default(),
            streets: block.streets.clone(),
            limits: block.limits.clone(),
        })
        .collect();
    let areas: Vec<AreaEntry> = config
        .areas
        .iter()
        .enumerate()
        .map(|(position, area)| {
            let own = blocks.iter().enumerate();
            let own = own.filter(|(_, block)| block.areas.contains(&position));
            AreaEntry {
                id: area.id.clone(),
                parent: area.parent.clone(),
                name: area.name.clone(),
                names: area.names.clone(),
                kind: area.kind,
                blocks: own.map(|(index, _)| index).collect(),
            }
        })
        .collect();
    let manifest = write_manifest(dataset, &config.attribution, &releases, &entries, &areas);
    // The app's own reader has the last word on what is publishable.
    Manifest::parse(manifest.as_bytes())?;

    Ok(Publication {
        manifest,
        new_releases: new_releases.iter().map(|tag| (*tag).to_owned()).collect(),
        obsolete_releases: earlier
            .iter()
            .filter(|tag| !used.contains(tag.as_str()))
            .cloned()
            .collect(),
        placements,
    })
}

#[cfg(test)]
mod tests {
    use needle_core::packages::{AreaStatus, Installed, area_bytes, area_status};

    use super::*;

    fn config() -> Config {
        Config::parse(
            r#"{ "areas": [
                { "id": "north", "name": "Northland", "kind": "continent" },
                { "id": "north/coast", "parent": "north", "name": "Coastland", "kind": "country",
                  "source": "coast.osm.pbf" },
                { "id": "north/hills", "parent": "north", "name": "Hillmark", "kind": "country",
                  "source": "hills.osm.pbf" }
            ] }"#,
        )
        .unwrap()
    }

    fn file(size: u64, content: u8) -> FileEntry {
        FileEntry {
            size,
            sha256: format!("{content:02x}").repeat(32),
        }
    }

    fn block(x: u32, content: u8, areas: &[usize]) -> BlockFiles {
        BlockFiles {
            tile: Tile {
                level: 2,
                x,
                y: 113,
            },
            streets: file(1_000, content),
            limits: content.is_multiple_of(2).then(|| file(100, content)),
            areas: areas.iter().copied().collect(),
        }
    }

    #[test]
    fn a_first_data_set_uploads_everything() {
        // Given out of order: the manifest lists blocks by tile.
        let blocks = vec![block(226, 2, &[2]), block(225, 1, &[1, 2])];
        let publication = publish(&config(), blocks, "2026-12-01", None).unwrap();
        assert_eq!(publication.new_releases, ["data-2026-12-01-000"]);
        assert!(publication.obsolete_releases.is_empty());
        assert!(
            publication
                .placements
                .iter()
                .all(|placement| placement.upload)
        );

        let manifest = Manifest::parse(publication.manifest.as_bytes()).unwrap();
        assert_eq!(manifest.dataset, "2026-12-01");
        assert_eq!(
            manifest.attribution,
            "© OpenStreetMap contributors, ODbL 1.0"
        );
        assert_eq!(manifest.blocks[0].id, "2-225-113");
        assert!(manifest.blocks[0].limits.is_none() && manifest.blocks[1].limits.is_some());
        // The border block belongs to both countries; the continent is the sum of them.
        let area = |id: &str| manifest.area_index(id).unwrap();
        assert_eq!(manifest.area_blocks(area("north/coast")), [0]);
        assert_eq!(manifest.area_blocks(area("north/hills")), [0, 1]);
        assert_eq!(manifest.area_blocks(area("north")), [0, 1]);
        assert_eq!(area_bytes(&manifest, area("north"), true), 2_100);
        let nothing = Installed::default();
        assert_eq!(
            area_status(&manifest, &nothing, area("north"), true),
            AreaStatus::NotInstalled
        );
    }

    #[test]
    fn many_blocks_are_spread_over_several_releases() {
        let blocks = (0..BLOCKS_PER_RELEASE as u32 + 1).map(|x| block(x, 1, &[1]));
        let publication = publish(&config(), blocks.collect(), "v1", None).unwrap();
        assert_eq!(publication.new_releases, ["data-v1-000", "data-v1-001"]);
        let last = publication.placements.last().unwrap();
        assert_eq!(last.release, "data-v1-001");
        let first_release = publication
            .placements
            .iter()
            .filter(|p| p.release == "data-v1-000");
        assert_eq!(first_release.count(), BLOCKS_PER_RELEASE);
    }

    #[test]
    fn only_what_changed_is_uploaded_again() {
        let first = vec![
            block(225, 1, &[1]),
            block(226, 2, &[1]),
            block(227, 3, &[2]),
        ];
        let before = publish(&config(), first, "2026-12-01", None).unwrap();
        let previous = Manifest::parse(before.manifest.as_bytes()).unwrap();

        // One block is unchanged, one has new content, one is gone and one is new.
        let second = vec![
            block(225, 1, &[1]),
            block(226, 4, &[1]),
            block(228, 5, &[2]),
        ];
        let after = publish(&config(), second.clone(), "2027-01-01", Some(&previous)).unwrap();
        let uploads: Vec<bool> = after.placements.iter().map(|p| p.upload).collect();
        assert_eq!(uploads, [false, true, true]);
        assert_eq!(after.placements[0].release, "data-2026-12-01-000");
        assert_eq!(after.new_releases, ["data-2027-01-01-000"]);
        // The old release still carries the unchanged block.
        assert!(after.obsolete_releases.is_empty());
        let manifest = Manifest::parse(after.manifest.as_bytes()).unwrap();
        assert_eq!(
            manifest.releases,
            ["data-2026-12-01-000", "data-2027-01-01-000"]
        );
        let releases: Vec<usize> = manifest.blocks.iter().map(|block| block.release).collect();
        assert_eq!(releases, [0, 1, 1]);

        // Once nothing of it is left, the old release is reported as obsolete.
        let third = vec![block(225, 7, &[1])];
        let later = Manifest::parse(after.manifest.as_bytes()).unwrap();
        let last = publish(&config(), third, "2027-02-01", Some(&later)).unwrap();
        assert_eq!(
            last.obsolete_releases,
            ["data-2026-12-01-000", "data-2027-01-01-000"]
        );

        // The same name cannot be used for two different data sets.
        assert!(publish(&config(), second, "2026-12-01", Some(&previous)).is_err());
        assert!(publish(&config(), Vec::new(), "Not A Name", None).is_err());
    }
}
