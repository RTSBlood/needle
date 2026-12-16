//! Joins the pieces of a street end to end. OpenStreetMap cuts a street into many ways; joined,
//! they simplify better and take less room.

use std::collections::HashMap;

use crate::geometry::Point;

/// A named line: one way, or several joined end to end.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Line {
    /// The name shown to the user.
    pub name: String,
    /// The speed limit as the data files store it; 0 when unknown.
    pub limit: u8,
    /// The line, with at least two points.
    pub points: Vec<Point>,
}

/// Joins the lines that share a name, a limit and an end point, where exactly two of them
/// meet. At a fork nothing is joined. The result does not depend on the order of the lines.
pub fn join(mut lines: Vec<Line>) -> Vec<Line> {
    lines.retain(|line| line.points.len() >= 2);
    lines.sort();
    lines.dedup();
    let mut joined = Vec::new();
    for group in
        lines.chunk_by(|first, second| (&first.name, first.limit) == (&second.name, second.limit))
    {
        join_group(group, &mut joined);
    }
    joined
}

fn ends(line: &Line) -> (Point, Point) {
    (line.points[0], line.points[line.points.len() - 1])
}

fn join_group(group: &[Line], joined: &mut Vec<Line>) {
    // Which lines end at each point. A line that closes on itself has no end to join.
    let mut meeting: HashMap<Point, Vec<usize>> = HashMap::new();
    for (index, line) in group.iter().enumerate() {
        let (first, last) = ends(line);
        if first != last {
            meeting.entry(first).or_default().push(index);
            meeting.entry(last).or_default().push(index);
        }
    }
    // The line that continues `line` beyond `point`: there is one when `line` and exactly one
    // other line end there.
    let continuation = |point: Point, line: usize| match *meeting.get(&point)?.as_slice() {
        [first, second] if first != second && first == line => Some(second),
        [first, second] if first != second && second == line => Some(first),
        _ => None,
    };

    let mut used = vec![false; group.len()];
    // First the chains that have a loose end, starting from it; what is left then are rings.
    for rings in [false, true] {
        for (index, line) in group.iter().enumerate() {
            let (first, last) = ends(line);
            let loose_first = continuation(first, index).is_none();
            let loose_last = continuation(last, index).is_none();
            if used[index] || (!rings && !loose_first && !loose_last) {
                continue;
            }
            let mut points = line.points.clone();
            if loose_last && !loose_first {
                points.reverse();
            }
            used[index] = true;
            let mut current = index;
            while let Some(next) = points
                .last()
                .and_then(|tail| continuation(*tail, current))
                .filter(|next| !used[*next])
            {
                let more = &group[next].points;
                if more.first() == points.last() {
                    points.extend_from_slice(&more[1..]);
                } else {
                    points.extend(more.iter().rev().skip(1));
                }
                used[next] = true;
                current = next;
            }
            joined.push(Line {
                name: line.name.clone(),
                limit: line.limit,
                points,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(name: &str, points: &[Point]) -> Line {
        Line {
            name: name.to_owned(),
            limit: 0,
            points: points.to_vec(),
        }
    }

    /// The lines as sets of points travelled in either direction, for comparison.
    fn shapes(lines: &[Line]) -> Vec<(String, Vec<Point>)> {
        let mut shapes: Vec<(String, Vec<Point>)> = lines
            .iter()
            .map(|line| {
                let mut backwards = line.points.clone();
                backwards.reverse();
                (line.name.clone(), line.points.clone().min(backwards))
            })
            .collect();
        shapes.sort();
        shapes
    }

    #[test]
    fn pieces_of_a_street_are_joined_whatever_their_direction() {
        let pieces = vec![
            line("Mill Lane", &[(0, 0), (10, 0)]),
            line("Mill Lane", &[(20, 0), (10, 0)]),
            line("Mill Lane", &[(20, 0), (30, 5), (40, 5)]),
        ];
        let joined = join(pieces.clone());
        let whole = [(0, 0), (10, 0), (20, 0), (30, 5), (40, 5)];
        assert_eq!(shapes(&joined), [("Mill Lane".to_owned(), whole.to_vec())]);
        // The order of the pieces does not matter.
        let mut shuffled = pieces;
        shuffled.rotate_left(1);
        assert_eq!(join(shuffled), joined);
    }

    #[test]
    fn different_streets_and_limits_stay_apart() {
        let mut slow = line("Mill Lane", &[(10, 0), (20, 0)]);
        slow.limit = 30;
        let lines = vec![
            line("Mill Lane", &[(0, 0), (10, 0)]),
            slow,
            line("Harbour Road", &[(0, 0), (0, 10)]),
        ];
        assert_eq!(join(lines).len(), 3);
    }

    #[test]
    fn nothing_is_joined_at_a_fork() {
        let lines = vec![
            line("Ring Road", &[(0, 0), (10, 0)]),
            line("Ring Road", &[(10, 0), (20, 5)]),
            line("Ring Road", &[(10, 0), (20, -5)]),
            line("Ring Road", &[(20, 5), (30, 5)]),
        ];
        let joined = join(lines);
        // Three lines meet at (10, 0): only the two beyond the fork are joined.
        assert_eq!(joined.len(), 3);
        assert!(
            shapes(&joined).contains(&("Ring Road".to_owned(), vec![(10, 0), (20, 5), (30, 5)]))
        );
    }

    #[test]
    fn rings_are_closed_and_kept_once() {
        let halves = vec![
            line("Circus", &[(0, 0), (10, 10), (20, 0)]),
            line("Circus", &[(20, 0), (10, -10), (0, 0)]),
        ];
        let joined = join(halves);
        assert_eq!(joined.len(), 1);
        assert_eq!(joined[0].points.len(), 5);
        assert_eq!(joined[0].points.first(), joined[0].points.last());

        // A way that is a ring by itself is left alone, like an exact duplicate.
        let alone = line("Circus", &[(0, 0), (10, 10), (20, 0), (0, 0)]);
        let lines = vec![
            alone.clone(),
            alone.clone(),
            line("Circus", &[(0, 0), (-10, 0)]),
        ];
        assert_eq!(join(lines).len(), 2);
        assert!(join(vec![line("Dot", &[(1, 1)])]).is_empty());
    }
}
