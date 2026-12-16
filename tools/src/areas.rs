//! The areas to publish: the tree the app shows, and the OpenStreetMap extract behind each
//! area.
//!
//! ```json
//! {
//!   "areas": [
//!     { "id": "europe", "name": "Europe", "kind": "continent" },
//!     { "id": "europe/monaco", "parent": "europe", "name": "Monaco", "kind": "country",
//!       "names": { "ja": "モナコ" },
//!       "source": "https://download.geofabrik.de/europe/monaco/monaco-latest.osm.pbf" }
//!   ]
//! }
//! ```
//!
//! An area with a `source` gets the blocks that hold the streets of its extract. An area without
//! one only groups others: its blocks are those of the areas below it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::Path;

use needle_core::packages::AreaKind;
use serde::{Deserialize, Serialize};

use crate::Failure;

/// The attribution OpenStreetMap asks for; the app shows it with the data.
const ATTRIBUTION: &str = "© OpenStreetMap contributors, ODbL 1.0";

fn attribution() -> String {
    ATTRIBUTION.to_owned()
}

/// One area of the tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Area {
    /// Unique identifier: lower-case words separated by `/`, such as `europe/france/alsace`.
    pub id: String,
    /// Identifier of the area this one belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// Name in the local language.
    pub name: String,
    /// Names in other languages, by language tag.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub names: BTreeMap<String, String>,
    /// Administrative level.
    pub kind: AreaKind,
    /// Address of the extract of the area. `sources` lists it for whoever downloads the files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// The whole configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// The attribution written into the manifest.
    #[serde(default = "attribution")]
    pub attribution: String,
    /// The areas, in the order the manifest lists them.
    pub areas: Vec<Area>,
}

impl Config {
    /// Reads and checks a configuration file.
    pub fn load(path: &Path) -> Result<Self, Failure> {
        let text = fs::read_to_string(path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        Self::parse(&text).map_err(|error| format!("{}: {error}", path.display()).into())
    }

    /// Parses and checks a configuration.
    pub fn parse(text: &str) -> Result<Self, Failure> {
        let config: Self = serde_json::from_str(text)?;
        let mut known = BTreeSet::new();
        for area in &config.areas {
            let words = area.id.split('/');
            let plain = |word: &str| {
                !word.is_empty()
                    && word.bytes().all(|byte| {
                        byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
                    })
            };
            if !words.clone().all(plain) {
                return Err(format!("\"{}\" is not a valid area id", area.id).into());
            }
            if !known.insert(area.id.as_str()) {
                return Err(format!("area \"{}\" is listed twice", area.id).into());
            }
        }
        for area in &config.areas {
            if let Some(parent) = &area.parent
                && !known.contains(parent.as_str())
            {
                return Err(format!(
                    "area \"{}\" belongs to an unknown area \"{parent}\"",
                    area.id
                )
                .into());
            }
        }
        if !config.areas.iter().any(|area| area.source.is_some()) {
            return Err("no area has a source".into());
        }
        Ok(config)
    }

    /// Position of an area.
    pub fn position(&self, id: &str) -> Option<usize> {
        self.areas.iter().position(|area| area.id == id)
    }

    /// Name of the directory holding the streets of an area in the work directory.
    pub fn directory(&self, area: usize) -> String {
        self.areas[area].id.replace('/', "_")
    }

    /// The areas that have an extract, by position.
    pub fn with_source(&self) -> Vec<usize> {
        let areas = self.areas.iter().enumerate();
        areas
            .filter(|(_, area)| area.source.is_some())
            .map(|(position, _)| position)
            .collect()
    }
}

/// One entry of the index of extracts that Geofabrik publishes (`index-v1-nogeom.json`).
#[derive(Deserialize)]
struct Extract {
    id: String,
    #[serde(default)]
    parent: Option<String>,
    name: String,
    #[serde(default)]
    urls: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Feature {
    properties: Extract,
}

#[derive(Deserialize)]
struct ExtractIndex {
    features: Vec<Feature>,
}

/// An extract and those above it up to the top of the tree, the extract first.
fn chain<'a>(extracts: &HashMap<&'a str, &'a Extract>, id: &'a str) -> Vec<&'a str> {
    let mut chain = vec![id];
    // The bound guards against a loop in the index.
    while chain.len() <= extracts.len()
        && let Some(parent) = chain
            .last()
            .and_then(|last| extracts.get(last)?.parent.as_deref())
    {
        chain.push(parent);
    }
    chain
}

/// Writes a configuration for some extracts of Geofabrik's index and everything below them:
/// a starting point to edit by hand. The areas above the chosen ones are kept as groups, and
/// only the areas that have no smaller area below them get a source, so that nothing is
/// processed twice.
pub fn from_geofabrik(index: &str, chosen: &[String]) -> Result<Config, Failure> {
    let index: ExtractIndex = serde_json::from_str(index)?;
    let extracts: HashMap<&str, &Extract> = index
        .features
        .iter()
        .map(|feature| (feature.properties.id.as_str(), &feature.properties))
        .collect();
    if let Some(unknown) = chosen.iter().find(|id| !extracts.contains_key(id.as_str())) {
        return Err(format!("the index has no extract \"{unknown}\"").into());
    }

    // An extract is kept when it is chosen, below a chosen one, or above one.
    let chains = extracts.keys().map(|id| chain(&extracts, id));
    let chosen_or_below = chains.filter(|chain| {
        chain
            .iter()
            .any(|id| chosen.iter().any(|chosen| chosen == id))
    });
    let kept: BTreeSet<&str> = chosen_or_below.flatten().collect();
    let has_smaller = |id: &str| {
        let parents = kept
            .iter()
            .filter_map(|other| extracts.get(other)?.parent.as_deref());
        parents.into_iter().any(|parent| parent == id)
    };
    // "us/alabama" below "north-america/us" becomes "north-america/us/us-alabama".
    let path = |chain: &[&str]| {
        let words = chain.iter().rev().map(|id| id.replace('/', "-"));
        words.collect::<Vec<_>>().join("/")
    };

    let mut areas: Vec<Area> = kept
        .iter()
        .filter_map(|id| {
            let extract = extracts.get(id)?;
            let above = chain(&extracts, id);
            Some(Area {
                id: path(&above),
                parent: (above.len() > 1).then(|| path(&above[1..])),
                name: extract.name.clone(),
                names: BTreeMap::new(),
                kind: match above.len() {
                    1 => AreaKind::Continent,
                    2 => AreaKind::Country,
                    3 => AreaKind::Region,
                    _ => AreaKind::District,
                },
                source: extract
                    .urls
                    .get("pbf")
                    .filter(|_| !has_smaller(id))
                    .cloned(),
            })
        })
        .collect();
    // An area sorts right after the area it belongs to.
    areas.sort_by(|first, second| first.id.cmp(&second.id));
    Ok(Config {
        attribution: attribution(),
        areas,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = r#"{ "areas": [
        { "id": "north", "name": "Northland", "kind": "continent" },
        { "id": "north/coast", "parent": "north", "name": "Coastland", "kind": "country",
          "names": { "fr": "Pays-Côtier" }, "source": "https://example.org/coast.osm.pbf" },
        { "id": "north/hills", "parent": "north", "name": "Hillmark", "kind": "country",
          "source": "https://example.org/hills.osm.pbf" }
    ] }"#;

    #[test]
    fn a_configuration_is_read_and_checked() {
        let config = Config::parse(EXAMPLE).unwrap();
        assert_eq!(config.attribution, ATTRIBUTION);
        assert_eq!(config.with_source(), [1, 2]);
        assert_eq!(config.position("north/hills"), Some(2));
        assert_eq!(config.directory(1), "north_coast");
        assert_eq!(config.areas[1].names["fr"], "Pays-Côtier");

        let broken = [
            (
                "\"north/hills\", \"parent\": \"north\"",
                "\"north/coast\", \"parent\": \"north\"",
            ),
            (
                "\"parent\": \"north\", \"name\": \"Hillmark\"",
                "\"parent\": \"south\", \"name\": \"Hillmark\"",
            ),
            ("\"id\": \"north/hills\"", "\"id\": \"north/../hills\""),
            ("\"id\": \"north/hills\"", "\"id\": \"North/Hills\""),
            ("\"kind\": \"continent\"", "\"kind\": \"planet\""),
            (
                "\"kind\": \"continent\"",
                "\"kind\": \"continent\", \"colour\": \"red\"",
            ),
        ];
        for (from, to) in broken {
            assert!(EXAMPLE.contains(from), "{from}");
            assert!(
                Config::parse(&EXAMPLE.replacen(from, to, 1)).is_err(),
                "{to}"
            );
        }
        // A configuration that would build nothing is refused too.
        let groups_only =
            r#"{ "areas": [ { "id": "north", "name": "Northland", "kind": "continent" } ] }"#;
        assert!(Config::parse(groups_only).is_err());
    }

    #[test]
    fn a_configuration_is_drafted_from_the_index_of_extracts() {
        let index = r#"{ "features": [
            { "properties": { "id": "north", "parent": null, "name": "Northland",
              "urls": { "pbf": "https://example.org/north.osm.pbf" } } },
            { "properties": { "id": "coast", "parent": "north", "name": "Coastland",
              "urls": { "pbf": "https://example.org/coast.osm.pbf" } } },
            { "properties": { "id": "coast/harbour", "parent": "coast", "name": "Harbour County",
              "urls": { "pbf": "https://example.org/harbour.osm.pbf" } } },
            { "properties": { "id": "hills", "parent": "north", "name": "Hillmark",
              "urls": { "pbf": "https://example.org/hills.osm.pbf" } } },
            { "properties": { "id": "south", "name": "Southland", "urls": {} } }
        ] }"#;
        let config = from_geofabrik(index, &["coast".to_owned()]).unwrap();
        let listed: Vec<(&str, Option<&str>, bool)> = config
            .areas
            .iter()
            .map(|area| {
                (
                    area.id.as_str(),
                    area.parent.as_deref(),
                    area.source.is_some(),
                )
            })
            .collect();
        // The country, what is below it, and the continent above it as a group.
        assert_eq!(
            listed,
            [
                ("north", None, false),
                ("north/coast", Some("north"), false),
                ("north/coast/coast-harbour", Some("north/coast"), true),
            ]
        );
        assert_eq!(config.areas[0].kind, AreaKind::Continent);
        assert_eq!(config.areas[2].kind, AreaKind::Region);
        // What it writes is a configuration it reads.
        let text = serde_json::to_string_pretty(&config).unwrap();
        assert_eq!(Config::parse(&text).unwrap(), config);
        assert!(from_geofabrik(index, &["atlantis".to_owned()]).is_err());
    }
}
