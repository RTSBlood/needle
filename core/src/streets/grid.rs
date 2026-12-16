//! The fixed grid that street data is cut along.
//!
//! Positions are whole numbers of 1e-5 degree ("quanta", about 1.1 m): `x` counts eastward from
//! 180° W and `y` northward from 90° S. A cell is 0.05° wide and tall. A tile, the area of one
//! data block, is a square of `2^level` cells.

/// Quanta per degree.
pub const QUANTA_PER_DEGREE: f64 = 100_000.0;
/// Width and height of a cell in quanta.
pub const CELL_QUANTA: i32 = 5_000;
/// Largest tile level: one tile then covers the whole grid.
pub const MAX_LEVEL: u8 = 13;

const WORLD_X: i64 = 36_000_000;
const WORLD_Y: i64 = 18_000_000;
const CELLS_X: u16 = 7_200;
const CELLS_Y: u16 = 3_600;

/// Converts a position in degrees to quanta. Longitudes wrap around; latitudes are clamped.
pub fn quantize(latitude: f64, longitude: f64) -> (i32, i32) {
    // A float-to-integer cast saturates, so absurd inputs cannot overflow.
    let x = ((longitude + 180.0) * QUANTA_PER_DEGREE).round() as i64;
    let y = ((latitude + 90.0) * QUANTA_PER_DEGREE).round() as i64;
    (x.rem_euclid(WORLD_X) as i32, y.clamp(0, WORLD_Y - 1) as i32)
}

/// Converts quanta back to (latitude, longitude) in degrees.
pub fn dequantize(x: i32, y: i32) -> (f64, f64) {
    (
        f64::from(y) / QUANTA_PER_DEGREE - 90.0,
        f64::from(x) / QUANTA_PER_DEGREE - 180.0,
    )
}

/// One cell of the grid, counted from the south-west corner of the world.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CellId {
    /// Column, `0..7200`.
    pub x: u16,
    /// Row, `0..3600`.
    pub y: u16,
}

impl CellId {
    /// The cell containing a position given in quanta.
    pub fn containing(x: i32, y: i32) -> Self {
        let column = (x.div_euclid(CELL_QUANTA)).clamp(0, i32::from(CELLS_X) - 1);
        let row = (y.div_euclid(CELL_QUANTA)).clamp(0, i32::from(CELLS_Y) - 1);
        Self {
            x: column as u16,
            y: row as u16,
        }
    }

    /// South-west corner of the cell in quanta.
    pub fn origin(self) -> (i32, i32) {
        (
            i32::from(self.x) * CELL_QUANTA,
            i32::from(self.y) * CELL_QUANTA,
        )
    }

    /// The cell and its neighbours: up to nine cells. Columns wrap around the globe; rows stop
    /// at the poles.
    pub fn neighbourhood(self) -> impl Iterator<Item = CellId> {
        let rows = self.y.saturating_sub(1)..=(self.y + 1).min(CELLS_Y - 1);
        rows.flat_map(move |y| {
            [CELLS_X - 1, 0, 1].into_iter().map(move |shift| CellId {
                x: (self.x + shift) % CELLS_X,
                y,
            })
        })
    }
}

/// The area of one data block: a square of `2^level` cells aligned on the grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Tile {
    /// Size of the tile: `2^level` cells on each side.
    pub level: u8,
    /// Column of the tile at this level.
    pub x: u32,
    /// Row of the tile at this level.
    pub y: u32,
}

impl Tile {
    /// The tile of a given level that contains a cell.
    pub fn containing(cell: CellId, level: u8) -> Self {
        let level = level.min(MAX_LEVEL);
        Self {
            level,
            x: u32::from(cell.x >> level),
            y: u32::from(cell.y >> level),
        }
    }

    /// Whether a cell lies in this tile.
    pub fn contains(self, cell: CellId) -> bool {
        Self::containing(cell, self.level) == self
    }

    /// Position of a cell relative to the tile's first (south-west) cell, when it lies in it.
    pub fn offset_of(self, cell: CellId) -> Option<(u16, u16)> {
        self.contains(cell).then(|| {
            let mask = (1u16 << self.level) - 1;
            (cell.x & mask, cell.y & mask)
        })
    }

    /// The cell at an offset from the tile's first cell, when it exists.
    pub fn cell_at(self, offset_x: u16, offset_y: u16) -> Option<CellId> {
        let side = 1u32 << self.level;
        let x = (self.x << self.level) + u32::from(offset_x);
        let y = (self.y << self.level) + u32::from(offset_y);
        (u32::from(offset_x) < side
            && u32::from(offset_y) < side
            && x < u32::from(CELLS_X)
            && y < u32::from(CELLS_Y))
        .then_some(CellId {
            x: x as u16,
            y: y as u16,
        })
    }

    /// Text form used in file names: `<level>-<x>-<y>`.
    pub fn id(self) -> String {
        format!("{}-{}-{}", self.level, self.x, self.y)
    }

    /// Parses the text form; `None` when it does not name a tile of the grid.
    pub fn parse(id: &str) -> Option<Self> {
        let mut parts = id.split('-');
        let level: u8 = parts.next()?.parse().ok()?;
        let x: u32 = parts.next()?.parse().ok()?;
        let y: u32 = parts.next()?.parse().ok()?;
        let in_grid = level <= MAX_LEVEL
            && x <= u32::from(CELLS_X - 1) >> level
            && y <= u32::from(CELLS_Y - 1) >> level;
        (parts.next().is_none() && in_grid).then_some(Self { level, x, y })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_round_trip_within_a_quantum() {
        let (x, y) = quantize(0.5, 0.5);
        assert_eq!((x, y), (18_050_000, 9_050_000));
        let (latitude, longitude) = dequantize(x, y);
        assert!((latitude - 0.5).abs() < 1e-9 && (longitude - 0.5).abs() < 1e-9);
    }

    #[test]
    fn longitudes_wrap_and_latitudes_clamp() {
        assert_eq!(quantize(0.0, 180.0).0, 0);
        assert_eq!(quantize(0.0, -180.0).0, 0);
        assert_eq!(quantize(90.0, 0.0).1, 17_999_999);
        assert_eq!(quantize(-95.0, 0.0).1, 0);
    }

    #[test]
    fn cells_and_tiles_nest() {
        let (x, y) = quantize(0.5, 0.5);
        let cell = CellId::containing(x, y);
        assert_eq!(cell, CellId { x: 3610, y: 1810 });
        assert_eq!(cell.origin(), (18_050_000, 9_050_000));
        let tile = Tile::containing(cell, 4);
        assert_eq!(
            tile,
            Tile {
                level: 4,
                x: 225,
                y: 113
            }
        );
        assert!(tile.contains(cell));
        assert_eq!(tile.offset_of(cell), Some((10, 2)));
        assert_eq!(tile.cell_at(10, 2), Some(cell));
        assert_eq!(tile.cell_at(16, 0), None);
        assert!(!tile.contains(CellId { x: 3616, y: 1810 }));
    }

    #[test]
    fn neighbourhoods_wrap_east_west_and_stop_at_the_poles() {
        let corner: Vec<CellId> = CellId { x: 0, y: 0 }.neighbourhood().collect();
        assert_eq!(corner.len(), 6);
        assert!(corner.contains(&CellId { x: 7199, y: 1 }));
        assert_eq!(CellId { x: 3610, y: 1810 }.neighbourhood().count(), 9);
    }

    #[test]
    fn tile_ids_round_trip_and_reject_nonsense() {
        let tile = Tile {
            level: 6,
            x: 56,
            y: 42,
        };
        assert_eq!(tile.id(), "6-56-42");
        assert_eq!(Tile::parse("6-56-42"), Some(tile));
        assert_eq!(
            Tile::parse("13-0-0"),
            Some(Tile {
                level: 13,
                x: 0,
                y: 0
            })
        );
        for bad in [
            "",
            "6-56",
            "6-56-42-1",
            "14-0-0",
            "6-999-0",
            "6-0-99",
            "a-b-c",
        ] {
            assert_eq!(Tile::parse(bad), None, "{bad:?}");
        }
    }
}
