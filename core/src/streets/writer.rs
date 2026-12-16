//! Builds data blocks. Used by the data generator, the simulator and the tests.

use std::collections::{BTreeMap, BTreeSet};

use sha2::{Digest, Sha256};

use super::format::{
    FORMAT_VERSION, FormatError, LIMITS_CELL_ENTRY_LEN, LIMITS_HEADER_LEN, LIMITS_MAGIC,
    MAX_NAME_BYTES, NAME_ENTRY_LEN, NAMES_PER_CHUNK, STREETS_CELL_ENTRY_LEN, STREETS_HEADER_LEN,
    STREETS_MAGIC, crc32, put_varint, put_zigzag,
};
use super::grid::{CELL_QUANTA, CellId, Tile};
use crate::maxspeed::SpeedLimit;

/// Points further apart than this in longitude are on either side of the antimeridian.
const HALF_WORLD: i64 = 18_000_000;
/// Largest raw block of a zstd frame.
const MAX_RAW_BLOCK: usize = 128 * 1024;

/// The part of a street that lies in one cell, in cell-local quanta.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Piece {
    name: String,
    points: Vec<(u16, u16)>,
    limit_code: u8,
}

/// A finished block, ready to be written to disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuiltBlock {
    /// Content of the `<tile>.streets` file.
    pub streets: Vec<u8>,
    /// Content of the `<tile>.limits` file; `None` when no street has a known limit.
    pub limits: Option<Vec<u8>>,
    /// Number of cells that contain streets.
    pub cells: u32,
    /// Number of street segments.
    pub segments: u32,
    /// Number of distinct street names.
    pub names: u32,
}

/// Collects the streets of one tile and encodes them.
#[derive(Debug)]
pub struct BlockBuilder {
    tile: Tile,
    /// Pieces by (row, column) within the tile: the order of the cell index.
    cells: BTreeMap<(u16, u16), Vec<Piece>>,
}

impl BlockBuilder {
    /// Starts an empty block for a tile.
    pub fn new(tile: Tile) -> Self {
        Self {
            tile,
            cells: BTreeMap::new(),
        }
    }

    /// Whether nothing was added inside the tile.
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    /// Adds a street as a line of positions in quanta. The line is cut along the cell grid; what
    /// lies outside the tile is dropped. The name is trimmed and capped at 255 bytes; unnamed
    /// streets are ignored.
    pub fn add_street(&mut self, name: &str, limit: Option<SpeedLimit>, points: &[(i32, i32)]) {
        let name = truncated(name.trim());
        if name.is_empty() {
            return;
        }
        let limit_code = limit.map_or(0, SpeedLimit::to_code);
        let mut open: Option<(CellId, Vec<(u16, u16)>)> = None;
        for pair in points.windows(2) {
            for (cell, from, to) in cut_at_cell_borders(pair[0], pair[1]) {
                match &mut open {
                    Some((current, line)) if *current == cell && line.last() == Some(&from) => {
                        line.push(to);
                    }
                    _ => {
                        self.keep(open.take(), name, limit_code);
                        open = Some((cell, vec![from, to]));
                    }
                }
            }
        }
        self.keep(open, name, limit_code);
    }

    /// Stores a finished piece if it is a real line inside the tile.
    fn keep(&mut self, piece: Option<(CellId, Vec<(u16, u16)>)>, name: &str, limit_code: u8) {
        let Some((cell, mut points)) = piece else {
            return;
        };
        points.dedup();
        if let Some((column, row)) = self.tile.offset_of(cell)
            && points.len() >= 2
        {
            self.cells.entry((row, column)).or_default().push(Piece {
                name: name.to_owned(),
                points,
                limit_code,
            });
        }
    }

    /// Encodes the block. `compress` turns one blob into one zstd frame. The same streets give
    /// the same bytes whatever the order they were added in.
    pub fn finish(
        mut self,
        compress: &mut dyn FnMut(&[u8]) -> Vec<u8>,
    ) -> Result<BuiltBlock, FormatError> {
        for pieces in self.cells.values_mut() {
            pieces.sort();
            pieces.dedup();
        }
        let names: Vec<String> = self
            .cells
            .values()
            .flatten()
            .map(|piece| piece.name.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let name_id = |name: &String| names.binary_search(name).unwrap_or(0) as u32;

        // Encode every cell: the geometry, and one limit code per segment.
        let mut cells = Vec::with_capacity(self.cells.len());
        let mut pairing = Sha256::new();
        let mut segment_count: u32 = 0;
        for (&(row, column), pieces) in &self.cells {
            let mut blob = Vec::new();
            put_varint(&mut blob, pieces.len() as u32);
            let mut previous_id = 0;
            for piece in pieces {
                let id = name_id(&piece.name);
                put_varint(&mut blob, id - previous_id);
                previous_id = id;
                put_varint(&mut blob, piece.points.len() as u32);
                let mut previous: Option<(u16, u16)> = None;
                for &(x, y) in &piece.points {
                    match previous {
                        None => {
                            put_varint(&mut blob, u32::from(x));
                            put_varint(&mut blob, u32::from(y));
                        }
                        Some((last_x, last_y)) => {
                            put_zigzag(&mut blob, i32::from(x) - i32::from(last_x));
                            put_zigzag(&mut blob, i32::from(y) - i32::from(last_y));
                        }
                    }
                    previous = Some((x, y));
                }
            }
            pairing.update(&blob);
            let codes: Vec<u8> = pieces.iter().map(|piece| piece.limit_code).collect();
            cells.push((column, row, compress(&blob), codes, segment_count));
            segment_count += pieces.len() as u32;
        }
        let mut pairing_id = [0u8; 16];
        pairing_id.copy_from_slice(&pairing.finalize()[..16]);

        let chunks: Vec<Vec<u8>> = names
            .chunks(usize::from(NAMES_PER_CHUNK))
            .map(|chunk| {
                let mut blob = Vec::new();
                for name in chunk {
                    put_varint(&mut blob, name.len() as u32);
                    blob.extend_from_slice(name.as_bytes());
                }
                compress(&blob)
            })
            .collect();

        // Streets file: header, cell index, name index, blobs.
        let cell_index_offset = STREETS_HEADER_LEN;
        let name_index_offset = cell_index_offset + cells.len() * STREETS_CELL_ENTRY_LEN;
        let mut blob_offset = name_index_offset + chunks.len() * NAME_ENTRY_LEN;

        let mut streets = Vec::new();
        streets.extend_from_slice(STREETS_MAGIC);
        streets.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        streets.extend_from_slice(&[self.tile.level, 0]);
        streets.extend_from_slice(&self.tile.x.to_le_bytes());
        streets.extend_from_slice(&self.tile.y.to_le_bytes());
        streets.extend_from_slice(&(cells.len() as u32).to_le_bytes());
        streets.extend_from_slice(&segment_count.to_le_bytes());
        streets.extend_from_slice(&(names.len() as u32).to_le_bytes());
        streets.extend_from_slice(&(chunks.len() as u32).to_le_bytes());
        streets.extend_from_slice(&NAMES_PER_CHUNK.to_le_bytes());
        streets.extend_from_slice(&[0, 0]);
        streets.extend_from_slice(&pairing_id);
        streets.extend_from_slice(&offset(cell_index_offset)?.to_le_bytes());
        streets.extend_from_slice(&offset(name_index_offset)?.to_le_bytes());
        streets.extend_from_slice(&[0; 4]);
        let header_crc = crc32(&streets);
        streets.extend_from_slice(&header_crc.to_le_bytes());

        for (column, row, blob, _, first_segment) in &cells {
            streets.extend_from_slice(&column.to_le_bytes());
            streets.extend_from_slice(&row.to_le_bytes());
            streets.extend_from_slice(&offset(blob_offset)?.to_le_bytes());
            streets.extend_from_slice(&offset(blob.len())?.to_le_bytes());
            streets.extend_from_slice(&first_segment.to_le_bytes());
            streets.extend_from_slice(&crc32(blob).to_le_bytes());
            blob_offset += blob.len();
        }
        for blob in &chunks {
            streets.extend_from_slice(&offset(blob_offset)?.to_le_bytes());
            streets.extend_from_slice(&offset(blob.len())?.to_le_bytes());
            streets.extend_from_slice(&crc32(blob).to_le_bytes());
            blob_offset += blob.len();
        }
        offset(blob_offset)?;
        for (_, _, blob, _, _) in &cells {
            streets.extend_from_slice(blob);
        }
        for blob in &chunks {
            streets.extend_from_slice(blob);
        }

        // Limits file: only the cells where at least one limit is known.
        let limited: Vec<(u16, u16, Vec<u8>)> = cells
            .iter()
            .filter(|(_, _, _, codes, _)| codes.iter().any(|code| *code != 0))
            .map(|(column, row, _, codes, _)| (*column, *row, compress(codes)))
            .collect();
        let limits = if limited.is_empty() {
            None
        } else {
            let mut limits = Vec::new();
            limits.extend_from_slice(LIMITS_MAGIC);
            limits.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
            limits.extend_from_slice(&[self.tile.level, 0]);
            limits.extend_from_slice(&self.tile.x.to_le_bytes());
            limits.extend_from_slice(&self.tile.y.to_le_bytes());
            limits.extend_from_slice(&(limited.len() as u32).to_le_bytes());
            limits.extend_from_slice(&segment_count.to_le_bytes());
            limits.extend_from_slice(&pairing_id);
            let header_crc = crc32(&limits);
            limits.extend_from_slice(&header_crc.to_le_bytes());
            let mut blob_offset = LIMITS_HEADER_LEN + limited.len() * LIMITS_CELL_ENTRY_LEN;
            for (column, row, blob) in &limited {
                limits.extend_from_slice(&column.to_le_bytes());
                limits.extend_from_slice(&row.to_le_bytes());
                limits.extend_from_slice(&offset(blob_offset)?.to_le_bytes());
                limits.extend_from_slice(&offset(blob.len())?.to_le_bytes());
                limits.extend_from_slice(&crc32(blob).to_le_bytes());
                blob_offset += blob.len();
            }
            for (_, _, blob) in &limited {
                limits.extend_from_slice(blob);
            }
            Some(limits)
        };

        Ok(BuiltBlock {
            streets,
            limits,
            cells: cells.len() as u32,
            segments: segment_count,
            names: names.len() as u32,
        })
    }
}

/// File offsets and lengths are 32 bits: a block cannot exceed 4 GiB.
fn offset(value: usize) -> Result<u32, FormatError> {
    u32::try_from(value).map_err(|_| FormatError::Corrupt("block larger than 4 GiB"))
}

/// Caps a name at the longest stored length, without cutting a character in two.
fn truncated(name: &str) -> &str {
    let mut end = name.len().min(MAX_NAME_BYTES);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    &name[..end]
}

/// A stretch of a line inside one cell: the cell, and both ends in cell-local quanta.
type Part = (CellId, (u16, u16), (u16, u16));

/// Cuts the segment `a`–`b` wherever it crosses a line of the cell grid; a cut point lies
/// exactly on the border.
fn cut_at_cell_borders(a: (i32, i32), b: (i32, i32)) -> Vec<Part> {
    let (ax, ay) = (i64::from(a.0), i64::from(a.1));
    let (dx, dy) = (i64::from(b.0) - ax, i64::from(b.1) - ay);
    if dx.abs() > HALF_WORLD {
        return Vec::new();
    }
    let cell = i64::from(CELL_QUANTA);
    // Where the segment starts, ends and crosses grid lines, as (position along it, point).
    let mut stops = vec![(0.0, (ax, ay)), (1.0, (ax + dx, ay + dy))];
    let lines_between = |from: i64, to: i64| {
        let (low, high) = (from.min(to), from.max(to));
        (low.div_euclid(cell) + 1..=(high - 1).div_euclid(cell)).map(move |index| index * cell)
    };
    for line in lines_between(ax, ax + dx) {
        let along = (line - ax) as f64 / dx as f64;
        stops.push((along, (line, ay + (along * dy as f64).round() as i64)));
    }
    for line in lines_between(ay, ay + dy) {
        let along = (line - ay) as f64 / dy as f64;
        stops.push((along, (ax + (along * dx as f64).round() as i64, line)));
    }
    stops.sort_by(|left, right| left.0.total_cmp(&right.0));

    stops
        .windows(2)
        .filter(|pair| pair[0].1 != pair[1].1)
        .map(|pair| {
            let (from, to) = (pair[0].1, pair[1].1);
            // The middle of a part is inside its cell even when both ends are on borders.
            let middle = ((from.0 + to.0).div_euclid(2), (from.1 + to.1).div_euclid(2));
            let cell_id = CellId::containing(middle.0 as i32, middle.1 as i32);
            let (origin_x, origin_y) = cell_id.origin();
            let local = |point: (i64, i64)| {
                (
                    (point.0 - i64::from(origin_x)).clamp(0, cell) as u16,
                    (point.1 - i64::from(origin_y)).clamp(0, cell) as u16,
                )
            };
            (cell_id, local(from), local(to))
        })
        .collect()
}

/// Wraps data in a valid zstd frame made of raw (uncompressed) blocks. Enough for demo data and
/// tests; the data generator uses a real compressor.
pub fn store_frame(data: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(data.len() + 16);
    // Magic number, then a header declaring a single segment and an 8-byte content size.
    frame.extend_from_slice(&[0x28, 0xB5, 0x2F, 0xFD, 0xE0]);
    frame.extend_from_slice(&(data.len() as u64).to_le_bytes());
    let mut blocks = data.chunks(MAX_RAW_BLOCK).peekable();
    if blocks.peek().is_none() {
        frame.extend_from_slice(&[1, 0, 0]);
    }
    while let Some(block) = blocks.next() {
        // Block header: 21 bits of size, 2 bits of type (0 = raw), 1 "last block" bit.
        let last = u32::from(blocks.peek().is_none());
        let header = (block.len() as u32) << 3 | last;
        frame.extend_from_slice(&header.to_le_bytes()[..3]);
        frame.extend_from_slice(block);
    }
    frame
}

#[cfg(test)]
mod tests {
    use super::super::format::decompress;
    use super::*;

    #[test]
    fn stored_frames_are_valid_zstd() {
        for size in [0usize, 1, 1000, MAX_RAW_BLOCK, MAX_RAW_BLOCK + 1, 300_000] {
            let data: Vec<u8> = (0..size).map(|index| (index % 251) as u8).collect();
            assert_eq!(decompress(&store_frame(&data), 1 << 20).unwrap(), data);
        }
    }

    #[test]
    fn a_segment_inside_one_cell_is_not_cut() {
        let parts = cut_at_cell_borders((18_050_100, 9_050_100), (18_050_300, 9_050_200));
        assert_eq!(
            parts,
            vec![(CellId { x: 3610, y: 1810 }, (100, 100), (300, 200))]
        );
    }

    #[test]
    fn a_segment_is_cut_exactly_on_the_border() {
        // From 100 quanta west of a column border to 300 quanta east of it.
        let parts = cut_at_cell_borders((18_054_900, 9_050_000), (18_055_300, 9_050_400));
        assert_eq!(
            parts,
            vec![
                (CellId { x: 3610, y: 1810 }, (4900, 0), (5000, 100)),
                (CellId { x: 3611, y: 1810 }, (0, 100), (300, 400)),
            ]
        );
    }

    #[test]
    fn a_jump_across_the_antimeridian_is_dropped() {
        assert!(cut_at_cell_borders((35_999_990, 9_000_000), (10, 9_000_000)).is_empty());
    }

    #[test]
    fn long_names_are_cut_between_characters() {
        let name = "é".repeat(200);
        assert_eq!(truncated(&name).len(), 254);
        assert_eq!(truncated("Mill Lane"), "Mill Lane");
    }
}
