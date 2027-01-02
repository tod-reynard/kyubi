// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Places, springs, camera transform and curved-arc geometry of the profile
//! network map
//! ([D1070](../../../../../docs/architecture.md#decision-records);
//! [plans/network-map.md](../../../../../docs/plans/network-map.md)).
//!
//! [`Simulation`] stays with the interface: where each node is drawn, which
//! are pinned, and how warm the map is. The steps are computed in a
//! [`Round`], which takes the layout's memory along to a background thread and
//! brings it back (D1280); what the user did meanwhile wins.
//!
//! Lives in `kyubi-ui` under verification exception `EX-1` (floating-point
//! pixel geometry, [verification.md](../../../../../docs/verification.md#where-verification-stops)),
//! with bounded model checks (`#[cfg(kani)]`) on coordinate sanitization,
//! camera clamping and Bezier curve evaluation (D109). Zero third-party
//! physics crates (D842).

// Named by its path, as `kyubi-media` builds this file for Kani from elsewhere.
#[path = "layout.rs"]
mod layout;

use std::collections::HashMap;
use std::hash::{BuildHasher as _, BuildHasherDefault, DefaultHasher};

use kyubi_core::network_map::{
    GraphNode, NetworkGraph, NodeKind, NodeRef, SizeMode, SpaceEdgeKind, score_log,
};

use self::layout::{Layout, Spring};

/// Minimum allowed camera zoom.
pub(super) const ZOOM_MIN: f32 = 0.12;
/// Maximum allowed camera zoom.
pub(super) const ZOOM_MAX: f32 = 3.5;
/// Coordinate bound keeping simulated positions finite and well-behaved.
const COORD_BOUND: f32 = 6000.0;
/// Minimum alpha before the simulation goes to sleep.
const ALPHA_MIN: f32 = 0.002;
/// Exponential cooling per simulation tick.
const ALPHA_DECAY: f32 = 0.028;
/// A step in which no node goes further than this ends the movement, whatever
/// warmth is left: nobody would see another.
const STILL: f32 = 0.04;
/// How warm a map becomes of the smallest change, one node or line. A larger
/// one warms it by the part of the map that is new, and fully from about
/// two thirds on.
const CHANGED_LEAST: f32 = 0.05;
/// Steps at once while the map is hot. Nobody can follow the nodes then, so
/// those steps aren't drawn.
const HOT_STEPS: u32 = 40;
/// Nodes moved between two frames while the map is hot, so that a large map
/// shows what it is at several times a second.
const HOT_NODES: usize = 200_000;
/// Steps at once after a user's change that should end at rest unseen
/// (reduced motion).
const STEPS_TO_REST: u32 = 200;
/// Nodes moved between two frames while the map is warm: a small map takes
/// more steps a frame, and so settles sooner.
const WARM_NODES: usize = 16_000;
/// How often a round tries to part nodes that lie over each other before they
/// are drawn, while the map moves and once it rests.
const TRIES: u32 = 6;
const TRIES_AT_REST: u32 = 200;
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

/// What the sizes of the nodes say.
#[derive(Clone, Copy)]
pub(super) struct Sizes<'a> {
    pub(super) mode: SizeMode,
    /// The members each space counts.
    pub(super) spaces: &'a HashMap<u64, u64>,
}

/// Somebody with this many messages in the window is drawn as large as people
/// get.
const MESSAGES_MOST: u64 = 1_000;

/// A space of this many members is drawn as large as spaces get.
const SPACE_MEMBERS_MOST: u64 = 5_000;

/// Visual radius in world units for one node under `sizes`.
#[must_use]
pub(super) fn node_radius(node: &GraphNode, sizes: &Sizes<'_>) -> f32 {
    let part = |value, most| f32::from(score_log(value, most)) / 1000.0;
    match node.kind {
        NodeKind::Space => match sizes.mode {
            SizeMode::Dual | SizeMode::Members => {
                let members = sizes.spaces.get(&node.id).copied();
                let members = members.unwrap_or(node.members);
                12.5 + part(members, SPACE_MEMBERS_MOST) * 15.0
            }
            SizeMode::Activity => 17.5,
        },
        NodeKind::Account => 14.0,
        NodeKind::Person => match sizes.mode {
            SizeMode::Dual | SizeMode::Activity => {
                4.5 + part(node.msgs_in_window, MESSAGES_MOST) * 9.5
            }
            SizeMode::Members => 5.5,
        },
        NodeKind::Room => {
            let mem = f32::from(node.member_score) / 1000.0;
            let act = f32::from(node.activity_score) / 1000.0;
            match sizes.mode {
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

/// One node and where it is drawn, in world coordinates.
#[derive(Clone, Debug)]
pub(super) struct SimNode {
    /// Opaque `(kind, id)` key matching `GraphNode`.
    pub(super) key: NodeRef,
    /// Current world x.
    pub(super) x: f32,
    /// Current world y.
    pub(super) y: f32,
    /// Where the user pinned it.
    pub(super) pin: Option<(f32, f32)>,
    /// Collision & drawing radius in world units.
    pub(super) radius: f32,
    /// Many-body charge (negative repels).
    charge: f32,
}

impl SimNode {
    /// How far from its middle anything of it is drawn: a room or an account is a square
    /// with rounded corners, which reach further than its sides.
    fn reach(&self) -> f32 {
        match self.key.kind {
            NodeKind::Room | NodeKind::Account => self.radius * 1.3,
            _ => self.radius,
        }
    }
}

/// A line of the map between two indices in [`Simulation::nodes`].
#[derive(Clone, Copy, Debug)]
pub(super) struct Link {
    /// The person or account, or the parent space.
    pub(super) source: u32,
    /// The room, or the child.
    pub(super) target: u32,
    distance: f32,
    strength: f32,
}

/// How long the line of a member to a room likes to be, and how strongly it
/// pulls, where they sent `sent` messages there and `most` in their busiest
/// room. The more of what somebody says is said in a room, the nearer to it
/// they are (D1292); who says nothing is as near to each of their rooms.
fn pull(account: bool, sent: u64, most: u64) -> (f32, f32) {
    let (distance, strength) = if account { (118.0, 0.14) } else { (62.0, 0.22) };
    if most == 0 {
        return (distance, strength);
    }
    let part = f32::from(score_log(sent, most)) / 1000.0;
    (
        distance * (1.35 - 0.6 * part),
        strength * (0.45 + 1.75 * part),
    )
}

/// What a graph is as nodes and lines by index. Made once per graph, off the
/// interface's thread: a map of 150,000 lines takes some 30 ms.
#[derive(Default)]
pub(super) struct Wiring {
    index: HashMap<(u8, u64), u32>,
    /// Lines between spaces and what is in them.
    hierarchy: Vec<Link>,
    /// Lines between people or accounts and their rooms, those first that
    /// say most ([`Wiring::of`]).
    memberships: Vec<Link>,
    /// Lines between two people.
    people: Vec<Link>,
    /// Changes with any node or line, whatever their order.
    print: u64,
}

impl Wiring {
    const fn lines(&self) -> usize {
        self.hierarchy.len() + self.memberships.len() + self.people.len()
    }

    /// Every line.
    fn all(&self) -> impl Iterator<Item = &Link> {
        let others = self.hierarchy.iter().chain(&self.memberships);
        others.chain(&self.people)
    }

    /// The lines of `graph`, and those of `between` people. Memberships are sorted so that a part from the
    /// front still shows the map's shape: every node's busiest line, then the
    /// other lines on which messages were sent, then the silent ones.
    pub(super) fn of(graph: &NetworkGraph, between: &[[NodeRef; 2]]) -> Self {
        let count = graph.nodes.len();
        let mut index = HashMap::with_capacity(count);
        let hasher = BuildHasherDefault::<DefaultHasher>::default();
        let mut print = 0_u64;
        for (at, node) in (0_u32..).zip(&graph.nodes) {
            let key = (kind_key(node.kind), node.id);
            index.insert(key, at);
            print = print.wrapping_add(hasher.hash_one(key));
        }
        let room = |id| {
            let of = |kind| index.get(&(kind_key(kind), id)).copied();
            of(NodeKind::Room).or_else(|| of(NodeKind::Space))
        };

        let mut hierarchy = Vec::with_capacity(graph.space_edges.len());
        for edge in &graph.space_edges {
            let parent = index.get(&(kind_key(NodeKind::Space), edge.parent));
            if let (Some(&source), Some(target)) = (parent, room(edge.child)) {
                let (distance, strength) = match edge.kind {
                    SpaceEdgeKind::Canonical => (76.0, 0.55),
                    SpaceEdgeKind::Listed => (138.0, 0.16),
                };
                let canonical = edge.kind == SpaceEdgeKind::Canonical;
                print = print.wrapping_add(hasher.hash_one((source, target, canonical)));
                hierarchy.push(Link {
                    source,
                    target,
                    distance,
                    strength,
                });
            }
        }

        // The edges come sorted by member, so a member's busiest is found in
        // one pass over its run.
        let mut ranked = Vec::with_capacity(graph.member_edges.len());
        let mut busiest: Option<(u32, usize, u64)> = None;
        for edge in &graph.member_edges {
            let member = index.get(&(kind_key(edge.member_kind), edge.member));
            let (Some(&source), Some(target)) = (member, room(edge.room)) else {
                continue;
            };
            print = print.wrapping_add(hasher.hash_one((source, target)));
            let here = ranked.len();
            let sent = edge.msgs_in_window;
            ranked.push((
                u8::from(sent == 0) + 1,
                Link {
                    source,
                    target,
                    distance: 0.0,
                    strength: 0.0,
                },
                sent,
            ));
            busiest = match busiest {
                Some((of, at, most)) if of == source && most >= sent => Some((of, at, most)),
                Some((of, ..)) if of == source => Some((source, here, sent)),
                before => {
                    if let Some((_, at, _)) = before {
                        ranked[at].0 = 0;
                    }
                    Some((source, here, sent))
                }
            };
        }
        if let Some((_, at, _)) = busiest {
            ranked[at].0 = 0;
        }
        let mut most: HashMap<u32, u64> = HashMap::new();
        for (_, link, sent) in ranked.iter().filter(|(rank, ..)| *rank == 0) {
            most.insert(link.source, *sent);
        }
        for (_, link, sent) in &mut ranked {
            let account = graph.nodes.get(link.source as usize);
            let account = account.is_some_and(|node| node.kind == NodeKind::Account);
            let most = most.get(&link.source).copied().unwrap_or(0);
            (link.distance, link.strength) = pull(account, *sent, most);
        }
        ranked.sort_by_key(|(rank, ..)| *rank);

        let mut people = Vec::with_capacity(between.len());
        for ends in between {
            let [source, target] = ends.map(|end| index.get(&(kind_key(end.kind), end.id)));
            let (Some(&source), Some(&target)) = (source, target) else {
                continue;
            };
            print = print.wrapping_add(hasher.hash_one((source, target, "people")));
            people.push(Link {
                source,
                target,
                distance: 84.0,
                strength: 0.2,
            });
        }
        Self {
            index,
            hierarchy,
            memberships: ranked.into_iter().map(|(_, link, _)| link).collect(),
            people,
            print,
        }
    }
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

/// Where the nodes were when the map was last open, kept while it is closed
/// so that it opens as it was left.
#[derive(Default)]
struct Parked {
    /// Each node's place, and whether it was pinned there.
    places: HashMap<(u8, u64), (f32, f32, bool)>,
    lines: usize,
    print: u64,
}

/// Steps of the layout to compute away from the interface's thread.
pub(super) struct Round {
    layout: Box<Layout>,
    forces: ForceConfig,
    alpha: f32,
    alpha_target: f32,
    steps: u32,
    to_rest: bool,
    epoch: u64,
}

impl Round {
    /// Where the round has put node `at`.
    pub(super) fn place(&self, at: usize) -> Option<(f32, f32)> {
        Some((*self.layout.x.get(at)?, *self.layout.y.get(at)?))
    }

    /// Computes the steps; fewer when the map comes to rest before.
    pub(super) fn run(mut self) -> Self {
        for _ in 0..self.steps {
            self.alpha += (self.alpha_target - self.alpha) * ALPHA_DECAY;
            let furthest = self.layout.step(self.forces, self.alpha);
            let still = furthest < STILL && self.alpha_target <= ALPHA_MIN;
            if still || (self.alpha <= ALPHA_MIN && self.alpha_target <= ALPHA_MIN) {
                self.alpha = 0.0;
                break;
            }
        }
        if self.to_rest {
            self.alpha = 0.0;
        }
        let rests = self.alpha <= 0.0;
        self.layout
            .lay_bare(if rests { TRIES_AT_REST } else { TRIES });
        self
    }
}

/// The nodes of the map, where they are drawn, and how warm the map is.
#[derive(Default)]
pub(super) struct Simulation {
    pub(super) nodes: Vec<SimNode>,
    wiring: Wiring,
    forces: ForceConfig,
    alpha: f32,
    alpha_target: f32,
    /// The layout between two rounds. Gone while a round has it.
    layout: Option<Box<Layout>>,
    /// Counts up when the nodes or their places were replaced, so that a
    /// round begun before is not taken in.
    epoch: u64,
    /// Whether the map was warmed up since the round that is away began.
    warmed: bool,
    /// Counts up whenever a node moves or changes its size.
    moves: u64,
    /// The map as it was left, until the whole graph is back.
    parked: Option<Parked>,
    whole: bool,
}

const fn kind_key(kind: NodeKind) -> u8 {
    match kind {
        NodeKind::Account => 0,
        NodeKind::Space => 1,
        NodeKind::Room => 2,
        NodeKind::Person => 3,
    }
}

const fn ref_key(r: NodeRef) -> (u8, u64) {
    (kind_key(r.kind), r.id)
}

/// The angle between one node and the next on the spiral a map starts as:
/// the golden one, which puts no two behind each other.
const GOLDEN_ANGLE: f32 = 2.399_963_2;

/// A place on the spiral.
fn on_spiral(at: usize, distance: f32, turn: f32) -> (f32, f32) {
    #[expect(
        clippy::cast_precision_loss,
        reason = "a map has at most some 20,000 nodes"
    )]
    let step = (at + 1) as f32;
    let (angle, distance) = (step * GOLDEN_ANGLE + turn, distance * step.sqrt());
    (
        sanitize_coord(angle.cos() * distance),
        sanitize_coord(angle.sin() * distance),
    )
}

impl Simulation {
    /// Gives back the nodes, the lines and the layout, and keeps the forces
    /// and where each node was.
    pub(super) fn close(&mut self) {
        let old = std::mem::take(self);
        self.forces = old.forces;
        self.moves = old.moves + 1;
        self.parked = old.parked.or_else(|| {
            (!old.nodes.is_empty()).then(|| Parked {
                places: old
                    .nodes
                    .iter()
                    .map(|n| (ref_key(n.key), (n.x, n.y, n.pin.is_some())))
                    .collect(),
                lines: old.wiring.lines(),
                print: old.wiring.print,
            })
        });
    }

    /// A number that is another whenever a node has moved or changed its size.
    pub(super) const fn moves(&self) -> u64 {
        self.moves
    }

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

    /// Clears all manual pins, scatters nodes deterministically, and reheats.
    pub(super) fn reset_layout(&mut self) {
        for n in &mut self.nodes {
            n.pin = None;
        }
        self.reseed();
    }

    /// Takes over `graph`, wired as `wiring`. Nodes the map has, or had when
    /// it was last open, keep their places and pins; new ones appear beside
    /// what they are tied to, or spread out where most are new. The map warms up by how much is new, and not at
    /// all if nothing is.
    ///
    /// `whole` is false for the graph shown until every account has told what
    /// it knows: where the other nodes were stays kept then.
    pub(super) fn take_graph(
        &mut self,
        graph: &NetworkGraph,
        wiring: Wiring,
        sizes: &Sizes<'_>,
        whole: bool,
    ) {
        let parked = self.parked.take();
        let mut fresh = vec![false; graph.nodes.len()];
        let mut nodes = Vec::with_capacity(graph.nodes.len());
        for (at, gn) in graph.nodes.iter().enumerate() {
            let key = NodeRef {
                kind: gn.kind,
                id: gn.id,
            };
            let known = self
                .index_of(key)
                .and_then(|i| self.nodes.get(i))
                .map(|n| ((n.x, n.y), n.pin))
                .or_else(|| {
                    let &(x, y, pinned) = parked.as_ref()?.places.get(&ref_key(key))?;
                    Some(((x, y), pinned.then_some((x, y))))
                });
            fresh[at] = known.is_none();
            let ((x, y), pin) = known.unwrap_or_else(|| {
                let distance = match gn.kind {
                    NodeKind::Space => 45.0,
                    NodeKind::Account => 70.0,
                    NodeKind::Room => 32.0,
                    NodeKind::Person => 26.0,
                };
                (on_spiral(at, distance, 0.0), None)
            });
            nodes.push(SimNode {
                key,
                x,
                y,
                pin,
                radius: node_radius(gn, sizes),
                charge: match gn.kind {
                    NodeKind::Space => -340.0,
                    NodeKind::Account => -280.0,
                    NodeKind::Room => -180.0 - (f32::from(gn.member_score) / 1000.0) * 140.0,
                    NodeKind::Person => -65.0,
                },
            });
        }

        let new = fresh.iter().filter(|new| **new).count();
        // Beside a few nodes there is no room for many: those stay where a
        // map starts, or all of them would begin in one pile.
        if new <= nodes.len() / 2 {
            place_beside(&mut nodes, &fresh, &wiring);
        }
        // Compared with the map as it was left, where there is one: what came
        // back in between is only part of it.
        let (nodes_before, lines_before, print_before) = parked.as_ref().map_or_else(
            || (self.nodes.len(), self.wiring.lines(), self.wiring.print),
            |left| (left.places.len(), left.lines, left.print),
        );
        let gone = (nodes_before + new).saturating_sub(nodes.len());
        let lines = wiring.lines();
        #[expect(clippy::cast_precision_loss, reason = "a part of a whole")]
        let changed = (new + gone) as f32 / nodes.len().max(1) as f32
            + lines_before.abs_diff(lines) as f32 / lines.max(1) as f32;
        let same = wiring.print == print_before || (parked.is_some() && !whole && new == 0);

        self.parked = parked.filter(|_| !whole);
        self.whole = whole;
        self.nodes = nodes;
        self.wiring = wiring;
        self.epoch += 1;
        self.moves += 1;
        self.rebuild_layout();
        if self.nodes.is_empty() {
            self.alpha = 0.0;
        } else if !same {
            self.reheat((changed * 1.4).max(CHANGED_LEAST));
        }
    }

    /// Whether the graph taken last was all there is.
    pub(super) const fn is_whole(&self) -> bool {
        self.whole
    }

    /// Lines between people or accounts and their rooms, by what they say
    /// ([`Wiring::of`]).
    pub(super) fn memberships(&self) -> &[Link] {
        &self.wiring.memberships
    }

    /// The two ends of every line, by index.
    pub(super) fn ties(&self) -> impl Iterator<Item = (usize, usize)> {
        self.wiring
            .all()
            .map(|link| (link.source as usize, link.target as usize))
    }

    /// Lines between spaces and what is in them.
    #[cfg(test)]
    fn hierarchy(&self) -> &[Link] {
        &self.wiring.hierarchy
    }

    /// Fills the layout from the nodes and lines. Nodes start at rest.
    fn rebuild_layout(&mut self) {
        let mut layout = self.layout.take().unwrap_or_default();
        layout.clear();
        let mut lines = vec![0_u32; self.nodes.len()];
        for link in self.wiring.all() {
            lines[link.source as usize] += 1;
            lines[link.target as usize] += 1;
        }
        for (at, node) in self.nodes.iter().enumerate() {
            layout.add(node.x, node.y, node.reach(), node.charge);
            layout.hold(at, node.pin);
        }
        #[expect(clippy::cast_precision_loss, reason = "a count of lines at a node")]
        let spring = |link: &Link, in_space: bool| {
            let source = lines[link.source as usize] as f32;
            let target = lines[link.target as usize] as f32;
            let even = source / (source + target);
            Spring {
                source: link.source,
                target: link.target,
                distance: link.distance,
                strength: link.strength,
                // A room follows its space however many people hold it, so
                // that the rooms of a space stay together and its outline is
                // of one piece where it can be.
                share: if in_space {
                    even.max(1.0 - 1.0 / source.max(1.0))
                } else {
                    even
                },
            }
        };
        let wiring = &self.wiring;
        let in_spaces = wiring.hierarchy.iter().map(|link| spring(link, true));
        let others = wiring.memberships.iter().chain(&wiring.people);
        layout.set_springs(in_spaces.chain(others.map(|link| spring(link, false))));
        self.layout = Some(layout);
    }

    /// Begins the next round: many steps while the map is hot, a few once the
    /// eye can follow them, and with `to_rest` all there are. `None` when the
    /// map is at rest.
    ///
    /// A round that never comes back is no loss: the next begins from where
    /// the nodes are drawn.
    pub(super) fn begin_round(&mut self, to_rest: bool) -> Option<Round> {
        if !self.is_active() {
            return None;
        }
        if self.layout.is_none() {
            self.epoch += 1;
            self.rebuild_layout();
        }
        let mut layout = self.layout.take()?;
        for (at, node) in self.nodes.iter().enumerate() {
            layout.hold(at, node.pin);
            layout.set_radius(at, node.reach());
        }
        self.warmed = false;
        let at_once =
            |moved: usize| u32::try_from(moved / self.nodes.len().max(1)).unwrap_or(u32::MAX);
        let steps = if to_rest {
            STEPS_TO_REST
        } else if self.alpha > 0.35 {
            at_once(HOT_NODES).clamp(8, HOT_STEPS)
        } else if self.alpha > 0.1 && self.alpha_target <= ALPHA_MIN {
            at_once(WARM_NODES).clamp(2, 12)
        } else {
            2
        };
        Some(Round {
            layout,
            forces: self.forces,
            alpha: self.alpha,
            alpha_target: self.alpha_target,
            steps,
            to_rest,
            epoch: self.epoch,
        })
    }

    /// Takes a round's places in, and says whether it did. What was pinned or
    /// dragged since it began stays where the user put it.
    pub(super) fn finish_round(&mut self, round: Round) -> bool {
        if round.epoch != self.epoch {
            return false;
        }
        for (node, (&x, &y)) in self
            .nodes
            .iter_mut()
            .zip(round.layout.x.iter().zip(&round.layout.y))
        {
            (node.x, node.y) = node.pin.unwrap_or((x, y));
        }
        self.alpha = if self.warmed {
            self.alpha.max(round.alpha)
        } else {
            round.alpha
        };
        self.layout = Some(round.layout);
        self.moves += 1;
        true
    }

    /// Updates collision/drawing radii without disturbing positions when
    /// switching `Dual` / `Members` / `Activity`.
    pub(super) fn update_radii(&mut self, graph: &NetworkGraph, sizes: &Sizes<'_>) {
        for gn in &graph.nodes {
            let key = NodeRef {
                kind: gn.kind,
                id: gn.id,
            };
            if let Some(idx) = self.index_of(key) {
                self.nodes[idx].radius = node_radius(gn, sizes);
            }
        }
        self.moves += 1;
        self.reheat(0.28);
    }

    /// Re-scatters all unpinned nodes and reheats to full energy.
    pub(super) fn reseed(&mut self) {
        for (at, n) in self.nodes.iter_mut().enumerate() {
            if n.pin.is_none() {
                (n.x, n.y) = on_spiral(at, 36.0, 0.7);
            }
        }
        self.epoch += 1;
        self.moves += 1;
        self.rebuild_layout();
        self.reheat(1.0);
    }

    /// Raises simulation temperature so physics visibly settles.
    pub(super) fn reheat(&mut self, alpha: f32) {
        self.alpha = self.alpha.max(alpha.clamp(0.0, 1.0));
        self.warmed = true;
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
        self.wiring.index.get(&ref_key(key)).map(|at| *at as usize)
    }

    /// Looks up a node's world position by `NodeRef`.
    #[must_use]
    pub(super) fn pos_of(&self, key: NodeRef) -> Option<(f32, f32)> {
        let n = self.nodes.get(self.index_of(key)?)?;
        Some((n.x, n.y))
    }

    /// Whether a node is currently pinned.
    #[must_use]
    pub(super) fn is_pinned(&self, key: NodeRef) -> bool {
        self.index_of(key)
            .and_then(|i| self.nodes.get(i))
            .is_some_and(|n| n.pin.is_some())
    }

    /// Pins or unpins a node at its current coordinates.
    pub(super) fn toggle_pin(&mut self, key: NodeRef) -> bool {
        let Some(idx) = self.index_of(key) else {
            return false;
        };
        let n = &mut self.nodes[idx];
        if n.pin.take().is_some() {
            self.reheat(0.35);
            false
        } else {
            n.pin = Some((n.x, n.y));
            true
        }
    }

    /// Moves a dragged node to `(wx, wy)` and pins it there.
    pub(super) fn drag_to(&mut self, key: NodeRef, wx: f32, wy: f32) {
        if let Some(idx) = self.index_of(key) {
            let x = sanitize_coord(wx);
            let y = sanitize_coord(wy);
            let n = &mut self.nodes[idx];
            (n.x, n.y) = (x, y);
            n.pin = Some((x, y));
            self.moves += 1;
            self.reheat(0.35);
        }
    }

    /// Releases a pin on `key`.
    pub(super) fn unpin(&mut self, key: NodeRef) {
        if let Some(idx) = self.index_of(key) {
            self.nodes[idx].pin = None;
            self.reheat(0.35);
        }
    }

    /// Brings the map to rest here and now.
    #[cfg(test)]
    fn settle(&mut self) {
        if let Some(round) = self.begin_round(true) {
            self.finish_round(round.run());
        }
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

/// Puts each `fresh` node beside the middle of what it is tied to among the
/// others, and leaves it where it is if that is nothing.
fn place_beside(nodes: &mut [SimNode], fresh: &[bool], wiring: &Wiring) {
    let mut ties = vec![(0.0_f32, 0.0_f32, 0_u32); nodes.len()];
    for link in wiring.all() {
        let (source, target) = (link.source as usize, link.target as usize);
        for (new, old) in [(source, target), (target, source)] {
            if fresh[new] && !fresh[old] {
                let tie = &mut ties[new];
                tie.0 += nodes[old].x;
                tie.1 += nodes[old].y;
                tie.2 += 1;
            }
        }
    }
    for (at, (node, (x, y, count))) in nodes.iter_mut().zip(ties).enumerate() {
        if count > 0 {
            #[expect(clippy::cast_precision_loss, reason = "a count of ties and an angle")]
            let (count, angle) = (count as f32, at as f32 * GOLDEN_ANGLE);
            node.x = sanitize_coord(x / count + angle.cos() * 18.0);
            node.y = sanitize_coord(y / count + angle.sin() * 18.0);
        }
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

/// Kani bounded model checks (D109, testing-and-automation.md §9): checks
/// the camera's zoom bounds and that curves are finite, with no panic and no
/// NaN. The layout's tree has unit tests instead (`layout.rs`): Kani doesn't
/// finish on it.
#[cfg(kani)]
mod model_check {
    use super::{Camera, ZOOM_MAX, ZOOM_MIN, eval_quad_bezier, quad_arc_control, sanitize_coord};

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
}

#[cfg(test)]
mod tests {
    use kyubi_core::network_map::{MemberEdge, SpaceEdge};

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

    fn person(id: u64) -> GraphNode {
        GraphNode {
            kind: NodeKind::Person,
            ..room_node(id)
        }
    }

    fn joined(member: u64, room: u64, msgs_in_window: u64) -> MemberEdge {
        MemberEdge {
            member,
            member_kind: NodeKind::Person,
            room,
            msgs_in_window,
        }
    }

    const fn sizes(spaces: &HashMap<u64, u64>) -> Sizes<'_> {
        Sizes {
            mode: SizeMode::Dual,
            spaces,
        }
    }

    fn take(sim: &mut Simulation, graph: &NetworkGraph) {
        sim.take_graph(graph, Wiring::of(graph, &[]), &sizes(&HashMap::new()), true);
    }

    /// Two rooms, and three people who are in both.
    fn small_graph() -> NetworkGraph {
        NetworkGraph {
            nodes: vec![room_node(1), room_node(2), person(3), person(4), person(5)],
            space_edges: Vec::new(),
            member_edges: vec![
                joined(3, 1, 0),
                joined(3, 2, 7),
                joined(4, 1, 0),
                joined(4, 2, 0),
                joined(5, 1, 9),
                joined(5, 2, 2),
            ],
        }
    }

    /// A part from the front holds a line of everybody, the busiest, and the
    /// silent lines come last.
    #[test]
    fn lines_are_sorted_by_what_they_say() {
        let wiring = Wiring::of(&small_graph(), &[]);
        let order: Vec<_> = wiring
            .memberships
            .iter()
            .map(|link| (link.source, link.target))
            .collect();
        assert_eq!(order, [(2, 1), (3, 0), (4, 0), (4, 1), (2, 0), (3, 1)]);
    }

    /// The first account's two nodes are on the map when all the others come:
    /// their first frame is no pile around those two.
    #[test]
    fn many_new_nodes_do_not_start_in_one_place() {
        let mut graph = NetworkGraph {
            nodes: vec![person(3), room_node(20)],
            space_edges: Vec::new(),
            member_edges: vec![joined(3, 20, 1)],
        };
        let mut sim = Simulation::default();
        take(&mut sim, &graph);
        sim.settle();
        for room in 21..50 {
            graph.nodes.push(room_node(room));
            graph.member_edges.push(joined(3, room, 1));
        }
        take(&mut sim, &graph);
        let new = &sim.nodes[2..];
        for (at, one) in new.iter().enumerate() {
            for other in &new[at + 1..] {
                let distance = (one.x - other.x).hypot(one.y - other.y);
                assert!(distance > one.radius + other.radius, "{distance}");
            }
        }
    }

    #[test]
    fn unchanged_topology_does_not_reheat_settled_simulation() {
        let graph = small_graph();
        let mut sim = Simulation::default();
        take(&mut sim, &graph);
        sim.settle();
        assert!(!sim.is_active(), "simulation should be settled");

        // The same graph again, as after a sync that changed nothing here,
        // must keep the map still.
        take(&mut sim, &graph);
        assert!(!sim.is_active());

        // One line less is a small change, and warms it a little.
        let mut less = graph;
        less.member_edges.pop();
        take(&mut sim, &less);
        assert!(sim.is_active());
        assert!(sim.alpha < 0.3, "{}", sim.alpha);
    }

    /// A line that was swapped for another is a change, though their number
    /// is the same.
    #[test]
    fn a_swapped_line_is_a_change() {
        let mut graph = small_graph();
        graph.member_edges.remove(1);
        let mut sim = Simulation::default();
        take(&mut sim, &graph);
        sim.settle();
        graph.member_edges[0].room = 2;
        take(&mut sim, &graph);
        assert!(sim.is_active());
    }

    #[test]
    fn a_map_opens_as_it_was_left() {
        let graph = small_graph();
        let mut sim = Simulation::default();
        take(&mut sim, &graph);
        sim.settle();
        sim.toggle_pin(sim.nodes[0].key);
        let places: Vec<_> = sim.nodes.iter().map(|n| (n.x, n.y, n.pin)).collect();

        sim.close();
        assert!(sim.nodes.is_empty() && sim.layout.is_none());

        // First only the rooms are back, then everybody.
        let rooms = NetworkGraph {
            nodes: graph.nodes[..2].to_vec(),
            space_edges: Vec::new(),
            member_edges: Vec::new(),
        };
        sim.take_graph(
            &rooms,
            Wiring::of(&rooms, &[]),
            &sizes(&HashMap::new()),
            false,
        );
        assert!(!sim.is_active());
        take(&mut sim, &graph);
        assert!(!sim.is_active());
        let now: Vec<_> = sim.nodes.iter().map(|n| (n.x, n.y, n.pin)).collect();
        assert_eq!(now, places);
        assert!(sim.parked.is_none());
    }

    /// The round that took the layout along never comes back when the map is
    /// hidden meanwhile.
    #[test]
    fn a_lost_round_is_begun_again() {
        let mut sim = Simulation::default();
        take(&mut sim, &small_graph());
        drop(sim.begin_round(false));
        let round = sim.begin_round(false).expect("still warm");
        assert!(sim.finish_round(round.run()));
    }

    /// What the user does while a round is away is not undone by it, and a
    /// round for nodes that are gone is dropped.
    #[test]
    fn a_round_gives_way_to_the_user() {
        let graph = small_graph();
        let mut sim = Simulation::default();
        take(&mut sim, &graph);
        let round = sim.begin_round(false).expect("a warm map");
        let key = sim.nodes[2].key;
        sim.drag_to(key, 400.0, -30.0);
        assert!(sim.finish_round(round.run()));
        assert_eq!(sim.pos_of(key), Some((400.0, -30.0)));
        assert!(sim.is_active());

        let round = sim.begin_round(false).expect("still warm");
        take(&mut sim, &graph);
        assert!(!sim.finish_round(round.run()));
        assert!(sim.begin_round(false).is_some(), "the map goes on");
    }

    #[test]
    fn hierarchy_lines_join_a_space_and_its_rooms() {
        let mut graph = small_graph();
        graph.nodes.insert(
            0,
            GraphNode {
                kind: NodeKind::Space,
                ..room_node(9)
            },
        );
        graph.space_edges.push(SpaceEdge {
            parent: 9,
            child: 2,
            kind: SpaceEdgeKind::Canonical,
            has_opposite: false,
        });
        let mut sim = Simulation::default();
        take(&mut sim, &graph);
        let links: Vec<_> = sim
            .hierarchy()
            .iter()
            .map(|l| (l.source, l.target))
            .collect();
        assert_eq!(links, [(0, 2)]);
    }

    #[test]
    fn force_config_sanitizes_and_reset_layout_clears_pins() {
        let graph = NetworkGraph {
            nodes: vec![room_node(1), room_node(2)],
            space_edges: Vec::new(),
            member_edges: Vec::new(),
        };
        let mut sim = Simulation::default();
        take(&mut sim, &graph);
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

        sim.set_force_config(ForceConfig::default());
        assert_eq!(sim.force_config(), ForceConfig::default());

        sim.reset_layout();
        assert!(!sim.is_pinned(key));
        assert!(sim.is_active());
    }
}
