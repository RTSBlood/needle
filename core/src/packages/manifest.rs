//! The manifest (`index.json`): the tree of downloadable areas and the blocks they are made of.
//!
//! ```json
//! {
//!   "manifest_version": 1,
//!   "data_format": 1,
//!   "dataset": "2026-12-01",
//!   "attribution": "© OpenStreetMap contributors, ODbL 1.0",
//!   "releases": ["data-2026-12-01-000"],
//!   "blocks": [
//!     { "id": "6-56-42", "release": 0,
//!       "streets": { "size": 1830211, "sha256": "…" },
//!       "limits":  { "size": 20481,   "sha256": "…" } }
//!   ],
//!   "areas": [
//!     { "id": "europe", "name": "Europe", "kind": "continent", "blocks": [] },
//!     { "id": "europe/france", "parent": "europe", "name": "France", "kind": "country",
//!       "names": { "de": "Frankreich" }, "blocks": [0] }
//!   ]
//! }
//! ```
//!
//! An area is just a list of blocks: `blocks` holds indexes into the top-level `blocks` array
//! for the area's own blocks, and the full set of an area is its own list plus the sets of all
//! its descendants. A block's files are `<id>.streets` and `<id>.limits` in the release
//! `releases[release]`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::streets::{FORMAT_VERSION, Tile};

/// The only manifest version this code reads.
pub const MANIFEST_VERSION: u32 = 1;

/// Size and checksum of one downloadable file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    /// Size in bytes.
    pub size: u64,
    /// SHA-256 of the content, as 64 lowercase hexadecimal digits.
    pub sha256: String,
}

/// One data block and where to get it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockEntry {
    /// The tile id, such as `6-56-42`.
    pub id: String,
    /// Index of the release that carries the files, in `Manifest::releases`.
    pub release: usize,
    /// The street names file.
    pub streets: FileEntry,
    /// The speed limits file, when the block has any limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<FileEntry>,
}

/// Administrative level of an area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum AreaKind {
    Continent,
    Country,
    Region,
    District,
}

/// One downloadable area.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AreaEntry {
    /// Unique identifier, such as `europe/france/bretagne`.
    pub id: String,
    /// Identifier of the area this one belongs to; `None` at the top of the tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// Name in the local language.
    pub name: String,
    /// Names in other languages, by language tag.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub names: BTreeMap<String, String>,
    /// Administrative level.
    pub kind: AreaKind,
    /// Indexes of the area's own blocks (those of its sub-areas are not repeated here).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<usize>,
}

/// A manifest as it is written: the versions first, then what the data set defines.
#[derive(Serialize)]
struct Written<'a> {
    manifest_version: u32,
    data_format: u16,
    dataset: &'a str,
    attribution: &'a str,
    releases: &'a [String],
    blocks: &'a [BlockEntry],
    areas: &'a [AreaEntry],
}

/// Writes a manifest that this version of the app reads. The data generator publishes the
/// result as `index.json`; [`Manifest::parse`] tells whether it is consistent.
pub fn write_manifest(
    dataset: &str,
    attribution: &str,
    releases: &[String],
    blocks: &[BlockEntry],
    areas: &[AreaEntry],
) -> String {
    let written = Written {
        manifest_version: MANIFEST_VERSION,
        data_format: FORMAT_VERSION,
        dataset,
        attribution,
        releases,
        blocks,
        areas,
    };
    // Serialising plain data into a string cannot fail.
    serde_json::to_string(&written).unwrap_or_default()
}

/// Why a manifest cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestError {
    /// Not valid JSON, or not shaped like a manifest.
    Syntax(String),
    /// Written for a version of the app that reads another manifest version.
    UnsupportedManifestVersion(u32),
    /// The data files use a format this version of the app does not know.
    UnsupportedDataFormat(u16),
    /// Inconsistent content; the text says what.
    Invalid(&'static str),
}

impl fmt::Display for ManifestError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(detail) => write!(formatter, "the list of areas is unreadable: {detail}"),
            Self::UnsupportedManifestVersion(found) => write!(
                formatter,
                "the list of areas has version {found}; this app reads version {MANIFEST_VERSION}"
            ),
            Self::UnsupportedDataFormat(found) => write!(
                formatter,
                "the data uses format version {found}; this app reads version {FORMAT_VERSION}"
            ),
            Self::Invalid(what) => write!(formatter, "the list of areas is inconsistent: {what}"),
        }
    }
}

impl std::error::Error for ManifestError {}

/// The two fields read first, so that a newer manifest is refused for the right reason.
#[derive(Deserialize)]
struct Versions {
    manifest_version: u32,
    #[serde(default)]
    data_format: u16,
}

#[derive(Deserialize)]
struct Content {
    dataset: String,
    #[serde(default)]
    attribution: String,
    releases: Vec<String>,
    blocks: Vec<BlockEntry>,
    areas: Vec<AreaEntry>,
}

/// A validated manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    /// Version of the data set, typically the date of the OpenStreetMap snapshot.
    pub dataset: String,
    /// Attribution of the data, shown to the user.
    pub attribution: String,
    /// Release tags that carry the block files.
    pub releases: Vec<String>,
    /// Every block of the data set.
    pub blocks: Vec<BlockEntry>,
    /// Every area, parents before or after their children.
    pub areas: Vec<AreaEntry>,
    parents: Vec<Option<usize>>,
    children: Vec<Vec<usize>>,
    roots: Vec<usize>,
}

impl Manifest {
    /// Parses and validates a manifest. Unknown JSON fields are ignored.
    pub fn parse(bytes: &[u8]) -> Result<Self, ManifestError> {
        let syntax = |error: serde_json::Error| ManifestError::Syntax(error.to_string());
        let versions: Versions = serde_json::from_slice(bytes).map_err(syntax)?;
        if versions.manifest_version != MANIFEST_VERSION {
            return Err(ManifestError::UnsupportedManifestVersion(
                versions.manifest_version,
            ));
        }
        if versions.data_format > FORMAT_VERSION {
            return Err(ManifestError::UnsupportedDataFormat(versions.data_format));
        }
        let content: Content = serde_json::from_slice(bytes).map_err(syntax)?;

        let mut block_ids = HashSet::new();
        for block in &content.blocks {
            if Tile::parse(&block.id).is_none() || !block_ids.insert(block.id.as_str()) {
                return Err(ManifestError::Invalid("block id"));
            }
            if block.release >= content.releases.len() {
                return Err(ManifestError::Invalid("release index"));
            }
            let files = [Some(&block.streets), block.limits.as_ref()];
            if files
                .into_iter()
                .flatten()
                .any(|file| !is_sha256(&file.sha256))
            {
                return Err(ManifestError::Invalid("checksum"));
            }
        }

        let mut positions = HashMap::new();
        for (position, area) in content.areas.iter().enumerate() {
            if positions.insert(area.id.as_str(), position).is_some() {
                return Err(ManifestError::Invalid("duplicate area id"));
            }
            if area
                .blocks
                .iter()
                .any(|block| *block >= content.blocks.len())
            {
                return Err(ManifestError::Invalid("block index"));
            }
        }
        let mut parents = vec![None; content.areas.len()];
        let mut children = vec![Vec::new(); content.areas.len()];
        let mut roots = Vec::new();
        for (position, area) in content.areas.iter().enumerate() {
            match &area.parent {
                None => roots.push(position),
                Some(parent) => {
                    let parent = positions
                        .get(parent.as_str())
                        .ok_or(ManifestError::Invalid("unknown parent area"))?;
                    parents[position] = Some(*parent);
                    children[*parent].push(position);
                }
            }
        }
        // Every area must hang from a root: a loop of parents would never reach one.
        let mut reached = 0;
        let mut pending = roots.clone();
        while let Some(area) = pending.pop() {
            reached += 1;
            pending.extend(&children[area]);
        }
        if reached != content.areas.len() {
            return Err(ManifestError::Invalid("areas form a loop"));
        }

        Ok(Self {
            dataset: content.dataset,
            attribution: content.attribution,
            releases: content.releases,
            blocks: content.blocks,
            areas: content.areas,
            parents,
            children,
            roots,
        })
    }

    /// Position of the area with the given id.
    pub fn area_index(&self, id: &str) -> Option<usize> {
        self.areas.iter().position(|area| area.id == id)
    }

    /// The areas at the top of the tree.
    pub fn roots(&self) -> &[usize] {
        &self.roots
    }

    /// The areas directly inside an area.
    pub fn children(&self, area: usize) -> &[usize] {
        self.children.get(area).map_or(&[], Vec::as_slice)
    }

    /// The areas that contain an area, from the nearest to the outermost.
    pub fn ancestors(&self, area: usize) -> impl Iterator<Item = usize> + '_ {
        let parent = |area: usize| self.parents.get(area).copied().flatten();
        // The areas were checked for loops when the manifest was read: the way up ends.
        std::iter::successors(parent(area), move |above| parent(*above))
    }

    /// An area and every area inside it.
    pub fn subtree(&self, area: usize) -> Vec<usize> {
        let mut areas = Vec::new();
        let mut pending = vec![area];
        while let Some(area) = pending.pop() {
            if area < self.areas.len() {
                areas.push(area);
                pending.extend(self.children(area));
            }
        }
        areas
    }

    /// The blocks of an area: its own and those of all its sub-areas, sorted, each once.
    pub fn area_blocks(&self, area: usize) -> Vec<usize> {
        let mut blocks = Vec::new();
        let mut pending = vec![area];
        while let Some(area) = pending.pop() {
            if let Some(entry) = self.areas.get(area) {
                blocks.extend(&entry.blocks);
                pending.extend(self.children(area));
            }
        }
        blocks.sort_unstable();
        blocks.dedup();
        blocks
    }

    /// The area's name in `language` when the manifest has it, otherwise its local name.
    pub fn display_name(&self, area: usize, language: &str) -> &str {
        // "zh-Hans" falls back to "zh", then to the area's default name.
        let primary = language.split('-').next().unwrap_or(language);
        self.areas.get(area).map_or("", |entry| {
            let names = &entry.names;
            let translated = names.get(language).or_else(|| names.get(primary));
            translated.unwrap_or(&entry.name).as_str()
        })
    }

    /// The areas whose name, in any language, contains the query. Case and accents are ignored.
    pub fn search(&self, query: &str) -> Vec<usize> {
        let query = folded(query.trim());
        if query.is_empty() {
            return Vec::new();
        }
        let matches = |area: &AreaEntry| {
            std::iter::once(&area.name)
                .chain(area.names.values())
                .any(|name| folded(name).contains(&query))
        };
        (0..self.areas.len())
            .filter(|position| matches(&self.areas[*position]))
            .collect()
    }
}

fn is_sha256(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Lower case, with the accents of Latin letters removed, for forgiving searches.
fn folded(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    for character in text.chars().flat_map(char::to_lowercase) {
        match character {
            'à'..='å' | 'ā' | 'ă' | 'ą' => folded.push('a'),
            'ç' | 'ć' | 'č' => folded.push('c'),
            'ď' | 'đ' => folded.push('d'),
            'è'..='ë' | 'ē' | 'ė' | 'ę' | 'ě' => folded.push('e'),
            'ğ' => folded.push('g'),
            'ì'..='ï' | 'ī' | 'į' | 'ı' => folded.push('i'),
            'ł' => folded.push('l'),
            'ñ' | 'ń' | 'ň' => folded.push('n'),
            'ò'..='ö' | 'ø' | 'ō' | 'ő' => folded.push('o'),
            'ř' => folded.push('r'),
            'ś' | 'š' | 'ş' => folded.push('s'),
            'ť' | 'ţ' => folded.push('t'),
            'ù'..='ü' | 'ū' | 'ů' | 'ű' | 'ų' => folded.push('u'),
            'ý' | 'ÿ' => folded.push('y'),
            'ź' | 'ż' | 'ž' => folded.push('z'),
            'æ' => folded.push_str("ae"),
            'œ' => folded.push_str("oe"),
            'ß' => folded.push_str("ss"),
            other => folded.push(other),
        }
    }
    folded
}
