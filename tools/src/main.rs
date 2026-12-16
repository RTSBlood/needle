//! Turns OpenStreetMap extracts into the offline street data of the Needle speedometer.
//!
//! ```text
//! needle-data sources   <areas.json>
//! needle-data extract   <areas.json> <area id> <extract.osm.pbf> <work directory>
//! needle-data build     <areas.json> <work directory> <output directory> <data set name>
//!                       [--previous <index.json>] [--block-points <number>]
//! needle-data locate    <directory of blocks> <latitude> <longitude>
//! needle-data geofabrik <index-v1-nogeom.json> <extract id>...
//! ```
//!
//! `extract` reads the extract of one area and keeps its named streets; `build` cuts the
//! streets of all areas into blocks and writes them with the manifest. `sources` lists the
//! extracts a configuration needs, `locate` shows what the app would find at a position and
//! `geofabrik` drafts a configuration. The README next to this crate describes the whole chain.

mod areas;
mod blocks;
mod bucket;
mod chains;
mod geometry;
mod osm;
mod publish;
#[cfg(test)]
mod tests;

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use needle_core::packages::{FileEntry, Manifest, area_bytes};
use needle_core::streets::StreetIndex;
use rayon::prelude::*;
use sha2::{Digest, Sha256};

use crate::areas::Config;
use crate::blocks::Settings;
use crate::publish::BlockFiles;

/// What goes wrong, as a message for the person running the tool.
type Failure = Box<dyn std::error::Error + Send + Sync>;

const USAGE: &str = "usage:
  needle-data sources   <areas.json>
  needle-data extract   <areas.json> <area id> <extract.osm.pbf> <work directory>
  needle-data build     <areas.json> <work directory> <output directory> <data set name>
                        [--previous <index.json>] [--block-points <number>]
  needle-data locate    <directory of blocks> <latitude> <longitude>
  needle-data geofabrik <index-v1-nogeom.json> <extract id>...";

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let outcome = match words.as_slice() {
        ["sources", config] => sources(Path::new(config)),
        ["extract", config, area, extract, work] => {
            self::extract(Path::new(config), area, Path::new(extract), Path::new(work))
        }
        ["build", config, work, output, dataset, options @ ..] => {
            build_options(options).and_then(|(previous, settings)| {
                let (config, work, output) =
                    (Path::new(config), Path::new(work), Path::new(output));
                build(config, work, output, dataset, previous, &settings)
            })
        }
        ["locate", directory, latitude, longitude] => {
            locate(Path::new(directory), latitude, longitude)
        }
        ["geofabrik", index, chosen @ ..] if !chosen.is_empty() => {
            geofabrik(Path::new(index), chosen)
        }
        _ => Err(USAGE.into()),
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            eprintln!("error: {failure}");
            ExitCode::FAILURE
        }
    }
}

/// Reads the options of `build`: the previous manifest, and how blocks are made.
fn build_options<'a>(mut options: &[&'a str]) -> Result<(Option<&'a Path>, Settings), Failure> {
    let mut previous = None;
    let mut settings = Settings::default();
    while let [option, value, rest @ ..] = options {
        match *option {
            "--previous" => previous = Some(Path::new(*value)),
            "--block-points" => settings.max_weight = value.parse()?,
            other => return Err(format!("unknown option {other}\n{USAGE}").into()),
        }
        options = rest;
    }
    match options {
        [] => Ok((previous, settings)),
        [alone, ..] => Err(format!("{alone} needs a value\n{USAGE}").into()),
    }
}

/// Lists the extracts a configuration needs: one line per area, the area id and the address
/// of its extract separated by a tab.
fn sources(config: &Path) -> Result<(), Failure> {
    let config = Config::load(config)?;
    for area in &config.areas {
        if let Some(source) = &area.source {
            println!("{}\t{source}", area.id);
        }
    }
    Ok(())
}

/// Reads the extract of one area and files its streets in the work directory.
fn extract(config: &Path, area: &str, extract: &Path, work: &Path) -> Result<(), Failure> {
    let config = Config::load(config)?;
    let position = config
        .position(area)
        .filter(|position| config.areas[*position].source.is_some())
        .ok_or_else(|| format!("the configuration has no area \"{area}\" with a source"))?;
    let (streets, stats) = osm::read_streets(extract)
        .map_err(|error| format!("cannot read {}: {error}", extract.display()))?;
    fs::create_dir_all(work)?;
    let roots = bucket::write_area(work, &config.directory(position), &streets)?;
    println!(
        "{area}: {} of {} highways kept as streets, {} with a speed limit, {} root tiles",
        stats.kept, stats.highways, stats.with_limit, roots
    );
    if stats.missing_points > 0 {
        println!(
            "{area}: {} points of streets lie outside the extract; streets were cut there",
            stats.missing_points
        );
    }
    Ok(())
}

/// Size and checksum of a file about to be written.
fn describe(content: &[u8]) -> FileEntry {
    FileEntry {
        size: content.len() as u64,
        sha256: Sha256::digest(content)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    }
}

/// A size for the summary.
fn size(bytes: u64) -> String {
    if bytes < 1_000_000 {
        format!("{} kB", bytes.div_ceil(1000))
    } else {
        format!("{:.1} MB", bytes as f64 / 1e6)
    }
}

/// Builds the blocks of every area and writes the data set:
///
/// ```text
/// <output>/index.json                   the manifest
/// <output>/releases/<tag>/<tile>.*      the files to upload, by release
/// <output>/unchanged/<tag>/<tile>.*     the files that the previous data set already published
/// <output>/new-releases.txt             the tags of `releases`, one per line
/// <output>/obsolete-releases.txt        the tags that no block uses any more
/// ```
fn build(
    config: &Path,
    work: &Path,
    output: &Path,
    dataset: &str,
    previous: Option<&Path>,
    settings: &Settings,
) -> Result<(), Failure> {
    let config = Config::load(config)?;
    let previous = match previous {
        Some(path) => {
            let content = fs::read(path)
                .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
            Some(
                Manifest::parse(&content)
                    .map_err(|error| format!("{}: {error}", path.display()))?,
            )
        }
        None => None,
    };
    let areas = config.with_source();
    let directories: Vec<String> = areas.iter().map(|area| config.directory(*area)).collect();
    let missing = areas.iter().zip(&directories);
    let missing: Vec<&str> = missing
        .filter(|(_, directory)| !bucket::is_written(work, directory))
        .map(|(area, _)| config.areas[*area].id.as_str())
        .collect();
    if !missing.is_empty() {
        return Err(format!("not extracted yet: {}", missing.join(", ")).into());
    }
    if output
        .read_dir()
        .is_ok_and(|mut entries| entries.next().is_some())
    {
        return Err(format!("{} is not empty", output.display()).into());
    }
    let staging = output.join("blocks");
    fs::create_dir_all(&staging)?;

    // Each root tile is independent of the others: they are built side by side.
    let roots: Vec<_> = bucket::roots(work, &directories)?.into_iter().collect();
    let built: Vec<Vec<BlockFiles>> = roots
        .par_iter()
        .map(|root| -> Result<Vec<BlockFiles>, Failure> {
            let mut inputs = Vec::with_capacity(areas.len());
            for (area, directory) in areas.iter().zip(&directories) {
                inputs.push((*area, bucket::read_root(work, directory, *root)?));
            }
            let mut files = Vec::new();
            for block in blocks::build_root(*root, inputs, settings)? {
                let id = block.tile.id();
                fs::write(staging.join(format!("{id}.streets")), &block.streets)?;
                if let Some(limits) = &block.limits {
                    fs::write(staging.join(format!("{id}.limits")), limits)?;
                }
                files.push(BlockFiles {
                    tile: block.tile,
                    streets: describe(&block.streets),
                    limits: block.limits.as_deref().map(describe),
                    areas: block.areas,
                });
            }
            Ok(files)
        })
        .collect::<Result<_, _>>()?;
    let files: Vec<BlockFiles> = built.into_iter().flatten().collect();

    let publication = publish::publish(&config, files, dataset, previous.as_ref())?;
    for placement in &publication.placements {
        let kind = if placement.upload {
            "releases"
        } else {
            "unchanged"
        };
        let directory = output.join(kind).join(&placement.release);
        fs::create_dir_all(&directory)?;
        for extension in ["streets", "limits"] {
            let name = format!("{}.{extension}", placement.tile.id());
            if staging.join(&name).is_file() {
                fs::rename(staging.join(&name), directory.join(&name))?;
            }
        }
    }
    fs::remove_dir(&staging)?;
    let lines = |tags: &[String]| {
        tags.iter()
            .map(|tag| format!("{tag}\n"))
            .collect::<String>()
    };
    fs::write(
        output.join("new-releases.txt"),
        lines(&publication.new_releases),
    )?;
    fs::write(
        output.join("obsolete-releases.txt"),
        lines(&publication.obsolete_releases),
    )?;
    fs::write(output.join("index.json"), &publication.manifest)?;

    let manifest = Manifest::parse(publication.manifest.as_bytes())?;
    let uploads = publication
        .placements
        .iter()
        .filter(|placement| placement.upload)
        .count();
    println!(
        "data set {dataset}: {} blocks from {} root tiles, {} to upload in {} releases, list of {} kB",
        manifest.blocks.len(),
        roots.len(),
        uploads,
        publication.new_releases.len(),
        publication.manifest.len() / 1000,
    );
    for area in manifest.roots() {
        summarise(&manifest, *area, 0);
    }
    Ok(())
}

/// Prints the size of an area and of the areas below it, down to countries and regions.
fn summarise(manifest: &Manifest, area: usize, depth: usize) {
    let streets = area_bytes(manifest, area, false);
    let limits = area_bytes(manifest, area, true) - streets;
    println!(
        "{:indent$}{}: {} blocks, streets {}, speed limits {}",
        "",
        manifest.areas[area].name,
        manifest.area_blocks(area).len(),
        size(streets),
        size(limits),
        indent = depth * 2,
    );
    if depth < 2 {
        for smaller in manifest.children(area) {
            summarise(manifest, *smaller, depth + 1);
        }
    }
}

/// Shows the streets the app would find within 50 metres of a position, nearest first, using
/// the block files of a directory: a way to check a data set by hand.
fn locate(directory: &Path, latitude: &str, longitude: &str) -> Result<(), Failure> {
    let (latitude, longitude): (f64, f64) = (latitude.parse()?, longitude.parse()?);
    let mut index = StreetIndex::open(directory, true)
        .map_err(|error| format!("cannot read {}: {error}", directory.display()))?;
    let streets = index.nearby(latitude, longitude, 50.0);
    for (file, problem) in index.problems() {
        println!("{file}: {problem}");
    }
    if streets.is_empty() {
        println!("no street within 50 m");
    }
    for street in streets {
        let limit = street
            .limit
            .map_or_else(String::new, |limit| format!(", limit {limit:?}"));
        println!("{:5.1} m  {}{limit}", street.distance_m, street.name);
    }
    Ok(())
}

/// Drafts a configuration from Geofabrik's index of extracts and prints it.
fn geofabrik(index: &Path, chosen: &[&str]) -> Result<(), Failure> {
    let text = fs::read_to_string(index)
        .map_err(|error| format!("cannot read {}: {error}", index.display()))?;
    let chosen: Vec<String> = chosen.iter().map(|id| (*id).to_owned()).collect();
    let config = areas::from_geofabrik(&text, &chosen)?;
    println!("{}", serde_json::to_string_pretty(&config)?);
    Ok(())
}
