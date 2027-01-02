// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The 2D profile network map (`ViewKind::NetworkMap`,
//! [D1070](../../../docs/architecture.md#decision-records);
//! [plans/network-map.md](../../../docs/plans/network-map.md)):
//! visualizes the active profile's locally synced spaces, dual-encoded rooms
//! (memberships + msgs/day), active people, own profile accounts, directed
//! canonical vs. listed space arcs, and live message comets — with zero
//! Matrix HTTP requests.
//!
//! All discrete graph decisions (profile isolation, canonical edge
//! classification, opposing-arc flags, shared-room max merging, filtering,
//! two-stage people caps, monotone integer scores, multi-account open
//! safety, canonical hulls and keyboard stepping) live in the Verus-verified
//! `kyubi_core::network_map` (component 183). Floating-point Barnes–Hut
//! physics and GPUI canvas drawing live in [`sim`] and [`paint`] under
//! `EX-1`.

pub mod actions;
mod building;
mod draw;
mod filter;
mod find;
mod look;
mod numbers;
mod paint;
mod reading;
mod regions;
mod show;
mod shown;
pub(super) mod sim;
mod view;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    App, AppContext as _, Bounds, Context, Entity, Hsla, InteractiveElement, Pixels, Task, Window,
};
use kyubi_core::account_state::sync_phase;
use kyubi_core::gate::SyncPhase;
use kyubi_core::layout::OpenKind;
use kyubi_core::map_view::{Spot, Way, nearest_towards};
use kyubi_core::network_map::{
    AccountObs, ActivityWindow, Filter, GraphNode, LabelMode, NetworkGraph, NodeKind, NodeRef,
    OpenDecision, RoomObs, SizeMode, SpaceEdgeKind, StepDir, cycle_label_mode, next_size_mode,
    open_room_decision, step_selection,
};
use kyubi_core::reruns::{Reruns, Told};
use kyubi_core::tasks::Item as TaskItem;
use kyubi_core::timing::{Draw, GapBounds, fan_out_schedule};
use kyubi_matrix::account::actor::{AccountState, Command};
use kyubi_matrix::account::network_map::{
    NetworkMapSnapshot, NetworkMembersSyncProgress, NetworkPulse,
};
use kyubi_matrix::account::rows::{Membership, RoomKey};
use kyubi_matrix::key_pool::{FAN_OUT_MAX_GAP_MS, FAN_OUT_MIN_GAP_MS};
use kyubi_settings::groups::{
    NetworkMap as NetworkMapSettings, NetworkMapLabels, NetworkMapSizeMode, NetworkMapWindow,
};
use tokio::sync::{mpsc, oneshot, watch};

use self::building::{Built, Parts};
use self::paint::NetworkMapCanvas;
use self::reading::AccountReading;
use self::regions::{Insides, Outlines, Outlining, fineness};
use self::sim::{Camera, ForceConfig, MAX_PULSES, Pulse, Ripple, Round, Simulation, Sizes};
use super::Workspace;
use super::tasks::{About, What};
use crate::accounts::Reader;
use crate::settings::SettingsGlobal;
use crate::theme::IdentityPalette;
use crate::views::ViewKind;

/// Scheduled per-account turn for opt-in member-list syncing (D1071, D11).
type SyncTurn = (
    usize,
    u32,
    Option<oneshot::Sender<()>>,
    mpsc::UnboundedReceiver<NetworkMembersSyncProgress>,
    usize,
);

/// Frame interval (~30 fps) for smooth physics settle and live signal comets.
const ANIM_STEP: Duration = Duration::from_millis(33);

/// The colours of the map's nodes, and what they were chosen from.
#[derive(Default)]
struct NodeColours {
    palette: Option<Arc<IdentityPalette>>,
    text: Hsla,
    nodes: Rc<[Hsla]>,
}

/// Steps of the layout and the outlines after them, to compute away from the
/// interface's thread.
struct Begun {
    round: Round,
    outlining: Option<Outlining>,
}

/// What came of a [`Begun`]: the round, and the outlines with their fineness.
struct Done {
    round: Round,
    outlines: Option<(f32, Outlines)>,
}

impl Begun {
    fn run(self) -> Done {
        let round = self.round.run();
        let outlines = self.outlining.map(|outlining| {
            let outlines = outlining.draw(|at| round.place(at));
            (outlining.fineness, outlines)
        });
        Done { round, outlines }
    }
}

/// The outlines of spaces, and what they were made for.
#[derive(Default)]
struct DrawnOutlines {
    /// [`Simulation::moves`] then, and the bits of the fineness.
    made_for: Option<(u64, u32)>,
    spaces: Rc<Outlines>,
}

/// UI metadata for a merged room or space node (never logged in `Debug`).
#[derive(Clone, Default)]
pub(super) struct RoomMeta {
    pub(super) name: String,
    pub(super) colour_seed: u64,
    pub(super) is_space: bool,
    /// Active-profile account indices that have this as a direct chat.
    pub(super) direct_to: HashSet<usize>,
    pub(super) encrypted: bool,
    /// Active-profile account indices that observe this room or space.
    pub(super) seen_by_accounts: HashSet<usize>,
    /// Active-profile account indices whose local store already holds this
    /// room's full member list (`Room::are_members_synced()`, D1071).
    pub(super) members_synced_by: HashSet<usize>,
    /// Per-account `RoomKey` so opening as account `idx` opens that actor's timeline.
    pub(super) keys: HashMap<usize, RoomKey>,
    /// Its picture, from the first account that knows of one.
    picture: Option<look::Pictured>,
}

impl RoomMeta {
    /// Whether this is a direct chat: to the one account that the map is
    /// narrowed to, or else to any.
    fn is_direct(&self, under: Option<usize>) -> bool {
        under.map_or(!self.direct_to.is_empty(), |account| {
            self.direct_to.contains(&account)
        })
    }
}

/// UI metadata for a merged person node.
pub(super) struct PersonMeta {
    pub(super) name: Arc<str>,
    pub(super) colour_seed: u64,
    picture: Option<look::Pictured>,
}

/// UI metadata for an own active-profile account node.
#[derive(Clone, Default)]
pub(super) struct AccountMeta {
    /// Neutral label (`"Account N"`) for accessible labels and snapshots (D92).
    pub(super) label: String,
    /// Drawn display name for eye rendering (`Reader::Eye`).
    pub(super) drawn_name: String,
    pub(super) colour_seed: u64,
    pub(super) paused: bool,
}

/// Pointer pan drag origin.
#[derive(Clone, Copy)]
pub(super) struct PanDrag {
    pub(super) start_x: f32,
    pub(super) start_y: f32,
    pub(super) cam_tx: f32,
    pub(super) cam_ty: f32,
    pub(super) moved: bool,
    /// Whether a press that moves nothing takes the selection away: one on
    /// the free canvas, not one that may have hit a node.
    pub(super) clears: bool,
}

/// Pointer node drag state.
#[derive(Clone, Copy)]
pub(super) struct NodeDrag {
    pub(super) node: NodeRef,
    pub(super) start_wx: f32,
    pub(super) start_wy: f32,
    pub(super) moved: bool,
}

/// Selected node summary exposed in [`NetworkMapSnap`] (zero Matrix IDs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectedNodeSnap {
    /// `account`, `space`, `room`, or `person`.
    pub kind: &'static str,
    /// Opaque profile-interned handle.
    pub id: u64,
    /// Visible label (redacted in non-fixture automation snapshots).
    pub label: String,
    /// Total joined memberships (for rooms/spaces) or connected rooms.
    pub members: u64,
    /// Window-normalized messages per day in tenths.
    pub msgs_per_day_tenths: u64,
    /// Normalized membership score (`0..=1000`).
    pub member_score: u16,
    /// Normalized activity score (`0..=1000`).
    pub activity_score: u16,
    /// Whether this node is manually pinned.
    pub pinned: bool,
    /// 1-based positions of active-profile accounts that observe this node.
    pub seen_by: Vec<usize>,
    /// Count of canonical parent spaces.
    pub canonical_parents: usize,
    /// Count of non-canonical listed spaces.
    pub listed_parents: usize,
}

/// Semantic snapshot of the Network Map panel for `kyubi-ctl` and tests
/// (D25, D22: carries zero Matrix identifiers).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkMapSnap {
    /// Visible space count.
    pub spaces: usize,
    /// Visible room count.
    pub rooms: usize,
    /// Visible person count.
    pub people: usize,
    /// Visible own-account count.
    pub accounts: usize,
    /// Visible canonical space edges.
    pub canonical_edges: usize,
    /// Visible non-canonical listed space edges.
    pub listed_edges: usize,
    /// Lines between two people.
    pub people_lines: usize,
    /// How many nodes the map is narrowed to, with their connections; 0 when
    /// it shows everything.
    pub chosen: usize,
    /// How many connections from a chosen node are shown.
    pub connections: u32,
    /// How many nodes the user hid.
    pub hidden: usize,
    /// Direct chats as `lines`, as `rooms`, or `hidden`.
    pub direct_chats: &'static str,
    /// Whether replies and mentions are lines between people.
    pub talk_lines: bool,
    /// Whether every node is a circle.
    pub circles: bool,
    /// Whether a node's colour says what it is.
    pub type_colours: bool,
    /// Whether nodes show their pictures.
    pub pictures: bool,
    /// Whether a space's size counts the members of its rooms.
    pub space_rooms: bool,
    /// 1-based filtered account, or `None` for all accounts.
    pub account_filter: Option<usize>,
    /// `dual`, `members`, or `activity`.
    pub size_mode: &'static str,
    /// `24h`, `7d`, `30d`, or `all`.
    pub window: &'static str,
    /// `auto`, `all`, or `none`.
    pub labels: &'static str,
    /// Whether space hierarchy arcs are shown.
    pub show_hierarchy: bool,
    /// Whether canonical space hulls are shown.
    pub show_hulls: bool,
    /// Whether locally observed people are shown.
    pub show_people: bool,
    /// Whether live message signal comets are enabled.
    pub live_signals: bool,
    /// Whether local activity coverage is partial.
    pub activity_partial: bool,
    /// Visible rooms and spaces whose full member list is locally cached (D1071).
    pub members_synced_rooms: usize,
    /// Total visible rooms and spaces in the current view (D1071).
    pub members_total_rooms: usize,
    /// Whether an opt-in member-list fetch is currently running (D1071).
    pub syncing_members: bool,
    /// Current camera zoom percentage.
    pub zoom_pct: u32,
    /// Whether the right-hand inspector is open.
    pub inspector_open: bool,
    /// Pending multi-account open choices (1-based account indices), if asking.
    pub choosing_account: Vec<usize>,
    /// Currently selected node summary, if any.
    pub selected: Option<SelectedNodeSnap>,
}

/// Workspace-owned state of the active profile's Network Map panel.
pub(super) struct NetworkMapUi {
    /// 0-based filtered account index, or `None` for all profile accounts.
    pub(super) account_filter: Option<usize>,
    pub(super) size_mode: SizeMode,
    pub(super) window: ActivityWindow,
    pub(super) show_hierarchy: bool,
    pub(super) show_hulls: bool,
    pub(super) show_people: bool,
    pub(super) labels: LabelMode,
    pub(super) live_signals: bool,
    pub(super) max_people_per_room: usize,
    pub(super) max_people_total: usize,
    /// How the numbers of the controls are being changed.
    pub(super) numbers: numbers::NumbersUi,
    /// The search by name.
    find: find::FindUi,
    /// The settings as last read. A choice made in the panel stays until the
    /// setting behind it changes.
    pub(super) settings: Option<NetworkMapSettings>,
    /// Lines between people and rooms drawn at once.
    pub(super) max_lines: usize,
    /// What the user chose to see and to hide.
    choice: filter::Choice,
    /// How the nodes look.
    look: look::Look,

    /// Last collected per-account local snapshots (keyed by 0-based account index)
    /// tagged with the [`ActivityWindow`] whose cutoff produced their counts.
    pub(super) snapshots: HashMap<usize, (ActivityWindow, Arc<NetworkMapSnapshot>)>,
    /// Verified graph output from `kyubi_core::network_map::build_graph`.
    pub(super) graph: NetworkGraph,
    /// Lines between two people.
    lines_between: Vec<filter::PeopleLine>,
    /// The direct chats that are such lines, by room.
    chats: BTreeMap<u64, filter::Chat>,
    /// The members each space's size counts.
    space_sizes: HashMap<u64, u64>,
    /// Precomputed `room_id -> NodeKind` (Room vs. Space) for `O(1)` painting.
    pub(super) room_kinds: HashMap<u64, NodeKind>,
    /// What lies in the outline of each space.
    outlines: Arc<Insides>,
    /// The outlines as they were last made.
    drawn_outlines: RefCell<DrawnOutlines>,
    /// What the nodes were last drawn in.
    colours: RefCell<NodeColours>,
    /// Total distinct non-own people observed across visible rooms before
    /// `max_people_per_room` / `max_people_total` capping.
    pub(super) observed_people: usize,
    pub(super) room_meta: HashMap<u64, RoomMeta>,
    pub(super) person_meta: HashMap<u64, PersonMeta>,
    pub(super) account_meta: HashMap<u64, AccountMeta>,
    pub(super) activity_partial: bool,

    /// Isolated GPUI entity that owns canvas painting so 30 fps physics/signal
    /// ticks and mouse hover/pan never re-render the rest of `Workspace`.
    canvas_entity: RefCell<Option<Entity<NetworkMapCanvas>>>,
    sim: Simulation,
    camera: Camera,
    /// Whether the whole map was brought into view once, or the user moved it.
    /// Until then the view follows the map as it settles.
    pub(super) fitted_once: bool,
    pub(super) canvas_size: (f32, f32),
    /// Last painted canvas bounds in window coordinates (updated in canvas prepaint).
    pub(super) canvas_bounds: Rc<Cell<Bounds<Pixels>>>,

    pub(super) selected: Option<NodeRef>,
    pub(super) hovered: Option<NodeRef>,
    /// What the map was asked to show and has not found yet.
    wanted: Option<show::Sought>,
    /// The node kept in the middle while the map settles, until the user
    /// moves the view.
    followed: Option<NodeRef>,
    pub(super) dragging: Option<NodeDrag>,
    pub(super) panning: Option<PanDrag>,
    pub(super) inspector_open: bool,
    pub(super) controls_open: bool,
    pub(super) legend_open: bool,
    /// When opening a room visible to 2+ accounts under `All accounts`,
    /// stores `(node_id, eligible_0_based_account_indices)`; the node is the
    /// room, or the person of a direct chat drawn as a line.
    pub(super) choosing_account: Option<(u64, Vec<usize>)>,

    pulses: Vec<Pulse>,
    ripples: Vec<Ripple>,
    pub(super) room_flash: HashMap<u64, f32>,
    pub(super) reduced_motion: bool,

    /// Each account's reading of its rooms, by 0-based index.
    reads: HashMap<usize, AccountReading>,
    pub(super) watching_pulses: HashSet<usize>,
    pub(super) backgrounded: bool,
    pub(super) syncing_members: bool,
    pub(super) sync_members_done: usize,
    pub(super) sync_members_failed: usize,
    pub(super) sync_members_total: usize,
    sync_members_task_id: Option<u64>,
    sync_members_reported_done: usize,
    sync_members_reported_failed: usize,
    sync_members_task_steps: usize,
    sync_members_cancels: HashMap<usize, watch::Sender<bool>>,
    sync_members_task: Option<Task<()>>,
    /// Whether a graph is being built in the background, and another owed.
    builds: Reruns,
    build_task: Option<Task<()>>,
    anim_task: Option<Task<()>>,
    build_generation: u64,
}

impl NetworkMapUi {
    /// Takes over how large each node is now.
    fn resize(&mut self) {
        let sizes = Sizes {
            mode: self.size_mode,
            spaces: &self.space_sizes,
        };
        self.sim.update_radii(&self.graph, &sizes);
    }

    /// What the outlines of spaces are made from, besides where the nodes
    /// are; nothing where they aren't shown.
    fn outlining(&self) -> Option<Outlining> {
        let nodes = &self.sim.nodes;
        let places = self.outlines.places.iter();
        self.show_hulls.then(|| Outlining {
            insides: Arc::clone(&self.outlines),
            radii: places
                .map_while(|at| nodes.get(*at).map(|node| node.radius))
                .collect(),
            fineness: fineness(self.camera.zoom),
        })
    }

    /// Begins a round of the layout, and the outlines after it.
    fn begin_round(&mut self, to_rest: bool) -> Option<Begun> {
        let outlining = self.outlining();
        let round = self.sim.begin_round(to_rest)?;
        Some(Begun { round, outlining })
    }

    /// Keeps outlines that were made for where the nodes are now.
    fn keep_outlines(&self, fineness: f32, spaces: Outlines) -> Rc<Outlines> {
        let spaces = Rc::new(spaces);
        *self.drawn_outlines.borrow_mut() = DrawnOutlines {
            made_for: Some((self.sim.moves(), fineness.to_bits())),
            spaces: Rc::clone(&spaces),
        };
        spaces
    }

    /// The outlines of spaces. Made here only where no round of the layout
    /// has brought them along: after a zoom, or a node was dragged.
    fn outlines_now(&self) -> Rc<Outlines> {
        let fineness = fineness(self.camera.zoom);
        let kept = self.drawn_outlines.borrow();
        if kept.made_for == Some((self.sim.moves(), fineness.to_bits())) {
            return Rc::clone(&kept.spaces);
        }
        drop(kept);
        let Some(outlining) = self.outlining() else {
            return Rc::default();
        };
        let nodes = &self.sim.nodes;
        let spaces = outlining.draw(|at| nodes.get(at).map(|node| (node.x, node.y)));
        self.keep_outlines(fineness, spaces)
    }

    /// Takes in a round of the layout and the outlines that came with it, and
    /// says whether it did.
    fn finish_round(&mut self, done: Done) -> bool {
        let taken = self.sim.finish_round(done.round);
        if let Some((fineness, spaces)) = done.outlines
            && taken
        {
            self.keep_outlines(fineness, spaces);
        }
        taken
    }

    /// Gives back everything the map only needs while it is shown: the graph,
    /// names, each account's answer, the layout and the canvas. Kept are the
    /// user's choices, the view and where the nodes were, so that it opens as
    /// it was left, and a running fetch of member lists (D1280).
    fn release(&mut self) {
        let mut old = std::mem::take(self);
        old.sim.close();
        *self = Self {
            // The user's choices.
            account_filter: old.account_filter,
            size_mode: old.size_mode,
            window: old.window,
            show_hierarchy: old.show_hierarchy,
            show_hulls: old.show_hulls,
            show_people: old.show_people,
            labels: old.labels,
            live_signals: old.live_signals,
            max_people_per_room: old.max_people_per_room,
            max_people_total: old.max_people_total,
            max_lines: old.max_lines,
            choice: old.choice,
            look: old.look,
            settings: old.settings,
            // An answer that is on its way is still waited for.
            reads: old.reads,
            inspector_open: old.inspector_open,
            controls_open: old.controls_open,
            legend_open: old.legend_open,
            selected: old.selected,
            sim: old.sim,
            camera: old.camera,
            fitted_once: old.fitted_once,
            canvas_size: old.canvas_size,
            canvas_bounds: old.canvas_bounds,
            reduced_motion: old.reduced_motion,
            // What goes on without the map.
            watching_pulses: old.watching_pulses,
            backgrounded: old.backgrounded,
            syncing_members: old.syncing_members,
            sync_members_done: old.sync_members_done,
            sync_members_failed: old.sync_members_failed,
            sync_members_total: old.sync_members_total,
            sync_members_task_id: old.sync_members_task_id,
            sync_members_reported_done: old.sync_members_reported_done,
            sync_members_reported_failed: old.sync_members_reported_failed,
            sync_members_task_steps: old.sync_members_task_steps,
            sync_members_cancels: old.sync_members_cancels,
            sync_members_task: old.sync_members_task,
            build_generation: old.build_generation.wrapping_add(1),
            ..Self::default()
        };
    }

    /// Whether anything is held that [`NetworkMapUi::release`] gives back.
    #[cfg(test)]
    pub(super) fn holds_data(&self) -> bool {
        !self.graph.nodes.is_empty()
            || !self.sim.nodes.is_empty()
            || !self.snapshots.is_empty()
            || !self.room_meta.is_empty()
            || !self.person_meta.is_empty()
            || !self.account_meta.is_empty()
            || !self.outlines.places.is_empty()
            || !self.drawn_outlines.borrow().spaces.is_empty()
            || !self.lines_between.is_empty()
            || !self.chats.is_empty()
            || !self.room_kinds.is_empty()
    }

    /// Precomputed `NodeKind` (`Space` or `Room`) for a room/space ID in `O(1)`.
    pub(super) fn room_kind(&self, id: u64) -> NodeKind {
        self.room_kinds.get(&id).copied().unwrap_or(NodeKind::Room)
    }

    /// How many lines between people and rooms there are, and how many of
    /// them are drawn at most.
    pub(super) fn lines(&self) -> (usize, usize) {
        let all = self.sim.memberships().len();
        (all, all.min(self.max_lines))
    }

    /// The node the pointer is on, or else the selected one.
    fn focus(&self) -> Option<NodeRef> {
        self.hovered.or(self.selected)
    }

    /// Current force-directed tuning parameters.
    #[must_use]
    const fn force_config(&self) -> ForceConfig {
        self.sim.force_config()
    }

    /// Whether the physics simulation still has active energy (used by reduced-motion view tests).
    #[cfg(test)]
    pub(super) fn sim_is_active(&self) -> bool {
        self.sim.is_active()
    }

    /// Currently active pulse sender nodes (used by pulse attribution view tests).
    #[cfg(test)]
    pub(super) fn pulse_senders(&self) -> Vec<NodeRef> {
        self.pulses.iter().map(|p| p.from).collect()
    }

    /// Active Background Tasks ID for an in-flight member-list fetch (for tests).
    #[cfg(test)]
    pub(super) const fn sync_members_task_id(&self) -> Option<u64> {
        self.sync_members_task_id
    }
}

impl Default for NetworkMapUi {
    fn default() -> Self {
        Self {
            account_filter: None,
            size_mode: SizeMode::Dual,
            window: ActivityWindow::Days7,
            show_hierarchy: true,
            show_hulls: true,
            show_people: true,
            labels: LabelMode::Auto,
            live_signals: true,
            max_people_per_room: 50,
            max_people_total: 1500,
            numbers: numbers::NumbersUi::default(),
            find: find::FindUi::default(),
            settings: None,
            max_lines: 20_000,
            choice: filter::Choice::default(),
            snapshots: HashMap::new(),
            graph: NetworkGraph {
                nodes: Vec::new(),
                space_edges: Vec::new(),
                member_edges: Vec::new(),
            },
            lines_between: Vec::new(),
            chats: BTreeMap::new(),
            room_kinds: HashMap::new(),
            outlines: Arc::default(),
            drawn_outlines: RefCell::default(),
            space_sizes: HashMap::new(),
            look: look::Look {
                pictures: true,
                ..look::Look::default()
            },
            colours: RefCell::default(),
            observed_people: 0,
            room_meta: HashMap::new(),
            person_meta: HashMap::new(),
            account_meta: HashMap::new(),
            activity_partial: false,
            canvas_entity: RefCell::new(None),
            sim: Simulation::default(),
            camera: Camera::default(),
            fitted_once: false,
            canvas_size: (960.0, 560.0),
            canvas_bounds: Rc::new(Cell::new(Bounds::default())),
            selected: None,
            hovered: None,
            wanted: None,
            followed: None,
            dragging: None,
            panning: None,
            inspector_open: true,
            controls_open: false,
            legend_open: false,
            choosing_account: None,
            pulses: Vec::new(),
            ripples: Vec::new(),
            room_flash: HashMap::new(),
            reduced_motion: false,
            reads: HashMap::new(),
            watching_pulses: HashSet::new(),
            backgrounded: false,
            syncing_members: false,
            sync_members_done: 0,
            sync_members_failed: 0,
            sync_members_total: 0,
            sync_members_task_id: None,
            sync_members_reported_done: 0,
            sync_members_reported_failed: 0,
            sync_members_task_steps: 0,
            sync_members_cancels: HashMap::new(),
            sync_members_task: None,
            builds: Reruns::default(),
            build_task: None,
            anim_task: None,
            build_generation: 0,
        }
    }
}

/// Registers every `network_map::*` action handler on the workspace root (D25).
pub(super) fn on_actions<E: InteractiveElement>(root: E, cx: &Context<'_, Workspace>) -> E {
    let root = look::on_actions(numbers::on_actions(find::on_actions(root, cx), cx), cx);
    shown::on_actions(show::on_actions(root, cx), cx)
        .on_action(cx.listener(|this, _: &actions::Open, w, cx| this.open_network_map(w, cx)))
        .on_action(cx.listener(|this, _: &actions::Toggle, w, cx| this.toggle_network_map(w, cx)))
        .on_action(cx.listener(|this, _: &actions::StepNext, _, cx| {
            this.step_network_selection(StepDir::Next, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::StepPrev, _, cx| {
            this.step_network_selection(StepDir::Prev, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::StepSpaceNext, _, cx| {
            this.step_network_selection(StepDir::SpaceNext, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::StepSpacePrev, _, cx| {
            this.step_network_selection(StepDir::SpacePrev, cx);
        }))
        .on_action(cx.listener(|this, a: &actions::SelectNode, _, cx| {
            let target = NodeRef {
                kind: a.kind.into_core(),
                id: a.id,
            };
            this.select_network_node(Some(target), true, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::OpenSelected, w, cx| {
            this.open_selected_network_room(w, cx);
        }))
        .on_action(cx.listener(|this, a: &actions::OpenSelectedAs, w, cx| {
            if let Some(acct) = a.account.checked_sub(1) {
                this.open_selected_network_room_as(acct, w, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &actions::TogglePin, _, cx| {
            if let Some(sel) = this.network_map.selected {
                this.network_map.sim.toggle_pin(sel);
                this.settle_or_animate_network(cx);
                this.network_map_acted(cx);
            }
        }))
        .on_action(cx.listener(|this, a: &actions::SetAccountFilter, _, cx| {
            let filter = a
                .account
                .and_then(|n| n.checked_sub(1))
                .filter(|&i| this.accounts.get(i).is_some_and(|acct| !acct.removed));
            this.network_map.account_filter = filter;
            this.network_map.choosing_account = None;
            this.rebuild_network_map_graph(cx);
            this.network_map_acted(cx);
        }))
        .on_action(cx.listener(|this, a: &actions::SetSizeMode, _, cx| {
            this.network_map.size_mode = a.mode.into_core();
            this.network_map.resize();
            this.settle_or_animate_network(cx);
            this.network_map_acted(cx);
        }))
        .on_action(cx.listener(|this, _: &actions::NextSizeMode, _, cx| {
            this.network_map.size_mode = next_size_mode(this.network_map.size_mode);
            this.network_map.resize();
            this.settle_or_animate_network(cx);
            this.network_map_acted(cx);
        }))
        .on_action(cx.listener(|this, a: &actions::SetWindow, _, cx| {
            let next = a.window.into_core();
            if this.network_map.window != next {
                this.network_map.window = next;
                this.collect_network_map_now(cx);
                this.rebuild_network_map_graph(cx);
            }
            this.network_map_acted(cx);
        }))
        .on_action(cx.listener(|this, _: &actions::ToggleHierarchy, _, cx| {
            this.network_map.show_hierarchy = !this.network_map.show_hierarchy;
            this.network_map_acted(cx);
        }))
        .on_action(cx.listener(|this, _: &actions::ToggleHulls, _, cx| {
            this.network_map.show_hulls = !this.network_map.show_hulls;
            this.network_map_acted(cx);
        }))
        .on_action(cx.listener(|this, _: &actions::TogglePeople, _, cx| {
            this.network_map.show_people = !this.network_map.show_people;
            this.rebuild_network_map_graph(cx);
            this.network_map_acted(cx);
        }))
        .on_action(cx.listener(|this, _: &actions::CycleLabels, _, cx| {
            this.network_map.labels = cycle_label_mode(this.network_map.labels);
            this.network_map_acted(cx);
        }))
        .on_action(cx.listener(|this, a: &actions::SetLabels, _, cx| {
            this.network_map.labels = a.labels.into_core();
            this.network_map_acted(cx);
        }))
        .on_action(cx.listener(|this, _: &actions::ToggleSignals, _, cx| {
            this.network_map.live_signals = !this.network_map.live_signals;
            if !this.network_map.live_signals {
                this.network_map.pulses.clear();
                this.network_map.ripples.clear();
                this.network_map.room_flash.clear();
            }
            this.sync_network_pulse_watch(cx);
            this.network_map_acted(cx);
        }))
        .on_action(cx.listener(|this, _: &actions::BurstSignals, _, cx| {
            this.burst_network_signals(cx);
        }))
        .on_action(cx.listener(|this, _: &actions::ZoomIn, _, cx| {
            let (w, h) = this.network_canvas_dims();
            this.network_map.camera.zoom_around(w * 0.5, h * 0.5, 1.22);
            this.network_map.fitted_once = true;
            this.network_map_acted(cx);
        }))
        .on_action(cx.listener(|this, _: &actions::ZoomOut, _, cx| {
            let (w, h) = this.network_canvas_dims();
            this.network_map
                .camera
                .zoom_around(w * 0.5, h * 0.5, 1.0 / 1.22);
            this.network_map.fitted_once = true;
            this.network_map_acted(cx);
        }))
        .on_action(cx.listener(|this, _: &actions::Fit, _, cx| {
            let (w, h) = this.network_canvas_dims();
            this.network_map.camera = this.network_map.sim.fit(w, h);
            this.network_map.followed = None;
            this.network_map.fitted_once = true;
            this.network_map_acted(cx);
        }))
        .on_action(cx.listener(|this, _: &actions::Reseed, _, cx| {
            this.network_map.sim.reseed();
            this.network_map.fitted_once = false;
            this.fit_network_map_once();
            this.settle_or_animate_network(cx);
            this.network_map.followed = None;
            this.network_map_acted(cx);
        }))
        .on_action(cx.listener(|this, _: &actions::ResetLayout, _, cx| {
            this.network_map.sim.reset_layout();
            this.network_map.fitted_once = false;
            this.fit_network_map_once();
            this.settle_or_animate_network(cx);
            this.network_map.followed = None;
            this.network_map_acted(cx);
        }))
        .on_action(cx.listener(|this, a: &actions::StepTowards, _, cx| {
            this.step_network_towards(a.direction, cx);
        }))
        .on_action(cx.listener(|this, a: &actions::Pan, _, cx| {
            this.pan_network_map(a.direction, cx);
        }))
        .on_action(
            cx.listener(|this, _: &actions::ToggleControls, window, cx| {
                let open = !this.network_map.controls_open;
                this.select_map_number(None, window, cx);
                this.network_map.controls_open = open;
                this.network_map_acted(cx);
            }),
        )
        .on_action(cx.listener(|this, _: &actions::ToggleInspector, _, cx| {
            this.network_map.inspector_open = !this.network_map.inspector_open;
            this.network_map_acted(cx);
        }))
        .on_action(cx.listener(|this, _: &actions::ToggleLegend, _, cx| {
            this.network_map.legend_open = !this.network_map.legend_open;
            this.network_map_acted(cx);
        }))
        .on_action(cx.listener(|this, _: &actions::ClearSelection, _, cx| {
            this.network_map.choosing_account = None;
            if this.network_map.selected.is_some() {
                this.network_map.selected = None;
            } else {
                this.network_map.controls_open = false;
            }
            this.network_map_acted(cx);
        }))
        .on_action(
            cx.listener(|this, _: &actions::CancelChooseAccount, _, cx| {
                this.network_map.choosing_account = None;
                this.network_map_acted(cx);
            }),
        )
        .on_action(cx.listener(|this, _: &actions::SyncMembers, _, cx| {
            this.sync_network_members(cx);
        }))
        .on_action(cx.listener(|this, _: &actions::CancelSyncMembers, _, cx| {
            this.cancel_network_member_sync_with_cx(cx);
            this.network_map_acted(cx);
        }))
}

impl Workspace {
    /// Opens or focuses `ViewKind::NetworkMap` in the centre workspace.
    pub(super) fn open_network_map(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.load_network_map_defaults(cx);
        self.network_map.reduced_motion = cx.reduce_motion();
        let was_open = self.network_map_is_open();
        self.open_in_preview(ViewKind::NetworkMap.facts(), window, cx);
        if was_open {
            self.on_network_map_opened(cx);
        }
        self.network_map_acted(cx);
    }

    /// Initializes, watches pulses, collects snapshots, and builds the graph
    /// whenever `ViewKind::NetworkMap` becomes open (via `open_network_map`,
    /// layout restore, `OpenLayout`, or `ReopenClosed`).
    pub(super) fn on_network_map_opened(&mut self, cx: &mut Context<'_, Self>) {
        self.load_network_map_defaults(cx);
        self.network_map.reduced_motion = cx.reduce_motion();
        self.sync_network_pulse_watch(cx);
        self.collect_network_map_now(cx);
        self.rebuild_network_map_graph(cx);
    }

    /// Whether this workspace is foregrounded (shown on stage, or standalone in tests).
    fn network_map_is_foreground(&self) -> bool {
        !self.network_map.backgrounded && (self.stage.is_none() || self.shown)
    }

    /// Gives back what the map holds here, and has each account forget the
    /// members it read for it.
    fn release_network_map(&mut self) {
        self.leave_network_reading();
        self.network_map.release();
        for index in self.live_accounts() {
            if let Some(account) = self.accounts.get(index) {
                // One that has stopped holds nothing any more.
                let _gone = account.handle.command(Command::LeaveNetworkMap);
            }
        }
    }

    /// Gives back the map's memory when its last panel closes.
    pub(super) fn network_map_closed(&mut self) {
        self.cancel_network_member_sync();
        self.release_network_map();
    }

    /// Stops pulse watching and background tasks, and gives back the map's
    /// memory, when another profile takes the window (D134).
    pub(super) fn network_map_step_back(&mut self, cx: &App) {
        self.network_map.backgrounded = true;
        self.cancel_network_member_sync();
        self.release_network_map();
        self.sync_network_pulse_watch(cx);
    }

    /// Resumes pulse watching and refreshes stale snapshots when this profile comes forward.
    pub(super) fn network_map_come_forward(&mut self, cx: &mut Context<'_, Self>) {
        self.network_map.backgrounded = false;
        self.network_map.reduced_motion = cx.reduce_motion();
        self.sync_network_pulse_watch(cx);
        if self.network_map_is_open() {
            self.collect_network_map_now(cx);
            self.rebuild_network_map_graph(cx);
        }
    }

    /// Stops all pulse watches and cancels network map tasks on profile retire / quit.
    pub(super) fn network_map_stop_all(&mut self) {
        self.network_map.backgrounded = true;
        self.cancel_network_member_sync();
        self.release_network_map();
        for index in self.network_map.watching_pulses.drain() {
            if let Some(account) = self.accounts.get(index) {
                let _gone = account
                    .handle
                    .command(Command::WatchNetworkPulses { enabled: false });
            }
        }
    }

    /// Wires a newly started account into live pulse watching and collection.
    pub(super) fn network_map_account_added(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        self.sync_network_pulse_watch(cx);
        if self.network_map_is_open() {
            self.network_map_told(index, Told::Asked, cx);
            self.rebuild_network_map_graph(cx);
        }
    }

    /// Re-watches pulses and re-collects after an account's actor is replaced (reroute).
    pub(super) fn network_map_actor_replaced(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        self.cancel_network_member_sync_for(index);
        self.network_map.watching_pulses.remove(&index);
        self.network_map.snapshots.remove(&index);
        // The actor that read is gone, and its reading with it.
        self.network_map.reads.remove(&index);
        self.sync_network_pulse_watch(cx);
        if self.network_map_is_open() {
            self.network_map_told(index, Told::Asked, cx);
            self.rebuild_network_map_graph(cx);
        }
    }

    /// Clears stale snapshots, pulse tracking, filter, and pending chooser when
    /// an account is removed or its actor stops.
    pub(super) fn forget_network_map_account(
        &mut self,
        index: usize,
        removed: bool,
        cx: &mut Context<'_, Self>,
    ) {
        self.cancel_network_member_sync_for(index);
        self.network_map.snapshots.remove(&index);
        self.network_map.reads.remove(&index);
        self.network_map.watching_pulses.remove(&index);
        if removed && self.network_map.account_filter == Some(index) {
            self.network_map.account_filter = None;
        }
        if self
            .network_map
            .choosing_account
            .as_ref()
            .is_some_and(|(_, choices)| choices.contains(&index))
        {
            self.network_map.choosing_account = None;
        }
        if self.network_map_is_open() {
            self.rebuild_network_map_graph(cx);
            cx.notify();
        }
    }

    /// Synchronizes `Command::WatchNetworkPulses` per active-profile actor so
    /// live message signals only stream while the map is open, foregrounded,
    /// live, and not under reduced motion.
    pub(super) fn sync_network_pulse_watch(&mut self, cx: &App) {
        let reduced = cx.reduce_motion();
        self.network_map.reduced_motion = reduced;
        let active_open = self.network_map_is_open() && self.network_map_is_foreground();
        if !active_open {
            self.network_map.anim_task = None;
            self.leave_network_reading();
        }
        let want = active_open && self.network_map.live_signals && !reduced;
        if !want {
            for index in self.network_map.watching_pulses.drain() {
                if let Some(account) = self.accounts.get(index).filter(|a| !a.removed) {
                    let _gone = account
                        .handle
                        .command(Command::WatchNetworkPulses { enabled: false });
                }
            }
            return;
        }
        let live = self.live_accounts();
        let drop_list: Vec<usize> = self
            .network_map
            .watching_pulses
            .iter()
            .copied()
            .filter(|idx| !live.contains(idx))
            .collect();
        for index in drop_list {
            self.network_map.watching_pulses.remove(&index);
            if let Some(account) = self.accounts.get(index).filter(|a| !a.removed) {
                let _gone = account
                    .handle
                    .command(Command::WatchNetworkPulses { enabled: false });
            }
        }
        for index in live {
            if self.network_map.watching_pulses.contains(&index) {
                continue;
            }
            if let Some(account) = self.accounts.get(index)
                && account
                    .handle
                    .command(Command::WatchNetworkPulses { enabled: true })
                    .is_ok()
            {
                self.network_map.watching_pulses.insert(index);
            }
        }
    }

    /// Lets a warm map settle: at about 30 frames a second, or unseen under
    /// reduced motion.
    pub(super) fn settle_or_animate_network(&mut self, cx: &mut Context<'_, Self>) {
        self.network_map.reduced_motion = cx.reduce_motion();
        self.ensure_network_anim(cx);
    }

    /// Toggles `ViewKind::NetworkMap`: closes it if already open, otherwise opens it.
    pub(super) fn toggle_network_map(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(panel) = self.layout.find(ViewKind::NetworkMap.key()) {
            self.cancel_network_member_sync_with_cx(cx);
            self.edited(window, cx, |l| l.close(panel));
            self.sync_network_pulse_watch(cx);
            cx.notify();
        } else {
            self.open_network_map(window, cx);
        }
    }

    /// Cancels any running opt-in network-map member-list fetch (D1071) without
    /// requiring `cx` (used from layout close and stop-all paths).
    pub(super) fn cancel_network_member_sync(&mut self) {
        for (_, cancel) in self.network_map.sync_members_cancels.drain() {
            let _gone = cancel.send(true);
        }
        if let Some(id) = self.network_map.sync_members_task_id.take() {
            self.tasks.cut_silent(id);
        }
        self.network_map.sync_members_task = None;
        self.network_map.syncing_members = false;
        self.network_map.sync_members_done = 0;
        self.network_map.sync_members_failed = 0;
        self.network_map.sync_members_total = 0;
        self.network_map.sync_members_reported_done = 0;
        self.network_map.sync_members_reported_failed = 0;
        self.network_map.sync_members_task_steps = 0;
    }

    /// Cancels an active member-list fetch and updates its Background Tasks
    /// entry cleanly when `cx` is available.
    fn cancel_network_member_sync_with_cx(&mut self, cx: &mut Context<'_, Self>) {
        let task_id = self.network_map.sync_members_task_id.take();
        let steps = self.network_map.sync_members_task_steps;
        let reported = self
            .network_map
            .sync_members_reported_done
            .saturating_add(self.network_map.sync_members_reported_failed);
        self.cancel_network_member_sync();
        if let Some(id) = task_id {
            for step in reported..steps {
                self.task_heard(id, step, TaskItem::NotSent, None, cx);
            }
            self.task_gone(id, cx);
        }
    }

    /// Called by Background Tasks (`tasks::end_task`) when the user cancels
    /// the member-list fetch from the Background Tasks dock.
    pub(super) fn cancel_network_member_sync_from_task(
        &mut self,
        id: u64,
        cx: &mut Context<'_, Self>,
    ) {
        if self.network_map.sync_members_task_id != Some(id) {
            return;
        }
        let steps = self.network_map.sync_members_task_steps;
        let reported = self
            .network_map
            .sync_members_reported_done
            .saturating_add(self.network_map.sync_members_reported_failed);
        self.network_map.sync_members_task_id = None;
        self.cancel_network_member_sync();
        for step in reported..steps {
            self.task_heard(id, step, TaskItem::NotSent, None, cx);
        }
        self.network_map_acted(cx);
    }

    /// Advances the Background Tasks entry to match the latest cumulative
    /// synced/failed room counts.
    fn report_network_member_task_progress(
        &mut self,
        done_now: usize,
        failed_now: usize,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(id) = self.network_map.sync_members_task_id else {
            return;
        };
        let cap = self.network_map.sync_members_task_steps;
        let mut cursor = self
            .network_map
            .sync_members_reported_done
            .saturating_add(self.network_map.sync_members_reported_failed);
        while self.network_map.sync_members_reported_done < done_now && cursor < cap {
            self.task_heard(id, cursor, TaskItem::Done, None, cx);
            self.network_map.sync_members_reported_done += 1;
            cursor += 1;
        }
        while self.network_map.sync_members_reported_failed < failed_now && cursor < cap {
            self.task_heard(id, cursor, TaskItem::Failed, None, cx);
            self.network_map.sync_members_reported_failed += 1;
            cursor += 1;
        }
    }

    /// Cancels an in-flight or queued member-list fetch for a single account
    /// (called when that account is paused, stopped, rerouted, removed, or moved).
    pub(super) fn cancel_network_member_sync_for(&mut self, index: usize) {
        if let Some(cancel) = self.network_map.sync_members_cancels.remove(&index) {
            let _gone = cancel.send(true);
        }
    }

    /// Whether account `index` is currently runnable (not removed, not manually
    /// paused, and its verified `kyubi_core::account_state::sync_phase` is
    /// neither `TokenRejected` nor `Stopped`).
    fn network_account_runnable(&self, index: usize) -> bool {
        self.accounts.get(index).is_some_and(|acct| {
            !acct.removed
                && !self.rests.by_hand(index)
                && !matches!(
                    sync_phase(acct.state),
                    SyncPhase::TokenRejected | SyncPhase::Stopped
                )
        })
    }

    /// Starts an explicit, paced, cancellable fetch of missing full room member
    /// lists (`GET /rooms/{roomId}/members`) for the active profile's filtered
    /// accounts (D1071). When 2+ accounts fetch in one pass, they take turns via
    /// the verified `kyubi_core::timing::fan_out_schedule` with fresh OS-random
    /// gaps (D11, D134). Paused, stopped, locked, signed-out, or unsupported
    /// accounts are never touched.
    pub(super) fn sync_network_members(&mut self, cx: &mut Context<'_, Self>) {
        if !self.network_map_is_open() || !self.network_map_is_foreground() {
            self.status = Some("Refused: open the network map first".into());
            cx.notify();
            return;
        }
        if self.network_map.syncing_members {
            return;
        }
        let filter = self.network_map.account_filter;
        let mut eligible: Vec<(usize, usize)> = Vec::new();
        let mut skipped_inactive = false;
        for index in self.live_accounts() {
            if filter.is_some_and(|f| f != index) {
                continue;
            }
            let Some(acct) = self.accounts.get(index) else {
                continue;
            };
            let missing = self.network_map.snapshots.get(&index).map_or_else(
                || {
                    acct.rooms
                        .iter()
                        .filter(|r| r.membership == Membership::Joined)
                        .count()
                },
                |(_, snap)| snap.rooms.iter().filter(|r| !r.members_synced).count(),
            );
            if missing == 0 {
                continue;
            }
            if !self.network_account_runnable(index) {
                skipped_inactive = true;
                continue;
            }
            eligible.push((index, missing));
        }

        if eligible.is_empty() {
            self.status = Some(if skipped_inactive {
                "Some accounts are paused or signed out; resume them to fetch their missing member lists".into()
            } else {
                "All synced rooms already have full member lists".into()
            });
            self.network_map_acted(cx);
            return;
        }

        // Clear any prior status before the randomness loop so a partial
        // `random_seed()` failure warning survives into the rendered UI.
        self.status = None;

        let mut cancels: HashMap<usize, watch::Sender<bool>> = HashMap::new();
        let mut turns: Vec<SyncTurn> = Vec::new();
        if let &[(index, est)] = eligible.as_slice() {
            let (cancel_tx, cancel_rx) = watch::channel(false);
            let (prog_tx, prog_rx) = mpsc::unbounded_channel();
            if let Some(acct) = self.accounts.get(index)
                && acct
                    .handle
                    .command(Command::SyncNetworkMembers {
                        turn: None,
                        cancel: cancel_rx,
                        progress: prog_tx,
                    })
                    .is_ok()
            {
                cancels.insert(index, cancel_tx);
                turns.push((index, 0, None, prog_rx, est));
            }
        } else {
            let mut draws = Vec::new();
            let mut waiting: Vec<(u128, usize, usize)> = Vec::new();
            for (index, est) in eligible {
                let raw = self.accounts.get(index).map(|m| m.acct.as_u128());
                let seed = kyubi_matrix::storage::keys::random_seed();
                let (Some(raw), Ok(seed)) = (raw, seed) else {
                    self.status = Some(
                        "No randomness to space accounts' member-list fetches: some accounts skipped"
                            .into(),
                    );
                    continue;
                };
                draws.push(Draw {
                    account: kyubi_core::key_pool::AcctId::new(raw),
                    seed,
                });
                waiting.push((raw, index, est));
            }
            let bounds = GapBounds {
                min: FAN_OUT_MIN_GAP_MS,
                max: FAN_OUT_MAX_GAP_MS,
            };
            for step in fan_out_schedule(&draws, bounds) {
                let Some(at) = waiting
                    .iter()
                    .position(|(raw, ..)| *raw == step.account.raw())
                else {
                    continue;
                };
                let (_, index, est) = waiting.swap_remove(at);
                let Some(acct) = self.accounts.get(index) else {
                    continue;
                };
                let (cancel_tx, cancel_rx) = watch::channel(false);
                let (go, turn) = oneshot::channel();
                let (prog_tx, prog_rx) = mpsc::unbounded_channel();
                if acct
                    .handle
                    .command(Command::SyncNetworkMembers {
                        turn: Some(turn),
                        cancel: cancel_rx,
                        progress: prog_tx,
                    })
                    .is_ok()
                {
                    cancels.insert(index, cancel_tx);
                    turns.push((index, step.wait, Some(go), prog_rx, est));
                }
            }
        }

        if turns.is_empty() {
            self.network_map_acted(cx);
            return;
        }

        let est_total: usize = turns.iter().map(|t| t.4).sum();
        let task_steps = est_total.max(1);
        let task_id = self.begin_task(
            filter,
            What::NetworkMembers,
            (0..task_steps).map(|_| About::Unnamed).collect(),
            None,
            cx,
        );
        self.network_map.syncing_members = true;
        self.network_map.sync_members_done = 0;
        self.network_map.sync_members_failed = 0;
        self.network_map.sync_members_total = est_total;
        self.network_map.sync_members_task_id = Some(task_id);
        self.network_map.sync_members_reported_done = 0;
        self.network_map.sync_members_reported_failed = 0;
        self.network_map.sync_members_task_steps = task_steps;
        self.network_map.sync_members_cancels = cancels;

        self.network_map.sync_members_task = Some(cx.spawn(async move |this, cx| {
            let mut completed_done = 0usize;
            let mut completed_failed = 0usize;
            let mut running_total = est_total;

            for (index, wait, go, mut prog_rx, est_missing) in turns {
                // Skip this account's turn (without sleeping its gap) if it was
                // cancelled, paused, stopped, rerouted, or removed mid-sync.
                let still_active = this
                    .update(cx, |ws, cx| {
                        if !ws.network_map.syncing_members {
                            return Some(false);
                        }
                        if !ws.network_map.sync_members_cancels.contains_key(&index)
                            || !ws.network_account_runnable(index)
                        {
                            ws.cancel_network_member_sync_for(index);
                            running_total = running_total.saturating_sub(est_missing);
                            ws.network_map.sync_members_total =
                                running_total.max(completed_done.saturating_add(completed_failed));
                            ws.network_map_acted(cx);
                            return Some(true);
                        }
                        None
                    })
                    .unwrap_or(Some(false));
                match still_active {
                    Some(false) => return,
                    Some(true) => continue,
                    None => {}
                }

                if let Some(go) = go {
                    if wait > 0 {
                        cx.background_executor()
                            .timer(Duration::from_millis(u64::from(wait)))
                            .await;
                    }
                    // Re-check after the gap wait in case this account changed
                    // state while sleeping.
                    let ready = this
                        .update(cx, |ws, cx| {
                            if !ws.network_map.syncing_members {
                                return Some(false);
                            }
                            if !ws.network_map.sync_members_cancels.contains_key(&index)
                                || !ws.network_account_runnable(index)
                            {
                                ws.cancel_network_member_sync_for(index);
                                running_total = running_total.saturating_sub(est_missing);
                                ws.network_map.sync_members_total = running_total
                                    .max(completed_done.saturating_add(completed_failed));
                                ws.network_map_acted(cx);
                                return Some(true);
                            }
                            None
                        })
                        .unwrap_or(Some(false));
                    match ready {
                        Some(false) => return,
                        Some(true) => continue,
                        None => {}
                    }
                    let _told = go.send(());
                }

                let mut adjusted = false;
                let mut last_synced = 0usize;
                let mut last_failed = 0usize;
                let mut last_refreshed = 0usize;

                while let Some(u) = prog_rx.recv().await {
                    if !adjusted {
                        adjusted = true;
                        running_total = running_total
                            .saturating_sub(est_missing)
                            .saturating_add(u.total);
                    }
                    last_synced = u.synced;
                    last_failed = u.failed;
                    let should_refresh = (u.done && u.synced > last_refreshed)
                        || u.synced.saturating_sub(last_refreshed) >= 5;
                    if should_refresh {
                        last_refreshed = u.synced;
                    }
                    let done_now = completed_done.saturating_add(u.synced);
                    let failed_now = completed_failed.saturating_add(u.failed);
                    let total_now = running_total.max(done_now.saturating_add(failed_now));
                    let alive = this
                        .update(cx, |ws, cx| {
                            if !ws.network_map.syncing_members {
                                return false;
                            }
                            ws.network_map.sync_members_done = done_now;
                            ws.network_map.sync_members_failed = failed_now;
                            ws.network_map.sync_members_total = total_now;
                            ws.report_network_member_task_progress(done_now, failed_now, cx);
                            if should_refresh {
                                let told = if u.done { Told::Asked } else { Told::Changed };
                                ws.network_map_told(index, told, cx);
                            }
                            ws.network_map_acted(cx);
                            true
                        })
                        .unwrap_or(false);
                    if !alive {
                        return;
                    }
                    if u.done {
                        break;
                    }
                }
                if !adjusted {
                    running_total = running_total.saturating_sub(est_missing);
                }
                completed_done = completed_done.saturating_add(last_synced);
                completed_failed = completed_failed.saturating_add(last_failed);
                let _gone = this.update(cx, |ws, cx| {
                    ws.network_map.sync_members_cancels.remove(&index);
                    ws.network_map.sync_members_total =
                        running_total.max(completed_done.saturating_add(completed_failed));
                    cx.notify();
                });
            }

            let _gone = this.update(cx, |ws, cx| {
                ws.report_network_member_task_progress(completed_done, completed_failed, cx);
                if let Some(id) = ws.network_map.sync_members_task_id.take() {
                    let reported = ws
                        .network_map
                        .sync_members_reported_done
                        .saturating_add(ws.network_map.sync_members_reported_failed);
                    let steps = ws.network_map.sync_members_task_steps;
                    for step in reported..steps {
                        ws.task_heard(id, step, TaskItem::Done, None, cx);
                    }
                    ws.task_gone(id, cx);
                }
                ws.network_map.sync_members_cancels.clear();
                ws.network_map.sync_members_task = None;
                ws.network_map.syncing_members = false;
                ws.network_map.sync_members_done = completed_done;
                ws.network_map.sync_members_failed = completed_failed;
                ws.network_map.sync_members_reported_done = 0;
                ws.network_map.sync_members_reported_failed = 0;
                ws.network_map.sync_members_task_steps = 0;
                if completed_failed > 0 {
                    ws.status = Some(
                        format!(
                            "Fetched member lists ({completed_done} rooms; {completed_failed} failed)"
                        )
                        .into(),
                    );
                }
                ws.network_map_acted(cx);
            });
        }));
        self.network_map_acted(cx);
    }

    /// Whether a `ViewKind::NetworkMap` panel is currently open in this workspace.
    pub(super) fn network_map_is_open(&self) -> bool {
        self.layout.find(ViewKind::NetworkMap.key()).is_some()
    }

    /// The `network_map.*` settings that hold in this window.
    fn network_map_settings(&self, cx: &App) -> NetworkMapSettings {
        let context = kyubi_settings::store::Context::Window {
            profile: self.window_profile(),
        };
        cx.try_global::<SettingsGlobal>()
            .and_then(|s| s.0.stack(&context).ok())
            .and_then(|stack| stack.group().ok())
            .unwrap_or_default()
    }

    /// The key context of the map: a question comes first, then a number of
    /// the controls.
    pub(super) const fn network_map_key_context(&self) -> &'static str {
        if self.network_map.choosing_account.is_some() {
            "NetworkMap choosing"
        } else if self.network_map.controls_open && self.network_map.numbers.has_keys() {
            "NetworkMap numbers"
        } else {
            "NetworkMap"
        }
    }

    /// Where the selected node is drawn, in the window.
    #[cfg(test)]
    pub(super) fn network_node_place(&self) -> Option<gpui::Point<Pixels>> {
        let (wx, wy) = self.network_map.sim.pos_of(self.network_map.selected?)?;
        let (x, y) = self.network_map.camera.world_to_screen(wx, wy);
        let at = self.network_map.canvas_bounds.get().origin;
        Some(gpui::point(at.x + gpui::px(x), at.y + gpui::px(y)))
    }

    /// Moves the view over the map by part of its size.
    fn pan_network_map(&mut self, direction: actions::DirectionArg, cx: &mut Context<'_, Self>) {
        let (w, h) = self.network_canvas_dims();
        let step = (w.min(h) * 0.15).max(24.);
        let (dx, dy) = match direction {
            actions::DirectionArg::Left => (step, 0.),
            actions::DirectionArg::Right => (-step, 0.),
            actions::DirectionArg::Up => (0., step),
            actions::DirectionArg::Down => (0., -step),
        };
        self.network_map.followed = None;
        self.network_map.camera.tx += dx;
        self.network_map.camera.ty += dy;
        self.network_map_acted(cx);
    }

    /// Loads the preferences of `network_map.*` once per workspace.
    fn load_network_map_defaults(&mut self, cx: &App) {
        if self.network_map.settings.is_none() {
            self.take_network_map_settings(cx);
        }
    }

    /// Reads `network_map.*` after a setting was written, whichever it was.
    /// What the user chose in the panel stays as it is unless the setting
    /// behind it changed (B1630).
    pub(super) fn network_map_settings_changed(&mut self, cx: &mut Context<'_, Self>) {
        let window = self.network_map.window;
        if !self.take_network_map_settings(cx) {
            return;
        }
        self.sync_network_pulse_watch(cx);
        if self.network_map_is_open() {
            if self.network_map.window != window {
                self.collect_network_map_now(cx);
            }
            self.rebuild_network_map_graph(cx);
            cx.notify();
        }
    }

    /// Takes over each setting that is not as it was last read, all of them
    /// the first time. Says whether there was one.
    fn take_network_map_settings(&mut self, cx: &App) -> bool {
        let now = self.network_map_settings(cx);
        let was = self.network_map.settings.replace(now.clone());
        if was.as_ref() == Some(&now) {
            return false;
        }
        let was = was.as_ref();
        let map = &mut self.network_map;
        if was.is_none_or(|was| was.size_mode != now.size_mode) {
            map.size_mode = match now.size_mode {
                NetworkMapSizeMode::Dual => SizeMode::Dual,
                NetworkMapSizeMode::Members => SizeMode::Members,
                NetworkMapSizeMode::Activity => SizeMode::Activity,
            };
        }
        if was.is_none_or(|was| was.window != now.window) {
            map.window = match now.window {
                NetworkMapWindow::Hours24 => ActivityWindow::Hours24,
                NetworkMapWindow::Days7 => ActivityWindow::Days7,
                NetworkMapWindow::Days30 => ActivityWindow::Days30,
                NetworkMapWindow::All => ActivityWindow::All,
            };
        }
        if was.is_none_or(|was| was.show_hierarchy != now.show_hierarchy) {
            map.show_hierarchy = now.show_hierarchy;
        }
        if was.is_none_or(|was| was.show_hulls != now.show_hulls) {
            map.show_hulls = now.show_hulls;
        }
        if was.is_none_or(|was| was.show_people != now.show_people) {
            map.show_people = now.show_people;
        }
        if was.is_none_or(|was| was.direct_chats != now.direct_chats) {
            map.choice.directs = shown::directs_of(now.direct_chats);
        }
        if was.is_none_or(|was| was.talk_lines != now.talk_lines) {
            map.choice.talk = now.talk_lines;
        }
        if was.is_none_or(|was| was.labels != now.labels) {
            map.labels = match now.labels {
                NetworkMapLabels::Auto => LabelMode::Auto,
                NetworkMapLabels::All => LabelMode::All,
                NetworkMapLabels::None => LabelMode::None,
            };
        }
        map.look.follow(&now, was);
        map.colours.take();
        if was.is_none_or(|was| was.live_signals != now.live_signals) {
            map.live_signals = now.live_signals;
        }
        if was.is_none_or(|was| was.max_people_per_room != now.max_people_per_room) {
            map.max_people_per_room =
                usize::try_from(now.max_people_per_room.get()).unwrap_or(usize::MAX);
        }
        if was.is_none_or(|was| was.max_lines != now.max_lines) {
            map.max_lines = usize::try_from(now.max_lines.get()).unwrap_or(usize::MAX);
        }
        if was.is_none_or(|was| was.max_people_total != now.max_people_total) {
            map.max_people_total =
                usize::try_from(now.max_people_total.get()).unwrap_or(usize::MAX);
        }
        true
    }

    /// Keeps what account `index` told, and says whether it is news.
    fn take_network_snapshot(
        &mut self,
        index: usize,
        window: ActivityWindow,
        told: NetworkMapSnapshot,
    ) -> bool {
        let snapshots = &mut self.network_map.snapshots;
        let known = snapshots
            .get(&index)
            .is_some_and(|(of, known)| *of == window && **known == told);
        if !known {
            snapshots.insert(index, (window, Arc::new(told)));
        }
        !known
    }

    /// Rebuilds the verified `NetworkGraph` via `kyubi_core::network_map::build_graph`
    /// from the active profile's cached snapshots (or mirrored rooms while an
    /// actor snapshot has not arrived yet) and warm-syncs the 2D simulation.
    /// A graph that is being built for what was asked before is not shown.
    pub(super) fn rebuild_network_map_graph(&mut self, cx: &mut Context<'_, Self>) {
        self.network_map.build_generation = self.network_map.build_generation.wrapping_add(1);
        self.network_map_graph_told(Told::Asked, cx);
    }

    /// Builds the graph of what is known now.
    fn build_network_map_graph(&mut self, cx: &mut Context<'_, Self>) {
        self.network_map.build_generation = self.network_map.build_generation.wrapping_add(1);
        self.network_map.reduced_motion = cx.reduce_motion();

        let live = self.live_accounts();
        let whole = live
            .iter()
            .all(|index| self.network_map.snapshots.contains_key(index));
        let mut told = Vec::with_capacity(live.len());
        let mut accounts = Vec::with_capacity(live.len());
        let mut rooms = Vec::new();
        let mut room_meta: HashMap<u64, RoomMeta> = HashMap::new();
        let mut account_meta: HashMap<u64, AccountMeta> = HashMap::new();
        let mut activity_partial = false;

        for &index in &live {
            let Some(acct) = self.accounts.get(index) else {
                continue;
            };
            let acct_id_u64 = u64::try_from(index).unwrap_or(u64::MAX);
            let colour_seed = kyubi_matrix::account::avatars::seed(&acct.acct.to_string());
            let paused = self.rests.by_hand(index) || acct.state == AccountState::Paused;
            account_meta.insert(
                acct_id_u64,
                AccountMeta {
                    label: self.account_name(index, Reader::Tree),
                    drawn_name: self.account_name(index, Reader::Eye),
                    colour_seed,
                    paused,
                },
            );
            let unknown_user = 1_000_000_000_u64.wrapping_add(acct_id_u64);

            if let Some((window, snapshot)) = self.network_map.snapshots.get(&index) {
                let same_window = *window == self.network_map.window;
                activity_partial |= snapshot.activity_partial || !same_window;
                accounts.push(AccountObs {
                    account: acct_id_u64,
                    user_id: if snapshot.own_user_id == 0 {
                        unknown_user
                    } else {
                        snapshot.own_user_id
                    },
                });
                told.push(building::Told {
                    index,
                    same_window,
                    snapshot: Arc::clone(snapshot),
                });
            } else {
                // Graceful fallback from already-mirrored joined rooms before the
                // first async snapshot returns (zero extra requests).
                activity_partial = true;
                accounts.push(AccountObs {
                    account: acct_id_u64,
                    user_id: unknown_user,
                });
                let space_ids: HashMap<u64, Vec<u64>> = acct
                    .space_children
                    .iter()
                    .map(|sc| (sc.space, sc.children.clone()))
                    .collect();
                for entry in &acct.rooms {
                    if entry.membership != Membership::Joined {
                        continue;
                    }
                    let shared_id = acct
                        .handle
                        .shared_room(entry.room)
                        .unwrap_or((acct_id_u64 << 32) | entry.room.0);
                    let is_space = entry.space;
                    let children = space_ids
                        .get(&entry.room.0)
                        .into_iter()
                        .flatten()
                        .map(|&ck| {
                            acct.handle
                                .shared_room(RoomKey(ck))
                                .unwrap_or((acct_id_u64 << 32) | ck)
                        })
                        .collect();
                    let meta = room_meta.entry(shared_id).or_default();
                    if meta.name.is_empty() {
                        meta.name.clone_from(&entry.name);
                        meta.colour_seed = entry.face.seed;
                    }
                    meta.is_space |= is_space;
                    if entry.direct {
                        meta.direct_to.insert(index);
                    }
                    meta.encrypted |= entry.encrypted;
                    meta.seen_by_accounts.insert(index);
                    meta.keys.insert(index, entry.room);

                    rooms.push(RoomObs {
                        account: acct_id_u64,
                        room: shared_id,
                        is_space,
                        members: 1,
                        msgs_in_window: 0,
                        observed_span_days: 1,
                        child_level: 50,
                        children,
                        parents: Vec::new(),
                    });
                }
            }
        }

        let filter = Filter {
            account: self
                .network_map
                .account_filter
                .map(|i| u64::try_from(i).unwrap_or(u64::MAX)),
            window: self.network_map.window,
            // What lies in which space is known whether or not it is drawn:
            // it holds a space's rooms together, and the outlines go by it.
            show_hierarchy: true,
            show_people: self.network_map.show_people,
            max_people_per_room: self.network_map.max_people_per_room,
            max_people_total: self.network_map.max_people_total,
        };

        let build_gen = self.network_map.build_generation;
        let parts = Parts {
            told,
            accounts,
            rooms,
            room_meta,
            filter,
            choice: self.network_map.choice.clone(),
            space_rooms: self.network_map.look.space_rooms,
            whole,
        };
        if parts.is_small() {
            self.apply_rebuilt_network_graph(parts.build(), account_meta, activity_partial, cx);
            self.network_map_graph_told(Told::Ended, cx);
            return;
        }
        self.network_map.build_task = Some(cx.spawn(async move |this, cx| {
            let built = cx
                .background_executor()
                .spawn(async move { parts.build() })
                .await;
            let _gone = this.update(cx, |this, cx| {
                if this.network_map.build_generation == build_gen {
                    this.apply_rebuilt_network_graph(built, account_meta, activity_partial, cx);
                    cx.notify();
                }
                this.network_map_graph_told(Told::Ended, cx);
            });
        }));
    }

    fn apply_rebuilt_network_graph(
        &mut self,
        built: Built,
        account_meta: HashMap<u64, AccountMeta>,
        activity_partial: bool,
        cx: &mut Context<'_, Self>,
    ) {
        // Keep selection only if still present in the rebuilt graph.
        if let Some(sel) = self.network_map.selected
            && built.whole
            && !built
                .graph
                .nodes
                .iter()
                .any(|n| n.kind == sel.kind && n.id == sel.id)
        {
            self.network_map.selected = None;
            self.network_map.choosing_account = None;
        }

        self.network_map.graph = built.graph;
        self.network_map.lines_between = built.lines;
        self.network_map.chats = built.chats;
        self.network_map.space_sizes = built.space_sizes;
        self.network_map.room_kinds = built.room_kinds;
        self.network_map.outlines = built.outlines;
        self.network_map.colours.take();
        self.network_map.observed_people = built.observed_people;
        self.network_map.room_meta = built.room_meta;
        self.network_map.person_meta = built.person_meta;
        self.network_map.account_meta = account_meta;
        self.network_map.activity_partial = activity_partial;

        let map = &mut self.network_map;
        let sizes = Sizes {
            mode: map.size_mode,
            spaces: &map.space_sizes,
        };
        map.sim
            .take_graph(&map.graph, built.wiring, &sizes, built.whole);
        self.fit_network_map_once();
        self.ensure_network_anim(cx);
        self.notify_network_canvas(cx);
    }

    /// Returns (creating lazily if needed) the isolated `NetworkMapCanvas` entity.
    fn network_canvas_entity(
        &self,
        panel: u64,
        cx: &mut Context<'_, Self>,
    ) -> Entity<NetworkMapCanvas> {
        let existing = self.network_map.canvas_entity.borrow().clone();
        if let Some(existing) = existing {
            if existing.read(cx).panel() != panel {
                existing.update(cx, |c, _| c.set_panel(panel));
            }
            return existing;
        }
        let weak = cx.weak_entity();
        let created = cx.new(|_| NetworkMapCanvas::new(weak, panel));
        *self.network_map.canvas_entity.borrow_mut() = Some(created.clone());
        created
    }

    /// Keeps the whole map in view until it has settled once or the user has
    /// moved the view.
    fn fit_network_map_once(&mut self) {
        if self.network_map.fitted_once || self.network_map.graph.nodes.is_empty() {
            return;
        }
        let (w, h) = self.network_canvas_dims();
        self.network_map.camera = self.network_map.sim.fit(w, h);
        self.network_map.fitted_once =
            self.network_map.sim.is_whole() && !self.network_map.sim.is_active();
    }

    /// Repaints ONLY the isolated network-map canvas entity without triggering
    /// a full `Workspace::render`.
    pub(super) fn notify_network_canvas(&self, cx: &mut App) {
        let canvas = self.network_map.canvas_entity.borrow().clone();
        if let Some(canvas) = canvas {
            canvas.update(cx, |_, cx| cx.notify());
        }
    }

    /// Handles an incoming live synced message signal (`AccountEvent::NetworkPulse`).
    pub(super) fn receive_network_pulse(
        &mut self,
        _account_index: usize,
        pulse: NetworkPulse,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.network_map_is_open()
            || !self.network_map_is_foreground()
            || !self.network_map.live_signals
            || self.network_map.reduced_motion
        {
            return;
        }
        if self.network_map.pulses.len() >= MAX_PULSES {
            return;
        }
        // Match sender to either an emitted Person node or an own Account node
        // (never falling back to an own Account when a third-party sender is
        // hidden or capped).
        let person = NodeRef {
            kind: NodeKind::Person,
            id: pulse.sender_shared_id,
        };
        let from = if self.network_map.sim.index_of(person).is_some() {
            person
        } else {
            let own = self
                .network_map
                .snapshots
                .iter()
                .find(|(_, (_, snap))| {
                    snap.own_user_id != 0 && snap.own_user_id == pulse.sender_shared_id
                })
                .map(|(&index, _)| NodeRef {
                    kind: NodeKind::Account,
                    id: u64::try_from(index).unwrap_or(u64::MAX),
                });
            let Some(own) = own.filter(|own| self.network_map.sim.index_of(*own).is_some()) else {
                return;
            };
            own
        };

        let room = pulse.room_shared_id;
        let to: Vec<NodeRef> = if let Some(&kind) = self.network_map.room_kinds.get(&room) {
            vec![NodeRef { kind, id: room }]
        } else if let Some(chat) = self.network_map.chats.get(&room) {
            // Along the lines that stand for the chat.
            let people = chat.people.iter().copied();
            people.filter(|who| *who != from).collect()
        } else {
            return;
        };
        for to in to {
            self.network_map.pulses.push(Pulse {
                from,
                to,
                t: 0.0,
                speed: 0.72,
                colour_seed: pulse.sender_colour_seed,
            });
        }
        self.ensure_network_anim(cx);
        self.notify_network_canvas(cx);
    }

    /// Emits a small synthetic burst of comets across visible member edges so
    /// the user can test or preview message signal animations.
    fn burst_network_signals(&mut self, cx: &mut Context<'_, Self>) {
        if self.network_map.reduced_motion {
            self.status = Some("Live signal animations are paused under reduced motion".into());
            cx.notify();
            return;
        }
        self.network_map.live_signals = true;
        let between = self.network_map.lines_between.iter().take(4).map(|line| {
            let [from, to] = line.ends;
            (from, to, self.node_colour_seed(from))
        });
        let edges: Vec<(NodeRef, NodeRef, u64)> = self
            .network_map
            .graph
            .member_edges
            .iter()
            .take(8)
            .map(|e| {
                let from = NodeRef {
                    kind: e.member_kind,
                    id: e.member,
                };
                let to = NodeRef {
                    kind: self.network_map.room_kind(e.room),
                    id: e.room,
                };
                let seed = self.node_colour_seed(from);
                (from, to, seed)
            })
            .chain(between)
            .collect();
        for (i, (from, to, seed)) in edges.into_iter().enumerate() {
            if self.network_map.pulses.len() >= MAX_PULSES {
                break;
            }
            self.network_map.pulses.push(Pulse {
                from,
                to,
                t: 0.0,
                speed: 0.55 + f32::from(u8::try_from(i % 4).unwrap_or(0)) * 0.12,
                colour_seed: seed,
            });
        }
        self.ensure_network_anim(cx);
        self.network_map_acted(cx);
    }

    /// Runs the map's frames while it is warm or signals are under way, about
    /// 30 a second. The steps of the layout are computed in the background,
    /// beside the wait for the next frame. Under reduced motion there is one
    /// frame, with the map at rest.
    pub(super) fn ensure_network_anim(&mut self, cx: &mut Context<'_, Self>) {
        if self.network_map.anim_task.is_some() || !self.network_map_needs_frames() {
            return;
        }
        self.network_map.anim_task = Some(cx.spawn(async move |this, cx| {
            loop {
                let begun = this.update(cx, |this, _| {
                    let going = this.network_map_needs_frames();
                    if !going {
                        this.network_map.anim_task = None;
                    }
                    let reduced = this.network_map.reduced_motion;
                    going.then(|| (this.network_map.begin_round(reduced), reduced))
                });
                let Ok(Some((round, reduced))) = begun else {
                    break;
                };
                let next_frame = cx.background_executor().timer(ANIM_STEP);
                let round = match round {
                    Some(round) => {
                        let steps = cx.background_executor().spawn(async move { round.run() });
                        Some(steps.await)
                    }
                    None => None,
                };
                let shown = this.update(cx, |this, cx| {
                    if let Some(round) = round {
                        let rests = this.network_map.finish_round(round);
                        this.follow_network_node();
                        if rests {
                            this.network_map.followed = None;
                            this.fit_network_map_once();
                        }
                    }
                    this.step_network_signals(ANIM_STEP.as_secs_f32());
                    this.notify_network_canvas(cx);
                });
                if shown.is_err() {
                    break;
                }
                if !reduced {
                    next_frame.await;
                }
            }
        }));
    }

    /// Takes one round of steps at once, for the next frame to draw, and says
    /// how long the steps took.
    #[cfg(test)]
    pub(super) fn step_network_map_by_hand(
        &mut self,
        cx: &mut Context<'_, Self>,
    ) -> Option<Duration> {
        let round = self.network_map.begin_round(false)?;
        let at = std::time::Instant::now();
        let round = round.run();
        let steps = at.elapsed();
        self.network_map.finish_round(round);
        self.fit_network_map_once();
        self.notify_network_canvas(cx);
        Some(steps)
    }

    /// Whether the map is shown and something in it moves. Under reduced
    /// motion a node in hand is not settled around.
    fn network_map_needs_frames(&self) -> bool {
        let nm = &self.network_map;
        let moves = if nm.reduced_motion {
            nm.sim.is_active() && nm.dragging.is_none()
        } else {
            nm.sim.is_active()
                || !nm.pulses.is_empty()
                || !nm.ripples.is_empty()
                || !nm.room_flash.is_empty()
        };
        moves && self.network_map_is_open() && self.network_map_is_foreground()
    }

    fn step_network_signals(&mut self, dt: f32) {
        let nm = &mut self.network_map;
        let mut i = nm.pulses.len();
        while i > 0 {
            i -= 1;
            nm.pulses[i].t += dt * nm.pulses[i].speed;
            if nm.pulses[i].t >= 1.0 {
                let done = nm.pulses.remove(i);
                nm.ripples.push(Ripple {
                    room: done.to,
                    age: 0.0,
                    colour_seed: done.colour_seed,
                });
                nm.room_flash.insert(done.to.id, 0.85);
            }
        }
        let mut r = nm.ripples.len();
        while r > 0 {
            r -= 1;
            nm.ripples[r].age += dt * 1.5;
            if nm.ripples[r].age >= 1.0 {
                nm.ripples.remove(r);
            }
        }
        nm.room_flash.retain(|_, flash| {
            *flash -= dt * 1.6;
            *flash > 0.02
        });
    }

    /// Steps selection using verified `kyubi_core::network_map::step_selection` (NM-12).
    fn step_network_selection(&mut self, dir: StepDir, cx: &mut Context<'_, Self>) {
        let refs: Vec<NodeRef> = self
            .network_map
            .graph
            .nodes
            .iter()
            .map(|n| NodeRef {
                kind: n.kind,
                id: n.id,
            })
            .collect();
        let next = step_selection(&refs, self.network_map.selected, dir);
        self.select_network_node(next, true, cx);
    }

    /// Selects the nearest node that lies that way from the selected one
    /// (MV-9), or from the middle of the view. With none selected and none that
    /// way it is the first of all.
    fn step_network_towards(
        &mut self,
        direction: actions::DirectionArg,
        cx: &mut Context<'_, Self>,
    ) {
        let way = match direction {
            actions::DirectionArg::Left => Way::Left,
            actions::DirectionArg::Right => Way::Right,
            actions::DirectionArg::Up => Way::Up,
            actions::DirectionArg::Down => Way::Down,
        };
        let map = &self.network_map;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the map reaches some thousand pixels, and a cast saturates"
        )]
        let spot = |(x, y): (f32, f32)| Spot {
            x: x.round() as i32,
            y: y.round() as i32,
        };
        let selected = map.selected.and_then(|node| map.sim.pos_of(node));
        let from = selected.unwrap_or_else(|| {
            let (w, h) = self.network_canvas_dims();
            map.camera.screen_to_world(w / 2.0, h / 2.0)
        });
        let nodes = &map.sim.nodes;
        let spots: Vec<Spot> = nodes.iter().map(|node| spot((node.x, node.y))).collect();
        let next = nearest_towards(&spots, spot(from), way).and_then(|at| nodes.get(at));
        match next.map(|node| node.key) {
            Some(next) => self.select_network_node(Some(next), true, cx),
            None if selected.is_none() => self.step_network_selection(StepDir::Next, cx),
            None => {}
        }
    }

    /// Selects `target`, opens the inspector if `open_inspector` is true, and
    /// gently pans the camera if the node lies off-screen.
    pub(super) fn select_network_node(
        &mut self,
        target: Option<NodeRef>,
        open_inspector: bool,
        cx: &mut Context<'_, Self>,
    ) {
        self.network_map.selected = target;
        self.network_map.followed = None;
        self.network_map.choosing_account = None;
        if let Some(node) = target {
            if open_inspector {
                self.network_map.inspector_open = true;
            }
            if let Some((wx, wy)) = self.network_map.sim.pos_of(node) {
                let (w, h) = self.network_canvas_dims();
                let (sx, sy) = self.network_map.camera.world_to_screen(wx, wy);
                if sx < 40.0 || sx > w - 40.0 || sy < 40.0 || sy > h - 40.0 {
                    let z = self.network_map.camera.zoom;
                    self.network_map.camera.tx = w * 0.5 - wx * z;
                    self.network_map.camera.ty = h * 0.5 - wy * z;
                    self.network_map.fitted_once = true;
                }
            }
        }
        self.network_map_acted(cx);
    }

    /// Opens the selected room using verified `kyubi_core::network_map::open_room_decision`
    /// (NM-10): opens directly when 1 account qualifies (or filtered), or asks
    /// which account when 2+ accounts in the active profile see the room (D11).
    pub(super) fn open_selected_network_room(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(sel) = self.network_map.selected else {
            return;
        };
        if sel.kind == NodeKind::Space {
            self.network_map.inspector_open = true;
            self.network_map_acted(cx);
            return;
        }
        let rooms = self.rooms_to_open(sel);
        if rooms.is_empty() {
            return;
        }
        let seen_by: Vec<u64> = rooms.iter().map(|(account, _)| *account).collect();
        let active: Vec<u64> = self
            .live_accounts()
            .into_iter()
            .map(|i| u64::try_from(i).unwrap_or(u64::MAX))
            .collect();
        let filter = self
            .network_map
            .account_filter
            .map(|i| u64::try_from(i).unwrap_or(u64::MAX));
        match open_room_decision(&active, &seen_by, filter) {
            OpenDecision::OpenAs(acct) => {
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "active account indices come from self.live_accounts() usize indices"
                )]
                let index = acct as usize;
                self.open_selected_network_room_as(index, window, cx);
            }
            OpenDecision::ChooseAccount(accts) => {
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "active account indices come from self.live_accounts() usize indices"
                )]
                let choices: Vec<usize> = accts.into_iter().map(|a| a as usize).collect();
                self.network_map.choosing_account = Some((sel.id, choices));
                self.network_map.inspector_open = true;
                self.network_map_acted(cx);
            }
            OpenDecision::Unavailable => {
                self.status =
                    Some("Refused: room is not available for the active account filter".into());
                cx.notify();
            }
        }
    }

    /// Opens the selected room explicitly as active-profile account `index` (0-based),
    /// always validating against `kyubi_core::network_map::open_room_decision` (D11 / NM-10).
    pub(super) fn open_selected_network_room_as(
        &mut self,
        account: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(sel) = self.network_map.selected else {
            return;
        };
        if self.accounts.get(account).is_none_or(|a| a.removed) {
            self.status = Some("Refused: that account is no longer active".into());
            cx.notify();
            return;
        }
        let rooms = self.rooms_to_open(sel);
        if rooms.is_empty() {
            self.status = Some("Refused: room is not available in the active map".into());
            cx.notify();
            return;
        }
        let seen_by: Vec<u64> = rooms.iter().map(|(account, _)| *account).collect();
        let active: Vec<u64> = self
            .live_accounts()
            .into_iter()
            .map(|i| u64::try_from(i).unwrap_or(u64::MAX))
            .collect();
        let filter = self
            .network_map
            .account_filter
            .map(|i| u64::try_from(i).unwrap_or(u64::MAX));
        let target_u64 = u64::try_from(account).unwrap_or(u64::MAX);
        let permitted = match open_room_decision(&active, &seen_by, filter) {
            OpenDecision::OpenAs(a) => a == target_u64,
            OpenDecision::ChooseAccount(choices) => choices.contains(&target_u64),
            OpenDecision::Unavailable => false,
        };
        if !permitted {
            self.status = Some(
                "Refused: room is not available for that account under the active filter".into(),
            );
            cx.notify();
            return;
        }
        let Some(room_key) = rooms
            .iter()
            .find(|(own, _)| *own == target_u64)
            .and_then(|(_, room)| self.network_map.room_meta.get(room))
            .and_then(|meta| meta.keys.get(&account).copied())
        else {
            self.status = Some("Refused: that account is not in this room".into());
            cx.notify();
            return;
        };
        self.network_map.choosing_account = None;
        self.open_room(account, room_key, OpenKind::Target, window, cx);
    }

    /// Human-readable display label for a node (`Reader::Eye` for visual
    /// drawing, `Reader::Tree` for accessible labels and snapshots without
    /// exposing real account user IDs under D92/D96).
    pub(super) fn node_label(&self, node: NodeRef) -> String {
        self.node_label_for(node, Reader::Tree)
    }

    /// Label for visual rendering (`Reader::Eye`) vs. tree/snapshot (`Reader::Tree`).
    pub(super) fn node_label_for(&self, node: NodeRef, reader: Reader) -> String {
        match node.kind {
            NodeKind::Space | NodeKind::Room => self
                .network_map
                .room_meta
                .get(&node.id)
                .map(|m| m.name.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    if node.kind == NodeKind::Space {
                        "Space".to_owned()
                    } else {
                        "Room".to_owned()
                    }
                }),
            NodeKind::Person => self
                .network_map
                .person_meta
                .get(&node.id)
                .map(|m| m.name.to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Person".to_owned()),
            NodeKind::Account => self
                .network_map
                .account_meta
                .get(&node.id)
                .map(|m| match reader {
                    Reader::Eye => m.drawn_name.clone(),
                    Reader::Tree => m.label.clone(),
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("Account {}", node.id + 1)),
        }
    }

    /// Reads the latest painted canvas width and height in logical pixels,
    /// falling back to the last stored dimensions.
    pub(super) fn network_canvas_dims(&self) -> (f32, f32) {
        let b = self.network_map.canvas_bounds.get();
        let w = f32::from(b.size.width);
        let h = f32::from(b.size.height);
        if w > 40.0 && h > 40.0 {
            (w, h)
        } else {
            self.network_map.canvas_size
        }
    }

    /// Deterministic identity colour seed for a node.
    fn node_colour_seed(&self, node: NodeRef) -> u64 {
        match node.kind {
            NodeKind::Space | NodeKind::Room => self
                .network_map
                .room_meta
                .get(&node.id)
                .map_or(node.id, |m| m.colour_seed),
            NodeKind::Person => self
                .network_map
                .person_meta
                .get(&node.id)
                .map_or(node.id, |m| m.colour_seed),
            NodeKind::Account => self
                .network_map
                .account_meta
                .get(&node.id)
                .map_or(node.id, |m| m.colour_seed),
        }
    }

    /// The colour of each node, in the simulation's order. Choosing one weighs
    /// it against the whole palette, which for every node in every frame was a
    /// third of the time a frame took (B1644), so they are kept until the
    /// nodes or the theme change.
    fn network_node_colours(&self) -> Rc<[Hsla]> {
        let mut kept = self.network_map.colours.borrow_mut();
        let palette = &self.tokens.identity;
        let nodes = &self.network_map.sim.nodes;
        let same = kept.nodes.len() == nodes.len()
            && kept.text == self.tokens.text
            && kept
                .palette
                .as_ref()
                .is_some_and(|made| Arc::ptr_eq(made, palette));
        if !same {
            *kept = NodeColours {
                palette: Some(Arc::clone(palette)),
                text: self.tokens.text,
                nodes: nodes
                    .iter()
                    .map(|node| {
                        if self.network_map.look.by_type {
                            look::type_colour(&self.tokens, node.key.kind)
                        } else {
                            self.tokens.hashed(self.node_colour_seed(node.key))
                        }
                    })
                    .collect(),
            };
        }
        Rc::clone(&kept.nodes)
    }

    /// Whether every account matching the active filter that observes
    /// `shared_id` already has a full local member list (D1071). Using `.all`
    /// keeps the HUD/inspector coverage indicator in exact agreement with
    /// `SyncMembers` eligibility.
    pub(super) fn network_room_members_synced(&self, shared_id: u64) -> bool {
        let filter = self.network_map.account_filter;
        self.network_map.room_meta.get(&shared_id).is_some_and(|m| {
            let mut matching = m
                .seen_by_accounts
                .iter()
                .copied()
                .filter(|&acct| filter.is_none_or(|f| f == acct))
                .peekable();
            matching.peek().is_some() && matching.all(|acct| m.members_synced_by.contains(&acct))
        })
    }

    /// Semantic snapshot for `kyubi-ctl` and view tests (D25, D22).
    pub(super) fn network_map_snap(&self) -> NetworkMapSnap {
        let g = &self.network_map.graph;
        let (mut spaces, mut rooms, mut people, mut accounts) = (0, 0, 0, 0);
        let (mut members_synced_rooms, mut members_total_rooms) = (0, 0);
        for n in &g.nodes {
            match n.kind {
                NodeKind::Space => {
                    spaces += 1;
                    members_total_rooms += 1;
                    if self.network_room_members_synced(n.id) {
                        members_synced_rooms += 1;
                    }
                }
                NodeKind::Room => {
                    rooms += 1;
                    members_total_rooms += 1;
                    if self.network_room_members_synced(n.id) {
                        members_synced_rooms += 1;
                    }
                }
                NodeKind::Person => people += 1,
                NodeKind::Account => accounts += 1,
            }
        }
        // The lines that are drawn: the outlines need them also while they
        // aren't.
        let drawn = |kind| {
            let lines = g.space_edges.iter().filter(|e| e.kind == kind);
            if self.network_map.show_hierarchy {
                lines.count()
            } else {
                0
            }
        };
        let canonical_edges = drawn(SpaceEdgeKind::Canonical);
        let listed_edges = drawn(SpaceEdgeKind::Listed);

        let selected = self.network_map.selected.and_then(|sel| {
            let n = g
                .nodes
                .iter()
                .find(|n| n.kind == sel.kind && n.id == sel.id)?;
            Some(self.selected_node_snap(n))
        });

        let choosing_account = self
            .network_map
            .choosing_account
            .as_ref()
            .map_or_default(|(_, list)| list.iter().map(|i| i + 1).collect());

        NetworkMapSnap {
            spaces,
            rooms,
            people,
            accounts,
            canonical_edges,
            listed_edges,
            people_lines: self.network_map.lines_between.len(),
            chosen: self.network_map.choice.chosen.len(),
            connections: self.network_map.choice.steps,
            hidden: self.network_map.choice.hidden.len(),
            direct_chats: shown::directs_name(self.network_map.choice.directs),
            talk_lines: self.network_map.choice.talk,
            circles: self.network_map.look.circles,
            type_colours: self.network_map.look.by_type,
            pictures: self.network_map.look.pictures,
            space_rooms: self.network_map.look.space_rooms,
            account_filter: self.network_map.account_filter.map(|i| i + 1),
            size_mode: size_mode_name(self.network_map.size_mode),
            window: window_name(self.network_map.window),
            labels: label_mode_name(self.network_map.labels),
            show_hierarchy: self.network_map.show_hierarchy,
            show_hulls: self.network_map.show_hulls,
            show_people: self.network_map.show_people,
            live_signals: self.network_map.live_signals,
            activity_partial: self.network_map.activity_partial,
            members_synced_rooms,
            members_total_rooms,
            syncing_members: self.network_map.syncing_members,
            zoom_pct: self.network_map.camera.zoom_pct(),
            inspector_open: self.network_map.inspector_open,
            choosing_account,
            selected,
        }
    }

    fn selected_node_snap(&self, n: &GraphNode) -> SelectedNodeSnap {
        let nr = NodeRef {
            kind: n.kind,
            id: n.id,
        };
        let (canonical_parents, listed_parents) =
            if n.kind == NodeKind::Room || n.kind == NodeKind::Space {
                let c = self
                    .network_map
                    .graph
                    .space_edges
                    .iter()
                    .filter(|e| e.child == n.id && e.kind == SpaceEdgeKind::Canonical)
                    .count();
                let l = self
                    .network_map
                    .graph
                    .space_edges
                    .iter()
                    .filter(|e| e.child == n.id && e.kind == SpaceEdgeKind::Listed)
                    .count();
                (c, l)
            } else {
                (0, 0)
            };
        #[expect(
            clippy::cast_possible_truncation,
            reason = "seen_by holds 0-based active account indices"
        )]
        let seen_by = n.seen_by.iter().map(|&a| a as usize + 1).collect();
        SelectedNodeSnap {
            kind: node_kind_name(n.kind),
            id: n.id,
            label: self.node_label(nr),
            members: n.members,
            msgs_per_day_tenths: n.msgs_per_day_tenths,
            member_score: n.member_score,
            activity_score: n.activity_score,
            pinned: self.network_map.sim.is_pinned(nr),
            seen_by,
            canonical_parents,
            listed_parents,
        }
    }

    fn network_map_acted(&mut self, cx: &mut Context<'_, Self>) {
        self.data_revision += 1;
        self.notify_network_canvas(cx);
        cx.notify();
    }
}

pub(super) const fn node_kind_name(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Account => "account",
        NodeKind::Space => "space",
        NodeKind::Room => "room",
        NodeKind::Person => "person",
    }
}

pub(super) const fn size_mode_name(mode: SizeMode) -> &'static str {
    match mode {
        SizeMode::Dual => "dual",
        SizeMode::Members => "members",
        SizeMode::Activity => "activity",
    }
}

pub(super) const fn window_name(window: ActivityWindow) -> &'static str {
    match window {
        ActivityWindow::Hours24 => "24h",
        ActivityWindow::Days7 => "7d",
        ActivityWindow::Days30 => "30d",
        ActivityWindow::All => "all",
    }
}

pub(super) const fn label_mode_name(labels: LabelMode) -> &'static str {
    match labels {
        LabelMode::Auto => "auto",
        LabelMode::All => "all",
        LabelMode::None => "none",
    }
}

/// Formats integer `msgs_per_day_tenths` cleanly as `"4.2 msg/d"` or `"42 msg/d"`.
pub(super) fn format_rate(tenths: u64) -> String {
    let whole = tenths / 10;
    let frac = tenths % 10;
    if frac == 0 || whole >= 100 {
        format!("{whole} msg/d")
    } else {
        format!("{whole}.{frac} msg/d")
    }
}
