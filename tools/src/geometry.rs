//! Geometry on the grid of the street data: quantisation, simplification and the cells a line
//! passes through.

use std::collections::BTreeSet;

use needle_core::geo::{EARTH_RADIUS_M, point_segment_distance};
use needle_core::streets::{CELL_QUANTA, CellId, QUANTA_PER_DEGREE};

/// A position in quanta: `x` eastward from 180° W, `y` northward from 90° S.
pub type Point = (i32, i32);

/// Width of the world in quanta.
const WORLD_X: i64 = 36_000_000;
/// Height of the world in quanta.
const WORLD_Y: i64 = 18_000_000;

/// Converts OpenStreetMap's coordinates (whole 1e-7 degrees) to quanta, rounding to the
/// nearest. Longitudes wrap around and latitudes are clamped, as the app does.
pub fn quantize7(latitude7: i32, longitude7: i32) -> Point {
    let x = (i64::from(longitude7) + 1_800_000_000 + 50).div_euclid(100);
    let y = (i64::from(latitude7) + 900_000_000 + 50).div_euclid(100);
    (x.rem_euclid(WORLD_X) as i32, y.clamp(0, WORLD_Y - 1) as i32)
}

/// Cuts a line wherever it jumps across the antimeridian, so that no piece spans the world.
/// Pieces of a single point are dropped.
pub fn split_at_antimeridian(points: &[Point]) -> Vec<Vec<Point>> {
    let mut pieces: Vec<Vec<Point>> = vec![Vec::new()];
    for &point in points {
        let jump = pieces
            .last()
            .and_then(|piece| piece.last())
            .is_some_and(|last| i64::from(point.0 - last.0).abs() > WORLD_X / 2);
        if jump {
            pieces.push(Vec::new());
        }
        if let Some(piece) = pieces.last_mut() {
            piece.push(point);
        }
    }
    pieces.retain(|piece| piece.len() >= 2);
    pieces
}

/// Removes the points that are closer than `tolerance_m` to the line through the points kept
/// (Douglas-Peucker). The first and last points always stay.
pub fn simplify(points: &[Point], tolerance_m: f64) -> Vec<Point> {
    let Some((&origin, _)) = points.split_first().filter(|_| points.len() > 2) else {
        return points.to_vec();
    };
    // Metres per quantum: constant northward, shrinking with the latitude eastward.
    let north = EARTH_RADIUS_M.to_radians() / QUANTA_PER_DEGREE;
    let latitude = f64::from(origin.1) / QUANTA_PER_DEGREE - 90.0;
    let east = north * latitude.to_radians().cos().max(1e-6);
    let flat = |point: Point| {
        (
            f64::from(point.0 - origin.0) * east,
            f64::from(point.1 - origin.1) * north,
        )
    };

    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut spans = vec![(0, points.len() - 1)];
    while let Some((first, last)) = spans.pop() {
        let (from, to) = (flat(points[first]), flat(points[last]));
        // The first of the farthest points, so that the result does not depend on chance.
        let mut farthest = (first, tolerance_m);
        let between = points.iter().enumerate().take(last).skip(first + 1);
        for (index, point) in between {
            let (distance, _) = point_segment_distance(flat(*point), from, to);
            if distance > farthest.1 {
                farthest = (index, distance);
            }
        }
        if farthest.0 != first {
            keep[farthest.0] = true;
            spans.push((first, farthest.0));
            spans.push((farthest.0, last));
        }
    }
    let kept = points.iter().zip(&keep).filter(|(_, keep)| **keep);
    kept.map(|(point, _)| *point).collect()
}

/// The cells a line passes through, plus at most a few of their neighbours: a superset that
/// never misses a cell. The line must not cross the antimeridian.
pub fn touched_cells(points: &[Point]) -> BTreeSet<CellId> {
    // Shorter than a cell, so that a step never skips one.
    const STEP: i64 = (CELL_QUANTA / 2) as i64;
    let mut cells = BTreeSet::new();
    if let [only] = points {
        cells.insert(CellId::containing(only.0, only.1));
    }
    for pair in points.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        let (across, up) = (i64::from(to.0 - from.0), i64::from(to.1 - from.1));
        let steps = across.abs().max(up.abs()) / STEP + 1;
        let mut previous = from;
        for step in 1..=steps {
            let next = (
                from.0 + (across * step / steps) as i32,
                from.1 + (up * step / steps) as i32,
            );
            let low = CellId::containing(previous.0.min(next.0), previous.1.min(next.1));
            let high = CellId::containing(previous.0.max(next.0), previous.1.max(next.1));
            for x in low.x..=high.x {
                for y in low.y..=high.y {
                    cells.insert(CellId { x, y });
                }
            }
            previous = next;
        }
    }
    cells
}

#[cfg(test)]
mod tests {
    use needle_core::streets::quantize;

    use super::*;

    #[test]
    fn whole_coordinates_are_quantised_like_the_app_does() {
        for (latitude7, longitude7) in [
            (5_000_000, 5_000_000),
            (488_566_123, 23_522_219),
            (-338_688_197, 1_512_092_955),
            (-900_000_000, -1_800_000_000),
            (899_999_999, 1_799_999_999),
        ] {
            let degrees = (f64::from(latitude7) / 1e7, f64::from(longitude7) / 1e7);
            assert_eq!(
                quantize7(latitude7, longitude7),
                quantize(degrees.0, degrees.1)
            );
        }
        // 180° E is the same meridian as 180° W.
        assert_eq!(quantize7(0, 1_800_000_000).0, 0);
    }

    #[test]
    fn straight_stretches_lose_their_inner_points() {
        // About 1.1 m per quantum: a bump of 2 quanta disappears, one of 40 stays.
        let line = [(0, 9_000_000), (500, 9_000_002), (1_000, 9_000_000)];
        assert_eq!(simplify(&line, 5.0), [line[0], line[2]]);
        let corner = [(0, 9_000_000), (500, 9_000_040), (1_000, 9_000_000)];
        assert_eq!(simplify(&corner, 5.0), corner);
        // Short lines are returned as they are.
        assert_eq!(simplify(&line[..2], 5.0), &line[..2]);
        assert!(simplify(&[], 5.0).is_empty());
    }

    #[test]
    fn a_ring_keeps_its_shape() {
        let ring = [
            (0, 9_000_000),
            (100, 9_000_000),
            (100, 9_000_100),
            (0, 9_000_100),
            (0, 9_000_000),
        ];
        let simplified = simplify(&ring, 5.0);
        assert_eq!(simplified.first(), simplified.last());
        assert!(simplified.len() >= 4);
    }

    #[test]
    fn distances_shrink_eastward_away_from_the_equator() {
        // At 60° N a quantum eastward is half as long: a bump of 6 quanta is about 3.3 m.
        let north = 15_000_000;
        let sideways = [(0, north), (6, north + 500), (0, north + 1_000)];
        assert_eq!(simplify(&sideways, 5.0).len(), 2);
        let at_equator = [(0, 9_000_000), (6, 9_000_500), (0, 9_001_000)];
        assert_eq!(simplify(&at_equator, 5.0).len(), 3);
    }

    #[test]
    fn every_cell_under_a_line_is_found() {
        let cell = |x: u16, y: u16| CellId { x, y };
        // Within one cell.
        let cells = touched_cells(&[(100, 100), (4_000, 200)]);
        assert_eq!(cells.into_iter().collect::<Vec<_>>(), [cell(0, 0)]);
        // A long flat line crosses every cell on its way, although it has no point there.
        let cells = touched_cells(&[(100, 100), (22_000, 100)]);
        let columns: Vec<u16> = cells.iter().map(|cell| cell.x).collect();
        assert_eq!(columns, [0, 1, 2, 3, 4]);
        assert!(cells.iter().all(|cell| cell.y == 0));
        // A diagonal stays near its path instead of filling its whole bounding box.
        let cells = touched_cells(&[(100, 100), (49_900, 49_900)]);
        assert!(cells.contains(&cell(5, 5)) && cells.contains(&cell(9, 9)));
        assert!(!cells.contains(&cell(0, 9)) && !cells.contains(&cell(9, 0)));
        assert!(cells.len() < 40);
        assert_eq!(touched_cells(&[(7_000, 12_000)]).len(), 1);
    }

    #[test]
    fn lines_are_cut_at_the_antimeridian() {
        let line = [
            (35_999_000, 9_000_000),
            (35_999_900, 9_000_000),
            (100, 9_000_000),
            (900, 9_000_000),
            (35_999_950, 9_000_100),
        ];
        let pieces = split_at_antimeridian(&line);
        assert_eq!(pieces, [line[..2].to_vec(), line[2..4].to_vec()]);
        assert_eq!(split_at_antimeridian(&line[..2]), [line[..2].to_vec()]);
    }
}
