//! Byte-level conventions of the street data files (version 1). All integers are little-endian.
//!
//! Streets block, `<tile>.streets`:
//!
//! ```text
//! 0   8   magic "NDL-STRT"
//! 8   2   format version
//! 10  1   tile level          11  1  reserved
//! 12  4   tile x              16  4  tile y
//! 20  4   cell count          24  4  segment count
//! 28  4   name count          32  4  name chunk count
//! 36  2   names per chunk     38  2  reserved
//! 40  16  pairing id (ties a limits block to this block)
//! 56  4   cell index offset   60  4  name index offset
//! 64  4   reserved            68  4  CRC-32 of bytes 0..68
//! cell index:  20 bytes per cell, sorted by (row, column) within the tile:
//!              column u16, row u16, offset u32, length u32, first segment u32, CRC-32 u32
//! name index:  12 bytes per chunk: offset u32, length u32, CRC-32 u32
//! blobs:       one zstd frame each
//! ```
//!
//! A decoded cell blob is `varint segment_count`, then per segment `varint name_delta` (segments
//! are sorted by name id), `varint point_count`, the first point as two varints in cell-local
//! quanta, and the other points as zigzag varint deltas. A decoded name chunk is, per name,
//! `varint byte_length` and the UTF-8 bytes; names are sorted, the name id is the rank.
//!
//! Limits block, `<tile>.limits` (optional):
//!
//! ```text
//! 0   8   magic "NDL-LIMT"    8   2  format version
//! 10  1   tile level          11  1  reserved
//! 12  4   tile x              16  4  tile y
//! 20  4   cell count          24  4  segment count of the streets block
//! 28  16  pairing id          44  4  CRC-32 of bytes 0..44
//! cell index:  16 bytes per cell: column u16, row u16, offset u32, length u32, CRC-32 u32
//! blobs:       one zstd frame each; decoded, one speed-limit code per segment of the cell
//! ```

use std::fmt;
use std::io::Read;

/// The only format version this code reads and writes.
pub const FORMAT_VERSION: u16 = 1;

pub(super) const STREETS_MAGIC: &[u8; 8] = b"NDL-STRT";
pub(super) const LIMITS_MAGIC: &[u8; 8] = b"NDL-LIMT";
pub(super) const STREETS_HEADER_LEN: usize = 72;
pub(super) const LIMITS_HEADER_LEN: usize = 48;
pub(super) const STREETS_CELL_ENTRY_LEN: usize = 20;
pub(super) const LIMITS_CELL_ENTRY_LEN: usize = 16;
pub(super) const NAME_ENTRY_LEN: usize = 12;
pub(super) const NAMES_PER_CHUNK: u16 = 512;
/// Longest street name stored, in bytes.
pub(super) const MAX_NAME_BYTES: usize = 255;
/// Decoded blobs larger than these are refused: nothing legitimate comes close.
pub(super) const MAX_CELL_BYTES: usize = 16 << 20;
pub(super) const MAX_NAME_CHUNK_BYTES: usize = 1 << 20;

/// Why a data file cannot be used.
#[derive(Debug)]
pub enum FormatError {
    /// The file could not be read.
    Io(std::io::Error),
    /// The file is not a street data file.
    BadMagic,
    /// The file was written in a format this version of the app does not know.
    UnsupportedVersion {
        /// The version found in the file.
        found: u16,
    },
    /// The file is damaged; the text says where.
    Corrupt(&'static str),
}

impl fmt::Display for FormatError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "the data file cannot be read: {error}"),
            Self::BadMagic => write!(formatter, "this is not a street data file"),
            Self::UnsupportedVersion { found } => write!(
                formatter,
                "the data uses format version {found}; this app reads version {FORMAT_VERSION}"
            ),
            Self::Corrupt(what) => write!(formatter, "the data file is damaged ({what})"),
        }
    }
}

impl std::error::Error for FormatError {}

impl From<std::io::Error> for FormatError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// Reads fields from a byte slice, failing instead of running past its end.
pub(super) struct Cursor<'a> {
    bytes: &'a [u8],
}

impl<'a> Cursor<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub(super) fn take(&mut self, length: usize) -> Result<&'a [u8], FormatError> {
        let (head, tail) = self
            .bytes
            .split_at_checked(length)
            .ok_or(FormatError::Corrupt("unexpected end of data"))?;
        self.bytes = tail;
        Ok(head)
    }

    pub(super) fn array<const N: usize>(&mut self) -> Result<[u8; N], FormatError> {
        let mut array = [0; N];
        array.copy_from_slice(self.take(N)?);
        Ok(array)
    }

    pub(super) fn u8(&mut self) -> Result<u8, FormatError> {
        Ok(u8::from_le_bytes(self.array()?))
    }

    pub(super) fn u16(&mut self) -> Result<u16, FormatError> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    pub(super) fn u32(&mut self) -> Result<u32, FormatError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    /// An unsigned LEB128 number of at most 32 bits.
    pub(super) fn varint(&mut self) -> Result<u32, FormatError> {
        let mut value: u32 = 0;
        for shift in (0..35).step_by(7) {
            let byte = self.u8()?;
            let bits = u32::from(byte & 0x7F);
            if shift == 28 && bits > 0x0F {
                break;
            }
            value |= bits << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(FormatError::Corrupt("number too large"))
    }

    /// A zigzag-encoded signed number.
    pub(super) fn zigzag(&mut self) -> Result<i32, FormatError> {
        let value = self.varint()?;
        Ok((value >> 1) as i32 ^ -((value & 1) as i32))
    }
}

pub(super) fn put_varint(out: &mut Vec<u8>, mut value: u32) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

pub(super) fn put_zigzag(out: &mut Vec<u8>, value: i32) {
    put_varint(out, ((value << 1) ^ (value >> 31)) as u32);
}

/// CRC-32 (IEEE 802.3), bit by bit: the checked blobs are small.
pub(super) fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

/// Decodes one zstd frame, refusing to produce more than `limit` bytes.
pub(super) fn decompress(frame: &[u8], limit: usize) -> Result<Vec<u8>, FormatError> {
    let decoder = ruzstd::decoding::StreamingDecoder::new(frame)
        .map_err(|_| FormatError::Corrupt("compressed data"))?;
    let mut decoded = Vec::new();
    decoder
        .take(limit as u64 + 1)
        .read_to_end(&mut decoded)
        .map_err(|_| FormatError::Corrupt("compressed data"))?;
    if decoded.len() > limit {
        return Err(FormatError::Corrupt("oversized data"));
    }
    Ok(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varints_and_zigzags_round_trip() {
        let mut bytes = Vec::new();
        let unsigned = [0, 1, 127, 128, 5000, 65_535, u32::MAX];
        let signed = [0, -1, 1, -64, 64, -5000, i32::MAX, i32::MIN];
        unsigned
            .iter()
            .for_each(|value| put_varint(&mut bytes, *value));
        signed
            .iter()
            .for_each(|value| put_zigzag(&mut bytes, *value));
        let mut cursor = Cursor::new(&bytes);
        for value in unsigned {
            assert_eq!(cursor.varint().unwrap(), value);
        }
        for value in signed {
            assert_eq!(cursor.zigzag().unwrap(), value);
        }
        assert!(cursor.is_empty());
    }

    #[test]
    fn reading_past_the_end_or_overlong_numbers_fails() {
        assert!(Cursor::new(&[0x80]).varint().is_err());
        assert!(Cursor::new(&[0xFF; 6]).varint().is_err());
        assert!(Cursor::new(&[1, 2]).u32().is_err());
    }

    #[test]
    fn crc32_matches_the_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }
}
