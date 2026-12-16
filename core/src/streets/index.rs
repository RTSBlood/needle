//! Finds the streets near a position, keeping only the surrounding cells in memory.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::format::FormatError;
use super::grid::{CellId, MAX_LEVEL, QUANTA_PER_DEGREE, Tile, quantize};
use super::reader::{LimitBlock, StreetBlock};
use crate::geo::{EARTH_RADIUS_M, point_segment_distance};
use crate::maxspeed::SpeedLimit;

/// Length of one quantum of latitude in metres.
const METERS_PER_QUANTUM: f64 = EARTH_RADIUS_M * std::f64::consts::PI / 180.0 / QUANTA_PER_DEGREE;

/// A street close to the position that was asked for.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    /// Name of the street.
    pub name: String,
    /// Distance from the position to the street, in metres.
    pub distance_m: f64,
    /// Direction of the closest stretch of the street, `0..180` degrees from north.
    pub direction_deg: f64,
    /// Speed limit of that stretch, when known.
    pub limit: Option<SpeedLimit>,
}

/// A block with the name chunks decoded so far.
struct OpenBlock {
    streets: StreetBlock,
    limits: Option<LimitBlock>,
    names: HashMap<u32, Vec<String>>,
}

enum State {
    /// Known by its file name, not opened.
    Closed,
    Open(Box<OpenBlock>),
    /// Unusable; it is not tried again.
    Failed,
}

struct Entry {
    /// The streets file and the limits file; `None` for a block held in memory.
    files: Option<(PathBuf, Option<PathBuf>)>,
    state: State,
}

struct LoadedSegment {
    name_id: u32,
    limit: Option<SpeedLimit>,
    points: Vec<(i32, i32)>,
    /// Smallest and largest x and y of the points.
    bounds: [i32; 4],
}

struct LoadedCell {
    tile: Tile,
    segments: Vec<LoadedSegment>,
}

/// The street data available on the device.
pub struct StreetIndex {
    blocks: HashMap<Tile, Entry>,
    /// Decoded cells around the last position; `None` marks a cell without data.
    cells: HashMap<CellId, Option<LoadedCell>>,
    centre: Option<CellId>,
    problems: Vec<(String, FormatError)>,
}

impl StreetIndex {
    /// Lists the `<tile>.streets` files of a directory, with their `<tile>.limits` companions
    /// when `use_limits` is set. Files are only opened when a position needs them.
    pub fn open(directory: &Path, use_limits: bool) -> std::io::Result<Self> {
        let mut blocks = HashMap::new();
        for entry in std::fs::read_dir(directory)? {
            let path = entry?.path();
            let tile = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .and_then(Tile::parse);
            if let Some(tile) = tile
                && path
                    .extension()
                    .is_some_and(|extension| extension == "streets")
            {
                let limits = Some(path.with_extension("limits"))
                    .filter(|limits| use_limits && limits.is_file());
                blocks.insert(
                    tile,
                    Entry {
                        files: Some((path, limits)),
                        state: State::Closed,
                    },
                );
            }
        }
        Ok(Self::with_blocks(blocks))
    }

    /// Uses blocks held in memory (the simulator and tests).
    pub fn from_blocks(blocks: Vec<(StreetBlock, Option<LimitBlock>)>) -> Self {
        let mut index = Self::with_blocks(HashMap::new());
        for (streets, limits) in blocks {
            let tile = streets.tile();
            let limits = limits.filter(|limits| index.belongs(limits, &streets));
            let block = OpenBlock {
                streets,
                limits,
                names: HashMap::new(),
            };
            index.blocks.insert(
                tile,
                Entry {
                    files: None,
                    state: State::Open(Box::new(block)),
                },
            );
        }
        index
    }

    fn with_blocks(blocks: HashMap<Tile, Entry>) -> Self {
        Self {
            blocks,
            cells: HashMap::new(),
            centre: None,
            problems: Vec::new(),
        }
    }

    /// Whether there is no data at all.
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// Blocks that could not be used, with the reason, for the user interface.
    pub fn problems(&self) -> &[(String, FormatError)] {
        &self.problems
    }

    /// Drops every decoded cell and closes the files (required before deleting them).
    pub fn close(&mut self) {
        self.cells.clear();
        self.centre = None;
        for entry in self.blocks.values_mut() {
            if entry.files.is_some() && matches!(entry.state, State::Open(_)) {
                entry.state = State::Closed;
            }
        }
    }

    /// The streets within `radius_m` of a position, nearest first, one entry per name.
    pub fn nearby(&mut self, latitude: f64, longitude: f64, radius_m: f64) -> Vec<Candidate> {
        let (x, y) = quantize(latitude, longitude);
        let centre = CellId::containing(x, y);
        if self.centre != Some(centre) {
            self.recentre(centre);
        }

        // Metres per quantum: constant northward, shrinking with latitude eastward.
        let scale_y = METERS_PER_QUANTUM;
        let scale_x = METERS_PER_QUANTUM * latitude.to_radians().cos().max(1e-6);
        let reach_x = (radius_m / scale_x).min(1e8) as i32 + 1;
        let reach_y = (radius_m / scale_y).min(1e8) as i32 + 1;
        let flat = |point: (i32, i32)| {
            (
                f64::from(point.0 - x) * scale_x,
                f64::from(point.1 - y) * scale_y,
            )
        };

        let mut best: HashMap<(Tile, u32), Candidate> = HashMap::new();
        for cell in self.cells.values().flatten() {
            for segment in &cell.segments {
                let [min_x, min_y, max_x, max_y] = segment.bounds;
                if x < min_x - reach_x
                    || x > max_x + reach_x
                    || y < min_y - reach_y
                    || y > max_y + reach_y
                {
                    continue;
                }
                for pair in segment.points.windows(2) {
                    let (from, to) = (flat(pair[0]), flat(pair[1]));
                    let (distance_m, _) = point_segment_distance((0.0, 0.0), from, to);
                    let key = (cell.tile, segment.name_id);
                    let closer = best
                        .get(&key)
                        .is_none_or(|known| distance_m < known.distance_m);
                    if distance_m <= radius_m && closer {
                        let direction = (to.0 - from.0).atan2(to.1 - from.1).to_degrees();
                        best.insert(
                            key,
                            Candidate {
                                name: String::new(),
                                distance_m,
                                direction_deg: direction.rem_euclid(180.0),
                                limit: segment.limit,
                            },
                        );
                    }
                }
            }
        }

        // Resolve the names; a street spanning two blocks is one street.
        let mut by_name: HashMap<String, Candidate> = HashMap::new();
        for ((tile, name_id), mut candidate) in best {
            let Some(name) = self.name(tile, name_id) else {
                continue;
            };
            let closer = by_name
                .get(&name)
                .is_none_or(|known| candidate.distance_m < known.distance_m);
            if closer {
                candidate.name.clone_from(&name);
                by_name.insert(name, candidate);
            }
        }
        let mut candidates: Vec<Candidate> = by_name.into_values().collect();
        candidates.sort_by(|left, right| {
            left.distance_m
                .total_cmp(&right.distance_m)
                .then_with(|| left.name.cmp(&right.name))
        });
        candidates
    }

    /// Keeps the cell under the position and its neighbours; loads the missing ones.
    fn recentre(&mut self, centre: CellId) {
        let wanted: Vec<CellId> = centre.neighbourhood().collect();
        self.cells.retain(|cell, _| wanted.contains(cell));
        for cell in wanted {
            if !self.cells.contains_key(&cell) {
                let loaded = self.load(cell);
                self.cells.insert(cell, loaded);
            }
        }
        let in_use: HashSet<Tile> = self
            .cells
            .values()
            .flatten()
            .map(|cell| cell.tile)
            .collect();
        for (tile, entry) in &mut self.blocks {
            if !in_use.contains(tile)
                && entry.files.is_some()
                && matches!(entry.state, State::Open(_))
            {
                entry.state = State::Closed;
            }
        }
        self.centre = Some(centre);
    }

    /// Decodes one cell from the block that covers it, if any.
    fn load(&mut self, cell: CellId) -> Option<LoadedCell> {
        let tile = (0..=MAX_LEVEL)
            .map(|level| Tile::containing(cell, level))
            .find(|tile| self.blocks.contains_key(tile))?;
        let block = self.opened(tile)?;
        let data = match block.streets.load_cell(cell) {
            Ok(data) => data?,
            Err(error) => {
                self.fail(tile, error);
                return None;
            }
        };
        let codes = match &block.limits {
            Some(limits) => match limits.load_cell(cell, data.segments.len()) {
                Ok(codes) => codes,
                Err(error) => {
                    // Damaged limits do not make the street names unusable.
                    block.limits = None;
                    self.problems.push((format!("{}.limits", tile.id()), error));
                    None
                }
            },
            None => None,
        };
        let segments = data
            .segments
            .into_iter()
            .enumerate()
            .map(|(position, segment)| {
                let xs = segment.points.iter().map(|point| point.0);
                let ys = segment.points.iter().map(|point| point.1);
                LoadedSegment {
                    name_id: segment.name_id,
                    limit: codes
                        .as_ref()
                        .and_then(|codes| SpeedLimit::from_code(codes[position])),
                    bounds: [
                        xs.clone().min().unwrap_or(0),
                        ys.clone().min().unwrap_or(0),
                        xs.max().unwrap_or(0),
                        ys.max().unwrap_or(0),
                    ],
                    points: segment.points,
                }
            })
            .collect();
        Some(LoadedCell { tile, segments })
    }

    /// The open block of a tile, opening its files if needed.
    fn opened(&mut self, tile: Tile) -> Option<&mut OpenBlock> {
        let entry = self.blocks.get_mut(&tile)?;
        if matches!(entry.state, State::Closed) {
            let (streets_path, limits_path) = entry.files.as_ref()?;
            let streets = StreetBlock::open(streets_path).and_then(|streets| {
                if streets.tile() == tile {
                    Ok(streets)
                } else {
                    Err(FormatError::Corrupt("file name does not match its content"))
                }
            });
            match streets {
                Ok(streets) => {
                    let limits =
                        limits_path
                            .as_ref()
                            .and_then(|path| match LimitBlock::open(path) {
                                Ok(limits) => Some(limits),
                                Err(error) => {
                                    self.problems.push((format!("{}.limits", tile.id()), error));
                                    None
                                }
                            });
                    let limits = limits.filter(|limits| {
                        limits.tile() == tile && limits.pairing_id() == streets.pairing_id()
                    });
                    entry.state = State::Open(Box::new(OpenBlock {
                        streets,
                        limits,
                        names: HashMap::new(),
                    }));
                }
                Err(error) => {
                    self.problems
                        .push((format!("{}.streets", tile.id()), error));
                    entry.state = State::Failed;
                }
            }
        }
        match &mut entry.state {
            State::Open(block) => Some(block),
            State::Closed | State::Failed => None,
        }
    }

    /// Limits only count when they were generated together with the streets block.
    fn belongs(&self, limits: &LimitBlock, streets: &StreetBlock) -> bool {
        limits.tile() == streets.tile() && limits.pairing_id() == streets.pairing_id()
    }

    /// Records a block as unusable.
    fn fail(&mut self, tile: Tile, error: FormatError) {
        self.problems
            .push((format!("{}.streets", tile.id()), error));
        if let Some(entry) = self.blocks.get_mut(&tile) {
            entry.state = State::Failed;
        }
    }

    /// The name with the given id in a block, through a cache of decoded name chunks.
    fn name(&mut self, tile: Tile, name_id: u32) -> Option<String> {
        let block = self.opened(tile)?;
        let per_chunk = block.streets.names_per_chunk();
        let chunk = name_id / per_chunk;
        if !block.names.contains_key(&chunk) {
            match block.streets.name_chunk(chunk) {
                Ok(names) => {
                    block.names.insert(chunk, names);
                }
                Err(error) => {
                    self.fail(tile, error);
                    return None;
                }
            }
        }
        let block = self.opened(tile)?;
        block
            .names
            .get(&chunk)?
            .get((name_id % per_chunk) as usize)
            .cloned()
    }
}
