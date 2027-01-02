// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! One step of the network map's layout, over plain arrays: what a round on a
//! background thread computes ([D1280](../../../../../docs/architecture.md#decision-records)).
//!
//! The step is d3-force's, in its order: repulsion by Barnes–Hut, springs on
//! where the nodes will be, damping. Three things make it quick on a map of
//! 20,000 nodes and 150,000 lines:
//!
//! - **The tree lies in the order it is walked.** Nodes are sorted along a
//!   Z-order curve, so every cell is a run of them, and each cell knows where
//!   the walk goes on if it is not opened. No stack, and no cell that is empty.
//!   A leaf holds several nodes, which are looked at one by one.
//! - **A spring moves its lighter end.** A line is shared between its ends by
//!   how many lines each has (d3-force's bias). Halved instead, a room of a
//!   thousand people was pulled a thousand times at once and shook at the
//!   highest speed until the map had cooled.
//! - **Overlaps are looked for on a grid as fine as most nodes**, each pair
//!   once, by the larger of the two.

use super::{COORD_BOUND, ForceConfig, sanitize_coord};

/// Levels of the tree: each takes two bits of a node's place on the curve, so
/// nodes in one place end in one leaf.
const LEVELS: u32 = 16;
/// Nodes a cell may hold without being divided.
const LEAF: usize = 8;
/// Barnes–Hut: a cell is taken as one body where it is narrower than this
/// part of its distance.
const THETA: f32 = 0.9;
/// Distance beyond which a cell taken as one body repels nothing.
const FAR: f32 = 1800.0;
/// Squared distance below which repulsion grows no more.
const NEAR_SQUARED: f32 = 25.0;
/// What is left of a node's speed after a step.
const KEEP: f32 = 0.58;
/// The most a node moves in a step, along each axis.
const MAX_SPEED: f32 = 80.0;
/// How much of an overlap a step undoes at each of its two ends.
const PART: f32 = 0.42;

/// A spring between two nodes.
#[derive(Clone, Copy, Debug)]
pub(super) struct Spring {
    pub(super) source: u32,
    pub(super) target: u32,
    pub(super) distance: f32,
    pub(super) strength: f32,
    /// The part of the pull that moves `target`; the rest moves `source`.
    pub(super) share: f32,
}

/// A square of the plane and the nodes in it, taken as one body.
#[derive(Clone, Copy, Debug, Default)]
struct Cell {
    x: f32,
    y: f32,
    charge: f32,
    width_squared: f32,
    /// A leaf's nodes, as places on the curve; none for a divided cell.
    first: u32,
    count: u32,
    /// The cell after this one and everything in it.
    next: u32,
}

/// Every node's place, speed and weight, and the memory a step works in, kept
/// from one step to the next.
#[derive(Default)]
pub(super) struct Layout {
    pub(super) x: Vec<f32>,
    pub(super) y: Vec<f32>,
    vx: Vec<f32>,
    vy: Vec<f32>,
    radius: Vec<f32>,
    charge: Vec<f32>,
    /// Where the user holds a node.
    held: Vec<Option<(f32, f32)>>,
    springs: Vec<Spring>,

    /// Each node's place on the curve, above its index.
    curve: Vec<u64>,
    curve_x: Vec<f32>,
    curve_y: Vec<f32>,
    curve_charge: Vec<f32>,
    cells: Vec<Cell>,
    /// Per square of the grid, where its nodes end in `grid_nodes`.
    grid_ends: Vec<u32>,
    grid_nodes: Vec<u32>,
}

/// Puts a zero bit before each of the low 16 bits.
const fn spread(value: u32) -> u32 {
    let mut bits = value & 0xFFFF;
    bits = (bits | (bits << 8)) & 0x00FF_00FF;
    bits = (bits | (bits << 4)) & 0x0F0F_0F0F;
    bits = (bits | (bits << 2)) & 0x3333_3333;
    (bits | (bits << 1)) & 0x5555_5555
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

/// An index of a node, a cell or a square: far below `u32::MAX`, as the map
/// shows at most 20,000 people.
fn short(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(u32::MAX)
}

const fn long(index: u32) -> usize {
    index as usize
}

/// The smallest and largest of each axis.
fn extent(x: &[f32], y: &[f32]) -> (f32, f32, f32, f32) {
    let start = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    x.iter().zip(y).fold(start, |(x0, y0, x1, y1), (&x, &y)| {
        (x0.min(x), y0.min(y), x1.max(x), y1.max(y))
    })
}

impl Layout {
    /// Forgets the nodes and springs, and keeps the memory.
    pub(super) fn clear(&mut self) {
        for axis in [
            &mut self.x,
            &mut self.y,
            &mut self.vx,
            &mut self.vy,
            &mut self.radius,
            &mut self.charge,
        ] {
            axis.clear();
        }
        self.held.clear();
        self.springs.clear();
    }

    /// Adds a node at rest.
    pub(super) fn add(&mut self, x: f32, y: f32, radius: f32, charge: f32) {
        self.x.push(sanitize_coord(x));
        self.y.push(sanitize_coord(y));
        self.vx.push(0.0);
        self.vy.push(0.0);
        self.radius.push(radius);
        self.charge.push(charge);
        self.held.push(None);
    }

    /// Sets the springs. One that names no node is left out.
    pub(super) fn set_springs(&mut self, springs: impl Iterator<Item = Spring>) {
        let count = self.x.len();
        self.springs.clear();
        self.springs
            .extend(springs.filter(|s| long(s.source) < count && long(s.target) < count));
    }

    /// Holds node `index` at a place, or lets it go.
    pub(super) fn hold(&mut self, index: usize, place: Option<(f32, f32)>) {
        let place = place.map(|(x, y)| (sanitize_coord(x), sanitize_coord(y)));
        if let Some(held) = self.held.get_mut(index) {
            *held = place;
        }
        if let Some((x, y)) = place
            && index < self.x.len()
        {
            self.x[index] = x;
            self.y[index] = y;
        }
    }

    /// Sets how large node `index` is.
    pub(super) fn set_radius(&mut self, index: usize, radius: f32) {
        if let Some(slot) = self.radius.get_mut(index) {
            *slot = radius;
        }
    }

    /// Moves every node by one step at temperature `alpha`, and returns how
    /// far the node went that went furthest.
    pub(super) fn step(&mut self, forces: ForceConfig, alpha: f32) -> f32 {
        if self.x.is_empty() {
            return 0.0;
        }
        self.repel(alpha * forces.repel_strength);
        self.pull_in(alpha * forces.center_strength);
        self.stretch(alpha * forces.link_strength, forces.link_distance);
        self.separate(forces.collide_padding);
        self.advance()
    }

    fn repel(&mut self, strength: f32) {
        self.grow_tree();
        for place in 0..self.curve.len() {
            let (fx, fy) = self.repulsion_at(place);
            let node = (self.curve[place] & 0xFFFF_FFFF) as usize;
            self.vx[node] += fx * strength;
            self.vy[node] += fy * strength;
        }
    }

    /// Holds what no line ties to the rest in view.
    fn pull_in(&mut self, strength: f32) {
        for node in 0..self.x.len() {
            self.vx[node] -= self.x[node] * strength;
            self.vy[node] -= self.y[node] * strength;
        }
    }

    fn grow_tree(&mut self) {
        let (x0, y0, x1, y1) = extent(&self.x, &self.y);
        let width = (x1 - x0).max(y1 - y0).max(1.0);
        let scale = 65_535.0 / width;
        self.curve.clear();
        self.curve
            .extend(self.x.iter().zip(&self.y).enumerate().map(|(i, (x, y))| {
                let column = spread(short(whole((x - x0) * scale)));
                let row = spread(short(whole((y - y0) * scale)));
                u64::from(column | (row << 1)) << 32 | i as u64
            }));
        self.curve.sort_unstable();
        self.curve_x.clear();
        self.curve_y.clear();
        self.curve_charge.clear();
        for &key in &self.curve {
            let node = (key & 0xFFFF_FFFF) as usize;
            self.curve_x.push(self.x[node]);
            self.curve_y.push(self.y[node]);
            self.curve_charge.push(self.charge[node]);
        }
        self.cells.clear();
        self.grow_cell(0, self.curve.len(), 0, width);
    }

    /// Adds the cell of the nodes from `from` to `to` on the curve, and what
    /// is in it. Goes at most [`LEVELS`] deep.
    fn grow_cell(&mut self, from: usize, to: usize, level: u32, width: f32) {
        let at = self.cells.len();
        self.cells.push(Cell::default());
        let (mut charge, mut x, mut y) = (0.0_f32, 0.0_f32, 0.0_f32);
        let leaf = to - from <= LEAF || level >= LEVELS;
        if leaf {
            for place in from..to {
                let body = self.curve_charge[place];
                charge += body;
                x += body * self.curve_x[place];
                y += body * self.curve_y[place];
            }
        } else {
            let shift = 32 + 2 * (LEVELS - 1 - level);
            let mut start = from;
            for quarter in 0..4_u64 {
                let end = if quarter == 3 {
                    to
                } else {
                    start
                        + self.curve[start..to].partition_point(|key| (key >> shift) & 3 <= quarter)
                };
                if end > start {
                    let child = self.cells.len();
                    self.grow_cell(start, end, level + 1, width * 0.5);
                    let child = self.cells[child];
                    charge += child.charge;
                    x += child.charge * child.x;
                    y += child.charge * child.y;
                }
                start = end;
            }
        }
        // Without any charge the middle is nowhere, and it repels nothing.
        let (x, y) = if charge.abs() > 1e-6 {
            (x / charge, y / charge)
        } else {
            (self.curve_x[from], self.curve_y[from])
        };
        self.cells[at] = Cell {
            x,
            y,
            charge,
            width_squared: width * width,
            first: short(from),
            count: if leaf { short(to - from) } else { 0 },
            next: short(self.cells.len()),
        };
    }

    /// What pushes the node at `place` on the curve, at strength 1.
    fn repulsion_at(&self, place: usize) -> (f32, f32) {
        let (x, y) = (self.curve_x[place], self.curve_y[place]);
        let (mut fx, mut fy) = (0.0_f32, 0.0_f32);
        let mut at = 0;
        while let Some(cell) = self.cells.get(at) {
            let (dx, dy) = (cell.x - x, cell.y - y);
            let squared = dx * dx + dy * dy;
            if cell.width_squared < THETA * THETA * squared {
                if squared < FAR * FAR {
                    let weight = cell.charge / squared.max(NEAR_SQUARED);
                    fx += dx * weight;
                    fy += dy * weight;
                }
                at = long(cell.next);
            } else if cell.count > 0 {
                let run = long(cell.first)..long(cell.first + cell.count);
                let bodies = self.curve_x[run.clone()]
                    .iter()
                    .zip(&self.curve_y[run.clone()])
                    .zip(&self.curve_charge[run]);
                // The node itself is among them, at distance 0 and so without
                // a push.
                for ((&bx, &by), &charge) in bodies {
                    let (dx, dy) = (bx - x, by - y);
                    let weight = charge / (dx * dx + dy * dy).max(NEAR_SQUARED);
                    fx += dx * weight;
                    fy += dy * weight;
                }
                at = long(cell.next);
            } else {
                at += 1;
            }
        }
        (fx, fy)
    }

    fn stretch(&mut self, strength: f32, lengths: f32) {
        for spring in &self.springs {
            let (s, t) = (long(spring.source), long(spring.target));
            let dx = self.x[t] + self.vx[t] - self.x[s] - self.vx[s];
            let dy = self.y[t] + self.vy[t] - self.y[s] - self.vy[s];
            let length = (dx * dx + dy * dy).sqrt().max(1.0);
            let pull = (length - spring.distance * lengths) / length * strength * spring.strength;
            let (dx, dy) = (dx * pull, dy * pull);
            self.vx[t] -= dx * spring.share;
            self.vy[t] -= dy * spring.share;
            self.vx[s] += dx * (1.0 - spring.share);
            self.vy[s] += dy * (1.0 - spring.share);
        }
    }

    /// Parts the nodes that still lie over each other after the steps of a
    /// round, `tries` times at most: a step undoes only a part of an overlap,
    /// and what pulls two nodes together can undo that part again.
    pub(super) fn lay_bare(&mut self, tries: u32) {
        for _ in 0..tries {
            if self.separate(1.0) < 1.0 {
                break;
            }
        }
    }

    /// Pushes nodes apart that are nearer than `padding` to each other, and
    /// says how deep the deepest lay.
    fn separate(&mut self, padding: f32) -> f32 {
        let count = self.x.len();
        let mut deepest = 0.0_f32;
        if count < 2 {
            return deepest;
        }
        #[expect(clippy::cast_precision_loss, reason = "a mean of some thousand radii")]
        let mean = self.radius.iter().sum::<f32>() / count as f32;
        let (x0, y0, x1, y1) = extent(&self.x, &self.y);
        let mut square = ((mean * 2.0 + padding) * 1.5).max(4.0);
        let sides = |square: f32| (whole((x1 - x0) / square) + 1, whole((y1 - y0) / square) + 1);
        let (mut columns, mut rows) = sides(square);
        // A few nodes far apart need no fine grid.
        while columns * rows > count * 4 + 1024 {
            square *= 2.0;
            (columns, rows) = sides(square);
        }
        let column = |x: f32| whole((x - x0) / square).min(columns - 1);
        let row = |y: f32| whole((y - y0) / square).min(rows - 1);

        self.grid_ends.clear();
        self.grid_ends.resize(columns * rows, 0);
        for (&x, &y) in self.x.iter().zip(&self.y) {
            self.grid_ends[row(y) * columns + column(x)] += 1;
        }
        let mut total = 0;
        for end in &mut self.grid_ends {
            let here = *end;
            *end = total;
            total += here;
        }
        self.grid_nodes.clear();
        self.grid_nodes.resize(count, 0);
        for (node, (&x, &y)) in self.x.iter().zip(&self.y).enumerate() {
            let end = &mut self.grid_ends[row(y) * columns + column(x)];
            self.grid_nodes[long(*end)] = short(node);
            *end += 1;
        }

        for node in 0..count {
            let (x, y, radius) = (self.x[node], self.y[node], self.radius[node]);
            let reach = radius * 2.0 + padding;
            let (left, right) = (column(x - reach), column(x + reach));
            for line in row(y - reach)..=row(y + reach) {
                let start = (line * columns + left)
                    .checked_sub(1)
                    .map_or(0, |before| long(self.grid_ends[before]));
                for place in start..long(self.grid_ends[line * columns + right]) {
                    let other = long(self.grid_nodes[place]);
                    let its = self.radius[other];
                    if its > radius || (its >= radius && other <= node) {
                        continue;
                    }
                    deepest = deepest.max(self.part(node, other, radius + its + padding));
                }
            }
        }
        deepest
    }

    /// Moves two nodes towards being `apart` from each other, and says how
    /// much they lacked.
    fn part(&mut self, one: usize, other: usize, apart: f32) -> f32 {
        let mut dx = self.x[other] - self.x[one];
        let mut dy = self.y[other] - self.y[one];
        let squared = dx * dx + dy * dy;
        if squared >= apart * apart {
            return 0.0;
        }
        let mut distance = squared.sqrt();
        if distance < 0.01 {
            // In one place there is no way apart: each goes its own.
            #[expect(clippy::cast_precision_loss, reason = "any angle will do")]
            let angle = other as f32 * 2.4;
            (dx, dy, distance) = (angle.cos(), angle.sin(), 1.0);
        }
        let lacks = apart - distance;
        let push = lacks / distance.max(0.5) * PART;
        // A held node stays, and the other goes the whole way.
        let (one_moves, other_moves) = match (self.held[one], self.held[other]) {
            (None, None) => (push, push),
            (None, Some(_)) => (push * 2.0, 0.0),
            (Some(_), None) => (0.0, push * 2.0),
            (Some(_), Some(_)) => return 0.0,
        };
        self.x[one] -= dx * one_moves;
        self.y[one] -= dy * one_moves;
        self.x[other] += dx * other_moves;
        self.y[other] += dy * other_moves;
        lacks
    }

    /// Moves the nodes by their speed, damped.
    fn advance(&mut self) -> f32 {
        let mut furthest = 0.0_f32;
        for node in 0..self.x.len() {
            if let Some((x, y)) = self.held[node] {
                (self.x[node], self.y[node]) = (x, y);
                (self.vx[node], self.vy[node]) = (0.0, 0.0);
                continue;
            }
            let vx = (self.vx[node] * KEEP).clamp(-MAX_SPEED, MAX_SPEED);
            let vy = (self.vy[node] * KEEP).clamp(-MAX_SPEED, MAX_SPEED);
            (self.vx[node], self.vy[node]) = (vx, vy);
            self.x[node] = (self.x[node] + vx).clamp(-COORD_BOUND, COORD_BOUND);
            self.y[node] = (self.y[node] + vy).clamp(-COORD_BOUND, COORD_BOUND);
            furthest = furthest.max(vx.abs()).max(vy.abs());
        }
        furthest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(layout: &Layout) -> Vec<(f32, f32)> {
        layout
            .x
            .iter()
            .copied()
            .zip(layout.y.iter().copied())
            .collect()
    }

    /// A repeatable cloud of nodes.
    fn cloud(count: u32) -> Layout {
        let mut layout = Layout::default();
        let mut state = 0x9E37_79B9_u32;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            f32::from(u16::try_from(state >> 16).expect("16 bits")) / 65.536 - 500.0
        };
        for _ in 0..count {
            layout.add(next(), next(), 6.0, -65.0);
        }
        layout
    }

    /// The tree's answer stays near the sum over every pair.
    #[test]
    fn the_tree_repels_as_every_pair_would() {
        let mut layout = cloud(600);
        layout.grow_tree();
        let (mut wrong, mut whole) = (0.0_f32, 0.0_f32);
        for place in 0..600 {
            let (x, y) = (layout.curve_x[place], layout.curve_y[place]);
            let (mut fx, mut fy) = (0.0_f32, 0.0_f32);
            for other in 0..600 {
                let (dx, dy) = (layout.curve_x[other] - x, layout.curve_y[other] - y);
                let weight = layout.curve_charge[other] / (dx * dx + dy * dy).max(NEAR_SQUARED);
                fx += dx * weight;
                fy += dy * weight;
            }
            let (tx, ty) = layout.repulsion_at(place);
            wrong += (tx - fx).hypot(ty - fy);
            whole += fx.hypot(fy);
        }
        assert!(wrong < whole * 0.05, "off by {wrong} of {whole}");
    }

    /// Every node is in exactly one leaf, whatever their places.
    #[test]
    fn leaves_hold_each_node_once() {
        let mut layout = cloud(300);
        for _ in 0..40 {
            layout.add(7.0, 7.0, 6.0, -65.0);
        }
        layout.grow_tree();
        let mut held = vec![0; 340];
        for cell in &layout.cells {
            for place in cell.first..cell.first + cell.count {
                held[long(place)] += 1;
            }
        }
        assert!(held.iter().all(|times| *times == 1));
    }

    #[test]
    fn nodes_in_one_place_part() {
        let mut layout = Layout::default();
        for _ in 0..30 {
            layout.add(3.0, 3.0, 6.0, -65.0);
        }
        for _ in 0..200 {
            layout.step(ForceConfig::default(), 0.1);
        }
        let places = places(&layout);
        for (at, one) in places.iter().enumerate() {
            for other in &places[at + 1..] {
                let distance = (one.0 - other.0).hypot(one.1 - other.1);
                assert!(distance > 11.0, "{distance}");
            }
        }
    }

    /// However strongly lines pull a crowd together, nobody lies over another
    /// once it rests.
    #[test]
    fn a_crowd_pulled_together_lies_bare() {
        let mut layout = cloud(400);
        for at in 0..400 {
            layout.set_radius(at, if at % 5 == 0 { 24.0 } else { 6.0 });
        }
        layout.set_springs((1..400).map(|other| Spring {
            source: other,
            target: other % 5,
            distance: 20.0,
            strength: 1.5,
            share: 0.1,
        }));
        for _ in 0..60 {
            layout.step(ForceConfig::default(), 0.3);
        }
        layout.lay_bare(200);
        let places = places(&layout);
        for (at, one) in places.iter().enumerate() {
            for (other, two) in places.iter().enumerate().skip(at + 1) {
                let distance = (one.0 - two.0).hypot(one.1 - two.1);
                let least = layout.radius[at] + layout.radius[other];
                assert!(distance >= least - 0.01, "{at} and {other}: {distance}");
            }
        }
    }

    /// Nodes at the edge, infinite or not a number leave nothing but finite
    /// places.
    #[test]
    fn places_stay_finite() {
        let mut layout = Layout::default();
        let odd = [f32::NAN, f32::INFINITY, -COORD_BOUND, COORD_BOUND, 0.0];
        for x in odd {
            for y in odd {
                layout.add(x, y, 6.0, 0.0);
            }
        }
        layout.hold(3, Some((f32::NAN, 1.0)));
        for _ in 0..50 {
            layout.step(ForceConfig::default(), 1.0);
        }
        assert!(
            places(&layout)
                .iter()
                .all(|(x, y)| x.abs() <= COORD_BOUND && y.abs() <= COORD_BOUND)
        );
    }

    /// A room of a thousand people comes to rest instead of shaking.
    #[test]
    fn a_large_room_comes_to_rest() {
        let mut layout = cloud(1_001);
        layout.set_springs((1..=1_000).map(|person| Spring {
            source: person,
            target: 0,
            distance: 62.0,
            strength: 0.22,
            share: 1.0 / 1_001.0,
        }));
        let mut alpha = 1.0;
        let mut furthest = 0.0;
        for _ in 0..150 {
            alpha *= 0.972;
            furthest = layout.step(ForceConfig::default(), alpha);
        }
        assert!(furthest < 2.0, "still {furthest} a step");
    }

    #[test]
    fn a_held_node_stays() {
        let mut layout = cloud(50);
        layout.hold(4, Some((12.0, -9.0)));
        for _ in 0..20 {
            layout.step(ForceConfig::default(), 0.5);
        }
        assert_eq!(places(&layout)[4], (12.0, -9.0));
    }
}
