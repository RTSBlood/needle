//! Reads data blocks. Files are memory-mapped: only the cells that are asked for are decoded.

use std::fs::File;
use std::ops::Deref;
use std::path::Path;

use super::format::{
    Cursor, FORMAT_VERSION, FormatError, LIMITS_CELL_ENTRY_LEN, LIMITS_HEADER_LEN, LIMITS_MAGIC,
    MAX_CELL_BYTES, MAX_NAME_CHUNK_BYTES, NAME_ENTRY_LEN, STREETS_CELL_ENTRY_LEN,
    STREETS_HEADER_LEN, STREETS_MAGIC, crc32, decompress,
};
use super::grid::{CELL_QUANTA, CellId, Tile};

/// The bytes of a block: a memory-mapped file, or a buffer for blocks built in memory.
enum Bytes {
    Mapped(memmap2::Mmap),
    Owned(Vec<u8>),
}

impl Deref for Bytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            Self::Mapped(map) => map,
            Self::Owned(bytes) => bytes,
        }
    }
}

impl Bytes {
    #[allow(
        unsafe_code,
        reason = "memory-mapping a file is the one unsafe operation of this crate"
    )]
    fn map(path: &Path) -> Result<Self, FormatError> {
        let file = File::open(path)?;
        // SAFETY: data files are written once under a temporary name, renamed into place and
        // never modified afterwards, so the mapped bytes cannot change underneath the reader.
        // Every read of them is bounds-checked.
        Ok(Self::Mapped(unsafe { memmap2::Mmap::map(&file)? }))
    }

    /// The bytes at `offset..offset + length`, if they exist.
    fn range(&self, offset: usize, length: usize) -> Result<&[u8], FormatError> {
        offset
            .checked_add(length)
            .and_then(|end| self.get(offset..end))
            .ok_or(FormatError::Corrupt("index points outside the file"))
    }
}

/// Checks the magic and version, then returns the header once its checksum is verified.
fn checked_header<'a>(
    bytes: &'a [u8],
    magic: &[u8; 8],
    length: usize,
) -> Result<Cursor<'a>, FormatError> {
    if bytes.get(..8) != Some(magic.as_slice()) {
        return Err(FormatError::BadMagic);
    }
    // The version comes first: a newer format may lay out everything after it differently.
    let found = bytes
        .get(8..10)
        .map(|version| u16::from_le_bytes([version[0], version[1]]))
        .ok_or(FormatError::Corrupt("truncated header"))?;
    if found != FORMAT_VERSION {
        return Err(FormatError::UnsupportedVersion { found });
    }
    let header = bytes
        .get(..length)
        .ok_or(FormatError::Corrupt("truncated header"))?;
    let (fields, stored_crc) = header.split_at(length - 4);
    if crc32(fields).to_le_bytes() != stored_crc {
        return Err(FormatError::Corrupt("header checksum"));
    }
    let mut cursor = Cursor::new(fields);
    cursor.take(10)?;
    Ok(cursor)
}

/// One entry of a cell index.
struct CellEntry {
    offset: usize,
    length: usize,
    first_segment: u32,
    crc: u32,
}

/// Finds a cell in an index sorted by (row, column) with entries of `entry_length` bytes.
fn find_cell(
    index: &[u8],
    entry_length: usize,
    column: u16,
    row: u16,
) -> Result<Option<CellEntry>, FormatError> {
    let entry_key = |position: usize| -> Result<(u16, u16), FormatError> {
        let mut cursor = Cursor::new(&index[position * entry_length..]);
        let column = cursor.u16()?;
        Ok((cursor.u16()?, column))
    };
    let (mut low, mut high) = (0, index.len() / entry_length);
    while low < high {
        let middle = low + (high - low) / 2;
        match entry_key(middle)?.cmp(&(row, column)) {
            std::cmp::Ordering::Less => low = middle + 1,
            std::cmp::Ordering::Greater => high = middle,
            std::cmp::Ordering::Equal => {
                let mut cursor = Cursor::new(&index[middle * entry_length + 4..]);
                let offset = cursor.u32()? as usize;
                let length = cursor.u32()? as usize;
                let first_segment = if entry_length == STREETS_CELL_ENTRY_LEN {
                    cursor.u32()?
                } else {
                    0
                };
                let crc = cursor.u32()?;
                return Ok(Some(CellEntry {
                    offset,
                    length,
                    first_segment,
                    crc,
                }));
            }
        }
    }
    Ok(None)
}

/// A street as stored in one cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentData {
    /// Index of the street's name in the block.
    pub name_id: u32,
    /// The line, in quanta.
    pub points: Vec<(i32, i32)>,
}

/// The decoded content of one cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellData {
    /// Number of the cell's first segment within the block.
    pub first_segment: u32,
    /// The segments, in stored order.
    pub segments: Vec<SegmentData>,
}

/// A `<tile>.streets` file.
pub struct StreetBlock {
    bytes: Bytes,
    tile: Tile,
    pairing_id: [u8; 16],
    cell_count: usize,
    segment_count: u32,
    name_count: u32,
    chunk_count: u32,
    names_per_chunk: u32,
    cell_index: usize,
    name_index: usize,
}

impl StreetBlock {
    /// Opens a block file by mapping it into memory.
    pub fn open(path: &Path) -> Result<Self, FormatError> {
        Self::parse(Bytes::map(path)?)
    }

    /// Reads a block held in memory.
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, FormatError> {
        Self::parse(Bytes::Owned(bytes))
    }

    fn parse(bytes: Bytes) -> Result<Self, FormatError> {
        let mut header = checked_header(&bytes, STREETS_MAGIC, STREETS_HEADER_LEN)?;
        let level = header.u8()?;
        header.u8()?;
        let (x, y) = (header.u32()?, header.u32()?);
        let tile = Tile::parse(&format!("{level}-{x}-{y}"))
            .ok_or(FormatError::Corrupt("tile outside the grid"))?;
        let cell_count = header.u32()? as usize;
        let segment_count = header.u32()?;
        let name_count = header.u32()?;
        let chunk_count = header.u32()?;
        let names_per_chunk = u32::from(header.u16()?);
        header.u16()?;
        let pairing_id = header.array()?;
        let cell_index = header.u32()? as usize;
        let name_index = header.u32()? as usize;
        if names_per_chunk == 0 || name_count.div_ceil(names_per_chunk) != chunk_count {
            return Err(FormatError::Corrupt("name table size"));
        }
        let cells_length = cell_count
            .checked_mul(STREETS_CELL_ENTRY_LEN)
            .ok_or(FormatError::Corrupt("cell count"))?;
        bytes.range(cell_index, cells_length)?;
        bytes.range(name_index, chunk_count as usize * NAME_ENTRY_LEN)?;
        Ok(Self {
            bytes,
            tile,
            pairing_id,
            cell_count,
            segment_count,
            name_count,
            chunk_count,
            names_per_chunk,
            cell_index,
            name_index,
        })
    }

    /// The area this block covers.
    pub fn tile(&self) -> Tile {
        self.tile
    }

    /// Identifier that a limits block must share to belong to this block.
    pub fn pairing_id(&self) -> [u8; 16] {
        self.pairing_id
    }

    /// Number of street segments in the block.
    pub fn segment_count(&self) -> u32 {
        self.segment_count
    }

    /// Number of distinct street names in the block.
    pub fn name_count(&self) -> u32 {
        self.name_count
    }

    /// The cells that contain streets, in stored order.
    pub fn cells(&self) -> impl Iterator<Item = CellId> + '_ {
        let index = &self.bytes[self.cell_index..][..self.cell_count * STREETS_CELL_ENTRY_LEN];
        let (entries, _) = index.as_chunks::<STREETS_CELL_ENTRY_LEN>();
        entries.iter().filter_map(|entry| {
            let column = u16::from_le_bytes([entry[0], entry[1]]);
            let row = u16::from_le_bytes([entry[2], entry[3]]);
            self.tile.cell_at(column, row)
        })
    }

    /// Decodes one cell; `None` when the block has no street there.
    pub fn load_cell(&self, cell: CellId) -> Result<Option<CellData>, FormatError> {
        let Some((column, row)) = self.tile.offset_of(cell) else {
            return Ok(None);
        };
        let index = self
            .bytes
            .range(self.cell_index, self.cell_count * STREETS_CELL_ENTRY_LEN)?;
        let Some(entry) = find_cell(index, STREETS_CELL_ENTRY_LEN, column, row)? else {
            return Ok(None);
        };
        let blob = self.bytes.range(entry.offset, entry.length)?;
        if crc32(blob) != entry.crc {
            return Err(FormatError::Corrupt("cell checksum"));
        }
        let decoded = decompress(blob, MAX_CELL_BYTES)?;
        Ok(Some(CellData {
            first_segment: entry.first_segment,
            segments: decode_segments(&decoded, cell.origin(), self.name_count)?,
        }))
    }

    /// The name with the given id.
    pub fn name(&self, name_id: u32) -> Result<String, FormatError> {
        let chunk = self.name_chunk(name_id / self.names_per_chunk)?;
        chunk
            .into_iter()
            .nth((name_id % self.names_per_chunk) as usize)
            .ok_or(FormatError::Corrupt("name id"))
    }

    /// Decodes one chunk of the name table: the names `chunk * names_per_chunk ..`.
    pub fn name_chunk(&self, chunk: u32) -> Result<Vec<String>, FormatError> {
        if chunk >= self.chunk_count {
            return Err(FormatError::Corrupt("name id"));
        }
        let entry = self.bytes.range(
            self.name_index + chunk as usize * NAME_ENTRY_LEN,
            NAME_ENTRY_LEN,
        )?;
        let mut entry = Cursor::new(entry);
        let (offset, length, crc) = (entry.u32()?, entry.u32()?, entry.u32()?);
        let blob = self.bytes.range(offset as usize, length as usize)?;
        if crc32(blob) != crc {
            return Err(FormatError::Corrupt("name checksum"));
        }
        let decoded = decompress(blob, MAX_NAME_CHUNK_BYTES)?;
        let mut cursor = Cursor::new(&decoded);
        let mut names = Vec::new();
        while !cursor.is_empty() {
            let length = cursor.varint()? as usize;
            let name = std::str::from_utf8(cursor.take(length)?)
                .map_err(|_| FormatError::Corrupt("name encoding"))?;
            names.push(name.to_owned());
        }
        Ok(names)
    }

    /// Number of names per chunk of the name table.
    pub fn names_per_chunk(&self) -> u32 {
        self.names_per_chunk
    }
}

/// Decodes the segments of a cell whose south-west corner is `origin`.
fn decode_segments(
    blob: &[u8],
    origin: (i32, i32),
    name_count: u32,
) -> Result<Vec<SegmentData>, FormatError> {
    let mut cursor = Cursor::new(blob);
    let count = cursor.varint()?;
    let mut segments = Vec::new();
    let mut name_id: u32 = 0;
    let local = |value: i64| {
        (0..=i64::from(CELL_QUANTA))
            .contains(&value)
            .then_some(value as i32)
            .ok_or(FormatError::Corrupt("point outside its cell"))
    };
    for _ in 0..count {
        name_id = name_id
            .checked_add(cursor.varint()?)
            .filter(|id| *id < name_count)
            .ok_or(FormatError::Corrupt("name id"))?;
        let point_count = cursor.varint()?;
        if point_count < 2 {
            return Err(FormatError::Corrupt("segment with fewer than two points"));
        }
        let (mut x, mut y) = (i64::from(cursor.varint()?), i64::from(cursor.varint()?));
        let mut points = vec![(origin.0 + local(x)?, origin.1 + local(y)?)];
        for _ in 1..point_count {
            x += i64::from(cursor.zigzag()?);
            y += i64::from(cursor.zigzag()?);
            points.push((origin.0 + local(x)?, origin.1 + local(y)?));
        }
        segments.push(SegmentData { name_id, points });
    }
    if !cursor.is_empty() {
        return Err(FormatError::Corrupt(
            "unexpected data after the last segment",
        ));
    }
    Ok(segments)
}

/// A `<tile>.limits` file: the optional speed limits of a streets block.
pub struct LimitBlock {
    bytes: Bytes,
    tile: Tile,
    pairing_id: [u8; 16],
    cell_count: usize,
}

impl LimitBlock {
    /// Opens a limits file by mapping it into memory.
    pub fn open(path: &Path) -> Result<Self, FormatError> {
        Self::parse(Bytes::map(path)?)
    }

    /// Reads a limits block held in memory.
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, FormatError> {
        Self::parse(Bytes::Owned(bytes))
    }

    fn parse(bytes: Bytes) -> Result<Self, FormatError> {
        let mut header = checked_header(&bytes, LIMITS_MAGIC, LIMITS_HEADER_LEN)?;
        let level = header.u8()?;
        header.u8()?;
        let (x, y) = (header.u32()?, header.u32()?);
        let tile = Tile::parse(&format!("{level}-{x}-{y}"))
            .ok_or(FormatError::Corrupt("tile outside the grid"))?;
        let cell_count = header.u32()? as usize;
        header.u32()?;
        let pairing_id = header.array()?;
        let cells_length = cell_count
            .checked_mul(LIMITS_CELL_ENTRY_LEN)
            .ok_or(FormatError::Corrupt("cell count"))?;
        bytes.range(LIMITS_HEADER_LEN, cells_length)?;
        Ok(Self {
            bytes,
            tile,
            pairing_id,
            cell_count,
        })
    }

    /// The area this block covers.
    pub fn tile(&self) -> Tile {
        self.tile
    }

    /// Identifier of the streets block these limits belong to.
    pub fn pairing_id(&self) -> [u8; 16] {
        self.pairing_id
    }

    /// The limit codes of a cell, one per segment; `None` when no limit is known there.
    pub fn load_cell(
        &self,
        cell: CellId,
        segment_count: usize,
    ) -> Result<Option<Vec<u8>>, FormatError> {
        let Some((column, row)) = self.tile.offset_of(cell) else {
            return Ok(None);
        };
        let index = self
            .bytes
            .range(LIMITS_HEADER_LEN, self.cell_count * LIMITS_CELL_ENTRY_LEN)?;
        let Some(entry) = find_cell(index, LIMITS_CELL_ENTRY_LEN, column, row)? else {
            return Ok(None);
        };
        let blob = self.bytes.range(entry.offset, entry.length)?;
        if crc32(blob) != entry.crc {
            return Err(FormatError::Corrupt("limits checksum"));
        }
        let codes = decompress(blob, MAX_CELL_BYTES)?;
        if codes.len() != segment_count {
            return Err(FormatError::Corrupt("limits do not match the streets"));
        }
        Ok(Some(codes))
    }
}
