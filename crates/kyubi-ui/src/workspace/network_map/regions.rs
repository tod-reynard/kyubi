// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The outlines of spaces as a Venn diagram (D1292): a space's region is what
//! lies near the rooms in it and nearer to them than to any other room. So two
//! regions overlap at the rooms that are in both spaces and nowhere else, and
//! no region reaches over a room that isn't in its space.
//!
//! Every point of a grid learns the room it is nearest to, once for all
//! spaces. A space's border is then followed through the squares of the grid
//! whose corners differ (marching squares), and put where the two rooms are
//! equally near.
//!
//! Lives in `kyubi-ui` under verification exception `EX-1` (floating-point
//! pixel geometry). Which rooms are in a space is the core's to say.

use std::collections::HashMap;

/// A room's place and how large it is drawn.
pub(super) type Place = (f32, f32, f32);

/// A closed line; the region lies within an odd number of them.
pub(super) type Ring = Vec<(f32, f32)>;

/// How far a region reaches past the edge of a room.
pub(super) const REACH: f32 = 46.0;
/// Half the gap between two regions that meet.
const GAP: f32 = 2.5;
/// Squares of the grid along each side of the map, at most.
const MOST_SQUARES: f32 = 700.0;
/// No room is near.
const NOBODY: u32 = u32::MAX;

/// The points of a grid, each with the room it is nearest to.
pub(super) struct Nearest<'a> {
    places: &'a [Place],
    left: f32,
    top: f32,
    step: f32,
    columns: usize,
    rows: usize,
    near: Vec<u32>,
}

/// A float that is no less than 0 as a whole number.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a cast from a float saturates, and what is below 0 becomes 0"
)]
const fn whole(value: f32) -> usize {
    value as usize
}

#[expect(clippy::cast_precision_loss, reason = "at most some 700 squares")]
const fn part(count: usize) -> f32 {
    count as f32
}

impl<'a> Nearest<'a> {
    /// Looks up the nearest of `places` on a grid whose squares are `step`
    /// wide, or wider where the map is large.
    pub(super) fn of(places: &'a [Place], step: f32) -> Self {
        let start = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        let (x0, y0, x1, y1) = places.iter().fold(start, |(x0, y0, x1, y1), &(x, y, r)| {
            let far = r + REACH;
            (
                x0.min(x - far),
                y0.min(y - far),
                x1.max(x + far),
                y1.max(y + far),
            )
        });
        if places.is_empty() {
            return Self {
                places,
                left: 0.0,
                top: 0.0,
                step,
                columns: 0,
                rows: 0,
                near: Vec::new(),
            };
        }
        let step = step.max((x1 - x0).max(y1 - y0) / MOST_SQUARES).max(1.0);
        // A point more on every side, which is near to nothing.
        let (left, top) = (x0 - step, y0 - step);
        let columns = whole((x1 - left) / step) + 3;
        let rows = whole((y1 - top) / step) + 3;
        let mut grid = Self {
            places,
            left,
            top,
            step,
            columns,
            rows,
            near: vec![NOBODY; columns * rows],
        };
        let mut distance = vec![REACH; columns * rows];
        for (at, place) in (0_u32..).zip(places) {
            let (columns, rows) = grid.around(*place);
            for row in rows {
                for column in columns.clone() {
                    let point = row * grid.columns + column;
                    let away = away(grid.point(column, row), *place);
                    if away < distance[point] {
                        distance[point] = away;
                        grid.near[point] = at;
                    }
                }
            }
        }
        grid
    }

    /// The squares that hold anything within reach of `place`.
    fn around(&self, (x, y, r): Place) -> (std::ops::Range<usize>, std::ops::Range<usize>) {
        let far = r + REACH + self.step;
        let range = |middle: f32, start: f32, count: usize| {
            let from = whole((middle - far - start) / self.step);
            let to = whole((middle + far - start) / self.step) + 1;
            from..to.min(count - 1)
        };
        (
            range(x, self.left, self.columns),
            range(y, self.top, self.rows),
        )
    }

    fn point(&self, column: usize, row: usize) -> (f32, f32) {
        (
            self.left + part(column) * self.step,
            self.top + part(row) * self.step,
        )
    }

    /// The border of the region of those places that `inside` names.
    pub(super) fn region(&self, inside: &[bool]) -> Vec<Ring> {
        let is_in = |near: u32| {
            usize::try_from(near)
                .ok()
                .and_then(|at| inside.get(at))
                .copied()
                .unwrap_or(false)
        };
        // Each side of a square that the border crosses, with the next one:
        // the inside lies to the right of the way.
        let mut next: HashMap<usize, usize> = HashMap::new();
        for (place, _) in self
            .places
            .iter()
            .zip(inside)
            .filter(|(_, inside)| **inside)
        {
            let (columns, rows) = self.around(*place);
            for row in rows {
                for column in columns.clone() {
                    let at = row * self.columns + column;
                    let below = at + self.columns;
                    let [a, b, c, d] =
                        [at, at + 1, below + 1, below].map(|point| is_in(self.near[point]));
                    if a == b && b == c && c == d {
                        continue;
                    }
                    // The sides: above, to the right, below, to the left.
                    let (up, right, down, left) = (at * 2, (at + 1) * 2 + 1, below * 2, at * 2 + 1);
                    let mut go = |from, to| {
                        next.insert(from, to);
                    };
                    match (a, b, c, d) {
                        (true, false, false, false) => go(up, left),
                        (false, true, false, false) => go(right, up),
                        (false, false, true, false) => go(down, right),
                        (false, false, false, true) => go(left, down),
                        (true, true, false, false) => go(right, left),
                        (false, true, true, false) => go(down, up),
                        (false, false, true, true) => go(left, right),
                        (true, false, false, true) => go(up, down),
                        (false, true, true, true) => go(left, up),
                        (true, false, true, true) => go(up, right),
                        (true, true, false, true) => go(right, down),
                        (true, true, true, false) => go(down, left),
                        // Two corners across from each other don't touch.
                        (true, false, true, false) => {
                            go(up, left);
                            go(down, right);
                        }
                        (false, true, false, true) => {
                            go(right, up);
                            go(left, down);
                        }
                        (true, true, true, true) | (false, false, false, false) => {}
                    }
                }
            }
        }
        let mut starts: Vec<usize> = next.keys().copied().collect();
        starts.sort_unstable();
        let mut rings = Vec::new();
        for start in starts {
            let mut ring = Vec::new();
            let mut side = start;
            while let Some(to) = next.remove(&side) {
                ring.push(self.crossing(side, &is_in));
                side = to;
            }
            if ring.len() > 2 {
                rings.push(rounded(&ring));
            }
        }
        rings
    }

    /// Where the border crosses a side of a square.
    fn crossing(&self, side: usize, is_in: &impl Fn(u32) -> bool) -> (f32, f32) {
        let (one, upright) = (side / 2, side % 2 == 1);
        let other = one + if upright { self.columns } else { 1 };
        let (one, other) = if is_in(self.near[one]) {
            (one, other)
        } else {
            (other, one)
        };
        let point = |at: usize| self.point(at % self.columns, at / self.columns);
        let (from, to) = (point(one), point(other));
        let place = |near: u32| self.places.get(usize::try_from(near).ok()?).copied();
        let Some(mine) = place(self.near[one]) else {
            return from;
        };
        let theirs = place(self.near[other]);
        // How far a point is inside.
        let depth = |at: (f32, f32)| {
            let near = away(at, mine);
            let edge = REACH - near;
            theirs.map_or(edge, |theirs| {
                edge.min((away(at, theirs) - near) / 2.0 - GAP)
            })
        };
        let (inner, outer) = (depth(from), depth(to));
        let part = if inner - outer > 1e-3 {
            (inner / (inner - outer)).clamp(0.02, 0.98)
        } else {
            0.5
        };
        (
            from.0 + (to.0 - from.0) * part,
            from.1 + (to.1 - from.1) * part,
        )
    }
}

/// How far `at` is from the edge of `place`; less than 0 within it.
fn away(at: (f32, f32), place: Place) -> f32 {
    (at.0 - place.0).hypot(at.1 - place.1) - place.2
}

/// Times a border is evened out, each by less than half a square.
const EVENINGS: usize = 4;

/// The line evened out, and then with its corners cut (Chaikin's way).
fn rounded(ring: &[(f32, f32)]) -> Ring {
    let mut even = ring.to_vec();
    let mut before = Vec::with_capacity(ring.len());
    for _ in 0..EVENINGS {
        before.clone_from(&even);
        for (at, point) in even.iter_mut().enumerate() {
            let last = before[(at + before.len() - 1) % before.len()];
            let next = before[(at + 1) % before.len()];
            point.0 = point.0 / 2.0 + (last.0 + next.0) / 4.0;
            point.1 = point.1 / 2.0 + (last.1 + next.1) / 4.0;
        }
    }
    let mut cut = Vec::with_capacity(even.len() * 2);
    for (at, a) in even.iter().enumerate() {
        let b = even[(at + 1) % even.len()];
        cut.push((a.0 * 0.75 + b.0 * 0.25, a.1 * 0.75 + b.1 * 0.25));
        cut.push((a.0 * 0.25 + b.0 * 0.75, a.1 * 0.25 + b.1 * 0.75));
    }
    cut
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether `at` lies in the region that `rings` enclose.
    fn holds(rings: &[Ring], at: (f32, f32)) -> bool {
        let mut inside = false;
        for ring in rings {
            for (i, a) in ring.iter().enumerate() {
                let b = ring[(i + 1) % ring.len()];
                if (a.1 > at.1) != (b.1 > at.1)
                    && at.0 < (b.0 - a.0) * (at.1 - a.1) / (b.1 - a.1) + a.0
                {
                    inside = !inside;
                }
            }
        }
        inside
    }

    /// A repeatable crowd of rooms that stand apart from each other.
    fn crowd() -> Vec<Place> {
        let mut places: Vec<Place> = Vec::new();
        let mut state = 0x9E37_79B9_u32;
        let mut next = |most: u16| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            f32::from(u16::try_from(state >> 16).expect("16 bits") % most)
        };
        while places.len() < 60 {
            let (x, y, r) = (next(700) - 350.0, next(500) - 250.0, 9.0 + next(14));
            let free = |&(ox, oy, or): &Place| (x - ox).hypot(y - oy) > r + or + 5.0;
            if places.iter().all(free) {
                places.push((x, y, r));
            }
        }
        places
    }

    /// A region holds the whole of each of its rooms and nothing of another,
    /// and two regions have in common only what is nearest to a room of both.
    #[test]
    fn regions_overlap_at_shared_rooms_alone() {
        let places = crowd();
        let nearest = Nearest::of(&places, 8.0);
        let spaces: Vec<Vec<bool>> = (0..5)
            .map(|space| (0..places.len()).map(|at| (at + space) % 5 < 2).collect())
            .collect();
        let regions: Vec<_> = spaces.iter().map(|s| nearest.region(s)).collect();
        for (inside, rings) in spaces.iter().zip(&regions) {
            for (place, inside) in places.iter().zip(inside) {
                for turn in 0_u8..8 {
                    let angle = f32::from(turn) * std::f32::consts::FRAC_PI_4;
                    let edge = (
                        place.0 + angle.cos() * place.2 * 0.95,
                        place.1 + angle.sin() * place.2 * 0.95,
                    );
                    assert_eq!(holds(rings, edge), *inside, "{place:?} at {edge:?}");
                }
            }
        }
        for row in -30_i16..30 {
            for column in -45_i16..45 {
                let at = (f32::from(column) * 9.0, f32::from(row) * 9.0);
                let mut by_distance: Vec<_> = (0..places.len())
                    .map(|room| (away(at, places[room]), room))
                    .collect();
                by_distance.sort_by(|a, b| a.0.total_cmp(&b.0));
                // Near a border the corners of the grid decide.
                if by_distance[1].0 - by_distance[0].0 < 12.0 {
                    continue;
                }
                let (away, room) = by_distance[0];
                if (away - REACH).abs() < 8.0 {
                    continue;
                }
                for (inside, rings) in spaces.iter().zip(&regions) {
                    assert_eq!(holds(rings, at), inside[room] && away < REACH, "{at:?}");
                }
            }
        }
    }

    /// Rooms far from each other are regions of their own, and a space
    /// without rooms has none.
    #[test]
    fn a_room_far_away_is_a_ring_of_its_own() {
        let places = [(0.0, 0.0, 10.0), (40.0, 0.0, 10.0), (900.0, 0.0, 10.0)];
        let nearest = Nearest::of(&places, 8.0);
        assert_eq!(nearest.region(&[true, true, true]).len(), 2);
        assert_eq!(nearest.region(&[true, true, false]).len(), 1);
        assert_eq!(nearest.region(&[false, false, false]).len(), 0);
        assert_eq!(Nearest::of(&[], 8.0).region(&[]).len(), 0);
    }

    /// A room that isn't in the space makes a hole in it.
    #[test]
    fn another_room_in_the_middle_is_left_out() {
        let mut places = vec![(0.0, 0.0, 8.0)];
        for turn in 0_u8..8 {
            let angle = f32::from(turn) * std::f32::consts::FRAC_PI_4;
            places.push((angle.cos() * 55.0, angle.sin() * 55.0, 10.0));
        }
        let inside: Vec<bool> = (0..9).map(|at| at > 0).collect();
        let rings = Nearest::of(&places, 6.0).region(&inside);
        assert_eq!(rings.len(), 2);
        assert!(!holds(&rings, (0.0, 0.0)));
        assert!(holds(&rings, (55.0, 0.0)));
    }
}
