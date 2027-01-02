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
//! That takes some milliseconds on a map of hundreds of rooms, so it goes with
//! the steps of the layout, away from the interface's thread ([`Outlining`]),
//! and the lines are kept until a node moves or the zoom asks for finer ones.
//!
//! Lives in `kyubi-ui` under verification exception `EX-1` (floating-point
//! pixel geometry). Which rooms are in a space is the core's to say.

use std::collections::HashMap;
use std::sync::Arc;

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

/// Which rooms and spaces lie in the outline of which space.
#[derive(Default)]
pub(super) struct Insides {
    /// The index of each room and space among the map's nodes.
    pub(super) places: Vec<usize>,
    /// Each space with an outline, and which of `places` are in it.
    pub(super) spaces: Vec<(u64, Vec<bool>)>,
}

/// The outline of each space, in world coordinates.
pub(super) type Outlines = Vec<(u64, Vec<Ring>)>;

/// How fine outlines are made for a zoom: how long a pixel is in the world, in
/// steps of a quarter so that not every step of the zoom makes new ones.
pub(super) fn fineness(zoom: f32) -> f32 {
    let pixel = 1.0 / zoom.max(0.01);
    1.25_f32.powf((pixel.ln() / 1.25_f32.ln()).round())
}

/// Everything the outlines are made from but where the nodes are.
pub(super) struct Outlining {
    pub(super) insides: Arc<Insides>,
    /// How large each of the places is drawn.
    pub(super) radii: Vec<f32>,
    pub(super) fineness: f32,
}

impl Outlining {
    /// The outlines with each node where `place` says it is.
    pub(super) fn draw(&self, place: impl Fn(usize) -> Option<(f32, f32)>) -> Outlines {
        let places: Option<Vec<Place>> = self
            .insides
            .places
            .iter()
            .zip(&self.radii)
            .map(|(at, radius)| place(*at).map(|(x, y)| (x, y, *radius)))
            .collect();
        // Made for another graph than the nodes are of.
        let Some(places) = places else {
            return Outlines::new();
        };
        let nearest = Nearest::of(&places, (5.0 * self.fineness).clamp(7.0, 15.0));
        let spaces = self.insides.spaces.iter();
        spaces
            .map(|(space, inside)| {
                let rings = nearest.region(inside);
                let rings = rings.iter().map(|ring| thinned(ring, self.fineness * 0.15));
                (*space, rings.collect())
            })
            .collect()
    }
}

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

/// Points in a row that [`thinned`] leaves out at most.
const LEFT_OUT: usize = 12;

/// The line without the points that lie within `slack` of it: each costs the
/// painting of every frame.
fn thinned(ring: &[(f32, f32)], slack: f32) -> Ring {
    let off = |at: (f32, f32), from: (f32, f32), to: (f32, f32)| {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let length = dx.hypot(dy).max(1e-6);
        ((at.0 - from.0) * dy - (at.1 - from.1) * dx).abs() / length
    };
    let mut kept = Ring::new();
    let mut from = 0;
    while let Some(start) = ring.get(from) {
        kept.push(*start);
        let fits = |to: &usize| {
            let end = ring[to % ring.len()];
            ring[from + 1..*to]
                .iter()
                .all(|at| off(*at, *start, end) <= slack)
        };
        let furthest = (from + LEFT_OUT + 1).min(ring.len());
        from = (from + 2..=furthest)
            .take_while(fits)
            .last()
            .unwrap_or(from + 1);
    }
    if kept.len() > 2 { kept } else { ring.to_vec() }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Thinning takes points away and moves no border by more than it may.
    #[test]
    fn a_thinned_line_is_the_line() {
        let places = crowd();
        let nearest = Nearest::of(&places, 8.0);
        let inside: Vec<bool> = (0..places.len()).map(|at| at % 3 == 0).collect();
        let rings = nearest.region(&inside);
        let slack = 0.15;
        let (mut before, mut after) = (0, 0);
        for ring in &rings {
            let thin = thinned(ring, slack);
            before += ring.len();
            after += thin.len();
            for at in ring {
                let sides = (0..thin.len()).map(|i| (thin[i], thin[(i + 1) % thin.len()]));
                let near = sides.map(|(a, b)| {
                    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                    let along = ((at.0 - a.0) * dx + (at.1 - a.1) * dy) / dx.mul_add(dx, dy * dy);
                    let along = along.clamp(0.0, 1.0);
                    (at.0 - a.0 - dx * along).hypot(at.1 - a.1 - dy * along)
                });
                let near = near.fold(f32::MAX, f32::min);
                assert!(near <= slack + 0.01, "{near} away");
            }
        }
        assert!(
            after * 3 < before * 2,
            "{after} of {before} points are left"
        );
    }

    #[test]
    fn a_small_step_of_the_zoom_keeps_the_outlines() {
        assert_eq!(fineness(1.0).to_bits(), fineness(1.05).to_bits());
        assert!(fineness(1.0) > fineness(1.5));
    }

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
