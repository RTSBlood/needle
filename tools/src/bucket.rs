//! The work directory: the streets of every area, sorted into large tiles ("roots") so that
//! the blocks of one root can be built without loading anything else.
//!
//! ```text
//! <work>/<area>/<root tile>.ways    the streets of the area that touch the root tile
//! ```
//!
//! A street that crosses several roots is written to each of them. The directory of an area
//! appears only once all its files are complete.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use needle_core::streets::Tile;

use crate::Failure;
use crate::geometry::touched_cells;
use crate::osm::Street;

/// Level of the root tiles: 64 cells, or 3.2 degrees, on each side.
pub const ROOT_LEVEL: u8 = 6;

const MAGIC: &[u8; 8] = b"NDLWAYS1";
/// Fast compression: these files are read once and deleted.
const COMPRESSION: i32 = 3;
const EXTENSION: &str = "ways";

fn put_number(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

/// Stores a signed difference so that small ones, of either sign, stay short.
fn put_difference(out: &mut Vec<u8>, value: i64) {
    put_number(out, ((value << 1) ^ (value >> 63)) as u64);
}

/// Reads through a buffer; every read fails cleanly at its end.
struct Reader<'a> {
    rest: &'a [u8],
}

impl Reader<'_> {
    fn number(&mut self) -> Option<u64> {
        let mut value = 0;
        for shift in (0..64).step_by(7) {
            let (byte, rest) = self.rest.split_first()?;
            self.rest = rest;
            value |= u64::from(byte & 0x7F) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }

    fn difference(&mut self) -> Option<i64> {
        let value = self.number()?;
        Some((value >> 1) as i64 ^ -((value & 1) as i64))
    }

    fn bytes(&mut self, count: usize) -> Option<&[u8]> {
        let (bytes, rest) = self.rest.split_at_checked(count)?;
        self.rest = rest;
        Some(bytes)
    }

    fn street(&mut self) -> Option<Street> {
        let id = self.number()? as i64;
        let part = u16::try_from(self.number()?).ok()?;
        let limit = *self.bytes(1)?.first()?;
        let length = usize::try_from(self.number()?).ok()?;
        let name = String::from_utf8(self.bytes(length)?.to_vec()).ok()?;
        let count = usize::try_from(self.number()?).ok()?;
        // Each point takes at least two bytes: a count beyond that is damage.
        let mut points = Vec::with_capacity(count.min(self.rest.len() / 2));
        let mut last = (0i64, 0i64);
        for _ in 0..count {
            last = (last.0 + self.difference()?, last.1 + self.difference()?);
            points.push((i32::try_from(last.0).ok()?, i32::try_from(last.1).ok()?));
        }
        Some(Street {
            id,
            part,
            name,
            limit,
            points,
        })
    }
}

fn encode(streets: &[&Street]) -> Vec<u8> {
    let mut out = Vec::new();
    for street in streets {
        put_number(&mut out, street.id as u64);
        put_number(&mut out, u64::from(street.part));
        out.push(street.limit);
        put_number(&mut out, street.name.len() as u64);
        out.extend_from_slice(street.name.as_bytes());
        put_number(&mut out, street.points.len() as u64);
        let mut last = (0i64, 0i64);
        for &(x, y) in &street.points {
            put_difference(&mut out, i64::from(x) - last.0);
            put_difference(&mut out, i64::from(y) - last.1);
            last = (i64::from(x), i64::from(y));
        }
    }
    out
}

fn decode(mut records: &[u8]) -> Option<Vec<Street>> {
    let mut streets = Vec::new();
    while !records.is_empty() {
        let mut reader = Reader { rest: records };
        streets.push(reader.street()?);
        records = reader.rest;
    }
    Some(streets)
}

/// The root tiles a street touches.
pub fn roots_of(street: &Street) -> BTreeSet<Tile> {
    let cells = touched_cells(&street.points);
    cells
        .into_iter()
        .map(|cell| Tile::containing(cell, ROOT_LEVEL))
        .collect()
}

fn area_directory(work: &Path, area: &str) -> PathBuf {
    work.join(area)
}

/// Writes the streets of one area, replacing what an earlier run wrote for it. Returns the
/// number of root tiles the area touches.
pub fn write_area(work: &Path, area: &str, streets: &[Street]) -> Result<usize, Failure> {
    let mut by_root: BTreeMap<Tile, Vec<&Street>> = BTreeMap::new();
    for street in streets {
        for root in roots_of(street) {
            by_root.entry(root).or_default().push(street);
        }
    }
    let unfinished = work.join(format!("{area}.part"));
    if unfinished.exists() {
        fs::remove_dir_all(&unfinished)?;
    }
    fs::create_dir_all(&unfinished)?;
    for (root, streets) in &by_root {
        let mut content = MAGIC.to_vec();
        content.extend(zstd::bulk::compress(&encode(streets), COMPRESSION)?);
        fs::write(
            unfinished.join(format!("{}.{EXTENSION}", root.id())),
            content,
        )?;
    }
    let finished = area_directory(work, area);
    if finished.exists() {
        fs::remove_dir_all(&finished)?;
    }
    fs::rename(&unfinished, &finished)?;
    Ok(by_root.len())
}

/// Whether the streets of an area were written completely.
pub fn is_written(work: &Path, area: &str) -> bool {
    area_directory(work, area).is_dir()
}

/// The root tiles that at least one of the areas touches.
pub fn roots(work: &Path, areas: &[String]) -> io::Result<BTreeSet<Tile>> {
    let mut roots = BTreeSet::new();
    for area in areas {
        for entry in fs::read_dir(area_directory(work, area))? {
            let path = entry?.path();
            let stem = path.file_stem().and_then(|stem| stem.to_str());
            if let Some(root) = stem.and_then(Tile::parse)
                && path.extension().is_some_and(|found| found == EXTENSION)
            {
                roots.insert(root);
            }
        }
    }
    Ok(roots)
}

/// The streets of an area that touch a root tile; none when the area is elsewhere.
pub fn read_root(work: &Path, area: &str, root: Tile) -> Result<Vec<Street>, Failure> {
    let path = area_directory(work, area).join(format!("{}.{EXTENSION}", root.id()));
    let content = match fs::read(&path) {
        Ok(content) => content,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let damaged = || format!("{} is damaged; extract the area again", path.display());
    let compressed = content.strip_prefix(MAGIC).ok_or_else(damaged)?;
    let records = zstd::stream::decode_all(compressed).map_err(|_| damaged())?;
    Ok(decode(&records).ok_or_else(damaged)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn street(id: i64, points: &[(i32, i32)]) -> Street {
        Street {
            id,
            part: 3,
            name: "Quai des Brumes é".to_owned(),
            limit: 50,
            points: points.to_vec(),
        }
    }

    #[test]
    fn streets_come_back_as_they_were_written() {
        let streets = [
            street(1, &[(18_050_000, 9_050_000), (18_050_120, 9_049_870)]),
            street(i64::MAX, &[(0, 0), (35_999_999, 17_999_999), (5, 5)]),
        ];
        let references: Vec<&Street> = streets.iter().collect();
        assert_eq!(decode(&encode(&references)).unwrap(), streets);
        // Damage is noticed instead of being read as something else.
        let encoded = encode(&references);
        assert!(decode(&encoded[..encoded.len() - 1]).is_none());
        assert!(decode(&[]).unwrap().is_empty());
    }

    #[test]
    fn a_street_is_filed_under_every_root_it_touches() {
        // Roots are 64 cells of 5 000 quanta wide: a border lies at x = 320 000.
        let inside = street(1, &[(100_000, 100_000), (110_000, 100_000)]);
        let across = street(2, &[(310_000, 100_000), (330_000, 100_000)]);
        assert_eq!(roots_of(&inside).len(), 1);
        assert_eq!(roots_of(&across).len(), 2);

        let work = std::env::temp_dir().join(format!("needle-data-bucket-{}", std::process::id()));
        let _ = fs::remove_dir_all(&work);
        assert!(!is_written(&work, "area"));
        let streets = [inside.clone(), across.clone()];
        assert_eq!(write_area(&work, "area", &streets).unwrap(), 2);
        assert!(is_written(&work, "area"));
        let found = roots(&work, &["area".to_owned()]).unwrap();
        assert_eq!(found, roots_of(&across));
        let first = *found.first().unwrap();
        let second = *found.last().unwrap();
        assert_eq!(read_root(&work, "area", first).unwrap(), streets);
        let beyond = read_root(&work, "area", second).unwrap();
        assert_eq!(beyond, std::slice::from_ref(&across));
        // Another area has nothing there.
        assert!(read_root(&work, "elsewhere", first).unwrap().is_empty());
        // Writing an area again replaces what was there.
        assert_eq!(write_area(&work, "area", &[inside]).unwrap(), 1);
        assert!(read_root(&work, "area", second).unwrap().is_empty());
        fs::remove_dir_all(&work).unwrap();
    }
}
