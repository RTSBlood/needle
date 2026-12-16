//! Offline street names: the data format, its reader and writer, and the lookup of the street
//! at a position.
//!
//! The data is minimal by design: a street name and a very simplified line, cut along a fixed
//! grid of cells, plus — in a separate, optional file — one speed-limit code per segment.
//! There are no house numbers, no buildings, no points of interest, and nothing is ever drawn.

mod format;
mod grid;
mod index;
mod matcher;
mod reader;
mod writer;

#[cfg(test)]
mod tests;

pub use format::{FORMAT_VERSION, FormatError};
pub use grid::{CELL_QUANTA, CellId, MAX_LEVEL, QUANTA_PER_DEGREE, Tile, dequantize, quantize};
pub use index::{Candidate, StreetIndex};
pub use matcher::StreetMatcher;
pub use reader::{CellData, LimitBlock, SegmentData, StreetBlock};
pub use writer::{BlockBuilder, BuiltBlock, store_frame};
