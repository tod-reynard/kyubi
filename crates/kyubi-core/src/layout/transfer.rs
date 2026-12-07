// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Moving a panel or a whole tab group to another window's workspace
//! (LT-25). Both workspaces are inputs and outputs. Each moved panel
//! leaves the source by `close`'s rules and gets a fresh `PanelId` from the
//! destination's counter; filter links between panels that move together
//! are carried under the new IDs; both undo histories are emptied.
//!
//! The destination keeps everything else: `arrival_frame` says what an
//! arrival leaves alone, and `own_links_kept` which of its links stay.
//! `transfer_err` says which error is returned for which input; a refusal
//! leaves both workspaces as they were.
#[cfg(verus_only)]
use super::account::*;
use super::arena::Arena;
#[cfg(verus_only)]
use super::edit::*;
#[cfg(verus_only)]
use super::links::*;
#[cfg(verus_only)]
use super::local::*;
#[cfg(verus_only)]
use super::model::*;
use super::moves::is_start;
#[cfg(verus_only)]
use super::moves::*;
#[cfg(verus_only)]
use super::open::*;
#[cfg(verus_only)]
use super::ops::*;
use super::relocate::dir_axis_exec;
#[cfg(verus_only)]
use super::relocate::*;
#[cfg(verus_only)]
use super::repair::*;
#[cfg(verus_only)]
use super::trace::*;
#[cfg(verus_only)]
use super::tree::*;
#[cfg(verus_only)]
use super::util::*;
use super::util::{get, index_of_panel, one};
#[cfg(verus_only)]
use super::*;
use super::{
    Axis, ClosedPanel, Dest, EditError, Layout, Link, NodeId, PanelFacts, PanelId, PanelRole, Plan,
    Region, Side,
};
use vstd::prelude::*;

verus! {

/// What `transfer` moves to another window.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TransferItem {
    /// One panel.
    Panel(PanelId),
    /// A tab group with all its panels, in order.
    Group(NodeId),
}

/// What `transfer` returns.
pub struct Transferred {
    /// Each moved panel's ID in the source workspace with its new ID in
    /// the destination, in tab order.
    pub panels: Vec<(PanelId, PanelId)>,
    /// The destination's tab group that holds the moved panels.
    pub group: NodeId,
    /// Whether the move cleared a timeline's thread place in the source,
    /// for the status line.
    pub lost_thread_place: bool,
}

/// The panels `item` names, in tab order.
pub open spec fn item_panels(m: LayoutModel, item: TransferItem) -> Seq<PanelId> {
    match item {
        TransferItem::Panel(p) => seq![p],
        TransferItem::Group(g) => m.tabs(g),
    }
}

/// The item can be moved: a live panel that is not a start panel, or a
/// live tab group that does not hold one (WF-10).
pub open spec fn item_ok(m: LayoutModel, item: TransferItem) -> bool {
    match item {
        TransferItem::Panel(p) => m.info.contains_key(p) && m.info[p].facts.role !is Start,
        TransferItem::Group(g) => m.is_group(g) && !replaces_start(m, g),
    }
}

/// The region the item is in.
pub open spec fn item_region(m: LayoutModel, item: TransferItem) -> Region {
    match item {
        TransferItem::Panel(p) => m.panel_region(p),
        TransferItem::Group(g) => m.nodes[g].region,
    }
}

/// What the arrival of panels with `facts` does to the destination
/// (LT-25): one fresh panel per moved panel, numbered from the
/// destination's counter in order, with the moved panel's facts, all in
/// tab group `h`, which is focused. Every panel that was there keeps its
/// facts and its group; the only panel that can leave is a start panel
/// whose place an arriving panel takes.
pub open spec fn arrived(
    m: LayoutModel,
    m2: LayoutModel,
    facts: Seq<PanelFacts>,
    news: Seq<PanelId>,
    h: NodeId,
    next: nat,
) -> bool {
    &&& news.len() == facts.len()
    &&& forall|i: int|
        0 <= i < news.len() ==> {
            let p = #[trigger] news[i];
            &&& p.spec_raw() == next + i
            &&& !m.info.contains_key(p)
            &&& m2.info.contains_key(p)
            &&& m2.info[p].facts == facts[i]
            &&& m2.info[p].group == h
        }
    &&& m2.is_group(h)
    &&& m2.focus == h
    &&& forall|q: PanelId| #[trigger]
        m2.info.contains_key(q) ==> m.info.contains_key(q) || news.contains(q)
    &&& forall|q: PanelId| #[trigger]
        m.info.contains_key(q) ==> m2.info.contains_key(q) || m.info[q].facts.role is Start
    &&& panels_stay(m, m2)
}

/// Link `l` is the filter link between the moved panels at tab indices `i`
/// and `j`, under their new IDs, and the source held that link.
pub open spec fn carries(
    src: ISet<Link>,
    olds: Seq<PanelId>,
    news: Seq<PanelId>,
    i: int,
    j: int,
    l: Link,
) -> bool {
    &&& 0 <= i < olds.len()
    &&& 0 <= j < olds.len()
    &&& src.contains(Link::Filter { from: olds[i], to: olds[j] })
    &&& l == (Link::Filter { from: news[i], to: news[j] })
}

/// LT-25: the links a transfer carries: every link of the source whose two
/// ends both moved, renamed to the fresh IDs.
pub open spec fn carried(src: ISet<Link>, olds: Seq<PanelId>, news: Seq<PanelId>) -> ISet<Link> {
    ISet::new(|l: Link| exists|i: int, j: int| #[trigger] carries(src, olds, news, i, j, l))
}

/// Timeline `t` has a thread place: a target link of its own.
pub open spec fn holds_place(m: LayoutModel, t: PanelId) -> bool {
    m.info.contains_key(t) && m.info[t].facts.role is Timeline && link_target(m, t) is Some
}

/// LT-25: the edit cleared a thread place: some timeline had one and no
/// longer has it.
pub open spec fn lost_place(m: LayoutModel, m2: LayoutModel) -> bool {
    exists|t: PanelId| #[trigger] holds_place(m, t) && !holds_place(m2, t)
}

/// The workspace after a transfer installed the arrangement `now`
/// (LT-25): the undo and redo stacks are empty, because an entry could
/// bring back a panel that now lives in the other window, and the panel
/// counter is at `next`.
pub open spec fn transferred(w: WorkspaceModel, now: LayoutModel, next: nat) -> WorkspaceModel {
    WorkspaceModel {
        now,
        undo: Seq::empty(),
        redo: Seq::empty(),
        next_panel: next,
        resize_run: None,
        jumps: jumps_after(w.jumps, w.jump_at, now),
        jump_at: jump_at_after(w.jumps, w.jump_at, now),
        retired: retired_after(w, now),
        ..w
    }
}

/// `l` is the thread place of a timeline.
pub open spec fn targets_timeline(m: LayoutModel, l: Link) -> bool {
    l is Target && m.info.contains_key(l->Target_from)
        && m.info[l->Target_from].facts.role is Timeline
}

/// The new IDs of the moved panels, in tab order.
pub open spec fn new_ids(panels: Seq<(PanelId, PanelId)>) -> Seq<PanelId> {
    Seq::new(panels.len(), |i: int| panels[i].1)
}

/// The facts of each of `ps`, in order.
pub open spec fn facts_seq(m: LayoutModel, ps: Seq<PanelId>) -> Seq<PanelFacts> {
    Seq::new(ps.len(), |i: int| m.info[ps[i]].facts)
}

/// The active tab the item's group has in the destination: the group's own
/// for a group, and the only tab for a lone panel.
pub open spec fn item_active(m: LayoutModel, item: TransferItem) -> nat {
    match item {
        TransferItem::Panel(_) => 0,
        TransferItem::Group(g) => m.nodes[g].kind->active,
    }
}

/// Every node but `q`, as a predicate.
pub open spec fn other_than(q: NodeId) -> spec_fn(NodeId) -> bool {
    |x: NodeId| x != q
}

/// The axis along which a group that arrives in region `r` is put beside
/// the region's group: stacked in a side dock, side by side elsewhere.
pub open spec fn stack_axis(r: Region) -> Axis {
    if r is Left || r is Right {
        Axis::Vertical
    } else {
        Axis::Horizontal
    }
}

/// LT-25: where the item arrives in the destination `m`. `Into` and
/// `Beside` are taken as given. `Region(r)` means: the single group of a
/// dock that has no tree; otherwise, with the region's most recent group
/// ([`region_group_of`]), the tab after its active one for a lone panel, and
/// a new group after it for a group.
pub open spec fn arrival_plan(m: LayoutModel, single: bool, dest: Dest) -> Plan {
    match dest {
        Dest::Into(g, idx) => Plan::Into(g, idx),
        Dest::Beside(g, dir) => Plan::Beside(g, dir_axis(dir).0, dir_axis(dir).1),
        Dest::Region(r) => if !m.roots.contains_key(r) {
            Plan::NewDock(r)
        } else if single {
            Plan::Into(
                region_group_of(m, r),
                (m.nodes[region_group_of(m, r)].kind->active + 1) as usize,
            )
        } else {
            Plan::Beside(region_group_of(m, r), stack_axis(r), Side::After)
        },
    }
}

/// LT-25, LT-10: why the item cannot leave the source `m`: `Stale` when
/// it is not a live panel or node, `NotTabGroup` when the node is a split,
/// and `StartPanel` when it is a start panel or the group that holds one
/// (WF-10).
pub open spec fn item_refusal(m: LayoutModel, item: TransferItem) -> Option<EditError> {
    match item {
        TransferItem::Panel(p) => if !m.info.contains_key(p) {
            Some(EditError::Stale)
        } else if m.info[p].facts.role is Start {
            Some(EditError::StartPanel)
        } else {
            None
        },
        TransferItem::Group(g) => if !m.nodes.contains_key(g) {
            Some(EditError::Stale)
        } else if !m.is_group(g) {
            Some(EditError::NotTabGroup)
        } else if replaces_start(m, g) {
            Some(EditError::StartPanel)
        } else {
            None
        },
    }
}

/// LT-25, LT-10: why the destination `m` cannot take an arrival by `plan`,
/// as far as its arrangement decides. The group the plan names is `Stale`
/// when it is not a live node and `NotTabGroup` when it is a split; a tab
/// index past the end is `OutOfRange`; a new group that `split`'s rules do
/// not allow ([`split_fits`]) is `TooSmall` when it would join the group's
/// parent and `DepthLimit` when it would wrap the group. An empty dock
/// refuses nothing.
pub open spec fn plan_refusal(m: LayoutModel, plan: Plan) -> Option<EditError> {
    match plan {
        Plan::Into(g, idx) => if !m.nodes.contains_key(g) {
            Some(EditError::Stale)
        } else if !m.is_group(g) {
            Some(EditError::NotTabGroup)
        } else if idx > m.tabs(g).len() {
            Some(EditError::OutOfRange)
        } else {
            None
        },
        Plan::Beside(g, axis, _) => if !m.nodes.contains_key(g) {
            Some(EditError::Stale)
        } else if !m.is_group(g) {
            Some(EditError::NotTabGroup)
        } else if split_fits(m, g, axis) {
            None
        } else if joins_parent(m, g, axis) {
            Some(EditError::TooSmall)
        } else {
            Some(EditError::DepthLimit)
        },
        _ => None,
    }
}

/// LT-25: why the destination `m`, whose panel counter is at `next`,
/// refuses `n` arriving panels, in the order the checks are made:
/// `Exhausted` when the counter cannot number them, `Incompatible` when a
/// group is sent into a tab group, and then [`plan_refusal`] of where they
/// would arrive.
pub open spec fn arrival_refusal(
    m: LayoutModel,
    n: nat,
    next: nat,
    single: bool,
    dest: Dest,
) -> Option<EditError> {
    if next + n > u64::MAX {
        Some(EditError::Exhausted)
    } else if dest is Into && !single {
        Some(EditError::Incompatible)
    } else {
        plan_refusal(m, arrival_plan(m, single, dest))
    }
}

/// LT-25: the refusal of `transfer` that the two arrangements and the
/// destination's counter decide: first [`item_refusal`] in the source,
/// then [`arrival_refusal`] in the destination.
pub open spec fn transfer_refusal(
    sm: LayoutModel,
    dm: LayoutModel,
    d_next: nat,
    item: TransferItem,
    dest: Dest,
) -> Option<EditError> {
    match item_refusal(sm, item) {
        Some(e) => Some(e),
        None => arrival_refusal(dm, item_panels(sm, item).len(), d_next, item is Panel, dest),
    }
}

/// LT-25, LT-4: the source cannot let the item go: the item holds every
/// panel of the centre, so a start panel must take its place, and the
/// source's panel counter cannot number one.
pub open spec fn source_spent(sm: LayoutModel, s_next: nat, item: TransferItem) -> bool {
    s_next == u64::MAX && centre_within(sm, item_panels(sm, item))
}

/// LT-25: why an arrival that the destination's arrangement does not
/// refuse failed all the same: `Full`, and only when it needed a new tab
/// group. The arena cannot hold another node, which the model does not
/// show.
pub open spec fn arrival_full(m: LayoutModel, single: bool, dest: Dest, e: EditError) -> bool {
    e is Full && !(arrival_plan(m, single, dest) is Into)
}

/// LT-25, LT-2: which error `transfer` returns for which input. When the
/// arrangements decide a refusal ([`transfer_refusal`]), that error is
/// returned. Otherwise the error is `Full`, and then only when the arrival
/// needed a new tab group ([`arrival_full`]), or `Exhausted`, and then only
/// because the source cannot make its start panel ([`source_spent`]).
pub open spec fn transfer_err(
    sm: LayoutModel,
    s_next: nat,
    dm: LayoutModel,
    d_next: nat,
    item: TransferItem,
    dest: Dest,
    e: EditError,
) -> bool {
    match transfer_refusal(sm, dm, d_next, item, dest) {
        Some(x) => e == x,
        None => arrival_full(dm, item is Panel, dest, e) || (e is Exhausted && source_spent(
            sm,
            s_next,
            item,
        )),
    }
}

/// LT-25: the start panel an arrival by `plan` replaces: the single panel
/// of the tab group a lone panel joins, when that is the centre's start
/// panel (WF-10). No other panel of the destination leaves.
pub open spec fn replaced_start(m: LayoutModel, plan: Plan) -> Option<PanelId> {
    match plan {
        Plan::Into(g, _) => start_of(m, g),
        _ => None,
    }
}

/// LT-25, LT-18: the destination's own links after an arrival by `plan`:
/// all of them, except those that name the start panel the arriving panel
/// replaced, which are cleared with it.
pub open spec fn own_links_kept(m: LayoutModel, plan: Plan) -> ISet<Link> {
    match replaced_start(m, plan) {
        Some(s) => ISet::new(|l: Link| m.links.contains(l) && !names(l, s)),
        None => m.links,
    }
}

/// LT-25: where the arrived group `h` stands in the destination's trees
/// after an arrival by `plan`, and what the trees keep.
///
/// `Into(g, idx)`: `h` is `g`, which gains the panel at tab `idx` as its
/// active tab, or holds it alone when it held the start panel. No other
/// node changes, and the roots are the same.
///
/// `Beside(g, axis, side)`: `h` is a new group that stands beside `g`
/// along `axis` on `side`, by `split`'s rules. It holds the arrived panels
/// in order with tab `active` active. Every tab group that was there keeps
/// its panels, its active tab, its collapsed flag and its region, and no
/// other tab group joins. Every split but `g`'s parent is as it was
/// ([`beside_frame`]), and nothing outside `g`'s region changes.
///
/// `NewDock(d)`: `h` is a new node, the root and only node of dock `d`. No
/// other node changes.
pub open spec fn arrived_at(
    m: LayoutModel,
    m2: LayoutModel,
    plan: Plan,
    news: Seq<PanelId>,
    h: NodeId,
    active: nat,
) -> bool {
    match plan {
        Plan::Into(g, idx) => {
            &&& h == g
            &&& m.is_group(g)
            &&& idx <= m.tabs(g).len()
            &&& m2.nodes == m.nodes.insert(
                g,
                NodeModel {
                    kind: KindModel::TabGroup {
                        panels: if replaces_start(m, g) {
                            news
                        } else {
                            m.tabs(g).insert(idx as int, news[0])
                        },
                        active: if replaces_start(m, g) {
                            0
                        } else {
                            idx as nat
                        },
                        collapsed: m.nodes[g].kind->collapsed,
                    },
                    ..m.nodes[g]
                },
            )
            &&& m2.roots == m.roots
        },
        Plan::Beside(g, axis, side) => {
            &&& m.is_group(g)
            &&& split_fits(m, g, axis)
            &&& !m.nodes.contains_key(h)
            &&& placed_beside(m2, g, h, axis, side)
            &&& m2.nodes[h].region == m.nodes[g].region
            &&& m2.nodes[h].kind == (KindModel::TabGroup { panels: news, active, collapsed: false })
            &&& forall|x: NodeId| #[trigger]
                m.is_group(x) ==> m2.is_group(x) && m2.nodes[x].kind == m.nodes[x].kind
                    && m2.nodes[x].region == m.nodes[x].region
            &&& forall|x: NodeId| #[trigger] m2.is_group(x) ==> x == h || m.is_group(x)
            &&& beside_frame(m, m2, g)
            &&& same_outside(m, m2, m.nodes[g].region)
        },
        Plan::NewDock(d) => {
            &&& d !is Centre
            &&& !m.roots.contains_key(d)
            &&& !m.nodes.contains_key(h)
            &&& m2.nodes == m.nodes.insert(
                h,
                NodeModel {
                    parent: None,
                    region: d,
                    depth: 0,
                    kind: KindModel::TabGroup { panels: news, active, collapsed: false },
                },
            )
            &&& m2.roots == m.roots.insert(d, h)
        },
        _ => false,
    }
}

/// LT-25: the frame of an arrival by `plan`: everything in the
/// destination but the arriving panels and the links.
///
/// The trees are as [`arrived_at`] says. No dock changes size, and the
/// only visibility that changes is that of a hidden dock the arrived group
/// is in, which is shown. The arrived group is focused and goes to the
/// front of the focus history, whose other entries keep their order; a
/// zoom on another group is cleared. No panel leaves but the start panel
/// the arrival replaced. Every panel that stays keeps its record: its
/// facts, its group and its mark. The one exception is the `Preview` mark
/// of the panel that had focus, which a tab arrival in another group ends,
/// as `insert` does. The arrived panels carry no mark.
pub open spec fn arrival_frame(
    m: LayoutModel,
    m2: LayoutModel,
    plan: Plan,
    news: Seq<PanelId>,
    h: NodeId,
    active: nat,
) -> bool {
    &&& arrived_at(m, m2, plan, news, h, active)
    &&& m2.dock_size == m.dock_size
    &&& m2.dock_visibility == show_dock(m.dock_visibility, m2.nodes[h].region)
    &&& m2.zoomed == zoom_after(m, h)
    &&& m2.mru == seq![h] + keep(m.mru, other_than(h))
    &&& forall|q: PanelId| #[trigger]
        m.info.contains_key(q) ==> (m2.info.contains_key(q) <==> replaced_start(m, plan) != Some(q))
    &&& forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && m2.info.contains_key(q) ==> m2.info[q] == (if plan is Into && q
            == m.focused_panel() && m.focus != h {
            unpreviewed(m.info[q])
        } else {
            m.info[q]
        })
    &&& forall|i: int| 0 <= i < news.len() ==> m2.info[#[trigger] news[i]].opened_by is None
}

/// What an arrival by `plan` leaves, before the links between the moved
/// panels are carried: a well-formed arrangement with the panels in
/// ([`arrived`]), the frame ([`arrival_frame`]), and the destination's own
/// links ([`own_links_kept`]).
pub open spec fn arrival_post(
    m: LayoutModel,
    m2: LayoutModel,
    plan: Plan,
    facts: Seq<PanelFacts>,
    news: Seq<PanelId>,
    h: NodeId,
    active: nat,
    next: nat,
) -> bool {
    &&& m2.wf()
    &&& m2.panels_below(next + facts.len())
    &&& arrived(m, m2, facts, news, h, next)
    &&& arrival_frame(m, m2, plan, news, h, active)
    &&& m2.links == own_links_kept(m, plan)
}

/// LT-25: what the destination `d` is after it received the panels `olds`
/// of the source `sm` as `news` in group `h`: nothing refused the arrival,
/// the panels are in, the frame holds, and the links are the destination's
/// own with those the transfer carries.
pub open spec fn received(
    sm: LayoutModel,
    d: LayoutModel,
    d2: LayoutModel,
    olds: Seq<PanelId>,
    news: Seq<PanelId>,
    h: NodeId,
    active: nat,
    single: bool,
    dest: Dest,
    next: nat,
) -> bool {
    let plan = arrival_plan(d, single, dest);
    &&& next + olds.len() <= u64::MAX
    &&& arrival_refusal(d, olds.len(), next, single, dest) is None
    &&& d2.panels_below(next + olds.len())
    &&& arrived(d, d2, facts_seq(sm, olds), news, h, next)
    &&& arrival_frame(d, d2, plan, news, h, active)
    &&& d2.links == own_links_kept(d, plan).union(carried(sm.links, olds, news))
    &&& (!single ==> !d.nodes.contains_key(h) && d2.tabs(h) == news && d2.nodes[h].kind->active
        == active)
}

/// LT-25's frame: what `transfer` keeps, and that it was not refused.
///
/// No refusal condition held ([`transfer_refusal`], [`source_spent`]). The
/// destination `d2` is `d` with the item arrived by [`arrival_plan`] and
/// nothing else changed ([`arrival_frame`]). Its links are exactly its own
/// ([`own_links_kept`]) and the carried ones. The source closed the item's
/// panels one after another by `close`'s rules, so its links are repaired
/// at each step as LT-18 says ([`closes_in_order`]).
pub open spec fn transfer_frame(
    s: WorkspaceModel,
    d: WorkspaceModel,
    s2: WorkspaceModel,
    d2: WorkspaceModel,
    item: TransferItem,
    dest: Dest,
    news: Seq<PanelId>,
    h: NodeId,
) -> bool {
    let olds = item_panels(s.now, item);
    let plan = arrival_plan(d.now, item is Panel, dest);
    &&& transfer_refusal(s.now, d.now, d.next_panel, item, dest) is None
    &&& !source_spent(s.now, s.next_panel, item)
    &&& arrival_frame(d.now, d2.now, plan, news, h, item_active(s.now, item))
    &&& d2.now.links == own_links_kept(d.now, plan).union(carried(s.now.links, olds, news))
    &&& exists|t: CloseTrace| #[trigger]
        closes_in_order(t, s.now, s2.now, olds, s.next_panel, s2.next_panel, s.start)
}

impl Arena {
    /// Resolves where the item arrives (LT-25): [`arrival_plan`], or
    /// `Incompatible` for a group sent into a tab group.
    fn arrival_plan_op(&self, dest: Dest, single: bool) -> (r: Result<Plan, EditError>)
        requires
            self@.wf(),
        ensures
            match r {
                Ok(plan) => {
                    &&& plan == arrival_plan(self@, single, dest)
                    &&& !(dest is Into && !single)
                    &&& (plan matches Plan::NewDock(d) ==> d !is Centre
                        && !self@.roots.contains_key(d))
                },
                Err(e) => e is Incompatible && dest is Into && !single,
            },
    {
        match dest {
            Dest::Into(g, idx) => {
                if !single {
                    return Err(EditError::Incompatible);
                }
                Ok(Plan::Into(g, idx))
            },
            Dest::Beside(g, dir) => {
                let (axis, side) = dir_axis_exec(dir);
                Ok(Plan::Beside(g, axis, side))
            },
            Dest::Region(r) => {
                proof {
                    self@.lemma_roots();
                }
                match self.root(r) {
                    None => Ok(Plan::NewDock(r)),
                    Some(root) => {
                        let target = self.region_group(r, root);
                        if single {
                            proof {
                                self@.lemma_node(target);
                            }
                            let count = self.tab_count(target);
                            let act = self.active(target);
                            let at = if act < count {
                                act + 1
                            } else {
                                count
                            };
                            Ok(Plan::Into(target, at))
                        } else {
                            let axis = match r {
                                Region::Left | Region::Right => Axis::Vertical,
                                _ => Axis::Horizontal,
                            };
                            Ok(Plan::Beside(target, axis, Side::After))
                        }
                    },
                }
            },
        }
    }

    /// A lone panel arrives as tab `idx` of tab group `g`, which is
    /// focused (LT-25).
    fn arrive_tab(&mut self, facts: PanelFacts, g: NodeId, idx: usize, next_panel: u64) -> (r:
        Result<PanelId, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
            next_panel < u64::MAX,
            facts.role !is Start,
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(p) => final(self).repr_ok() && arrival_post(
                    old(self)@,
                    final(self)@,
                    Plan::Into(g, idx),
                    seq![facts],
                    seq![p],
                    g,
                    0,
                    next_panel as nat,
                ),
                Err(e) => plan_refusal(old(self)@, Plan::Into(g, idx)) == Some(e),
            },
    {
        let ghost m = self@;
        let p = match self.insert_op(facts, g, idx, next_panel) {
            Ok(p) => p,
            Err(e) => {
                return Err(e);
            },
        };
        let ghost m1 = self@;
        match self.focus_group_op(g) {
            Ok(()) => {},
            Err(e) => {
                proof {
                    // Dead: `g` is a live tab group after the insert.
                    assert(false);
                }
                return Err(e);
            },
        }
        proof {
            lemma_arrive_tab(m, m1, self@, facts, g, idx, p, next_panel as nat);
        }
        Ok(p)
    }

    /// A panel arrives as the single panel of a new group beside tab group
    /// `g`, which is focused (LT-25).
    fn arrive_beside(
        &mut self,
        facts: PanelFacts,
        g: NodeId,
        axis: Axis,
        side: Side,
        next_panel: u64,
    ) -> (r: Result<(PanelId, NodeId), EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
            next_panel < u64::MAX,
            facts.role !is Start,
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok((p, h)) => final(self).repr_ok() && arrival_post(
                    old(self)@,
                    final(self)@,
                    Plan::Beside(g, axis, side),
                    seq![facts],
                    seq![p],
                    h,
                    0,
                    next_panel as nat,
                ),
                Err(e) => match plan_refusal(old(self)@, Plan::Beside(g, axis, side)) {
                    Some(x) => e == x,
                    None => e is Full,
                },
            },
    {
        let ghost m = self@;
        let p = match self.split_op(g, axis, side, facts, next_panel) {
            Ok(p) => p,
            Err(e) => {
                return Err(e);
            },
        };
        let h = self.panel_group(p);
        proof {
            lemma_arrive_beside(m, self@, facts, g, axis, side, p, h, next_panel as nat);
        }
        Ok((p, h))
    }

    /// A panel arrives as the single group of dock `d`, which has no tree;
    /// the dock is shown and the group focused (LT-25).
    fn arrive_dock(&mut self, facts: PanelFacts, d: Region, next_panel: u64) -> (r: Result<
        (PanelId, NodeId),
        EditError,
    >)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
            next_panel < u64::MAX,
            facts.role !is Start,
            d !is Centre,
            !old(self)@.roots.contains_key(d),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok((p, h)) => final(self).repr_ok() && arrival_post(
                    old(self)@,
                    final(self)@,
                    Plan::NewDock(d),
                    seq![facts],
                    seq![p],
                    h,
                    0,
                    next_panel as nat,
                ),
                Err(e) => e is Full,
            },
    {
        let ghost m = self@;
        let p = PanelId { raw: next_panel };
        let h = match self.new_dock_root(d, p, facts) {
            Ok(h) => h,
            Err(e) => {
                return Err(e);
            },
        };
        let ghost m1 = self@;
        self.finish(h, None, None, false);
        proof {
            lemma_arrive_dock(m, m1, self@, facts, d, p, h, next_panel as nat);
        }
        Ok((p, h))
    }

    /// The arrival of moved panels (LT-25): the first where
    /// [`arrival_plan`] says, the rest as further tabs of its group, in
    /// order, with tab `active` active.
    #[expect(
        clippy::many_single_char_names,
        reason = "the names are those of the property's statement in docs/verification.md"
    )]
    pub(crate) fn arrive_op(
        &mut self,
        facts: &Vec<PanelFacts>,
        active: usize,
        dest: Dest,
        single: bool,
        next_panel: u64,
    ) -> (r: Result<(Vec<PanelId>, NodeId), EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
            facts@.len() >= 1,
            single ==> facts@.len() == 1,
            active < facts@.len(),
            forall|i: int| 0 <= i < facts@.len() ==> (#[trigger] facts@[i]).role !is Start,
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok((news, h)) => {
                    &&& final(self).repr_ok()
                    &&& next_panel as nat + facts@.len() <= u64::MAX
                    &&& arrival_refusal(
                        old(self)@,
                        facts@.len(),
                        next_panel as nat,
                        single,
                        dest,
                    ) is None
                    &&& arrival_post(
                        old(self)@,
                        final(self)@,
                        arrival_plan(old(self)@, single, dest),
                        facts@,
                        news@,
                        h,
                        active as nat,
                        next_panel as nat,
                    )
                    &&& forall|l: Link| #[trigger]
                        final(self)@.links.contains(l) ==> old(self)@.links.contains(l)
                    &&& (!single ==> !old(self)@.nodes.contains_key(h) && final(self)@.tabs(h)
                        == news@ && final(self)@.nodes[h].kind->active == active)
                },
                Err(e) => match arrival_refusal(
                    old(self)@,
                    facts@.len(),
                    next_panel as nat,
                    single,
                    dest,
                ) {
                    Some(x) => e == x,
                    None => arrival_full(old(self)@, single, dest, e),
                },
            },
    {
        let ghost m = self@;
        let n = facts.len();
        let room = u64::MAX - next_panel;
        match u64::try_from(n) {
            Ok(n64) if n64 <= room => {},
            _ => {
                return Err(EditError::Exhausted);
            },
        }
        let plan = match self.arrival_plan_op(dest, single) {
            Ok(plan) => plan,
            Err(e) => {
                return Err(e);
            },
        };
        let f0 = get(facts, 0);
        let (p0, h) = match plan {
            Plan::Into(g, idx) => match self.arrive_tab(f0, g, idx, next_panel) {
                Ok(p) => (p, g),
                Err(e) => {
                    return Err(e);
                },
            },
            Plan::Beside(g, axis, side) => match self.arrive_beside(f0, g, axis, side, next_panel) {
                Ok(x) => x,
                Err(e) => {
                    return Err(e);
                },
            },
            Plan::NewDock(d) => match self.arrive_dock(f0, d, next_panel) {
                Ok(x) => x,
                Err(e) => {
                    return Err(e);
                },
            },
            Plan::Noop | Plan::Reorder(_) => {
                proof {
                    // Dead: an arrival is never one of these plans.
                    assert(false);
                }
                return Err(EditError::Incompatible);
            },
        };
        let mut news = one(p0);
        proof {
            assert(facts@.take(1) =~= seq![facts@[0]]);
        }
        let mut i: usize = if single {
            n
        } else {
            1
        };
        while i < n
            invariant
                self.aged(*old(self)),
                1 <= i <= n,
                m.wf(),
                m.panels_below(next_panel as nat),
                single ==> i == n,
                n == facts@.len(),
                active < n,
                next_panel as nat + n <= u64::MAX,
                self.repr_ok(),
                !single ==> news@.len() == i,
                single ==> news@.len() == 1,
                plan == arrival_plan(m, single, dest),
                !single ==> !(plan is Into),
                arrival_post(
                    m,
                    self@,
                    plan,
                    facts@.take(news@.len() as int),
                    news@,
                    h,
                    (news@.len() - 1) as nat,
                    next_panel as nat,
                ),
                !single ==> !m.nodes.contains_key(h),
                !single ==> self@.tabs(h) == news@,
                forall|j: int| 0 <= j < facts@.len() ==> (#[trigger] facts@[j]).role !is Start,
            decreases n - i,
        {
            let ghost c = self@;
            let ghost prev = news@;
            let f = get(facts, i);
            proof {
                assert(c.info[prev[0]].facts == facts@.take(i as int)[0]);
                assert(c.tabs(h)[0] == prev[0]);
            }
            let Ok(add) = u64::try_from(i) else {
                proof {
                    // Dead: `i` is below the count that fits the counter.
                    assert(false);
                }
                return Err(EditError::Exhausted);
            };
            let p = match self.insert_op(f, h, i, next_panel + add) {
                Ok(p) => p,
                Err(e) => {
                    proof {
                        // Dead: the group is live, holds no start panel
                        // and has `i` tabs, and the counter has room.
                        assert(false);
                    }
                    return Err(e);
                },
            };
            news.push(p);
            proof {
                lemma_arrive_more(
                    m,
                    c,
                    self@,
                    plan,
                    facts@,
                    prev,
                    h,
                    p,
                    i as int,
                    next_panel as nat,
                );
                assert(facts@.take(i as int + 1) =~= facts@.take(i as int).push(f));
            }
            i += 1;
        }
        proof {
            assert(facts@.take(n as int) =~= facts@);
        }
        if !single {
            let ghost c = self@;
            match self.activate_op(h, active) {
                Ok(()) => {},
                Err(e) => {
                    proof {
                        // Dead: the group is live and has a tab `active`.
                        assert(false);
                    }
                    return Err(e);
                },
            }
            proof {
                lemma_arrive_active(
                    m,
                    c,
                    self@,
                    plan,
                    facts@,
                    news@,
                    h,
                    active as nat,
                    next_panel as nat,
                );
            }
        }
        Ok((news, h))
    }

    /// The panels of the item, in tab order, with the tab that is active
    /// in the destination, or why the item cannot leave (LT-25, LT-10).
    pub(crate) fn item_victims(&self, item: TransferItem) -> (r: Result<
        (Vec<PanelId>, usize),
        EditError,
    >)
        requires
            self.repr_ok(),
            self@.wf(),
        ensures
            match r {
                Ok((victims, active)) => {
                    let m = self@;
                    &&& item_refusal(m, item) is None
                    &&& victims@ == item_panels(m, item)
                    &&& victims@.len() >= 1
                    &&& active < victims@.len()
                    &&& active as nat == item_active(m, item)
                    &&& victims@.no_duplicates()
                    &&& forall|i: int|
                        0 <= i < victims@.len() ==> m.info.contains_key(#[trigger] victims@[i])
                            && m.panel_region(victims@[i]) == item_region(m, item)
                            && m.info[victims@[i]].facts.role !is Start
                },
                Err(e) => item_refusal(self@, item) == Some(e),
            },
    {
        let ghost m = self@;
        match item {
            TransferItem::Panel(p) => {
                if !self.has_panel(p) {
                    return Err(EditError::Stale);
                }
                if is_start(self.panel_facts(p).role) {
                    return Err(EditError::StartPanel);
                }
                let victims = one(p);
                proof {
                    assert(victims@.len() == 1);
                    assert(victims@[0] == p);
                }
                Ok((victims, 0))
            },
            TransferItem::Group(g) => {
                match self.check_group(g) {
                    Ok(()) => {},
                    Err(e) => {
                        return Err(e);
                    },
                }
                proof {
                    m.lemma_node(g);
                    m.lemma_tab(g, 0);
                }
                let tabs = self.tabs(g);
                if is_start(self.panel_facts(get(&tabs, 0)).role) {
                    return Err(EditError::StartPanel);
                }
                let active = self.active(g);
                proof {
                    assert forall|i: int| 0 <= i < tabs@.len() implies m.info.contains_key(
                        #[trigger] tabs@[i],
                    ) && m.panel_region(tabs@[i]) == m.nodes[g].region
                        && m.info[tabs@[i]].facts.role !is Start by {
                        m.lemma_tab(g, i);
                        m.lemma_tab(g, 0);
                    }
                }
                Ok((tabs, active))
            },
        }
    }

    /// The destination's half of a transfer (LT-25): the panels `victims`
    /// of `src` arrive by `dest`, and the filter links between them are
    /// carried under the new IDs.
    fn receive_op(
        &mut self,
        src: &Arena,
        victims: &Vec<PanelId>,
        active: usize,
        dest: Dest,
        single: bool,
        next_panel: u64,
    ) -> (r: Result<(Vec<PanelId>, NodeId), EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
            src.repr_ok(),
            src@.wf(),
            victims@.len() >= 1,
            single ==> victims@.len() == 1,
            active < victims@.len(),
            victims@.no_duplicates(),
            forall|i: int|
                0 <= i < victims@.len() ==> src@.info.contains_key(#[trigger] victims@[i])
                    && src@.info[victims@[i]].facts.role !is Start,
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok((news, h)) => final(self).repr_ok() && final(self)@.wf() && received(
                    src@,
                    old(self)@,
                    final(self)@,
                    victims@,
                    news@,
                    h,
                    active as nat,
                    single,
                    dest,
                    next_panel as nat,
                ),
                Err(e) => match arrival_refusal(
                    old(self)@,
                    victims@.len(),
                    next_panel as nat,
                    single,
                    dest,
                ) {
                    Some(x) => e == x,
                    None => arrival_full(old(self)@, single, dest, e),
                },
            },
    {
        let ghost sm = src@;
        let ghost d0 = self@;
        let ghost olds = victims@;
        let ghost plan = arrival_plan(d0, single, dest);
        let facts = src.facts_of(victims);
        let pairs = src.filter_pairs(victims);
        let (news, h) = match self.arrive_op(&facts, active, dest, single, next_panel) {
            Ok(x) => x,
            Err(e) => {
                return Err(e);
            },
        };
        let ghost d1 = self@;
        let ghost want = d1.links.union(carried(sm.links, olds, news@));
        proof {
            assert(facts@ =~= facts_seq(sm, olds));
            lemma_links_ok(sm);
            lemma_links_ok(d0);
            assert forall|x: int, y: int|
                0 <= x < news@.len() && 0 <= y < news@.len() && x != y implies news@[x]
                != news@[y] by {
                assert(news@[x].spec_raw() != news@[y].spec_raw());
            }
            assert forall|l: Link, i: int|
                #![trigger d1.links.contains(l), news@[i]]
                d1.links.contains(l) && 0 <= i < news@.len() implies !names(l, news@[i]) by {
                assert(d0.links.contains(l));
                assert(d0.link_ok(l));
            }
            assert forall|i: int, j: int|
                0 <= i < olds.len() && 0 <= j < olds.len() && #[trigger] sm.links.contains(
                    Link::Filter { from: olds[i], to: olds[j] },
                ) implies i != j && d1.info[news@[i]].facts.role is Navigation by {
                assert(sm.link_ok(Link::Filter { from: olds[i], to: olds[j] }));
            }
            assert(filter_acyclic(sm.links));
            lemma_carried_fit(d1, sm.links, olds, news@);
            assert forall|l: Link|
                want.contains(l) <==> d1.links.contains(l) || exists|k: int|
                    0 <= k < pairs@.len() && l == (Link::Filter {
                        from: news@[(#[trigger] pairs@[k]).0 as int],
                        to: news@[pairs@[k].1 as int],
                    }) by {
                let c = carried(sm.links, olds, news@);
                if c.contains(l) {
                    let (i, j) = choose|i: int, j: int| #[trigger]
                        carries(sm.links, olds, news@, i, j, l);
                    assert(pairs@.contains((i as usize, j as usize)));
                    let k = choose|k: int|
                        0 <= k < pairs@.len() && pairs@[k] == (i as usize, j as usize);
                    assert(l == (Link::Filter {
                        from: news@[pairs@[k].0 as int],
                        to: news@[pairs@[k].1 as int],
                    }));
                }
                if exists|k: int|
                    0 <= k < pairs@.len() && l == (Link::Filter {
                        from: news@[(#[trigger] pairs@[k]).0 as int],
                        to: news@[pairs@[k].1 as int],
                    }) {
                    let k = choose|k: int|
                        0 <= k < pairs@.len() && l == (Link::Filter {
                            from: news@[(#[trigger] pairs@[k]).0 as int],
                            to: news@[pairs@[k].1 as int],
                        });
                    assert(carries(
                        sm.links,
                        olds,
                        news@,
                        pairs@[k].0 as int,
                        pairs@[k].1 as int,
                        l,
                    ));
                }
            }
        }
        self.carry_op(&news, &pairs, Ghost(want));
        proof {
            lemma_links_keep_frame(
                d0,
                d1,
                self@,
                plan,
                facts@,
                news@,
                h,
                active as nat,
                next_panel as nat,
            );
        }
        Ok((news, h))
    }

    /// The facts of each of `ps`, in order.
    pub(crate) fn facts_of(&self, ps: &Vec<PanelId>) -> (r: Vec<PanelFacts>)
        requires
            self.repr_ok(),
            forall|i: int| 0 <= i < ps@.len() ==> self@.info.contains_key(#[trigger] ps@[i]),
        ensures
            r@.len() == ps@.len(),
            forall|i: int| 0 <= i < ps@.len() ==> #[trigger] r@[i] == self@.info[ps@[i]].facts,
    {
        let mut out: Vec<PanelFacts> = Vec::new();
        let mut i: usize = 0;
        while i < ps.len()
            invariant
                i <= ps@.len(),
                self.repr_ok(),
                out@.len() == i,
                forall|j: int| 0 <= j < ps@.len() ==> self@.info.contains_key(#[trigger] ps@[j]),
                forall|j: int| 0 <= j < i ==> #[trigger] out@[j] == self@.info[ps@[j]].facts,
            decreases ps@.len() - i,
        {
            out.push(self.panel_facts(get(ps, i)));
            i += 1;
        }
        out
    }

    /// The tab indices of the filter links between the panels `olds`: one
    /// pair for each link of this arrangement whose two ends are among
    /// them.
    fn filter_pairs(&self, olds: &Vec<PanelId>) -> (r: Vec<(usize, usize)>)
        requires
            olds@.no_duplicates(),
        ensures
            forall|k: int|
                0 <= k < r@.len() ==> {
                    let pair = #[trigger] r@[k];
                    &&& pair.0 < olds@.len()
                    &&& pair.1 < olds@.len()
                    &&& self@.links.contains(
                        Link::Filter { from: olds@[pair.0 as int], to: olds@[pair.1 as int] },
                    )
                },
            forall|i: int, j: int|
                0 <= i < olds@.len() && 0 <= j < olds@.len() && #[trigger] self@.links.contains(
                    Link::Filter { from: olds@[i], to: olds@[j] },
                ) ==> r@.contains((i as usize, j as usize)),
    {
        let ghost m = self@;
        let ls = self.links();
        let mut out: Vec<(usize, usize)> = Vec::new();
        let mut k: usize = 0;
        while k < ls.len()
            invariant
                k <= ls@.len(),
                m.links == seq_set(ls@),
                olds@.no_duplicates(),
                forall|x: int|
                    0 <= x < out@.len() ==> {
                        let pair = #[trigger] out@[x];
                        &&& pair.0 < olds@.len()
                        &&& pair.1 < olds@.len()
                        &&& m.links.contains(
                            Link::Filter { from: olds@[pair.0 as int], to: olds@[pair.1 as int] },
                        )
                    },
                forall|y: int, i: int, j: int|
                    0 <= y < k && 0 <= i < olds@.len() && 0 <= j < olds@.len() && #[trigger] ls@[y]
                        == (Link::Filter { from: #[trigger] olds@[i], to: #[trigger] olds@[j] })
                        ==> out@.contains((i as usize, j as usize)),
            decreases ls@.len() - k,
        {
            let ghost prev = out@;
            if let Link::Filter { from, to } = get(&ls, k) {
                let a = index_of_panel(olds, from);
                let b = index_of_panel(olds, to);
                if let (Some(i), Some(j)) = (a, b) {
                    proof {
                        assert(ls@.contains(ls@[k as int]));
                    }
                    out.push((i, j));
                    proof {
                        lemma_push_contains(prev, (i, j));
                    }
                }
            }
            proof {
                assert forall|x: (usize, usize)| prev.contains(x) implies out@.contains(x) by {
                    if out@.len() > prev.len() {
                        lemma_push_contains(prev, out@.last());
                        assert(out@ =~= prev.push(out@.last()));
                    }
                }
                assert forall|y: int, i: int, j: int|
                    0 <= y < k + 1 && 0 <= i < olds@.len() && 0 <= j < olds@.len()
                        && #[trigger] ls@[y] == (Link::Filter {
                        from: #[trigger] olds@[i],
                        to: #[trigger] olds@[j],
                    }) implies out@.contains((i as usize, j as usize)) by {
                    if y < k {
                        assert(prev.contains((i as usize, j as usize)));
                    } else {
                        assert(out@.last() == (i as usize, j as usize));
                        assert(out@[out@.len() - 1] == (i as usize, j as usize));
                    }
                }
            }
            k += 1;
        }
        proof {
            assert forall|i: int, j: int|
                0 <= i < olds@.len() && 0 <= j < olds@.len() && #[trigger] m.links.contains(
                    Link::Filter { from: olds@[i], to: olds@[j] },
                ) implies out@.contains((i as usize, j as usize)) by {
                let l = Link::Filter { from: olds@[i], to: olds@[j] };
                assert(ls@.contains(l));
                let y = choose|y: int| 0 <= y < ls@.len() && ls@[y] == l;
                assert(ls@[y] == (Link::Filter { from: olds@[i], to: olds@[j] }));
            }
        }
        out
    }

    /// The timelines that have a thread place.
    fn place_holders(&self) -> (r: Vec<PanelId>)
        requires
            self.repr_ok(),
            self@.wf(),
        ensures
            forall|t: PanelId| r@.contains(t) <==> holds_place(self@, t),
    {
        let ghost m = self@;
        let ls = self.links();
        let mut out: Vec<PanelId> = Vec::new();
        let mut k: usize = 0;
        proof {
            lemma_links_ok(m);
        }
        while k < ls.len()
            invariant
                k <= ls@.len(),
                self.repr_ok(),
                self@ == m,
                m.links == seq_set(ls@),
                forall|l: Link| #[trigger] m.links.contains(l) ==> m.link_ok(l),
                forall|t: PanelId| out@.contains(t) ==> holds_place(m, t),
                forall|y: int|
                    0 <= y < k && targets_timeline(m, #[trigger] ls@[y]) ==> out@.contains(
                        ls@[y]->Target_from,
                    ),
            decreases ls@.len() - k,
        {
            let ghost prev = out@;
            if let Link::Target { from, .. } = get(&ls, k) {
                proof {
                    assert(ls@.contains(ls@[k as int]));
                    assert(m.links.contains(ls@[k as int]));
                    assert(m.link_ok(ls@[k as int]));
                }
                if matches!(self.panel_facts(from).role, PanelRole::Timeline) {
                    out.push(from);
                    proof {
                        lemma_push_contains(prev, from);
                    }
                }
            }
            proof {
                assert forall|x: PanelId| prev.contains(x) implies out@.contains(x) by {
                    if out@.len() > prev.len() {
                        lemma_push_contains(prev, out@.last());
                        assert(out@ =~= prev.push(out@.last()));
                    }
                }
            }
            k += 1;
        }
        proof {
            assert forall|t: PanelId| holds_place(m, t) implies out@.contains(t) by {
                let x = link_target(m, t).unwrap();
                let l = Link::Target { from: t, to: x };
                assert(m.links.contains(l));
                assert(ls@.contains(l));
                let y = choose|y: int| 0 <= y < ls@.len() && ls@[y] == l;
                assert(targets_timeline(m, ls@[y]));
            }
        }
        out
    }

    /// Whether any of `holders` has no thread place here.
    fn place_lost(&self, holders: &Vec<PanelId>) -> (r: bool)
        requires
            self.repr_ok(),
            self@.wf(),
        ensures
            r == exists|i: int|
                0 <= i < holders@.len() && !holds_place(self@, #[trigger] holders@[i]),
    {
        let mut k: usize = 0;
        while k < holders.len()
            invariant
                k <= holders@.len(),
                self.repr_ok(),
                self@.wf(),
                forall|i: int| 0 <= i < k ==> holds_place(self@, #[trigger] holders@[i]),
            decreases holders@.len() - k,
        {
            let t = get(holders, k);
            let keeps = self.has_panel(t) && matches!(self.panel_facts(t).role, PanelRole::Timeline)
                && self.link_target_op(t).is_some();
            if !keeps {
                return true;
            }
            k += 1;
        }
        false
    }

    /// Adds the links a transfer carries (LT-25): one filter link between
    /// the arrived panels for each pair of tab indices.
    fn carry_op(
        &mut self,
        news: &Vec<PanelId>,
        pairs: &Vec<(usize, usize)>,
        Ghost(want): Ghost<ISet<Link>>,
    )
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            forall|k: int|
                0 <= k < pairs@.len() ==> (#[trigger] pairs@[k]).0 < news@.len() && pairs@[k].1
                    < news@.len(),
            forall|l: Link|
                want.contains(l) <==> old(self)@.links.contains(l) || exists|k: int|
                    0 <= k < pairs@.len() && l == (Link::Filter {
                        from: news@[(#[trigger] pairs@[k]).0 as int],
                        to: news@[pairs@[k].1 as int],
                    }),
            links_fit(old(self)@, want),
        ensures
            final(self).aged(*old(self)),
            final(self).repr_ok(),
            final(self)@.wf(),
            final(self)@ == (LayoutModel { links: want, ..old(self)@ }),
    {
        let ghost m = self@;
        let ls = self.links();
        let mut out = ls;
        let mut k: usize = 0;
        while k < pairs.len()
            invariant
                k <= pairs@.len(),
                forall|x: int|
                    0 <= x < pairs@.len() ==> (#[trigger] pairs@[x]).0 < news@.len() && pairs@[x].1
                        < news@.len(),
                forall|l: Link|
                    out@.contains(l) <==> m.links.contains(l) || exists|x: int|
                        0 <= x < k && l == (Link::Filter {
                            from: news@[(#[trigger] pairs@[x]).0 as int],
                            to: news@[pairs@[x].1 as int],
                        }),
            decreases pairs@.len() - k,
        {
            let pair = get(pairs, k);
            let l = Link::Filter { from: get(news, pair.0), to: get(news, pair.1) };
            let ghost prev = out@;
            out.push(l);
            proof {
                lemma_push_contains(prev, l);
                assert forall|y: Link|
                    out@.contains(y) <==> m.links.contains(y) || exists|x: int|
                        0 <= x < k + 1 && y == (Link::Filter {
                            from: news@[(#[trigger] pairs@[x]).0 as int],
                            to: news@[pairs@[x].1 as int],
                        }) by {
                    if out@.contains(y) && !m.links.contains(y) {
                        if prev.contains(y) {
                            let x = choose|x: int|
                                0 <= x < k && y == (Link::Filter {
                                    from: news@[(#[trigger] pairs@[x]).0 as int],
                                    to: news@[pairs@[x].1 as int],
                                });
                            assert(0 <= x < k + 1);
                        } else {
                            assert(y == (Link::Filter {
                                from: news@[pairs@[k as int].0 as int],
                                to: news@[pairs@[k as int].1 as int],
                            }));
                        }
                    }
                    if exists|x: int|
                        0 <= x < k + 1 && y == (Link::Filter {
                            from: news@[(#[trigger] pairs@[x]).0 as int],
                            to: news@[pairs@[x].1 as int],
                        }) {
                        let x = choose|x: int|
                            0 <= x < k + 1 && y == (Link::Filter {
                                from: news@[(#[trigger] pairs@[x]).0 as int],
                                to: news@[pairs@[x].1 as int],
                            });
                        if x < k {
                            assert(prev.contains(y));
                        }
                    }
                }
            }
            k += 1;
        }
        proof {
            assert(seq_set(out@) =~= want);
            lemma_frame(m, LayoutModel { links: want, ..m });
            let m2 = LayoutModel { links: want, ..m };
            assert(m2.links_wf()) by {
                reveal(LayoutModel::links_wf);
            }
        }
        self.set_links(out);
    }
}

impl Layout {
    /// Moves a panel, or a whole tab group, into another window's
    /// workspace at `dest` (LT-25). The item leaves this workspace by
    /// `close`'s rules, with a fresh start panel when it was the centre's
    /// last panel, and is not recorded in the closed list. Each moved panel
    /// gets a fresh `PanelId` from the destination's counter, with its
    /// facts; a group arrives as one new group, in order, with the same
    /// active tab. The filter links between panels that moved together are
    /// carried under the new IDs; every other link a moved panel was an end
    /// of is gone. The undo and redo stacks of both workspaces are emptied.
    /// Returns the old and new IDs, the destination group, and whether a
    /// thread place was cleared in this workspace.
    ///
    /// A single panel may go into a tab group at a tab index, beside a tab
    /// group, or into a region; a group may go beside a tab group or into a
    /// region. Into a region with a tree, a panel becomes the tab after the
    /// active one of the region's most recent group, and a group a new
    /// group after it, stacked in a side dock.
    ///
    /// The destination keeps everything else. Its own links stay, except a
    /// filter link to the start panel that the arriving panel replaced.
    /// Its other panels keep their facts, groups and marks, except that a
    /// tab arrival in another group than the focused one ends the preview
    /// mark of the panel that had focus. Its other tab groups, its dock
    /// sizes and the docks the arrival is not in are as they were.
    ///
    /// # Errors
    ///
    /// In this order, and with both workspaces unchanged (LT-2):
    ///
    /// - `Stale` when the item is not a live panel or node, `NotTabGroup`
    ///   when the node is a split, and `StartPanel` when the item is or
    ///   holds a start panel;
    /// - `Exhausted` when the destination's panel counter cannot number
    ///   the arriving panels;
    /// - `Incompatible` when a group is sent into a tab group;
    /// - `Stale` or `NotTabGroup` when the destination group is not a live
    ///   tab group (LT-10), and `OutOfRange` when the tab index is past the
    ///   end;
    /// - `TooSmall` or `DepthLimit` when `split`'s rules do not allow the
    ///   new group;
    /// - `Full` when the arrival needs a new group and the destination's
    ///   arena cannot hold it;
    /// - `Exhausted` when the item holds every panel of this workspace's
    ///   centre and its panel counter cannot number the start panel that
    ///   would take their place.
    pub(crate) fn transfer(&mut self, item: TransferItem, to: &mut Layout, dest: Dest) -> (r:
        Result<Transferred, EditError>)
        ensures
            match r {
                Ok(t) => {
                    let s = old(self)@;
                    let d = old(to)@;
                    let s2 = final(self)@;
                    let d2 = final(to)@;
                    let olds = item_panels(s.now, item);
                    let news = new_ids(t.panels@);
                    let facts = facts_seq(s.now, olds);
                    &&& item_ok(s.now, item)
                    &&& t.panels@.len() == olds.len()
                    &&& forall|i: int|
                        0 <= i < olds.len() ==> (#[trigger] t.panels@[i]).0 == olds[i]
                    &&& closed_set_post(
                        s.now,
                        s2.now,
                        olds,
                        item_region(s.now, item),
                        s.next_panel,
                        s2.next_panel,
                        s.start,
                    )
                    &&& arrived(d.now, d2.now, facts, news, t.group, d.next_panel)
                    &&& (item matches TransferItem::Group(g) ==> !d.now.nodes.contains_key(t.group)
                        && d2.now.tabs(t.group) == news && d2.now.nodes[t.group].kind->active
                        == s.now.nodes[g].kind->active)
                    &&& forall|l: Link| #[trigger]
                        d2.now.links.contains(l) ==> d.now.links.contains(l) || carried(
                            s.now.links,
                            olds,
                            news,
                        ).contains(l)
                    &&& forall|l: Link| #[trigger]
                        carried(s.now.links, olds, news).contains(l) ==> d2.now.links.contains(l)
                    &&& t.lost_thread_place == lost_place(s.now, s2.now)
                    &&& s2 == transferred(s, s2.now, s2.next_panel)
                    &&& d2 == transferred(d, d2.now, d.next_panel + olds.len())
                    &&& transfer_frame(s, d, s2, d2, item, dest, news, t.group)
                },
                Err(e) => final(self)@ == old(self)@ && final(to)@ == old(to)@ && transfer_err(
                    old(self)@.now,
                    old(self)@.next_panel,
                    old(to)@.now,
                    old(to)@.next_panel,
                    item,
                    dest,
                    e,
                ),
            },
    {
        proof {
            use_type_invariant(&*self);
            use_type_invariant(&*to);
        }
        let ghost s0 = self@;
        let ghost d0 = to@;
        let ghost sm = s0.now;
        let mut src = self.arena.dup();
        let mut dst = to.arena.dup();
        // The item, and what the destination needs to know of it.
        let (victims, active) = match src.item_victims(item) {
            Ok(x) => x,
            Err(e) => {
                return Err(e);
            },
        };
        let ghost olds = victims@;
        let ghost r = item_region(sm, item);
        let holders = src.place_holders();
        let single = matches!(item, TransferItem::Panel(_));
        // The destination first: it is the step the arrangements can refuse.
        let dnp = to.next_panel;
        let (news, h) = match dst.receive_op(&src, &victims, active, dest, single, dnp) {
            Ok(x) => x,
            Err(e) => {
                return Err(e);
            },
        };
        // The source: the item leaves by `close`'s rules.
        let snp = self.next_panel;
        let out = match src.close_all(&victims, Ghost(r), snp, self.start) {
            Ok(out) => out,
            Err(e) => {
                return Err(e);
            },
        };
        proof {
            lemma_source_not_spent(sm, src@, olds, r, snp as nat, out.next_panel as nat, s0.start);
        }
        let lost = src.place_lost(&holders);
        let Ok(moved) = u64::try_from(victims.len()) else {
            proof {
                // Dead: the destination's counter numbered every panel.
                assert(false);
            }
            return Err(EditError::Exhausted);
        };
        // Both workspaces lose their undo history, and take the result.
        let mut undo: Vec<Arena> = Vec::new();
        core::mem::swap(&mut self.undo, &mut undo);
        let mut redo: Vec<Arena> = Vec::new();
        core::mem::swap(&mut self.redo, &mut redo);
        let ghost s1 = self@;
        let closed: Vec<ClosedPanel> = Vec::new();
        self.commit(src, out.next_panel, false, false, None, &closed);
        let mut undo2: Vec<Arena> = Vec::new();
        core::mem::swap(&mut to.undo, &mut undo2);
        let mut redo2: Vec<Arena> = Vec::new();
        core::mem::swap(&mut to.redo, &mut redo2);
        let ghost d1w = to@;
        to.commit(dst, dnp + moved, false, false, None, &closed);
        // The old and new IDs, in tab order.
        let mut panels: Vec<(PanelId, PanelId)> = Vec::new();
        let mut i: usize = 0;
        while i < victims.len()
            invariant
                i <= victims@.len(),
                victims@.len() == news@.len(),
                panels@.len() == i,
                forall|j: int| 0 <= j < i ==> #[trigger] panels@[j] == (victims@[j], news@[j]),
            decreases victims@.len() - i,
        {
            panels.push((get(&victims, i), get(&news, i)));
            i += 1;
        }
        proof {
            assert(s1.undo =~= Seq::<LayoutModel>::empty());
            assert(s1.redo =~= Seq::<LayoutModel>::empty());
            assert(d1w.undo =~= Seq::<LayoutModel>::empty());
            assert(d1w.redo =~= Seq::<LayoutModel>::empty());
            assert(retired_after(s1, self@.now) =~= retired_after(s0, self@.now));
            assert(retired_after(d1w, to@.now) =~= retired_after(d0, to@.now));
            assert(new_ids(panels@) =~= news@);
            assert(lost == lost_place(sm, self@.now)) by {
                if lost {
                    let i = choose|i: int|
                        0 <= i < holders@.len() && !holds_place(self@.now, #[trigger] holders@[i]);
                    assert(holders@.contains(holders@[i]));
                    assert(holds_place(sm, holders@[i]));
                }
                if lost_place(sm, self@.now) {
                    let t = choose|t: PanelId| #[trigger]
                        holds_place(sm, t) && !holds_place(self@.now, t);
                    assert(holders@.contains(t));
                    let i = choose|i: int| 0 <= i < holders@.len() && holders@[i] == t;
                    assert(!holds_place(self@.now, holders@[i]));
                }
            }
        }
        Ok(Transferred { panels, group: h, lost_thread_place: lost })
    }
}

/// A walk that starts at a panel that did not arrive uses the links the
/// destination had, and never reaches an arrived panel.
proof fn lemma_walk_old(
    dl: ISet<Link>,
    src: ISet<Link>,
    olds: Seq<PanelId>,
    news: Seq<PanelId>,
    path: Seq<PanelId>,
    n: int,
)
    requires
        filter_walk(dl.union(carried(src, olds, news)), path),
        path.len() >= 1,
        !news.contains(path[0]),
        olds.len() == news.len(),
        forall|l: Link, i: int|
            #![trigger dl.contains(l), news[i]]
            dl.contains(l) && 0 <= i < news.len() ==> !names(l, news[i]),
        0 <= n < path.len(),
    ensures
        !news.contains(path[n]),
        forall|k: int| 0 <= k < n ==> #[trigger] hop(dl, path, k),
    decreases n,
{
    if n > 0 {
        lemma_walk_old(dl, src, olds, news, path, n - 1);
        let all = dl.union(carried(src, olds, news));
        let l = Link::Filter { from: path[n - 1], to: path[n - 1 + 1] };
        assert(hop(all, path, n - 1));
        if !dl.contains(l) {
            let (i, j) = choose|i: int, j: int| #[trigger] carries(src, olds, news, i, j, l);
            assert(news[i] == path[n - 1]);
        }
        assert(hop(dl, path, n - 1));
        if news.contains(path[n]) {
            let i = choose|i: int| 0 <= i < news.len() && news[i] == path[n];
            assert(!names(l, news[i]));
        }
    }
}

/// A walk that starts at an arrived panel uses carried links only, and
/// stays among the arrived panels.
proof fn lemma_walk_new(
    dl: ISet<Link>,
    src: ISet<Link>,
    olds: Seq<PanelId>,
    news: Seq<PanelId>,
    path: Seq<PanelId>,
    n: int,
)
    requires
        filter_walk(dl.union(carried(src, olds, news)), path),
        path.len() >= 1,
        news.contains(path[0]),
        olds.len() == news.len(),
        forall|l: Link, i: int|
            #![trigger dl.contains(l), news[i]]
            dl.contains(l) && 0 <= i < news.len() ==> !names(l, news[i]),
        0 <= n < path.len(),
    ensures
        news.contains(path[n]),
        forall|k: int| 0 <= k < n ==> #[trigger] hop(carried(src, olds, news), path, k),
    decreases n,
{
    if n > 0 {
        lemma_walk_new(dl, src, olds, news, path, n - 1);
        let all = dl.union(carried(src, olds, news));
        let l = Link::Filter { from: path[n - 1], to: path[n - 1 + 1] };
        assert(hop(all, path, n - 1));
        if dl.contains(l) {
            let i = choose|i: int| 0 <= i < news.len() && news[i] == path[n - 1];
            assert(!names(l, news[i]));
        }
        assert(carried(src, olds, news).contains(l));
        let (i, j) = choose|i: int, j: int| #[trigger] carries(src, olds, news, i, j, l);
        assert(news[j] == path[n]);
    }
}

/// LT-25: the links a transfer carries fit the destination (WF-11): each
/// joins two arrived panels, its driver is a navigation panel as it was in
/// the source, and with them the filter links still form no cycle.
proof fn lemma_carried_fit(d: LayoutModel, src: ISet<Link>, olds: Seq<PanelId>, news: Seq<PanelId>)
    requires
        d.wf(),
        filter_acyclic(src),
        olds.len() == news.len(),
        news.no_duplicates(),
        olds.no_duplicates(),
        forall|i: int| 0 <= i < news.len() ==> d.info.contains_key(#[trigger] news[i]),
        forall|l: Link, i: int|
            #![trigger d.links.contains(l), news[i]]
            d.links.contains(l) && 0 <= i < news.len() ==> !names(l, news[i]),
        forall|i: int, j: int|
            0 <= i < olds.len() && 0 <= j < olds.len() && #[trigger] src.contains(
                Link::Filter { from: olds[i], to: olds[j] },
            ) ==> i != j && d.info[news[i]].facts.role is Navigation,
    ensures
        links_fit(d, d.links.union(carried(src, olds, news))),
{
    hide(filter_path);
    let c = carried(src, olds, news);
    let all = d.links.union(c);
    lemma_links_ok(d);
    assert forall|l: Link| #[trigger] all.contains(l) implies d.link_ok(l) by {
        if !d.links.contains(l) {
            let (i, j) = choose|i: int, j: int| #[trigger] carries(src, olds, news, i, j, l);
            assert(news[i] != news[j]);
        }
    }
    assert(target_unique(all)) by {
        reveal(target_unique);
        assert forall|f: PanelId, t1: NodeId, t2: NodeId|
            #![trigger all.contains(Link::Target { from: f, to: t1 }), all.contains(Link::Target { from: f, to: t2 })]
            all.contains(Link::Target { from: f, to: t1 }) && all.contains(
                Link::Target { from: f, to: t2 },
            ) implies t1 == t2 by {
            let a = Link::Target { from: f, to: t1 };
            let b = Link::Target { from: f, to: t2 };
            if c.contains(a) {
                let (i, j) = choose|i: int, j: int| #[trigger] carries(src, olds, news, i, j, a);
            }
            if c.contains(b) {
                let (i, j) = choose|i: int, j: int| #[trigger] carries(src, olds, news, i, j, b);
            }
            assert(d.links.contains(a) && d.links.contains(b));
        }
    }
    assert(filter_acyclic(all)) by {
        reveal(filter_acyclic);
        assert forall|path: Seq<PanelId>| #[trigger] filter_path(all, path) implies path.first()
            != path.last() by {
            lemma_path_walk(all, path);
            let last = path.len() - 1;
            if news.contains(path[0]) {
                lemma_walk_new(d.links, src, olds, news, path, last);
                // The same walk in the source, under the old IDs.
                let back = Seq::new(path.len(), |k: int| olds[news.index_of(path[k])]);
                assert forall|k: int| 0 <= k < path.len() implies news.contains(
                    #[trigger] path[k],
                ) by {
                    lemma_walk_new(d.links, src, olds, news, path, k);
                }
                assert forall|k: int| 0 <= k < back.len() - 1 implies #[trigger] hop(
                    src,
                    back,
                    k,
                ) by {
                    assert(hop(c, path, k));
                    let l = Link::Filter { from: path[k], to: path[k + 1] };
                    let (i, j) = choose|i: int, j: int| #[trigger]
                        carries(src, olds, news, i, j, l);
                    assert(news.contains(path[k]) && news.contains(path[k + 1]));
                    let a = news.index_of(path[k]);
                    let b = news.index_of(path[k + 1]);
                    assert(news[a] == news[i] && news[b] == news[j]);
                    assert(a == i && b == j);
                }
                lemma_path_walk(src, back);
                assert(filter_path(src, back));
                if path.first() == path.last() {
                    assert(back.first() == back.last());
                }
            } else {
                lemma_walk_old(d.links, src, olds, news, path, last);
                assert(filter_walk(d.links, path));
                lemma_path_walk(d.links, path);
                assert(filter_path(d.links, path));
            }
        }
    }
}

/// The links an `insert` into tab group `g` leaves are the destination's
/// own, less those that name the start panel the new panel replaced
/// (LT-18): those are the links repair finds unsound.
proof fn lemma_tab_links(m: LayoutModel, m1: LayoutModel, g: NodeId, idx: usize)
    requires
        m.wf(),
        m.is_group(g),
        m1.is_group(g),
        groups_kept(m, m1, Some(g)),
        panels_stay(m, m1),
        forall|q: PanelId| #[trigger]
            m.info.contains_key(q) ==> (m1.info.contains_key(q) <==> start_of(m, g) != Some(q)),
        m1.links == repaired_links(m1, m.links, None, None, false),
    ensures
        m1.links == own_links_kept(m, Plan::Into(g, idx)),
{
    lemma_links_ok(m);
    let kept = own_links_kept(m, Plan::Into(g, idx));
    assert forall|l: Link| m1.links.contains(l) <==> kept.contains(l) by {
        if m1.links.contains(l) {
            let l0 = choose|l0: Link|
                m.links.contains(l0) && #[trigger] repaired_link(m1, l0, None, None, false) == Some(
                    l,
                );
            assert(l0 == l);
            assert(m.link_ok(l));
            assert(m1.link_ok(l));
        }
        if kept.contains(l) {
            assert(m.links.contains(l));
            assert(m.link_ok(l));
            match l {
                Link::Target { from, to } => {
                    assert(m.info.contains_key(from));
                    assert(m.is_group(to));
                },
                Link::Filter { from, to } => {
                    assert(m.info.contains_key(from));
                    assert(m.info.contains_key(to));
                },
            }
            assert(m1.link_ok(l));
            assert(repaired_link(m1, l, None, None, false) == Some(l));
        }
    }
    assert(m1.links =~= kept);
}

/// What `arrive_tab` ensures, from what `insert` and then `focus` ensure.
/// `m1` is the arrangement after the insert.
proof fn lemma_arrive_tab(
    m: LayoutModel,
    m1: LayoutModel,
    m2: LayoutModel,
    facts: PanelFacts,
    g: NodeId,
    idx: usize,
    p: PanelId,
    next: nat,
)
    requires
        m.wf(),
        m1.wf(),
        m2.wf(),
        m.is_group(g),
        idx <= m.tabs(g).len(),
        insert_post(m, m1, g, idx as int, p, facts, next),
        insert_frame(m, m1, g, p),
        m1.panels_below(next + 1),
        focused_post(m1, m2, g),
        marks_finished(m1, m2, g),
    ensures
        arrival_post(m, m2, Plan::Into(g, idx), seq![facts], seq![p], g, 0, next),
{
    let news = seq![p];
    let plan = Plan::Into(g, idx);
    reveal(marks_finished);
    reveal(LayoutModel::marks_wf);
    m.lemma_node(g);
    m.lemma_tab(g, 0);
    assert(m2.info.dom() =~= m1.info.dom());
    assert(news[0] == p);
    assert(seq![facts][0] == facts);
    assert(m1.info.dom().contains(p));
    assert(m1.mark_ok(p));
    assert(m1.tabs(g)[m1.nodes[g].kind->active as int] == p);
    assert(m2.info[p] == m1.info[p]);
    assert forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && m2.info.contains_key(q) implies m2.info[q] == (if q
        == m.focused_panel() && m.focus != g {
        unpreviewed(m.info[q])
    } else {
        m.info[q]
    }) by {
        assert(m1.info.dom().contains(q));
        assert(m1.mark_ok(q));
    }
    assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies m.info.contains_key(q)
        || news.contains(q) by {
        assert(m1.info.dom().contains(q));
        if q != p {
            assert(m.info.dom().contains(q));
        }
    }
    assert forall|q: PanelId| #[trigger] m.info.contains_key(q) implies (m2.info.contains_key(q)
        <==> replaced_start(m, plan) != Some(q)) by {
        assert(m2.info.contains_key(q) <==> m1.info.dom().contains(q));
    }
    assert(panels_stay(m, m2)) by {
        assert forall|q: PanelId| #[trigger]
            m.info.contains_key(q) && m2.info.contains_key(q) implies m2.info[q].facts
            == m.info[q].facts && m2.info[q].group == m.info[q].group by {
            assert(m1.info.dom().contains(q));
        }
    }
    assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies (q.spec_raw() as nat)
        < next + 1 by {
        assert(m1.info.dom().contains(q));
    }
    assert(arrived(m, m2, seq![facts], news, g, next));
    // The trees: only `g` changed, in its panels and its active tab.
    let node = NodeModel {
        kind: KindModel::TabGroup {
            panels: if replaces_start(m, g) {
                news
            } else {
                m.tabs(g).insert(idx as int, news[0])
            },
            active: if replaces_start(m, g) {
                0
            } else {
                idx as nat
            },
            collapsed: m.nodes[g].kind->collapsed,
        },
        ..m.nodes[g]
    };
    assert(m1.nodes[g].kind == node.kind);
    assert(m1.nodes[g] == node);
    // The focus history: `g` first, the rest in order.
    let pred = live_other(m1.nodes, g);
    assert forall|i: int| 0 <= i < m.mru.len() implies pred(#[trigger] m.mru[i]) == other_than(g)(
        m.mru[i],
    ) by {
        assert(m.is_group(m.mru[i]));
    }
    lemma_keep_agree(m.mru, pred, other_than(g));
    lemma_tab_links(m, m1, g, idx);
    assert(arrival_frame(m, m2, plan, news, g, 0));
}

/// What `arrive_beside` ensures, from what `split` ensures.
proof fn lemma_arrive_beside(
    m: LayoutModel,
    m2: LayoutModel,
    facts: PanelFacts,
    g: NodeId,
    axis: Axis,
    side: Side,
    p: PanelId,
    h: NodeId,
    next: nat,
)
    requires
        m.wf(),
        m2.wf(),
        m.is_group(g),
        split_post(m, m2, g, p, facts, next),
        split_frame(m, m2, g, p, axis, side),
        m2.panels_below(next + 1),
        h == m2.info[p].group,
    ensures
        arrival_post(m, m2, Plan::Beside(g, axis, side), seq![facts], seq![p], h, 0, next),
{
    let news = seq![p];
    let plan = Plan::Beside(g, axis, side);
    assert(news[0] == p);
    assert(seq![facts][0] == facts);
    assert(m2.info.dom().contains(p));
    assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies m.info.contains_key(q)
        || news.contains(q) by {
        assert(m2.info.dom().contains(q));
    }
    assert forall|q: PanelId| #[trigger] m.info.contains_key(q) implies m2.info.contains_key(q) by {
        assert(m.info.dom().insert(p).contains(q));
    }
    assert(arrived(m, m2, seq![facts], news, h, next));
    assert(m.is_group(m.focus));
    assert(m.zoomed != Some(h));
    assert forall|i: int| 0 <= i < m.mru.len() implies other_than(h)(#[trigger] m.mru[i]) by {
        assert(m.is_group(m.mru[i]));
    }
    lemma_keep_all(m.mru, other_than(h));
    assert(arrived_at(m, m2, plan, news, h, 0));
    assert(arrival_frame(m, m2, plan, news, h, 0));
}

/// What `arrive_dock` ensures, from what `new_dock_root` and then `finish`
/// ensure. `m1` is the arrangement with the new root.
proof fn lemma_arrive_dock(
    m: LayoutModel,
    m1: LayoutModel,
    m2: LayoutModel,
    facts: PanelFacts,
    d: Region,
    p: PanelId,
    h: NodeId,
    next: nat,
)
    requires
        m.wf(),
        m2.wf(),
        m.panels_below(next),
        p.spec_raw() == next,
        d !is Centre,
        !m.roots.contains_key(d),
        !m.nodes.contains_key(h),
        m1 == (LayoutModel {
            nodes: m.nodes.insert(
                h,
                NodeModel { parent: None, region: d, depth: 0, kind: tabs_of_one(p) },
            ),
            roots: m.roots.insert(d, h),
            info: m.info.insert(p, PanelInfoModel { facts, opened_by: None, group: h }),
            ..m
        }),
        m2.nodes == m1.nodes,
        m2.roots == m1.roots,
        m2.dock_size == m1.dock_size,
        info_kept(m1, m2),
        m2.links == repaired_links(m2, m1.links, None, None, false),
        m2.focus == h,
        m2.zoomed == zoom_after(m1, h),
        m2.mru == mru_after(m1, h),
        m2.dock_visibility == shown_for(m1, h),
        marks_finished(m1, m2, h),
    ensures
        arrival_post(m, m2, Plan::NewDock(d), seq![facts], seq![p], h, 0, next),
{
    let news = seq![p];
    let plan = Plan::NewDock(d);
    reveal(marks_finished);
    reveal(LayoutModel::marks_wf);
    assert(!m.info.contains_key(p));
    assert(news[0] == p);
    assert(seq![facts][0] == facts);
    assert(m1.tabs(h) =~= news);
    assert(m1.info.contains_key(p));
    assert(m1.mark_ok(p));
    assert(m2.info[p] == m1.info[p]);
    assert forall|q: PanelId| #[trigger] m.info.contains_key(q) implies m2.info.contains_key(q)
        && m2.info[q] == m.info[q] by {
        assert(m1.info.contains_key(q));
        assert(m.mark_ok(q));
        assert(m1.mark_ok(q));
        assert(m2.info.dom().contains(q));
    }
    assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies m.info.contains_key(q)
        || news.contains(q) by {
        assert(m1.info.dom().contains(q));
    }
    assert forall|q: PanelId| #[trigger] m2.info.contains_key(q) implies (q.spec_raw() as nat)
        < next + 1 by {
        assert(m1.info.dom().contains(q));
    }
    assert(m2.info.contains_key(p));
    assert(arrived(m, m2, seq![facts], news, h, next));
    lemma_links_stay(m, m2, false);
    assert(m.is_group(m.focus));
    assert(m.zoomed != Some(h));
    let pred = live_other(m1.nodes, h);
    assert forall|i: int| 0 <= i < m.mru.len() implies pred(#[trigger] m.mru[i]) && other_than(h)(
        m.mru[i],
    ) by {
        assert(m.is_group(m.mru[i]));
    }
    lemma_keep_all(m.mru, pred);
    lemma_keep_all(m.mru, other_than(h));
    assert(arrived_at(m, m2, plan, news, h, 0));
    assert(arrival_frame(m, m2, plan, news, h, 0));
}

/// One more panel of a group arrives as the last tab of the arrived group
/// `h`: what the arrival ensured for the first `i` panels, it ensures for
/// `i + 1`. `c` is the arrangement before the insert and `c2` after it.
proof fn lemma_arrive_more(
    m: LayoutModel,
    c: LayoutModel,
    c2: LayoutModel,
    plan: Plan,
    facts: Seq<PanelFacts>,
    prev: Seq<PanelId>,
    h: NodeId,
    p: PanelId,
    i: int,
    next: nat,
)
    requires
        m.wf(),
        m.panels_below(next),
        c2.wf(),
        1 <= i < facts.len(),
        prev.len() == i,
        !(plan is Into),
        !m.nodes.contains_key(h),
        c.tabs(h) == prev,
        arrival_post(m, c, plan, facts.take(i), prev, h, (i - 1) as nat, next),
        insert_post(c, c2, h, i, p, facts[i], (next + i) as nat),
        insert_frame(c, c2, h, p),
        c2.panels_below((next + i + 1) as nat),
        forall|j: int| 0 <= j < facts.len() ==> (#[trigger] facts[j]).role !is Start,
    ensures
        arrival_post(m, c2, plan, facts.take(i + 1), prev.push(p), h, i as nat, next),
        c2.tabs(h) == prev.push(p),
{
    let news = prev.push(p);
    let fs = facts.take(i + 1);
    let f = facts[i];
    assert(fs =~= facts.take(i).push(f));
    assert(c.info[prev[0]].facts == facts.take(i)[0]);
    assert(c.tabs(h)[0] == prev[0]);
    assert(!replaces_start(c, h));
    assert(c2.tabs(h) =~= news);
    lemma_push_contains(prev, p);
    assert(!c.info.contains_key(p));
    assert(c2.info.dom().contains(p));
    assert forall|j: int| 0 <= j < news.len() implies {
        let x = #[trigger] news[j];
        &&& x.spec_raw() == next + j
        &&& !m.info.contains_key(x)
        &&& c2.info.contains_key(x)
        &&& c2.info[x].facts == fs[j]
        &&& c2.info[x].group == h
        &&& c2.info[x].opened_by is None
    } by {
        if j < i {
            assert(news[j] == prev[j]);
            assert(c.info.contains_key(prev[j]));
            assert(c2.info.dom().contains(prev[j]));
            assert(fs[j] == facts.take(i)[j]);
        }
    }
    assert forall|q: PanelId| #[trigger] c2.info.contains_key(q) implies m.info.contains_key(q)
        || news.contains(q) by {
        assert(c2.info.dom().contains(q));
        if q != p {
            assert(c.info.contains_key(q));
        }
    }
    assert forall|q: PanelId| #[trigger] m.info.contains_key(q) implies (c2.info.contains_key(q)
        <==> replaced_start(m, plan) != Some(q)) by {
        assert(c2.info.contains_key(q) <==> c.info.dom().insert(p).contains(q));
    }
    assert forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && c2.info.contains_key(q) implies c2.info[q] == m.info[q] by {
        assert(c2.info.dom().contains(q));
        assert(c.info.contains_key(q));
    }
    assert(panels_stay(m, c2));
    assert(arrived(m, c2, fs, news, h, next));
    lemma_links_stay(c, c2, false);
    match plan {
        Plan::Beside(g, axis, side) => {
            assert(c.is_split(c.nodes[g].parent.unwrap()));
            assert(placed_beside(c2, g, h, axis, side));
            assert(c2.nodes[h].kind == (KindModel::TabGroup {
                panels: news,
                active: i as nat,
                collapsed: false,
            }));
            assert forall|x: NodeId| #[trigger] c2.is_group(x) implies x == h || m.is_group(x) by {
                if x != h {
                    assert(c.is_group(x));
                }
            }
            assert forall|x: NodeId| #[trigger] m.is_group(x) implies c2.is_group(x)
                && c2.nodes[x].kind == m.nodes[x].kind && c2.nodes[x].region
                == m.nodes[x].region by {
                assert(c.is_group(x));
            }
            assert forall|x: NodeId| #[trigger] c2.is_split(x) implies m.is_split(x)
                || c2.nodes[g].parent == Some(x) by {
                assert(c.is_split(x));
            }
            lemma_outside_trans(m, c, c2, m.nodes[g].region);
            assert(arrived_at(m, c2, plan, news, h, i as nat));
        },
        Plan::NewDock(d) => {
            let node = NodeModel {
                parent: None,
                region: d,
                depth: 0,
                kind: KindModel::TabGroup { panels: news, active: i as nat, collapsed: false },
            };
            assert(c2.nodes[h].kind == node.kind);
            assert(c2.nodes[h] == node);
            assert(c2.nodes =~= m.nodes.insert(h, node));
            assert(arrived_at(m, c2, plan, news, h, i as nat));
        },
        _ => {},
    }
    assert(arrival_frame(m, c2, plan, news, h, i as nat));
}

/// The arrived group `h` gets its active tab: what the arrival ensured with
/// the last tab active, it ensures with tab `active` active. `c` is the
/// arrangement before `activate` and `c2` after it.
proof fn lemma_arrive_active(
    m: LayoutModel,
    c: LayoutModel,
    c2: LayoutModel,
    plan: Plan,
    facts: Seq<PanelFacts>,
    news: Seq<PanelId>,
    h: NodeId,
    active: nat,
    next: nat,
)
    requires
        !(plan is Into),
        !m.nodes.contains_key(h),
        active < news.len(),
        c.tabs(h) == news,
        arrival_post(m, c, plan, facts, news, h, (news.len() - 1) as nat, next),
        c2.wf(),
        c2.nodes == with_kind(c, h, with_active(c, h, active)),
        c2.info == (if c.focus == h {
            c.info.insert(c.tabs(h)[active as int], unpreviewed(c.info[c.tabs(h)[active as int]]))
        } else {
            c.info
        }),
        c2.zoomed == (if c.zoomed == Some(h) {
            c.zoomed
        } else {
            None
        }),
        c2 == (LayoutModel { nodes: c2.nodes, info: c2.info, zoomed: c2.zoomed, ..c }),
    ensures
        arrival_post(m, c2, plan, facts, news, h, active, next),
        c2.tabs(h) == news,
        c2.nodes[h].kind->active == active,
{
    let tab = news[active as int];
    assert(c.info.contains_key(tab));
    assert(c.info[tab].opened_by is None);
    assert(c2.info =~= c.info);
    assert(arrived(m, c2, facts, news, h, next));
    match plan {
        Plan::Beside(g, axis, side) => {
            assert(c.is_split(c.nodes[g].parent.unwrap()));
            assert(placed_beside(c2, g, h, axis, side));
            assert forall|x: NodeId| #[trigger] c2.is_group(x) implies x == h || m.is_group(x) by {
                if x != h {
                    assert(c.is_group(x));
                }
            }
            assert forall|x: NodeId| #[trigger] m.is_group(x) implies c2.is_group(x)
                && c2.nodes[x].kind == m.nodes[x].kind && c2.nodes[x].region
                == m.nodes[x].region by {
                assert(c.is_group(x));
            }
            assert forall|x: NodeId| #[trigger] c2.is_split(x) implies m.is_split(x)
                || c2.nodes[g].parent == Some(x) by {
                assert(c.is_split(x));
            }
            assert(same_outside(c, c2, m.nodes[g].region));
            lemma_outside_trans(m, c, c2, m.nodes[g].region);
            assert(arrived_at(m, c2, plan, news, h, active));
        },
        Plan::NewDock(d) => {
            let node = NodeModel {
                parent: None,
                region: d,
                depth: 0,
                kind: KindModel::TabGroup { panels: news, active, collapsed: false },
            };
            assert(c2.nodes =~= m.nodes.insert(h, node));
            assert(arrived_at(m, c2, plan, news, h, active));
        },
        _ => {},
    }
    assert(arrival_frame(m, c2, plan, news, h, active));
}

/// Carrying links changes only the links, so what the arrival ensured of
/// the panels and of the frame still holds.
proof fn lemma_links_keep_frame(
    m: LayoutModel,
    d1: LayoutModel,
    d2: LayoutModel,
    plan: Plan,
    facts: Seq<PanelFacts>,
    news: Seq<PanelId>,
    h: NodeId,
    active: nat,
    next: nat,
)
    requires
        d2 == (LayoutModel { links: d2.links, ..d1 }),
        arrived(m, d1, facts, news, h, next),
        arrival_frame(m, d1, plan, news, h, active),
    ensures
        arrived(m, d2, facts, news, h, next),
        arrival_frame(m, d2, plan, news, h, active),
{
    assert(panels_stay(m, d2));
    match plan {
        Plan::Beside(g, axis, side) => {
            assert(placed_beside(d2, g, h, axis, side));
            assert(same_outside(m, d2, m.nodes[g].region));
            assert forall|x: NodeId| #[trigger] d2.is_group(x) implies x == h || m.is_group(x) by {
                assert(d1.is_group(x));
            }
            assert forall|x: NodeId| #[trigger] d2.is_split(x) implies m.is_split(x)
                || d2.nodes[g].parent == Some(x) by {
                assert(d1.is_split(x));
            }
        },
        _ => {},
    }
    assert(arrived_at(m, d2, plan, news, h, active));
}

/// LT-25, LT-4: a source whose counter is spent cannot let go of every
/// panel of its centre: the centre always holds a panel (D29), and the one
/// it holds afterwards would be a fresh start panel.
proof fn lemma_source_not_spent(
    m: LayoutModel,
    m2: LayoutModel,
    victims: Seq<PanelId>,
    r: Region,
    next: nat,
    next2: nat,
    key: ContextKey,
)
    requires
        m2.wf(),
        closed_set_post(m, m2, victims, r, next, next2, key),
        next2 <= u64::MAX,
    ensures
        !(next == u64::MAX && centre_within(m, victims)),
{
    if next == u64::MAX && centre_within(m, victims) {
        m2.lemma_roots();
        let c = m2.roots[Region::Centre];
        m2.lemma_node(c);
        let e = lemma_expanded_below(m2, c);
        m2.lemma_node(e);
        m2.lemma_tab(e, 0);
        let q = m2.tabs(e)[0];
        if m.info.contains_key(q) {
            assert(m.panel_region(q) is Centre);
            assert(victims.contains(q));
        } else {
            assert(next <= q.spec_raw() < next2);
        }
        assert(false);
    }
}

/// LT-25, LT-18: the destination keeps its own links. A link it had is
/// still there after the transfer, unless it is a filter link to the start
/// panel that the arriving panel replaced; and every link it has
/// afterwards is one it had or one the transfer carried.
pub proof fn lemma_lt25_destination_keeps_its_links(
    s: WorkspaceModel,
    d: WorkspaceModel,
    s2: WorkspaceModel,
    d2: WorkspaceModel,
    item: TransferItem,
    dest: Dest,
    news: Seq<PanelId>,
    h: NodeId,
    l: Link,
)
    requires
        d.now.wf(),
        transfer_frame(s, d, s2, d2, item, dest, news, h),
    ensures
        d.now.links.contains(l) ==> d2.now.links.contains(l) || (l is Filter && replaced_start(
            d.now,
            arrival_plan(d.now, item is Panel, dest),
        ) == Some(l->Filter_to)),
        d2.now.links.contains(l) ==> d.now.links.contains(l) || carried(
            s.now.links,
            item_panels(s.now, item),
            news,
        ).contains(l),
        replaced_start(d.now, arrival_plan(d.now, item is Panel, dest)) is None ==> d2.now.links
            == d.now.links.union(carried(s.now.links, item_panels(s.now, item), news)),
{
    let m = d.now;
    let plan = arrival_plan(m, item is Panel, dest);
    lemma_links_ok(m);
    if m.links.contains(l) {
        assert(m.link_ok(l));
        if let Some(st) = replaced_start(m, plan) {
            assert(m.info[st].facts.role is Start);
        }
    }
}

/// LT-25: a transfer changes nothing else in the destination. Every tab
/// group but the arrived one keeps its panels, its active tab, its
/// collapsed flag and its region. Every split is as it was, except the
/// parent of the group a new group was put beside. Every node outside the
/// region the item arrived in is as it was, and no dock changes size. A panel that stays
/// keeps its record, its facts, group and mark, except that the panel that
/// had focus may have its `Preview` mark ended; and the only panel that can
/// leave is a start panel.
pub proof fn lemma_lt25_transfer_changes_nothing_else(
    s: WorkspaceModel,
    d: WorkspaceModel,
    s2: WorkspaceModel,
    d2: WorkspaceModel,
    item: TransferItem,
    dest: Dest,
    news: Seq<PanelId>,
    h: NodeId,
    x: NodeId,
    q: PanelId,
)
    requires
        d.now.wf(),
        transfer_frame(s, d, s2, d2, item, dest, news, h),
    ensures
        d.now.is_group(x) && x != h ==> d2.now.is_group(x) && d2.now.nodes[x].kind
            == d.now.nodes[x].kind && d2.now.nodes[x].region == d.now.nodes[x].region,
        d.now.is_split(x) && (match arrival_plan(d.now, item is Panel, dest) {
            Plan::Beside(g, _, _) => d.now.nodes[g].parent != Some(x),
            _ => true,
        }) ==> d2.now.nodes.contains_key(x) && d2.now.nodes[x] == d.now.nodes[x],
        d.now.nodes.contains_key(x) && d.now.nodes[x].region != d2.now.nodes[h].region
            ==> d2.now.nodes.contains_key(x) && d2.now.nodes[x] == d.now.nodes[x],
        d2.now.dock_size == d.now.dock_size,
        d.now.info.contains_key(q) && d2.now.info.contains_key(q) ==> d2.now.info[q]
            == d.now.info[q] || (q == d.now.focused_panel() && d2.now.info[q] == unpreviewed(
            d.now.info[q],
        )),
        d.now.info.contains_key(q) && !d2.now.info.contains_key(q)
            ==> d.now.info[q].facts.role is Start,
{
    let m = d.now;
    let m2 = d2.now;
    let plan = arrival_plan(m, item is Panel, dest);
    match plan {
        Plan::Into(g, _) => {
            m.lemma_node(g);
        },
        Plan::Beside(g, _, _) => {
            m.lemma_node(g);
        },
        _ => {},
    }
}

/// LT-25, LT-2: each error of `transfer` names its cause, and the
/// arrangements decide the refusal. `Full` is returned only when nothing
/// in the two arrangements refuses the transfer and the arrival needs a
/// new tab group, and `Exhausted` only for
/// a spent panel counter: the destination's, which cannot number the
/// arriving panels, or the source's, which cannot number the start panel
/// its emptied centre needs. Two refusals of one input that the
/// arrangements decide are the same error.
pub proof fn lemma_lt25_errors_name_their_cause(
    sm: LayoutModel,
    s_next: nat,
    dm: LayoutModel,
    d_next: nat,
    item: TransferItem,
    dest: Dest,
    e: EditError,
    e2: EditError,
)
    requires
        transfer_err(sm, s_next, dm, d_next, item, dest, e),
    ensures
        e is Stale || e is NotTabGroup || e is StartPanel || e is Exhausted || e is Incompatible
            || e is OutOfRange || e is TooSmall || e is DepthLimit || e is Full,
        e is StartPanel ==> !item_ok(sm, item),
        e is Incompatible ==> item is Group && dest is Into,
        e is Exhausted ==> d_next + item_panels(sm, item).len() > u64::MAX || source_spent(
            sm,
            s_next,
            item,
        ),
        e is Stale || e is NotTabGroup ==> item_refusal(sm, item) == Some(e) || plan_refusal(
            dm,
            arrival_plan(dm, item is Panel, dest),
        ) == Some(e),
        e is OutOfRange ==> (match arrival_plan(dm, item is Panel, dest) {
            Plan::Into(g, idx) => dm.is_group(g) && idx > dm.tabs(g).len(),
            _ => false,
        }),
        e is TooSmall || e is DepthLimit ==> (match arrival_plan(dm, item is Panel, dest) {
            Plan::Beside(g, axis, _) => dm.is_group(g) && !split_fits(dm, g, axis),
            _ => false,
        }),
        e is Full ==> transfer_refusal(sm, dm, d_next, item, dest) is None && !(arrival_plan(
            dm,
            item is Panel,
            dest,
        ) is Into),
        transfer_refusal(sm, dm, d_next, item, dest) is Some && transfer_err(
            sm,
            s_next,
            dm,
            d_next,
            item,
            dest,
            e2,
        ) ==> e2 == e,
{
}

} // verus!
