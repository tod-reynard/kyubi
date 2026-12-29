// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! 2D Barnes–Hut velocity Verlet force simulation, camera transform,
//! curved-arc geometry and convex-hull helper for the profile network map
//! ([D1070](../../../../docs/architecture.md#decision-records);
//! [plans/network-map.md](../../../../docs/plans/network-map.md)).
//!
//! Lives in `kyubi-ui` under verification exception `EX-1` (floating-point
//! pixel geometry, [verification.md](../../../../docs/verification.md#where-verification-stops)),
//! with bounded model checks (`#[cfg(kani)]`) on quadtree insertion,
//! coordinate sanitization, camera clamping and Bezier curve evaluation
//! (D109). Zero third-party physics crates (D842).

use std::collections::{HashMap, HashSet};

use kyubi_core::network_map::{
    GraphNode, NetworkGraph, NodeKind, NodeRef, SizeMode, SpaceEdgeKind,
};

/// Minimum allowed camera zoom.
pub(super) const ZOOM_MIN: f32 = 0.12;
/// Maximum allowed camera zoom.
pub(super) const ZOOM_MAX: f32 = 3.5;
/// Coordinate bound keeping simulated positions finite and well-behaved.
const COORD_BOUND: f32 = 6000.0;
/// Maximum Barnes–Hut quadtree depth so coincident points always terminate.
const MAX_QUAD_DEPTH: u8 = 20;
/// Barnes–Hut opening angle threshold.
const THETA: f32 = 0.9;
/// Cutoff beyond which many-body repulsion is ignored.
const CHARGE_DISTANCE_MAX: f32 = 1800.0;
/// Minimum alpha before the simulation goes to sleep.
const ALPHA_MIN: f32 = 0.002;
/// Exponential cooling per simulation tick.
const ALPHA_DECAY: f32 = 0.028;
/// Per-tick velocity damping (`v *= 1 - VELOCITY_DECAY`).
const VELOCITY_DECAY: f32 = 0.42;
/// Maximum live message comets kept simultaneously.
pub(super) const MAX_PULSES: usize = 32;

/// User-tunable 2D force-directed physics parameters (d3-force / Obsidian style).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ForceConfig {
    /// Centering pull toward the origin (`0.0..=0.25`).
    pub(super) center_strength: f32,
    /// Many-body repulsion multiplier (`0.1..=3.0`).
    pub(super) repel_strength: f32,
    /// Spring attraction multiplier (`0.1..=3.0`).
    pub(super) link_strength: f32,
    /// Spring rest-length multiplier (`0.3..=2.5`).
    pub(super) link_distance: f32,
    /// Extra collision separation padding in world units (`0.0..=24.0`).
    pub(super) collide_padding: f32,
}

impl Default for ForceConfig {
    fn default() -> Self {
        Self {
            center_strength: 0.032,
            repel_strength: 1.0,
            link_strength: 1.0,
            link_distance: 1.0,
            collide_padding: 5.0,
        }
    }
}

impl ForceConfig {
    #[must_use]
    pub(super) fn sanitized(self) -> Self {
        let clamp_or = |v: f32, lo: f32, hi: f32, fallback: f32| {
            if v.is_finite() {
                v.clamp(lo, hi)
            } else {
                fallback
            }
        };
        let d = Self::default();
        Self {
            center_strength: clamp_or(self.center_strength, 0.0, 0.20, d.center_strength),
            repel_strength: clamp_or(self.repel_strength, 0.2, 3.0, d.repel_strength),
            link_strength: clamp_or(self.link_strength, 0.2, 3.0, d.link_strength),
            link_distance: clamp_or(self.link_distance, 0.4, 2.4, d.link_distance),
            collide_padding: clamp_or(self.collide_padding, 0.0, 20.0, d.collide_padding),
        }
    }
}

/// Clamp a float to finite range `[-COORD_BOUND, COORD_BOUND]`, turning NaN
/// or infinity into `0.0`.
#[must_use]
pub(super) fn sanitize_coord(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(-COORD_BOUND, COORD_BOUND)
    } else {
        0.0
    }
}

/// Visual radius in world units for one node under `size_mode`.
#[must_use]
pub(super) fn node_radius(node: &GraphNode, size_mode: SizeMode) -> f32 {
    match node.kind {
        NodeKind::Space => 17.5,
        NodeKind::Account => 14.0,
        NodeKind::Person => 5.5,
        NodeKind::Room => {
            let mem = f32::from(node.member_score) / 1000.0;
            let act = f32::from(node.activity_score) / 1000.0;
            match size_mode {
                SizeMode::Dual | SizeMode::Members => 9.5 + mem * 14.5,
                SizeMode::Activity => 9.5 + act * 14.5,
            }
        }
    }
}

/// Inner thermal core fill ratio (`0.26..=0.92`) and glow intensity (`0.0..=1.0`)
/// for a `Room` node under `size_mode`.
#[must_use]
pub(super) fn room_core_metrics(node: &GraphNode, size_mode: SizeMode) -> (f32, f32) {
    let act = (f32::from(node.activity_score) / 1000.0).clamp(0.0, 1.0);
    match size_mode {
        SizeMode::Dual => (0.26 + act * 0.66, act),
        SizeMode::Members => (0.58, 0.0),
        SizeMode::Activity => (0.84, act),
    }
}

/// One simulated particle in 2D world coordinates.
#[derive(Clone, Debug)]
pub(super) struct SimNode {
    /// Opaque `(kind, id)` key matching `GraphNode`.
    pub(super) key: NodeRef,
    /// Current world x.
    pub(super) x: f32,
    /// Current world y.
    pub(super) y: f32,
    /// Velocity x.
    pub(super) vx: f32,
    /// Velocity y.
    pub(super) vy: f32,
    /// Pinned x, if pinned by the user.
    pub(super) fx: Option<f32>,
    /// Pinned y, if pinned by the user.
    pub(super) fy: Option<f32>,
    /// Collision & drawing radius in world units.
    pub(super) radius: f32,
    /// Many-body charge (negative repels).
    pub(super) charge: f32,
}

/// One spring edge connecting two indices in `Simulation::nodes`.
#[derive(Clone, Copy, Debug)]
pub(super) struct SimEdge {
    pub(super) source: usize,
    pub(super) target: usize,
    pub(super) distance: f32,
    pub(super) strength: f32,
}

/// 2D pan/zoom camera mapping world coordinates `(wx, wy)` to screen
/// coordinates `(wx * zoom + tx, wy * zoom + ty)`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Camera {
    pub(super) tx: f32,
    pub(super) ty: f32,
    pub(super) zoom: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            tx: 0.0,
            ty: 0.0,
            zoom: 1.0,
        }
    }
}

impl Camera {
    /// Converts world coordinates to canvas-local screen pixels.
    #[must_use]
    pub(super) fn world_to_screen(self, wx: f32, wy: f32) -> (f32, f32) {
        (wx * self.zoom + self.tx, wy * self.zoom + self.ty)
    }

    /// Converts canvas-local screen pixels to world coordinates.
    #[must_use]
    pub(super) fn screen_to_world(self, sx: f32, sy: f32) -> (f32, f32) {
        let z = self.zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        ((sx - self.tx) / z, (sy - self.ty) / z)
    }

    /// Zooms by multiplicative `factor` anchored at canvas-local `(sx, sy)`.
    pub(super) fn zoom_around(&mut self, sx: f32, sy: f32, factor: f32) {
        if !factor.is_finite() || factor <= 0.0 || !sx.is_finite() || !sy.is_finite() {
            return;
        }
        let prev = self.zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        let next = (prev * factor).clamp(ZOOM_MIN, ZOOM_MAX);
        let ratio = next / prev;
        self.tx = sanitize_coord(sx - (sx - self.tx) * ratio);
        self.ty = sanitize_coord(sy - (sy - self.ty) * ratio);
        self.zoom = next;
    }

    /// Integer zoom percentage for HUD readout and snapshots.
    #[must_use]
    pub(super) fn zoom_pct(self) -> u32 {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "zoom is clamped to 0.25..=3.5 so zoom * 100 fits in 25..=350"
        )]
        let pct = (self.zoom.clamp(ZOOM_MIN, ZOOM_MAX) * 100.0).round() as u32;
        pct
    }
}

/// One live message comet travelling from sender to room along an edge.
#[derive(Clone, Copy, Debug)]
pub(super) struct Pulse {
    pub(super) from: NodeRef,
    pub(super) to: NodeRef,
    pub(super) t: f32,
    pub(super) speed: f32,
    pub(super) colour_seed: u64,
}

/// One brief arrival ripple expanding around a room node.
#[derive(Clone, Copy, Debug)]
pub(super) struct Ripple {
    pub(super) room: NodeRef,
    pub(super) age: f32,
    pub(super) colour_seed: u64,
}

/// Flat arena cell of the Barnes–Hut quadtree.
#[derive(Clone, Copy, Debug)]
struct QuadCell {
    cx: f32,
    cy: f32,
    half: f32,
    mass: f32,
    com_x: f32,
    com_y: f32,
    /// `None` if empty or subdivided; `Some(body)` if a leaf holding one body
    /// (or coincident bodies at `MAX_QUAD_DEPTH`).
    body: Option<(f32, f32, f32)>,
    /// Indices of the 4 child cells (NW, NE, SW, SE) when subdivided.
    children: [usize; 4],
    subdivided: bool,
}

impl QuadCell {
    fn empty(cx: f32, cy: f32, half: f32) -> Self {
        Self {
            cx,
            cy,
            half,
            mass: 0.0,
            com_x: 0.0,
            com_y: 0.0,
            body: None,
            children: [0; 4],
            subdivided: false,
        }
    }

    fn quadrant(&self, x: f32, y: f32) -> usize {
        let east = usize::from(x >= self.cx);
        let south = usize::from(y >= self.cy);
        (south << 1) | east
    }
}

struct QuadTree {
    cells: Vec<QuadCell>,
}

impl QuadTree {
    #[cfg(kani)]
    fn build(nodes: &[SimNode]) -> Self {
        let mut cells = Vec::new();
        Self::build_into(nodes, &mut cells);
        Self { cells }
    }

    fn build_into(nodes: &[SimNode], cells: &mut Vec<QuadCell>) {
        cells.clear();
        if nodes.is_empty() {
            return;
        }
        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for n in nodes {
            min_x = min_x.min(n.x);
            max_x = max_x.max(n.x);
            min_y = min_y.min(n.y);
            max_y = max_y.max(n.y);
        }
        let cx = f32::midpoint(min_x, max_x);
        let cy = f32::midpoint(min_y, max_y);
        let half = (0.5 * (max_x - min_x).max(max_y - min_y)).max(16.0) + 1.0;

        let target_cap = nodes.len().saturating_mul(2).max(16);
        if cells.capacity() < target_cap {
            cells.reserve(target_cap - cells.len());
        }
        let mut tree = Self {
            cells: std::mem::take(cells),
        };
        tree.cells.push(QuadCell::empty(cx, cy, half));
        for n in nodes {
            tree.insert(0, n.x, n.y, n.charge, 0);
        }
        tree.finalize_mass();
        *cells = tree.cells;
    }

    fn insert(&mut self, cell_idx: usize, x: f32, y: f32, charge: f32, depth: u8) {
        let cell = self.cells[cell_idx];
        if !cell.subdivided && cell.body.is_none() {
            self.cells[cell_idx].body = Some((x, y, charge));
            self.cells[cell_idx].mass = charge;
            self.cells[cell_idx].com_x = x * charge;
            self.cells[cell_idx].com_y = y * charge;
            return;
        }
        if depth >= MAX_QUAD_DEPTH {
            // Coincident or near-coincident points at max depth: aggregate
            // into this leaf directly so recursion always terminates.
            self.cells[cell_idx].mass += charge;
            self.cells[cell_idx].com_x += x * charge;
            self.cells[cell_idx].com_y += y * charge;
            return;
        }
        if !self.cells[cell_idx].subdivided {
            let existing = self.cells[cell_idx].body.take();
            let qhalf = (cell.half * 0.5).max(1e-4);
            let base = self.cells.len();
            self.cells
                .push(QuadCell::empty(cell.cx - qhalf, cell.cy - qhalf, qhalf));
            self.cells
                .push(QuadCell::empty(cell.cx + qhalf, cell.cy - qhalf, qhalf));
            self.cells
                .push(QuadCell::empty(cell.cx - qhalf, cell.cy + qhalf, qhalf));
            self.cells
                .push(QuadCell::empty(cell.cx + qhalf, cell.cy + qhalf, qhalf));
            self.cells[cell_idx].children = [base, base + 1, base + 2, base + 3];
            self.cells[cell_idx].subdivided = true;
            self.cells[cell_idx].mass = 0.0;
            self.cells[cell_idx].com_x = 0.0;
            self.cells[cell_idx].com_y = 0.0;
            if let Some((ex, ey, ec)) = existing {
                let q = self.cells[cell_idx].quadrant(ex, ey);
                let child = self.cells[cell_idx].children[q];
                self.insert(child, ex, ey, ec, depth + 1);
                self.cells[cell_idx].mass += ec;
                self.cells[cell_idx].com_x += ex * ec;
                self.cells[cell_idx].com_y += ey * ec;
            }
        }
        let q = self.cells[cell_idx].quadrant(x, y);
        let child = self.cells[cell_idx].children[q];
        self.insert(child, x, y, charge, depth + 1);
        self.cells[cell_idx].mass += charge;
        self.cells[cell_idx].com_x += x * charge;
        self.cells[cell_idx].com_y += y * charge;
    }

    fn finalize_mass(&mut self) {
        for cell in &mut self.cells {
            if cell.mass.abs() > 1e-6 {
                cell.com_x /= cell.mass;
                cell.com_y /= cell.mass;
            }
        }
    }

    #[cfg(kani)]
    fn apply_repulsion(&self, x: f32, y: f32, alpha: f32) -> (f32, f32) {
        let mut stack = Vec::with_capacity(32);
        apply_repulsion_cells(&self.cells, &mut stack, x, y, alpha)
    }
}

fn apply_repulsion_cells(
    cells: &[QuadCell],
    stack: &mut Vec<usize>,
    x: f32,
    y: f32,
    alpha: f32,
) -> (f32, f32) {
    if cells.is_empty() {
        return (0.0, 0.0);
    }
    let mut fx = 0.0_f32;
    let mut fy = 0.0_f32;
    stack.clear();
    stack.push(0usize);
    let max_d2 = CHARGE_DISTANCE_MAX * CHARGE_DISTANCE_MAX;
    while let Some(idx) = stack.pop() {
        let cell = cells[idx];
        if cell.mass.abs() <= 1e-6 {
            continue;
        }
        let dx = cell.com_x - x;
        let dy = cell.com_y - y;
        let d2 = dx * dx + dy * dy;
        if d2 > max_d2 {
            continue;
        }
        let width = cell.half * 2.0;
        if !cell.subdivided || (width * width < THETA * THETA * d2) {
            if d2 < 1e-3 {
                // Slight deterministic nudge prevents coincident bodies from sticking.
                let jitter = f32::from(u16::try_from(idx & 0xFFFF).unwrap_or(0));
                fx += (jitter * 0.13).sin() * 0.25 * alpha;
                fy += (jitter * 0.17).cos() * 0.25 * alpha;
            } else {
                let eff_d2 = d2.max(25.0);
                let w = cell.mass * alpha / eff_d2;
                fx += dx * w;
                fy += dy * w;
            }
        } else {
            for &child in &cell.children {
                if cells[child].mass.abs() > 1e-6 {
                    stack.push(child);
                }
            }
        }
    }
    (fx, fy)
}

/// Complete 2D force-directed physics state for the active profile graph.
#[derive(Default)]
pub(super) struct Simulation {
    pub(super) nodes: Vec<SimNode>,
    pub(super) edges: Vec<SimEdge>,
    index: HashMap<(u8, u64), usize>,
    edge_keys: HashSet<((u8, u64), (u8, u64))>,
    forces: ForceConfig,
    alpha: f32,
    alpha_target: f32,
    /// Reusable Barnes–Hut arena to avoid per-tick heap churn.
    quad_cells: Vec<QuadCell>,
    /// Reusable DFS traversal stack for Barnes–Hut repulsion.
    quad_stack: Vec<usize>,
    /// Reusable uniform spatial hash grid for `O(N)` overlap separation.
    collide_grid: HashMap<(i32, i32), Vec<usize>>,
}

fn ref_key(r: NodeRef) -> (u8, u64) {
    let k = match r.kind {
        NodeKind::Account => 0,
        NodeKind::Space => 1,
        NodeKind::Room => 2,
        NodeKind::Person => 3,
    };
    (k, r.id)
}

impl Simulation {
    /// Current force-directed tuning parameters.
    #[must_use]
    pub(super) const fn force_config(&self) -> ForceConfig {
        self.forces
    }

    /// Updates force tuning parameters and gently reheats so changes animate live.
    pub(super) fn set_force_config(&mut self, cfg: ForceConfig) {
        let next = cfg.sanitized();
        if next != self.forces {
            self.forces = next;
            self.reheat(0.32);
        }
    }

    /// Restores default force parameters and gently reheats.
    pub(super) fn reset_forces(&mut self) {
        self.set_force_config(ForceConfig::default());
    }

    /// Clears all manual pins, scatters nodes deterministically, and reheats.
    pub(super) fn reset_layout(&mut self) {
        for n in &mut self.nodes {
            n.fx = None;
            n.fy = None;
        }
        self.reseed();
    }

    /// Synchronizes particles and springs from `graph`, preserving positions,
    /// velocities, and pinned coordinates of existing nodes (warm start) and
    /// placing new nodes near their connected neighbour's centroid. Does NOT
    /// reheat the simulation when graph topology is unchanged.
    pub(super) fn sync_from_graph(&mut self, graph: &NetworkGraph, size_mode: SizeMode) {
        type PrevState = (f32, f32, f32, f32, Option<f32>, Option<f32>);
        let mut prev_pos: HashMap<(u8, u64), PrevState> = HashMap::with_capacity(self.nodes.len());
        for n in &self.nodes {
            prev_pos.insert(ref_key(n.key), (n.x, n.y, n.vx, n.vy, n.fx, n.fy));
        }

        let had_any = !prev_pos.is_empty();
        let mut next_nodes = Vec::with_capacity(graph.nodes.len());
        let mut next_index = HashMap::with_capacity(graph.nodes.len());
        let golden = std::f32::consts::PI * (3.0 - 5.0_f32.sqrt());

        for (i, gn) in graph.nodes.iter().enumerate() {
            let key = NodeRef {
                kind: gn.kind,
                id: gn.id,
            };
            let rk = ref_key(key);
            let radius = node_radius(gn, size_mode);
            let charge = match gn.kind {
                NodeKind::Space => -340.0,
                NodeKind::Account => -280.0,
                NodeKind::Room => -180.0 - (f32::from(gn.member_score) / 1000.0) * 140.0,
                NodeKind::Person => -65.0,
            };
            let (x, y, vx, vy, fx, fy) = if let Some(&(px, py, pvx, pvy, pfx, pfy)) =
                prev_pos.get(&rk)
            {
                (px, py, pvx, pvy, pfx, pfy)
            } else {
                // Golden-angle spiral gives deterministic spread without overlap.
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "node count is small (<100_000) and used only for initial spiral angle"
                )]
                let idx = (i + 1) as f32;
                let dist = match gn.kind {
                    NodeKind::Space => 45.0 * idx.sqrt(),
                    NodeKind::Account => 70.0 * idx.sqrt(),
                    NodeKind::Room => 32.0 * idx.sqrt(),
                    NodeKind::Person => 26.0 * idx.sqrt(),
                };
                let angle = idx * golden;
                (
                    sanitize_coord(angle.cos() * dist),
                    sanitize_coord(angle.sin() * dist),
                    0.0,
                    0.0,
                    None,
                    None,
                )
            };
            next_index.insert(rk, next_nodes.len());
            next_nodes.push(SimNode {
                key,
                x,
                y,
                vx,
                vy,
                fx,
                fy,
                radius,
                charge,
            });
        }

        let mut next_edges = Vec::with_capacity(graph.space_edges.len() + graph.member_edges.len());
        let mut next_edge_keys = HashSet::with_capacity(next_edges.capacity());
        for se in &graph.space_edges {
            let p_idx = next_index.get(&ref_key(NodeRef {
                kind: NodeKind::Space,
                id: se.parent,
            }));
            let c_idx = next_index
                .get(&ref_key(NodeRef {
                    kind: NodeKind::Space,
                    id: se.child,
                }))
                .or_else(|| {
                    next_index.get(&ref_key(NodeRef {
                        kind: NodeKind::Room,
                        id: se.child,
                    }))
                });
            if let (Some(&source), Some(&target)) = (p_idx, c_idx) {
                let (distance, strength) = match se.kind {
                    SpaceEdgeKind::Canonical => (76.0, 0.55),
                    SpaceEdgeKind::Listed => (138.0, 0.16),
                };
                next_edge_keys.insert((
                    ref_key(next_nodes[source].key),
                    ref_key(next_nodes[target].key),
                ));
                next_edges.push(SimEdge {
                    source,
                    target,
                    distance,
                    strength,
                });
            }
        }
        for me in &graph.member_edges {
            let m_idx = next_index.get(&ref_key(NodeRef {
                kind: me.member_kind,
                id: me.member,
            }));
            let r_idx = next_index
                .get(&ref_key(NodeRef {
                    kind: NodeKind::Room,
                    id: me.room,
                }))
                .or_else(|| {
                    next_index.get(&ref_key(NodeRef {
                        kind: NodeKind::Space,
                        id: me.room,
                    }))
                });
            if let (Some(&source), Some(&target)) = (m_idx, r_idx) {
                let (distance, strength) = match me.member_kind {
                    NodeKind::Account => (118.0, 0.14),
                    _ => (62.0, 0.22),
                };
                next_edge_keys.insert((
                    ref_key(next_nodes[source].key),
                    ref_key(next_nodes[target].key),
                ));
                next_edges.push(SimEdge {
                    source,
                    target,
                    distance,
                    strength,
                });
            }
        }

        // Warm-place newly spawned nodes near the centroid of existing neighbours.
        if had_any {
            let mut sum_x = vec![0.0_f32; next_nodes.len()];
            let mut sum_y = vec![0.0_f32; next_nodes.len()];
            let mut cnt = vec![0_u32; next_nodes.len()];
            for e in &next_edges {
                let s_old = prev_pos.contains_key(&ref_key(next_nodes[e.source].key));
                let t_old = prev_pos.contains_key(&ref_key(next_nodes[e.target].key));
                if s_old && !t_old {
                    sum_x[e.target] += next_nodes[e.source].x;
                    sum_y[e.target] += next_nodes[e.source].y;
                    cnt[e.target] += 1;
                } else if t_old && !s_old {
                    sum_x[e.source] += next_nodes[e.target].x;
                    sum_y[e.source] += next_nodes[e.target].y;
                    cnt[e.source] += 1;
                }
            }
            for (i, n) in next_nodes.iter_mut().enumerate() {
                if cnt[i] > 0 {
                    #[expect(
                        clippy::cast_precision_loss,
                        reason = "neighbour count and node index are small (<100_000) and used only for initial warm placement"
                    )]
                    let (denom, angle) = (cnt[i] as f32, (i as f32) * golden);
                    n.x = sanitize_coord(sum_x[i] / denom + angle.cos() * 18.0);
                    n.y = sanitize_coord(sum_y[i] / denom + angle.sin() * 18.0);
                }
            }
        }

        let topology_changed = next_nodes.len() != self.nodes.len()
            || next_edge_keys != self.edge_keys
            || next_nodes
                .iter()
                .any(|n| !prev_pos.contains_key(&ref_key(n.key)));

        self.nodes = next_nodes;
        self.edges = next_edges;
        self.index = next_index;
        self.edge_keys = next_edge_keys;

        if !had_any {
            self.alpha = 1.0;
        } else if topology_changed {
            // Gentle reheat so added/removed nodes settle without violently
            // jolting already-settled regions.
            self.alpha = self.alpha.max(0.28);
        }
        // When topology did not change (e.g. a background sync tick with
        // identical rooms/people), leave `self.alpha` untouched so the settled
        // graph stays completely still.
    }

    /// Updates collision/drawing radii without disturbing positions when
    /// switching `Dual` / `Members` / `Activity`.
    pub(super) fn update_radii(&mut self, graph: &NetworkGraph, size_mode: SizeMode) {
        for gn in &graph.nodes {
            if let Some(&idx) = self.index.get(&ref_key(NodeRef {
                kind: gn.kind,
                id: gn.id,
            })) {
                self.nodes[idx].radius = node_radius(gn, size_mode);
            }
        }
        self.reheat(0.28);
    }

    /// Re-scatters all unpinned nodes and reheats to full energy.
    pub(super) fn reseed(&mut self) {
        let golden = std::f32::consts::PI * (3.0 - 5.0_f32.sqrt());
        for (i, n) in self.nodes.iter_mut().enumerate() {
            if n.fx.is_some() && n.fy.is_some() {
                continue;
            }
            #[expect(clippy::cast_precision_loss, reason = "node count is small (<10_000)")]
            let idx = (i + 1) as f32;
            let dist = 36.0 * idx.sqrt();
            let angle = idx * golden + 0.7;
            n.x = sanitize_coord(angle.cos() * dist);
            n.y = sanitize_coord(angle.sin() * dist);
            n.vx = 0.0;
            n.vy = 0.0;
        }
        self.alpha = 1.0;
    }

    /// Raises simulation temperature so physics visibly settles.
    pub(super) fn reheat(&mut self, alpha: f32) {
        self.alpha = self.alpha.max(alpha.clamp(0.0, 1.0));
    }

    /// Sets the target alpha (non-zero while dragging a node so neighbours
    /// keep yielding smoothly).
    pub(super) fn set_alpha_target(&mut self, target: f32) {
        self.alpha_target = target.clamp(0.0, 0.5);
    }

    /// Whether the simulation still has meaningful energy.
    #[must_use]
    pub(super) fn is_active(&self) -> bool {
        !self.nodes.is_empty() && (self.alpha > ALPHA_MIN || self.alpha_target > ALPHA_MIN)
    }

    /// Looks up a node's current index by `NodeRef`.
    #[must_use]
    pub(super) fn index_of(&self, key: NodeRef) -> Option<usize> {
        self.index.get(&ref_key(key)).copied()
    }

    /// Looks up a node's world position by `NodeRef`.
    #[must_use]
    pub(super) fn pos_of(&self, key: NodeRef) -> Option<(f32, f32)> {
        let n = self.nodes.get(*self.index.get(&ref_key(key))?)?;
        Some((n.x, n.y))
    }

    /// Whether a node is currently pinned.
    #[must_use]
    pub(super) fn is_pinned(&self, key: NodeRef) -> bool {
        self.index_of(key)
            .and_then(|i| self.nodes.get(i))
            .is_some_and(|n| n.fx.is_some() && n.fy.is_some())
    }

    /// Pins or unpins a node at its current coordinates.
    pub(super) fn toggle_pin(&mut self, key: NodeRef) -> bool {
        let Some(idx) = self.index_of(key) else {
            return false;
        };
        let n = &mut self.nodes[idx];
        if n.fx.is_some() {
            n.fx = None;
            n.fy = None;
            self.reheat(0.35);
            false
        } else {
            n.fx = Some(n.x);
            n.fy = Some(n.y);
            true
        }
    }

    /// Moves a dragged node to `(wx, wy)` and pins it there.
    pub(super) fn drag_to(&mut self, key: NodeRef, wx: f32, wy: f32) {
        if let Some(idx) = self.index_of(key) {
            let x = sanitize_coord(wx);
            let y = sanitize_coord(wy);
            let n = &mut self.nodes[idx];
            n.x = x;
            n.y = y;
            n.fx = Some(x);
            n.fy = Some(y);
            n.vx = 0.0;
            n.vy = 0.0;
            self.reheat(0.35);
        }
    }

    /// Releases a pin on `key`.
    pub(super) fn unpin(&mut self, key: NodeRef) {
        if let Some(idx) = self.index_of(key) {
            self.nodes[idx].fx = None;
            self.nodes[idx].fy = None;
            self.reheat(0.35);
        }
    }

    /// Advances the velocity Verlet simulation by one step.
    pub(super) fn tick(&mut self) -> bool {
        if !self.is_active() {
            return false;
        }
        self.alpha += (self.alpha_target - self.alpha) * ALPHA_DECAY;
        let alpha = self.alpha;
        let cfg = self.forces;

        // 1. Barnes–Hut many-body repulsion (reused arena + traversal stack).
        QuadTree::build_into(&self.nodes, &mut self.quad_cells);
        let repel_alpha = alpha * cfg.repel_strength;
        let center_alpha = alpha * cfg.center_strength;
        for n in &mut self.nodes {
            let (fx, fy) = apply_repulsion_cells(
                &self.quad_cells,
                &mut self.quad_stack,
                n.x,
                n.y,
                repel_alpha,
            );
            n.vx += fx;
            n.vy += fy;
            // Gentle gravity holds disconnected components in view.
            n.vx -= n.x * center_alpha;
            n.vy -= n.y * center_alpha;
        }

        // 2. Link springs.
        for e in &self.edges {
            let (sx, sy) = (self.nodes[e.source].x, self.nodes[e.source].y);
            let (tx, ty) = (self.nodes[e.target].x, self.nodes[e.target].y);
            let mut dx = tx - sx;
            let mut dy = ty - sy;
            let dist = (dx * dx + dy * dy).sqrt().max(1.0);
            let target_dist = e.distance * cfg.link_distance;
            let delta = (dist - target_dist) / dist * alpha * e.strength * cfg.link_strength;
            dx *= delta;
            dy *= delta;
            self.nodes[e.target].vx -= dx * 0.5;
            self.nodes[e.target].vy -= dy * 0.5;
            self.nodes[e.source].vx += dx * 0.5;
            self.nodes[e.source].vy += dy * 0.5;
        }

        // 3. `O(N)` uniform spatial hash grid overlap separation.
        self.resolve_collisions(cfg.collide_padding);

        // 4. Integrate velocities with damping and enforce pins.
        let keep = 1.0 - VELOCITY_DECAY;
        for n in &mut self.nodes {
            if let (Some(fx), Some(fy)) = (n.fx, n.fy) {
                n.x = sanitize_coord(fx);
                n.y = sanitize_coord(fy);
                n.vx = 0.0;
                n.vy = 0.0;
            } else {
                n.vx = (n.vx * keep).clamp(-80.0, 80.0);
                n.vy = (n.vy * keep).clamp(-80.0, 80.0);
                n.x = sanitize_coord(n.x + n.vx);
                n.y = sanitize_coord(n.y + n.vy);
            }
        }

        self.is_active()
    }

    fn resolve_collisions(&mut self, padding: f32) {
        if self.nodes.len() < 2 {
            return;
        }
        let max_r = self.nodes.iter().fold(8.0_f32, |acc, n| acc.max(n.radius));
        let cell_size = (max_r * 2.0 + padding).max(16.0);
        let inv_cell = 1.0 / cell_size;

        for bucket in self.collide_grid.values_mut() {
            bucket.clear();
        }
        for (i, n) in self.nodes.iter().enumerate() {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "coordinates are clamped to [-COORD_BOUND, COORD_BOUND] so cell indices fit well inside i32"
            )]
            let cx = (n.x * inv_cell).floor() as i32;
            #[expect(
                clippy::cast_possible_truncation,
                reason = "coordinates are clamped to [-COORD_BOUND, COORD_BOUND] so cell indices fit well inside i32"
            )]
            let cy = (n.y * inv_cell).floor() as i32;
            self.collide_grid.entry((cx, cy)).or_default().push(i);
        }

        let len = self.nodes.len();
        for i in 0..len {
            let (xi, yi, ri) = (self.nodes[i].x, self.nodes[i].y, self.nodes[i].radius);
            #[expect(
                clippy::cast_possible_truncation,
                reason = "coordinates are clamped to [-COORD_BOUND, COORD_BOUND]"
            )]
            let cx = (xi * inv_cell).floor() as i32;
            #[expect(
                clippy::cast_possible_truncation,
                reason = "coordinates are clamped to [-COORD_BOUND, COORD_BOUND]"
            )]
            let cy = (yi * inv_cell).floor() as i32;

            for dy_cell in -1..=1 {
                for dx_cell in -1..=1 {
                    let Some(bucket) = self.collide_grid.get(&(cx + dx_cell, cy + dy_cell)) else {
                        continue;
                    };
                    for &j in bucket {
                        if j <= i {
                            continue;
                        }
                        let dx = self.nodes[j].x - self.nodes[i].x;
                        let dy = self.nodes[j].y - self.nodes[i].y;
                        let min_dist = ri + self.nodes[j].radius + padding;
                        let d2 = dx * dx + dy * dy;
                        if d2 < min_dist * min_dist {
                            let dist = d2.sqrt().max(0.5);
                            let push = (min_dist - dist) / dist * 0.42;
                            let px = dx * push;
                            let py = dy * push;
                            self.nodes[j].x = sanitize_coord(self.nodes[j].x + px);
                            self.nodes[j].y = sanitize_coord(self.nodes[j].y + py);
                            self.nodes[i].x = sanitize_coord(self.nodes[i].x - px);
                            self.nodes[i].y = sanitize_coord(self.nodes[i].y - py);
                        }
                    }
                }
            }
        }
        // Drop empty buckets occasionally if the graph shrunk sharply.
        if self.collide_grid.len() > len.saturating_mul(4).max(256) {
            self.collide_grid.retain(|_, v| !v.is_empty());
        }
    }

    /// Runs up to `max_steps` ticks synchronously until settled (used for
    /// reduced motion and initial layout convergence).
    pub(super) fn settle_static(&mut self, max_steps: usize) {
        self.alpha_target = 0.0;
        for _ in 0..max_steps {
            if !self.tick() {
                break;
            }
        }
        self.alpha = 0.0;
    }

    /// Computes a camera framing all nodes inside `(width, height)` with margin.
    #[must_use]
    pub(super) fn fit(&self, width: f32, height: f32) -> Camera {
        let w = width.max(120.0);
        let h = height.max(120.0);
        if self.nodes.is_empty() {
            return Camera {
                tx: w * 0.5,
                ty: h * 0.5,
                zoom: 1.0,
            };
        }
        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for n in &self.nodes {
            min_x = min_x.min(n.x - n.radius - 20.0);
            max_x = max_x.max(n.x + n.radius + 20.0);
            min_y = min_y.min(n.y - n.radius - 24.0);
            max_y = max_y.max(n.y + n.radius + 28.0);
        }
        let span_x = (max_x - min_x).max(80.0);
        let span_y = (max_y - min_y).max(80.0);
        let pad = 0.84;
        let zoom = ((w * pad) / span_x)
            .min((h * pad) / span_y)
            .clamp(ZOOM_MIN, 1.45);
        let cx = f32::midpoint(min_x, max_x);
        let cy = f32::midpoint(min_y, max_y);
        Camera {
            tx: sanitize_coord(w * 0.5 - cx * zoom),
            ty: sanitize_coord(h * 0.5 - cy * zoom),
            zoom,
        }
    }

    /// Hit-tests world coordinates `(wx, wy)`, preferring prominent entities
    /// drawn on top (Space/Account/Room before Person).
    #[must_use]
    pub(super) fn hit_test(&self, wx: f32, wy: f32) -> Option<NodeRef> {
        let mut best: Option<(u8, f32, NodeRef)> = None;
        for n in &self.nodes {
            let hit_r = (n.radius + 4.0).max(9.0);
            let dx = wx - n.x;
            let dy = wy - n.y;
            let d2 = dx * dx + dy * dy;
            if d2 <= hit_r * hit_r {
                let prio = n.kind_prio();
                let replace = match best {
                    None => true,
                    Some((bp, bd2, _)) => prio < bp || (prio == bp && d2 < bd2),
                };
                if replace {
                    best = Some((prio, d2, n.key));
                }
            }
        }
        best.map(|(_, _, key)| key)
    }
}

impl SimNode {
    fn kind_prio(&self) -> u8 {
        match self.key.kind {
            NodeKind::Account => 0,
            NodeKind::Space => 1,
            NodeKind::Room => 2,
            NodeKind::Person => 3,
        }
    }
}

/// Control point for a quadratic Bezier arc from `(x0, y0)` to `(x1, y1)`.
/// When `has_opposite` is true, curves more strongly to one side so mutual
/// directed arcs bow cleanly apart symmetrically.
#[must_use]
pub(super) fn quad_arc_control(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    has_opposite: bool,
) -> (f32, f32) {
    let x0 = sanitize_coord(x0);
    let y0 = sanitize_coord(y0);
    let x1 = sanitize_coord(x1);
    let y1 = sanitize_coord(y1);
    let mx = f32::midpoint(x0, x1);
    let my = f32::midpoint(y0, y1);
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len = (dx * dx + dy * dy).sqrt();
    if len <= 1e-3 || !len.is_finite() {
        return (mx, my);
    }
    let bend = if has_opposite {
        (len * 0.24).clamp(18.0, 56.0)
    } else {
        (len * 0.11).clamp(8.0, 26.0)
    };
    let nx = -dy / len;
    let ny = dx / len;
    (
        sanitize_coord(mx + nx * bend),
        sanitize_coord(my + ny * bend),
    )
}

/// Evaluates quadratic Bezier `B(t)` for `t` clamped to `0.0..=1.0`.
#[must_use]
pub(super) fn eval_quad_bezier(
    p0: (f32, f32),
    ctrl: (f32, f32),
    p1: (f32, f32),
    t: f32,
) -> (f32, f32) {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let u = 1.0 - t;
    let x = u * u * p0.0 + 2.0 * u * t * ctrl.0 + t * t * p1.0;
    let y = u * u * p0.1 + 2.0 * u * t * ctrl.1 + t * t * p1.1;
    (sanitize_coord(x), sanitize_coord(y))
}

/// Unit tangent of quadratic Bezier at `t` (`(1.0, 0.0)` fallback if degenerate).
#[must_use]
pub(super) fn quad_bezier_tangent(
    p0: (f32, f32),
    ctrl: (f32, f32),
    p1: (f32, f32),
    t: f32,
) -> (f32, f32) {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.5
    };
    let dx = 2.0 * (1.0 - t) * (ctrl.0 - p0.0) + 2.0 * t * (p1.0 - ctrl.0);
    let dy = 2.0 * (1.0 - t) * (ctrl.1 - p0.1) + 2.0 * t * (p1.1 - ctrl.1);
    let len = (dx * dx + dy * dy).sqrt();
    if len > 1e-4 && len.is_finite() {
        (dx / len, dy / len)
    } else {
        (1.0, 0.0)
    }
}

/// Andrew's monotone-chain 2D convex hull padded outward by `pad` around each
/// input point so soft space hulls comfortably enclose their canonical rooms.
#[must_use]
pub(super) fn padded_convex_hull(points: &[(f32, f32, f32)]) -> Vec<(f32, f32)> {
    if points.is_empty() {
        return Vec::new();
    }
    let mut ring = Vec::with_capacity(points.len() * 8);
    for &(x, y, r) in points {
        let pad = r + 14.0;
        for step in 0..8 {
            #[expect(clippy::cast_precision_loss, reason = "step is 0..8")]
            let ang = (step as f32) * std::f32::consts::FRAC_PI_4;
            ring.push((
                sanitize_coord(x + ang.cos() * pad),
                sanitize_coord(y + ang.sin() * pad),
            ));
        }
    }
    ring.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
    ring.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3);
    if ring.len() < 3 {
        return ring;
    }
    let cross = |o: (f32, f32), a: (f32, f32), b: (f32, f32)| -> f32 {
        (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
    };
    let mut lower: Vec<(f32, f32)> = Vec::new();
    for &p in &ring {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<(f32, f32)> = Vec::new();
    for &p in ring.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// Kani bounded model checks (D109, testing-and-automation.md §9): verifies
/// quadtree insertion termination on coincident points, camera zoom bounds,
/// and finite curve evaluation without panics or NaN propagation.
#[cfg(kani)]
mod model_check {
    use super::{
        Camera, QuadTree, SimNode, ZOOM_MAX, ZOOM_MIN, eval_quad_bezier, quad_arc_control,
        sanitize_coord,
    };
    use kyubi_core::network_map::{NodeKind, NodeRef};

    #[kani::proof]
    fn quad_arc_control_is_finite_and_panic_free() {
        let (x0, y0, x1, y1): (f32, f32, f32, f32) =
            (kani::any(), kani::any(), kani::any(), kani::any());
        let opp: bool = kani::any();
        let (cx, cy) = quad_arc_control(x0, y0, x1, y1, opp);
        assert!(cx.is_finite() && cy.is_finite());
    }

    #[kani::proof]
    fn eval_quad_bezier_stays_finite() {
        let p0 = (sanitize_coord(kani::any()), sanitize_coord(kani::any()));
        let ctrl = (sanitize_coord(kani::any()), sanitize_coord(kani::any()));
        let p1 = (sanitize_coord(kani::any()), sanitize_coord(kani::any()));
        let t: f32 = kani::any();
        let (x, y) = eval_quad_bezier(p0, ctrl, p1, t);
        assert!(x.is_finite() && y.is_finite());
    }

    #[kani::proof]
    fn camera_zoom_stays_clamped_and_finite() {
        let mut cam = Camera::default();
        cam.zoom_around(kani::any(), kani::any(), kani::any());
        assert!(cam.zoom.is_finite() && cam.zoom >= ZOOM_MIN && cam.zoom <= ZOOM_MAX);
        assert!(cam.tx.is_finite() && cam.ty.is_finite());
    }

    #[kani::proof]
    #[kani::unwind(24)]
    fn coincident_nodes_terminate_quadtree_build() {
        let x = sanitize_coord(kani::any());
        let y = sanitize_coord(kani::any());
        let mk = |id| SimNode {
            key: NodeRef {
                kind: NodeKind::Room,
                id,
            },
            x,
            y,
            vx: 0.0,
            vy: 0.0,
            fx: None,
            fy: None,
            radius: 12.0,
            charge: -180.0,
        };
        let nodes = [mk(1), mk(2)];
        let tree = QuadTree::build(&nodes);
        let (fx, fy) = tree.apply_repulsion(x, y, 0.5);
        assert!(fx.is_finite() && fy.is_finite());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room_node(id: u64) -> GraphNode {
        GraphNode {
            kind: NodeKind::Room,
            id,
            seen_by: vec![0],
            members: 10,
            msgs_in_window: 5,
            msgs_per_day_tenths: 10,
            member_score: 500,
            activity_score: 500,
        }
    }

    #[test]
    fn unchanged_topology_does_not_reheat_settled_simulation() {
        let graph = NetworkGraph {
            nodes: vec![room_node(1), room_node(2)],
            space_edges: Vec::new(),
            member_edges: Vec::new(),
        };
        let mut sim = Simulation::default();
        sim.sync_from_graph(&graph, SizeMode::Dual);
        sim.settle_static(200);
        assert!(!sim.is_active(), "simulation should be settled");

        // Re-syncing identical topology (as on background Matrix sync ticks)
        // must keep the simulation asleep instead of jolting nodes.
        sim.sync_from_graph(&graph, SizeMode::Dual);
        assert!(
            !sim.is_active(),
            "unchanged topology must not reheat settled simulation"
        );
    }

    #[test]
    fn spatial_grid_separates_overlapping_nodes() {
        let mut sim = Simulation {
            nodes: (0_u16..64)
                .map(|i| SimNode {
                    key: NodeRef {
                        kind: NodeKind::Person,
                        id: u64::from(i),
                    },
                    x: f32::from(i) * 0.1,
                    y: 0.0,
                    vx: 0.0,
                    vy: 0.0,
                    fx: None,
                    fy: None,
                    radius: 6.0,
                    charge: -65.0,
                })
                .collect(),
            ..Simulation::default()
        };
        sim.resolve_collisions(5.0);
        let max_span = sim
            .nodes
            .iter()
            .fold(0.0_f32, |acc, n| acc.max(n.x.abs().max(n.y.abs())));
        assert!(max_span > 10.0, "overlapping nodes should push apart");
    }

    #[test]
    fn force_config_sanitizes_and_reset_layout_clears_pins() {
        let graph = NetworkGraph {
            nodes: vec![room_node(1), room_node(2)],
            space_edges: Vec::new(),
            member_edges: Vec::new(),
        };
        let mut sim = Simulation::default();
        sim.sync_from_graph(&graph, SizeMode::Dual);
        let key = NodeRef {
            kind: NodeKind::Room,
            id: 1,
        };
        assert!(sim.toggle_pin(key));
        assert!(sim.is_pinned(key));

        sim.set_force_config(ForceConfig {
            center_strength: f32::NAN,
            repel_strength: 99.0,
            link_strength: -5.0,
            link_distance: 0.1,
            collide_padding: 50.0,
        });
        let cfg = sim.force_config();
        assert!((cfg.center_strength - ForceConfig::default().center_strength).abs() < 1e-6);
        assert!((cfg.repel_strength - 3.0).abs() < 1e-6);
        assert!((cfg.link_strength - 0.2).abs() < 1e-6);
        assert!((cfg.link_distance - 0.4).abs() < 1e-6);
        assert!((cfg.collide_padding - 20.0).abs() < 1e-6);

        sim.reset_forces();
        assert_eq!(sim.force_config(), ForceConfig::default());

        sim.reset_layout();
        assert!(!sim.is_pinned(key));
        assert!(sim.is_active());
    }
}
