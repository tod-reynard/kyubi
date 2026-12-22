// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The lenient loader of the session (LT-37): `restore_session` loads each
//! region of a description that passes its check and takes every other
//! region from a fallback description, so a damaged session file still
//! gives a well-formed workspace, and it says what it did.
//!
//! Everything is decided on descriptions. [`merged`] is the description
//! that has some regions of the session and the rest of the fallback, and
//! the strict loader says whether a description is well formed. The regions
//! are checked in the order centre, left, right, bottom: a region passes
//! when the session's regions accepted so far, that region and the
//! fallback's other regions, without links, are well formed together
//! ([`passing`]). So the regions that pass are well formed together by
//! construction, and whatever `restore_session` repairs it reports
//! ([`SessionReport`]).
use super::arena::Arena;
#[cfg(verus_only)]
use super::desc::*;
use super::desc::{LayoutDesc, LinkDesc, NodeDesc, NodeRef, PanelDesc, PanelRef, RegionDesc};
use super::load::LoadError;
#[cfg(verus_only)]
use super::load::*;
#[cfg(verus_only)]
use super::model::*;
use super::util::{get, vec_copy};
#[cfg(verus_only)]
use super::util::{keep, lemma_keep_step};
#[cfg(verus_only)]
use super::*;
use super::{ContextKey, Layout, ProfileRef, Region, Visibility};
use vstd::prelude::*;

verus! {

/// Region `r` is one of the regions `mask` names. A mask says, for the
/// centre, the left dock, the right dock and the bottom dock in that
/// order, whether the region is taken from the session.
pub open spec fn kept(mask: (bool, bool, bool, bool), r: Region) -> bool {
    match r {
        Region::Centre => mask.0,
        Region::Left => mask.1,
        Region::Right => mask.2,
        Region::Bottom => mask.3,
    }
}

/// The mask names a region.
pub open spec fn any_kept(mask: (bool, bool, bool, bool)) -> bool {
    mask.0 || mask.1 || mask.2 || mask.3
}

/// A merge keeps the mark of a panel of region `own` that names a panel of
/// region `to`: a thread mark that names a timeline, or since D110 a
/// preview mark that names a navigation panel. A plain merge keeps only
/// the marks that stay
/// inside one region. Any other merge keeps a mark when both regions come
/// from the same description, since an index into a swapped table names
/// another panel.
pub open spec fn mark_kept(
    to: Region,
    own: Region,
    mask: (bool, bool, bool, bool),
    plain: bool,
) -> bool {
    if plain {
        to == own
    } else {
        kept(mask, to) == kept(mask, own)
    }
}

/// A mark of a panel of region `own`, the panel it names, as a merge takes
/// it: kept only when the merge keeps it ([`mark_kept`]).
pub open spec fn merged_mark(
    m: Option<PanelRef>,
    own: Region,
    mask: (bool, bool, bool, bool),
    plain: bool,
) -> Option<PanelRef> {
    match m {
        Some(t) => if mark_kept(t.region, own, mask, plain) {
            Some(t)
        } else {
            None
        },
        None => None,
    }
}

/// A merge clears mark `m` of a panel of region `own`: the panel has the
/// mark and the merge does not keep it.
pub open spec fn mark_cleared(
    m: Option<PanelRef>,
    own: Region,
    mask: (bool, bool, bool, bool),
    plain: bool,
) -> bool {
    m is Some && !mark_kept(m.unwrap().region, own, mask, plain)
}

/// A panel of region `own` as a merge takes it: with its thread mark and
/// its preview mark each only when the merge keeps that mark
/// ([`mark_kept`]). A preview whose mark is cleared is loaded as an
/// ordinary tab.
pub open spec fn merged_panel(
    p: PanelDesc,
    own: Region,
    mask: (bool, bool, bool, bool),
    plain: bool,
) -> PanelDesc {
    PanelDesc {
        facts: p.facts,
        group: p.group,
        thread_of: merged_mark(p.thread_of, own, mask, plain),
        preview_of: merged_mark(p.preview_of, own, mask, plain),
    }
}

/// Region `x`, which is region `own`, as a merge takes it.
pub open spec fn strip_region(
    x: RegionSpec,
    own: Region,
    mask: (bool, bool, bool, bool),
    plain: bool,
) -> RegionSpec {
    RegionSpec {
        nodes: x.nodes,
        root: x.root,
        panels: Seq::new(x.panels.len(), |i: int| merged_panel(x.panels[i], own, mask, plain)),
        size: x.size,
        visibility: x.visibility,
    }
}

/// Region `r` of the merge: the session's when `mask` names it, else the
/// fallback's.
pub open spec fn merged_region(
    d: LayoutSpec,
    f: LayoutSpec,
    mask: (bool, bool, bool, bool),
    plain: bool,
    r: Region,
) -> RegionSpec {
    strip_region(
        if kept(mask, r) {
            region_desc(d, r)
        } else {
            region_desc(f, r)
        },
        r,
        mask,
        plain,
    )
}

/// Both ends of a link are in regions `mask` names.
pub open spec fn link_kept(l: LinkDesc, mask: (bool, bool, bool, bool)) -> bool {
    match l {
        LinkDesc::Target { from, to } => kept(mask, from.region) && kept(mask, to.region),
        LinkDesc::Filter { from, to } => kept(mask, from.region) && kept(mask, to.region),
    }
}

/// [`link_kept`] as a predicate.
pub open spec fn link_kept_pred(mask: (bool, bool, bool, bool)) -> spec_fn(LinkDesc) -> bool {
    |l: LinkDesc| link_kept(l, mask)
}

/// The nodes in regions `mask` names, as a predicate.
pub open spec fn node_kept_pred(mask: (bool, bool, bool, bool)) -> spec_fn(NodeRef) -> bool {
    |n: NodeRef| kept(mask, n.region)
}

/// The index of the first tab group of a node table at or after `i`, or
/// zero when there is none.
pub open spec fn tabs_from(nodes: Seq<NodeSpec>, i: int) -> int
    decreases nodes.len() - i,
{
    if i < 0 || i >= nodes.len() {
        0
    } else if nodes[i] is Tabs {
        i
    } else {
        tabs_from(nodes, i + 1)
    }
}

/// The focus a merge falls back to when nothing of the session's focus
/// history can hold it: the first tab group of its centre's node table.
pub open spec fn fallback_focus(centre: RegionSpec) -> NodeRef {
    NodeRef { region: Region::Centre, index: tabs_from(centre.nodes, 0) as usize }
}

/// The session's focus history without the entries in regions that were
/// replaced.
pub open spec fn merged_mru(d: LayoutSpec, mask: (bool, bool, bool, bool)) -> Seq<NodeRef> {
    match d.mru {
        Some(v) => keep(v, node_kept_pred(mask)),
        None => Seq::empty(),
    }
}

/// Group `n` can hold the focus of the merge that keeps the regions `mask`
/// names (WF-15): it is in the centre, or in a dock that the description
/// its region is taken from does not hide. Shown and auto-hide docks can
/// hold focus; a hidden dock cannot.
pub open spec fn merge_can_focus(
    d: LayoutSpec,
    f: LayoutSpec,
    mask: (bool, bool, bool, bool),
    n: NodeRef,
) -> bool {
    n.region is Centre || (if kept(mask, n.region) {
        region_desc(d, n.region)
    } else {
        region_desc(f, n.region)
    }).visibility !is Hidden
}

/// [`merge_can_focus`] as a predicate.
pub open spec fn merge_can_focus_pred(
    d: LayoutSpec,
    f: LayoutSpec,
    mask: (bool, bool, bool, bool),
) -> spec_fn(NodeRef) -> bool {
    |n: NodeRef| merge_can_focus(d, f, mask, n)
}

/// The index of the first entry of `s` at or after `i` that `pred`
/// accepts, or the length of `s` when there is none.
pub open spec fn first_accepted(s: Seq<NodeRef>, pred: spec_fn(NodeRef) -> bool, i: int) -> int
    decreases s.len() - i,
{
    if i < 0 || i >= s.len() {
        s.len() as int
    } else if pred(s[i]) {
        i
    } else {
        first_accepted(s, pred, i + 1)
    }
}

/// LT-37: the description that has the session `d`'s regions that `mask`
/// names and the fallback `f`'s other regions.
///
/// A thread or preview mark that would cross from one description's tables
/// into the
/// other's is cleared. The links are the session's links with both ends in
/// regions the mask names. Focus is the session's if its region is named,
/// with the session's focus history without the entries in regions that
/// were replaced.
///
/// Else focus falls back to the first entry of that remaining history
/// that can hold focus ([`merge_can_focus`]: not in a hidden dock), which
/// moves to the front of the history while the other entries keep their
/// order; and when no remaining entry can hold focus, to the first tab
/// group of the centre's table, put in front of the remaining history
/// (corrected 2026-12-19, L2-5 of the audit of 2026-12-16: before, focus
/// fell to the first remaining entry even in a hidden dock, which is never
/// well formed, so one hidden dock in the history cost the session its
/// links, history and marks).
///
/// With `plain`, the merge has no links and no focus history, focus is the
/// first tab group of the centre's table, and every thread or preview mark
/// that leaves its own region is cleared, so that no region refers to
/// another.
pub open spec fn merged(
    d: LayoutSpec,
    f: LayoutSpec,
    mask: (bool, bool, bool, bool),
    plain: bool,
) -> LayoutSpec {
    let centre = merged_region(d, f, mask, plain, Region::Centre);
    let mru = merged_mru(d, mask);
    let held = kept(mask, d.focus.region);
    let k = first_accepted(mru, merge_can_focus_pred(d, f, mask), 0);
    LayoutSpec {
        centre,
        left: merged_region(d, f, mask, plain, Region::Left),
        right: merged_region(d, f, mask, plain, Region::Right),
        bottom: merged_region(d, f, mask, plain, Region::Bottom),
        links: if plain {
            Seq::empty()
        } else {
            keep(d.links, link_kept_pred(mask))
        },
        focus: if plain {
            fallback_focus(centre)
        } else if held {
            d.focus
        } else if k < mru.len() {
            mru[k]
        } else {
            fallback_focus(centre)
        },
        mru: if plain || mru.len() == 0 {
            None
        } else if held {
            Some(mru)
        } else if k < mru.len() {
            Some(seq![mru[k]] + mru.remove(k))
        } else {
            Some(seq![fallback_focus(centre)] + mru)
        },
    }
}

/// LT-37: the regions of the session that pass their check.
///
/// The regions are checked in the order centre, left, right, bottom. A
/// region passes when the plain merge of the regions that passed before
/// it, the region itself and the fallback's other regions is well formed.
/// So a region is loaded only if it is sound together with the regions
/// already accepted, and the last check that passed is the check of all
/// the regions that pass ([`lemma_lt37_passing_regions_are_sound_together`]).
pub open spec fn passing(d: LayoutSpec, f: LayoutSpec) -> (bool, bool, bool, bool) {
    let c = desc_wf(merged(d, f, (true, false, false, false), true));
    let l = desc_wf(merged(d, f, (c, true, false, false), true));
    let r = desc_wf(merged(d, f, (c, l, true, false), true));
    let b = desc_wf(merged(d, f, (c, l, r, true), true));
    (c, l, r, b)
}

/// LT-37 (L2-7): the description region `r` is checked on: the regions of
/// the session that passed before it in the order centre, left, right,
/// bottom, `r` itself, and the fallback's other regions, without links
/// ([`passing`]).
pub open spec fn region_check(d: LayoutSpec, f: LayoutSpec, r: Region) -> LayoutSpec {
    let p = passing(d, f);
    match r {
        Region::Centre => merged(d, f, (true, false, false, false), true),
        Region::Left => merged(d, f, (p.0, true, false, false), true),
        Region::Right => merged(d, f, (p.0, p.1, true, false), true),
        Region::Bottom => merged(d, f, (p.0, p.1, p.2, true), true),
    }
}

/// LT-12, LT-37 (L2-7): the reason the strict loader gives for a
/// description that does not load: `BadIndex` when an index of it is out
/// of range, and else `NotWellFormed`. Loading never runs out of panel
/// numbers, so the reason is never `Exhausted`.
pub open spec fn load_reason(d: LayoutSpec) -> LoadError {
    if !refs_ok(d) {
        LoadError::BadIndex
    } else {
        LoadError::NotWellFormed
    }
}

/// The rejection of region `r`: none when it passed, and else the region
/// with the reason its check gave.
pub open spec fn rejection(d: LayoutSpec, f: LayoutSpec, r: Region) -> Seq<(Region, LoadError)> {
    if kept(passing(d, f), r) {
        Seq::empty()
    } else {
        seq![(r, load_reason(region_check(d, f, r)))]
    }
}

/// LT-37 (L2-7): the rejection list of a session that is not well formed
/// as written: each region that failed its check, once, in the order
/// centre, left, right, bottom, with the reason that check gave.
pub open spec fn rejection_list(d: LayoutSpec, f: LayoutSpec) -> Seq<(Region, LoadError)> {
    rejection(d, f, Region::Centre) + rejection(d, f, Region::Left) + rejection(d, f, Region::Right)
        + rejection(d, f, Region::Bottom)
}

/// The place of region `r` in the order the regions are checked in.
pub open spec fn region_rank(r: Region) -> int {
    match r {
        Region::Centre => 0,
        Region::Left => 1,
        Region::Right => 2,
        Region::Bottom => 3,
    }
}

/// The rejection list names region `r`.
pub open spec fn rejects(rejected: Seq<(Region, LoadError)>, r: Region) -> bool {
    exists|i: int| 0 <= i < rejected.len() && (#[trigger] rejected[i]).0 == r
}

/// LT-37: the workspace `restore_session` returns, the case it reports and
/// its rejection list.
///
/// A session that is well formed as written is loaded as written, and
/// nothing is rejected. Otherwise the rejection list names exactly the
/// regions that failed their check, each once, in the order they were
/// checked, with the reason its check gave ([`rejection_list`], L2-7).
/// When some region passed, the
/// workspace is the merge of the passing regions with the fallback's other
/// regions if that is well formed, and else the plain merge, which always
/// is. When no region passed, the workspace is the fallback's as written
/// if that is well formed, and else a single start panel.
pub open spec fn session_restored(
    l: WorkspaceModel,
    case: SessionCase,
    rejected: Seq<(Region, LoadError)>,
    d: LayoutSpec,
    f: LayoutSpec,
    start: ContextKey,
) -> bool {
    let mask = passing(d, f);
    let main = merged(d, f, mask, false);
    let plain = merged(d, f, mask, true);
    if desc_wf(d) {
        case is AsWritten && loaded(l, d, start) && rejected.len() == 0
    } else {
        &&& forall|r: Region| rejects(rejected, r) <==> !kept(mask, r)
        &&& rejected == rejection_list(d, f)
        &&& if any_kept(mask) {
            if desc_wf(main) {
                case is Merged && loaded(l, main, start)
            } else {
                case is Plain && loaded(l, plain, start)
            }
        } else if desc_wf(f) {
            case is Fallback && loaded(l, f, start)
        } else {
            case is Start && is_single(l, start)
        }
    }
}

/// The indices of the elements of `s` that fail `pred`, in order.
pub open spec fn dropped<T>(s: Seq<T>, pred: spec_fn(T) -> bool) -> Seq<usize>
    decreases s.len(),
{
    if s.len() == 0 {
        Seq::empty()
    } else if pred(s.last()) {
        dropped(s.drop_last(), pred)
    } else {
        dropped(s.drop_last(), pred).push((s.len() - 1) as usize)
    }
}

/// The links a merge keeps, as a predicate: none when it is plain.
pub open spec fn link_stays(mask: (bool, bool, bool, bool), plain: bool) -> spec_fn(
    LinkDesc,
) -> bool {
    |l: LinkDesc| !plain && link_kept(l, mask)
}

/// The focus-history entries a merge keeps, as a predicate: none when it
/// is plain.
pub open spec fn node_stays(mask: (bool, bool, bool, bool), plain: bool) -> spec_fn(
    NodeRef,
) -> bool {
    |n: NodeRef| !plain && kept(mask, n.region)
}

/// The panels of `panels`, the panel table of region `own`, whose thread
/// mark or preview mark a merge clears, each once.
pub open spec fn marks_cleared(
    panels: Seq<PanelDesc>,
    own: Region,
    mask: (bool, bool, bool, bool),
    plain: bool,
) -> Seq<PanelRef>
    decreases panels.len(),
{
    if panels.len() == 0 {
        Seq::empty()
    } else {
        let rest = marks_cleared(panels.drop_last(), own, mask, plain);
        if mark_cleared(panels.last().thread_of, own, mask, plain) || mark_cleared(
            panels.last().preview_of,
            own,
            mask,
            plain,
        ) {
            rest.push(PanelRef { region: own, index: (panels.len() - 1) as usize })
        } else {
            rest
        }
    }
}

/// The panels of the session's region `r` whose thread or preview mark a
/// merge clears: none when the region is not the session's.
pub open spec fn region_cleared(
    d: LayoutSpec,
    r: Region,
    mask: (bool, bool, bool, bool),
    plain: bool,
) -> Seq<PanelRef> {
    if kept(mask, r) {
        marks_cleared(region_desc(d, r).panels, r, mask, plain)
    } else {
        Seq::empty()
    }
}

/// The panels of the session's kept regions whose thread or preview mark a
/// merge clears, region by region: centre, left, right, bottom.
pub open spec fn session_cleared(d: LayoutSpec, mask: (bool, bool, bool, bool), plain: bool) -> Seq<
    PanelRef,
> {
    region_cleared(d, Region::Centre, mask, plain) + region_cleared(d, Region::Left, mask, plain)
        + region_cleared(d, Region::Right, mask, plain) + region_cleared(
        d,
        Region::Bottom,
        mask,
        plain,
    )
}

/// LT-37: the report of `restore_session` names everything of the session
/// that was dropped.
///
/// A session loaded as written lost nothing. For a merge, the report lists
/// the links with an end in a replaced region, the focus-history entries in
/// replaced regions, whether focus was in one, and the panels whose thread
/// or preview mark named a panel of one. For a plain merge it lists every
/// link, every focus-history entry and every such mark that left its
/// region, and
/// focus. When nothing of the session was kept, it lists every link and
/// every focus-history entry, and focus.
pub open spec fn reported(rep: SessionReport, d: LayoutSpec, f: LayoutSpec) -> bool {
    let mask = if rep.case is Merged || rep.case is Plain {
        passing(d, f)
    } else {
        (false, false, false, false)
    };
    let plain = !(rep.case is Merged);
    if rep.case is AsWritten {
        &&& rep.dropped_links@.len() == 0
        &&& rep.dropped_history@.len() == 0
        &&& !rep.focus_dropped
        &&& rep.cleared_marks@.len() == 0
    } else {
        &&& rep.dropped_links@ == dropped(d.links, link_stays(mask, plain))
        &&& rep.dropped_history@ == (match d.mru {
            Some(v) => dropped(v, node_stays(mask, plain)),
            None => Seq::empty(),
        })
        &&& rep.focus_dropped == (plain || !kept(mask, d.focus.region))
        &&& rep.cleared_marks@ == session_cleared(d, mask, plain)
    }
}

/// Which workspace `restore_session` built (LT-37).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SessionCase {
    /// The session is well formed and is loaded as written.
    AsWritten,
    /// The regions that passed their check are the session's, as written,
    /// with the session's links, focus and focus history where they name
    /// those regions; every other region is the fallback's.
    Merged,
    /// As `Merged`, without the session's links, focus and focus history
    /// and without the thread and preview marks that leave their region:
    /// with them the workspace was not well formed.
    Plain,
    /// No region of the session passed its check: the workspace is the
    /// fallback's, as written.
    Fallback,
    /// No region passed and the fallback is not well formed either: the
    /// workspace is a single start panel.
    Start,
}

/// How many panels a checked loader dropped (LT-50, D110): each panel
/// whose account is not at home in the window's profile, and each panel
/// the shell named as one it cannot show. Counts only, so that the shell
/// can log what happened without naming a context.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Dropped {
    /// Every panel dropped, for either reason.
    pub panels: usize,
    /// The panels among them whose account is not at home in the window's
    /// profile. The rest were dropped only because the shell named them.
    pub other_profile: usize,
}

/// What `restore_session` did to the session (LT-37): which workspace it
/// built, which regions it replaced and why, and everything else of the
/// session that it dropped. Nothing is repaired without being named here.
pub struct SessionReport {
    /// Which workspace was built.
    pub case: SessionCase,
    /// The regions of the session that failed their check, each with the
    /// reason the check gave. Unless the case is `Start`, they are the
    /// regions that were replaced by the fallback's.
    pub rejected: Vec<(Region, LoadError)>,
    /// The session's links that were dropped, by index in
    /// [`LayoutDesc::links`].
    pub dropped_links: Vec<usize>,
    /// The entries of the session's focus history that were dropped, by
    /// index in [`LayoutDesc::mru`].
    pub dropped_history: Vec<usize>,
    /// Whether the session's focused group was dropped, so that focus fell
    /// back to another group.
    pub focus_dropped: bool,
    /// The panels of the session's kept regions whose thread mark or
    /// preview mark was cleared.
    pub cleared_marks: Vec<PanelRef>,
    /// The panels `restore_session_within` dropped after the load (LT-50,
    /// D110): none for `restore_session`, which asks nothing.
    pub dropped: Dropped,
}

/// Whether `mask` names region `r`.
fn in_mask(mask: (bool, bool, bool, bool), r: Region) -> (b: bool)
    ensures
        b == kept(mask, r),
{
    match r {
        Region::Centre => mask.0,
        Region::Left => mask.1,
        Region::Right => mask.2,
        Region::Bottom => mask.3,
    }
}

/// Whether a merge keeps a thread mark from region `own` to region `to`.
fn mark_stays(to: Region, own: Region, mask: (bool, bool, bool, bool), plain: bool) -> (b: bool)
    ensures
        b == mark_kept(to, own, mask, plain),
{
    if plain {
        to.same(own)
    } else {
        in_mask(mask, to) == in_mask(mask, own)
    }
}

/// A copy of a node's description.
fn copy_node(n: &NodeDesc) -> (out: NodeDesc)
    ensures
        out@ == n@,
{
    match n {
        NodeDesc::Split { parent, depth, axis, children, weights } => NodeDesc::Split {
            parent: *parent,
            depth: *depth,
            axis: *axis,
            children: vec_copy(children),
            weights: vec_copy(weights),
        },
        NodeDesc::Tabs { parent, depth, panels, active, collapsed } => NodeDesc::Tabs {
            parent: *parent,
            depth: *depth,
            panels: vec_copy(panels),
            active: *active,
            collapsed: *collapsed,
        },
    }
}

/// Region `x`, which is region `own`, as a merge takes it.
#[expect(
    clippy::many_single_char_names,
    reason = "the names are those of the specification, `strip_region`"
)]
#[expect(
    clippy::manual_filter,
    reason = "kept as a match: `Option::filter` with a closure was not tried under Verus"
)]
fn copy_region(x: &RegionDesc, own: Region, mask: (bool, bool, bool, bool), plain: bool) -> (out:
    RegionDesc)
    ensures
        out@ == strip_region(x@, own, mask, plain),
{
    let mut nodes: Vec<NodeDesc> = Vec::new();
    let mut i: usize = 0;
    while i < x.nodes.len()
        invariant
            i <= x.nodes@.len(),
            nodes@.len() == i,
            forall|j: int| 0 <= j < i ==> (#[trigger] nodes@[j])@ == x.nodes@[j]@,
        decreases x.nodes@.len() - i,
    {
        nodes.push(copy_node(&x.nodes.as_slice()[i]));
        i += 1;
    }
    let mut panels: Vec<PanelDesc> = Vec::new();
    let mut k: usize = 0;
    while k < x.panels.len()
        invariant
            k <= x.panels@.len(),
            panels@.len() == k,
            forall|j: int|
                0 <= j < k ==> #[trigger] panels@[j] == merged_panel(
                    x.panels@[j],
                    own,
                    mask,
                    plain,
                ),
        decreases x.panels@.len() - k,
    {
        let p = get(&x.panels, k);
        let thread_of = match p.thread_of {
            Some(t) => if mark_stays(t.region, own, mask, plain) {
                Some(t)
            } else {
                None
            },
            None => None,
        };
        let preview_of = match p.preview_of {
            Some(n) => if mark_stays(n.region, own, mask, plain) {
                Some(n)
            } else {
                None
            },
            None => None,
        };
        panels.push(PanelDesc { facts: p.facts, group: p.group, thread_of, preview_of });
        k += 1;
    }
    let out = RegionDesc { nodes, root: x.root, panels, size: x.size, visibility: x.visibility };
    proof {
        assert(out@.nodes =~= x@.nodes);
        assert(out@.panels =~= strip_region(x@, own, mask, plain).panels);
    }
    out
}

/// The index of the first tab group of a region's node table, or zero.
fn first_tabs(x: &RegionDesc) -> (r: usize)
    ensures
        r == tabs_from(x@.nodes, 0),
{
    let mut i: usize = 0;
    while i < x.nodes.len()
        invariant
            i <= x.nodes@.len(),
            tabs_from(x@.nodes, 0) == tabs_from(x@.nodes, i as int),
        decreases x.nodes@.len() - i,
    {
        proof {
            assert(x@.nodes[i as int] == x.nodes@[i as int]@);
        }
        if let NodeDesc::Tabs { .. } = &x.nodes.as_slice()[i] {
            return i;
        }
        i += 1;
    }
    0
}

/// Whether both ends of a link are in regions `mask` names.
fn link_in_mask(l: LinkDesc, mask: (bool, bool, bool, bool)) -> (b: bool)
    ensures
        b == link_kept(l, mask),
{
    match l {
        LinkDesc::Target { from, to } => in_mask(mask, from.region) && in_mask(mask, to.region),
        LinkDesc::Filter { from, to } => in_mask(mask, from.region) && in_mask(mask, to.region),
    }
}

/// Whether group `n` can hold the focus of the merge of `d` and `f` that
/// keeps the regions `mask` names: it is in the centre, or in a dock that
/// the description its region is taken from does not hide.
fn can_hold_focus(d: &LayoutDesc, f: &LayoutDesc, mask: (bool, bool, bool, bool), n: NodeRef) -> (b:
    bool)
    ensures
        b == merge_can_focus(d@, f@, mask, n),
{
    let vis = match n.region {
        Region::Centre => Visibility::Shown,
        Region::Left => if mask.1 {
            d.left.visibility
        } else {
            f.left.visibility
        },
        Region::Right => if mask.2 {
            d.right.visibility
        } else {
            f.right.visibility
        },
        Region::Bottom => if mask.3 {
            d.bottom.visibility
        } else {
            f.bottom.visibility
        },
    };
    !matches!(vis, Visibility::Hidden)
}

/// The index of the first entry of `mru` that can hold the focus of the
/// merge of `d` and `f` that keeps the regions `mask` names, or the length
/// of `mru` when there is none.
fn first_can_hold(
    mru: &Vec<NodeRef>,
    d: &LayoutDesc,
    f: &LayoutDesc,
    mask: (bool, bool, bool, bool),
) -> (k: usize)
    ensures
        k == first_accepted(mru@, merge_can_focus_pred(d@, f@, mask), 0),
{
    let ghost pred = merge_can_focus_pred(d@, f@, mask);
    let mut i: usize = 0;
    while i < mru.len()
        invariant
            i <= mru@.len(),
            pred == merge_can_focus_pred(d@, f@, mask),
            first_accepted(mru@, pred, 0) == first_accepted(mru@, pred, i as int),
        decreases mru@.len() - i,
    {
        let entry = get(mru, i);
        proof {
            assert(pred(entry) == merge_can_focus(d@, f@, mask, entry));
        }
        if can_hold_focus(d, f, mask, entry) {
            return i;
        }
        i += 1;
    }
    i
}

/// LT-37: the merge of the session `d` and the fallback `f`.
#[expect(clippy::many_single_char_names, reason = "the names are those of the specification, `merged`")]
pub(super) fn merge(
    d: &LayoutDesc,
    f: &LayoutDesc,
    mask: (bool, bool, bool, bool),
    plain: bool,
) -> (out: LayoutDesc)
    ensures
        out@ == merged(d@, f@, mask, plain),
{
    let centre = copy_region(
        if mask.0 {
            &d.centre
        } else {
            &f.centre
        },
        Region::Centre,
        mask,
        plain,
    );
    let left = copy_region(
        if mask.1 {
            &d.left
        } else {
            &f.left
        },
        Region::Left,
        mask,
        plain,
    );
    let right = copy_region(
        if mask.2 {
            &d.right
        } else {
            &f.right
        },
        Region::Right,
        mask,
        plain,
    );
    let bottom = copy_region(
        if mask.3 {
            &d.bottom
        } else {
            &f.bottom
        },
        Region::Bottom,
        mask,
        plain,
    );
    let fallback = NodeRef { region: Region::Centre, index: first_tabs(&centre) };
    let mut links: Vec<LinkDesc> = Vec::new();
    let mut mru: Vec<NodeRef> = Vec::new();
    if !plain {
        let mut i: usize = 0;
        proof {
            assert(d.links@.take(0) =~= Seq::<LinkDesc>::empty());
        }
        while i < d.links.len()
            invariant
                i <= d.links@.len(),
                links@ == keep(d.links@.take(i as int), link_kept_pred(mask)),
            decreases d.links@.len() - i,
        {
            let l = get(&d.links, i);
            proof {
                lemma_keep_step(d.links@, link_kept_pred(mask), i as int);
            }
            if link_in_mask(l, mask) {
                links.push(l);
            }
            i += 1;
        }
        proof {
            assert(d.links@.take(d.links@.len() as int) =~= d.links@);
        }
        if let Some(given) = &d.mru {
            let mut k: usize = 0;
            proof {
                assert(given@.take(0) =~= Seq::<NodeRef>::empty());
            }
            while k < given.len()
                invariant
                    k <= given@.len(),
                    mru@ == keep(given@.take(k as int), node_kept_pred(mask)),
                decreases given@.len() - k,
            {
                let n = get(given, k);
                proof {
                    lemma_keep_step(given@, node_kept_pred(mask), k as int);
                }
                if in_mask(mask, n.region) {
                    mru.push(n);
                }
                k += 1;
            }
            proof {
                assert(given@.take(given@.len() as int) =~= given@);
            }
        }
    }
    proof {
        if !plain {
            assert(mru@ == merged_mru(d@, mask));
        }
    }
    let held = in_mask(mask, d.focus.region);
    let k = first_can_hold(&mru, d, f, mask);
    let ghost h = mru@;
    let focus = if plain {
        fallback
    } else if held {
        d.focus
    } else if k < mru.len() {
        get(&mru, k)
    } else {
        fallback
    };
    let history = if plain || mru.is_empty() {
        None
    } else if held {
        Some(mru)
    } else if k < mru.len() {
        let x = mru.remove(k);
        mru.insert(0, x);
        proof {
            assert(mru@ =~= seq![h[k as int]] + h.remove(k as int));
        }
        Some(mru)
    } else {
        mru.insert(0, fallback);
        proof {
            assert(mru@ =~= seq![fallback] + h);
        }
        Some(mru)
    };
    let out = LayoutDesc { centre, left, right, bottom, links, focus, mru: history };
    proof {
        let want = merged(d@, f@, mask, plain);
        assert(out@.centre == want.centre);
        assert(out@.left == want.left);
        assert(out@.right == want.right);
        assert(out@.bottom == want.bottom);
        assert(out@.links == want.links);
        assert(out@.focus == want.focus);
        assert(out@.mru == want.mru);
    }
    out
}

/// A workspace of profile `profile` with the arrangement `arena` and empty
/// histories.
pub(super) fn fresh_layout(
    arena: Arena,
    next_panel: u64,
    start: ContextKey,
    profile: ProfileRef,
) -> (l: Layout)
    requires
        arena.repr_ok(),
        arena@.wf(),
        arena@.panels_below(next_panel as nat),
    ensures
        l@.now == arena@,
        l@.next_panel == next_panel,
        fresh(l@, start),
        l@.profile == profile,
{
    Layout {
        arena,
        closed: Vec::new(),
        jumps: Vec::new(),
        jump_at: 0,
        undo: Vec::new(),
        redo: Vec::new(),
        next_panel,
        resize_run: None,
        start,
        profile,
        _retired: Ghost(ISet::empty()),
    }
}

/// LT-37: checks the regions of the session in the order centre, left,
/// right, bottom, each together with the regions accepted before it.
/// Returns the regions that pass and the rejection list of those that
/// fail, each with the reason its check gave.
#[expect(clippy::type_complexity, reason = "the two results are read once, by the caller")]
pub(super) fn region_checks(d: &LayoutDesc, fallback: &LayoutDesc) -> (r: (
    (bool, bool, bool, bool),
    Vec<(Region, LoadError)>,
))
    ensures
        r.0 == passing(d@, fallback@),
        forall|x: Region| rejects(r.1@, x) <==> !kept(r.0, x),
        r.1@ == rejection_list(d@, fallback@),
        !refs_ok(merged(d@, fallback@, (true, false, false, false), true)) ==> r.1@.len() > 0
            && r.1@[0] == (Region::Centre, LoadError::BadIndex),
{
    let mut rejected: Vec<(Region, LoadError)> = Vec::new();
    let centre = Arena::load(&merge(d, fallback, (true, false, false, false), true)).err();
    let centre_ok = centre.is_none();
    let left = Arena::load(&merge(d, fallback, (centre_ok, true, false, false), true)).err();
    let left_ok = left.is_none();
    let right = Arena::load(&merge(d, fallback, (centre_ok, left_ok, true, false), true)).err();
    let right_ok = right.is_none();
    let bottom = Arena::load(&merge(d, fallback, (centre_ok, left_ok, right_ok, true), true)).err();
    let bottom_ok = bottom.is_none();
    if let Some(e) = centre {
        rejected.push((Region::Centre, e));
    }
    if let Some(e) = left {
        rejected.push((Region::Left, e));
    }
    if let Some(e) = right {
        rejected.push((Region::Right, e));
    }
    if let Some(e) = bottom {
        rejected.push((Region::Bottom, e));
    }
    let mask = (centre_ok, left_ok, right_ok, bottom_ok);
    proof {
        assert(mask == passing(d@, fallback@));
        assert forall|x: Region| rejects(rejected@, x) <==> !kept(mask, x) by {
            if rejects(rejected@, x) {
                let i = choose|i: int| 0 <= i < rejected@.len() && (#[trigger] rejected@[i]).0 == x;
            }
            if !kept(mask, x) {
                let i = match x {
                    Region::Centre => 0int,
                    Region::Left => if mask.0 {
                        0int
                    } else {
                        1int
                    },
                    Region::Right => (if mask.0 {
                        0int
                    } else {
                        1int
                    }) + (if mask.1 {
                        0int
                    } else {
                        1int
                    }),
                    Region::Bottom => rejected@.len() - 1,
                };
                assert(rejected@[i].0 == x);
            }
        }
    }
    (mask, rejected)
}

/// The indices of the session's links that a merge drops.
fn dropped_links(links: &Vec<LinkDesc>, mask: (bool, bool, bool, bool), plain: bool) -> (out: Vec<
    usize,
>)
    ensures
        out@ == dropped(links@, link_stays(mask, plain)),
{
    let mut out: Vec<usize> = Vec::new();
    let mut i: usize = 0;
    proof {
        assert(links@.take(0) =~= Seq::<LinkDesc>::empty());
    }
    while i < links.len()
        invariant
            i <= links@.len(),
            out@ == dropped(links@.take(i as int), link_stays(mask, plain)),
        decreases links@.len() - i,
    {
        proof {
            lemma_dropped_step(links@, link_stays(mask, plain), i as int);
        }
        if plain || !link_in_mask(get(links, i), mask) {
            out.push(i);
        }
        i += 1;
    }
    proof {
        assert(links@.take(links@.len() as int) =~= links@);
    }
    out
}

/// The indices of the session's focus-history entries that a merge drops.
fn dropped_history(d: &LayoutDesc, mask: (bool, bool, bool, bool), plain: bool) -> (out: Vec<usize>)
    ensures
        out@ == (match d@.mru {
            Some(v) => dropped(v, node_stays(mask, plain)),
            None => Seq::empty(),
        }),
{
    let mut out: Vec<usize> = Vec::new();
    if let Some(given) = &d.mru {
        let mut i: usize = 0;
        proof {
            assert(given@.take(0) =~= Seq::<NodeRef>::empty());
        }
        while i < given.len()
            invariant
                i <= given@.len(),
                out@ == dropped(given@.take(i as int), node_stays(mask, plain)),
            decreases given@.len() - i,
        {
            proof {
                lemma_dropped_step(given@, node_stays(mask, plain), i as int);
            }
            if plain || !in_mask(mask, get(given, i).region) {
                out.push(i);
            }
            i += 1;
        }
        proof {
            assert(given@.take(given@.len() as int) =~= given@);
        }
    }
    out
}

/// Appends the panels of the session's region `own` whose thread mark a
/// merge clears.
fn cleared_in(
    x: &RegionDesc,
    own: Region,
    mask: (bool, bool, bool, bool),
    plain: bool,
    out: &mut Vec<PanelRef>,
)
    ensures
        final(out)@ == old(out)@ + (if kept(mask, own) {
            marks_cleared(x@.panels, own, mask, plain)
        } else {
            Seq::empty()
        }),
{
    if !in_mask(mask, own) {
        proof {
            assert(out@ =~= old(out)@ + Seq::<PanelRef>::empty());
        }
        return;
    }
    let mut k: usize = 0;
    proof {
        assert(x.panels@.take(0) =~= Seq::<PanelDesc>::empty());
        assert(out@ =~= old(out)@ + marks_cleared(x.panels@.take(0), own, mask, plain));
    }
    while k < x.panels.len()
        invariant
            k <= x.panels@.len(),
            out@ == old(out)@ + marks_cleared(x.panels@.take(k as int), own, mask, plain),
        decreases x.panels@.len() - k,
    {
        let p = get(&x.panels, k);
        let ghost before = out@;
        proof {
            lemma_marks_step(x.panels@, own, mask, plain, k as int);
        }
        let thread_cleared = match p.thread_of {
            Some(t) => !mark_stays(t.region, own, mask, plain),
            None => false,
        };
        let preview_cleared = match p.preview_of {
            Some(n) => !mark_stays(n.region, own, mask, plain),
            None => false,
        };
        proof {
            assert(thread_cleared == mark_cleared(x.panels@[k as int].thread_of, own, mask, plain));
            assert(preview_cleared == mark_cleared(
                x.panels@[k as int].preview_of,
                own,
                mask,
                plain,
            ));
        }
        if thread_cleared || preview_cleared {
            out.push(PanelRef { region: own, index: k });
            proof {
                assert(out@ =~= old(out)@ + marks_cleared(
                    x.panels@.take(k as int),
                    own,
                    mask,
                    plain,
                ).push(PanelRef { region: own, index: k }));
            }
        } else {
            proof {
                assert(out@ =~= old(out)@ + marks_cleared(
                    x.panels@.take(k as int + 1),
                    own,
                    mask,
                    plain,
                ));
            }
        }
        k += 1;
    }
    proof {
        assert(x.panels@.take(x.panels@.len() as int) =~= x.panels@);
    }
}

/// The report of a merge that keeps the regions `mask` names: everything
/// of the session `d` that the merge drops.
fn report(
    case: SessionCase,
    rejected: Vec<(Region, LoadError)>,
    d: &LayoutDesc,
    mask: (bool, bool, bool, bool),
    plain: bool,
) -> (rep: SessionReport)
    ensures
        rep.case == case,
        rep.rejected == rejected,
        rep.dropped_links@ == dropped(d@.links, link_stays(mask, plain)),
        rep.dropped_history@ == (match d@.mru {
            Some(v) => dropped(v, node_stays(mask, plain)),
            None => Seq::empty(),
        }),
        rep.focus_dropped == (plain || !kept(mask, d@.focus.region)),
        rep.cleared_marks@ == session_cleared(d@, mask, plain),
        rep.dropped == (Dropped { panels: 0, other_profile: 0 }),
{
    let mut cleared: Vec<PanelRef> = Vec::new();
    cleared_in(&d.centre, Region::Centre, mask, plain, &mut cleared);
    cleared_in(&d.left, Region::Left, mask, plain, &mut cleared);
    cleared_in(&d.right, Region::Right, mask, plain, &mut cleared);
    cleared_in(&d.bottom, Region::Bottom, mask, plain, &mut cleared);
    proof {
        assert(cleared@ =~= session_cleared(d@, mask, plain));
    }
    SessionReport {
        case,
        rejected,
        dropped_links: dropped_links(&d.links, mask, plain),
        dropped_history: dropped_history(d, mask, plain),
        focus_dropped: plain || !in_mask(mask, d.focus.region),
        cleared_marks: cleared,
        dropped: Dropped { panels: 0, other_profile: 0 },
    }
}

impl Layout {
    /// The workspace of a session file, whatever the file says, and what
    /// was done to it (LT-37).
    ///
    /// A session that is well formed is loaded as written. Otherwise the
    /// regions of `d` are checked in the order centre, left, right,
    /// bottom: a region passes when it is well formed together with the
    /// regions that passed before it and the fallback's other regions.
    /// Each region that passes is loaded as written, and each region that
    /// fails is replaced by the same region of `fallback`. A link with an
    /// end in a replaced region is dropped, and so are the focus-history
    /// entries in it and a thread or preview mark that names a panel of
    /// it; focus
    /// falls back to the first remaining entry that is not in a hidden
    /// dock, else to the first tab group of the centre's table, and the
    /// focus history begins with it. When what is left is still not well
    /// formed, the session's links, focus and focus history and the thread
    /// marks that leave their region are dropped too.
    ///
    /// When no region passes, the workspace is `fallback`'s as written,
    /// and failing that a single start panel.
    ///
    /// The report names the case, the rejected regions with the reason each
    /// check gave, and every link, focus-history entry and mark of the
    /// session that was dropped. No repair is made without it.
    ///
    /// The workspace is of profile `profile` (LT-48). No panel is asked
    /// about and none is dropped: [`Layout::restore_session_within`] is
    /// this loader followed by the drops of LT-50.
    pub fn restore_session(
        d: &LayoutDesc,
        fallback: &LayoutDesc,
        start: ContextKey,
        profile: ProfileRef,
    ) -> (r: (Layout, SessionReport))
        ensures
            session_restored(r.0@, r.1.case, r.1.rejected@, d@, fallback@, start),
            reported(r.1, d@, fallback@),
            r.0@.profile == profile,
            r.1.dropped == (Dropped { panels: 0, other_profile: 0 }),
            // L2-7, in literal terms: the list names no region twice and
            // goes centre, left, right, bottom; no reason is `Exhausted`;
            // and a centre whose check has an index out of range heads the
            // list with `BadIndex`.
            forall|i: int, j: int|
                0 <= i < j < r.1.rejected@.len() ==> region_rank((#[trigger] r.1.rejected@[i]).0)
                    < region_rank((#[trigger] r.1.rejected@[j]).0),
            forall|i: int|
                0 <= i < r.1.rejected@.len() ==> !((#[trigger] r.1.rejected@[i]).1 is Exhausted),
            !desc_wf(d@) && !refs_ok(merged(d@, fallback@, (true, false, false, false), true))
                ==> r.1.rejected@.len() > 0 && r.1.rejected@[0] == (
                Region::Centre,
                LoadError::BadIndex,
            ),
    {
        hide(merged);
        hide(desc_wf);
        hide(loaded_now);
        hide(fresh);
        hide(passing);
        hide(kept);
        hide(rejects);
        hide(dropped);
        hide(session_cleared);
        let none = (false, false, false, false);
        if let Ok((arena, next)) = Arena::load(d) {
            let rep = SessionReport {
                case: SessionCase::AsWritten,
                rejected: Vec::new(),
                dropped_links: Vec::new(),
                dropped_history: Vec::new(),
                focus_dropped: false,
                cleared_marks: Vec::new(),
                dropped: Dropped { panels: 0, other_profile: 0 },
            };
            return (fresh_layout(arena, next, start, profile), rep);
        }
        let (mask, rejected) = region_checks(d, fallback);
        if mask.0 || mask.1 || mask.2 || mask.3 {
            let main = merge(d, fallback, mask, false);
            if let Ok((arena, next)) = Arena::load(&main) {
                let rep = report(SessionCase::Merged, rejected, d, mask, false);
                return (fresh_layout(arena, next, start, profile), rep);
            }
            let plain = merge(d, fallback, mask, true);
            if let Ok((arena, next)) = Arena::load(&plain) {
                let rep = report(SessionCase::Plain, rejected, d, mask, true);
                (fresh_layout(arena, next, start, profile), rep)
            } else {
                proof {
                    // The plain merge is the last check that passed.
                    lemma_lt37_passing_regions_are_sound_together(d@, fallback@);
                    assert(false);
                }
                (
                    Layout::single(start, profile),
                    report(SessionCase::Start, rejected, d, none, true),
                )
            }
        } else if let Ok((arena, next)) = Arena::load(fallback) {
            let rep = report(SessionCase::Fallback, rejected, d, none, true);
            (fresh_layout(arena, next, start, profile), rep)
        } else {
            (Layout::single(start, profile), report(SessionCase::Start, rejected, d, none, true))
        }
    }
}

/// `dropped` over one more element.
proof fn lemma_dropped_step<T>(s: Seq<T>, pred: spec_fn(T) -> bool, i: int)
    requires
        0 <= i < s.len(),
    ensures
        dropped(s.take(i + 1), pred) == if pred(s[i]) {
            dropped(s.take(i), pred)
        } else {
            dropped(s.take(i), pred).push(i as usize)
        },
{
    assert(s.take(i + 1).drop_last() =~= s.take(i));
}

/// `marks_cleared` over one more panel.
proof fn lemma_marks_step(
    panels: Seq<PanelDesc>,
    own: Region,
    mask: (bool, bool, bool, bool),
    plain: bool,
    i: int,
)
    requires
        0 <= i < panels.len(),
    ensures
        marks_cleared(panels.take(i + 1), own, mask, plain) == if mark_cleared(
            panels[i].thread_of,
            own,
            mask,
            plain,
        ) || mark_cleared(panels[i].preview_of, own, mask, plain) {
            marks_cleared(panels.take(i), own, mask, plain).push(
                PanelRef { region: own, index: i as usize },
            )
        } else {
            marks_cleared(panels.take(i), own, mask, plain)
        },
{
    assert(panels.take(i + 1).drop_last() =~= panels.take(i));
}

/// LT-37: `dropped` lists exactly the indices whose element fails the
/// predicate. So each link and each focus-history entry of the session is
/// either kept or named in the report.
pub proof fn lemma_lt37_dropped_lists_what_failed<T>(s: Seq<T>, pred: spec_fn(T) -> bool, i: int)
    requires
        s.len() <= usize::MAX,
        0 <= i <= usize::MAX,
    ensures
        (i < s.len() && !pred(s[i])) <==> dropped(s, pred).contains(i as usize),
    decreases s.len(),
{
    if s.len() > 0 {
        let d = s.drop_last();
        lemma_lt37_dropped_lists_what_failed(d, pred, i);
        let rest = dropped(d, pred);
        let last = (s.len() - 1) as usize;
        if i < d.len() {
            assert(d[i] == s[i]);
        }
        if !pred(s.last()) {
            super::util::lemma_push_contains(rest, last);
            assert(i as usize == last <==> i == s.len() - 1);
        }
    }
}

/// LT-37: the regions that pass their check are sound together: when any
/// region passes, the plain merge of the passing regions with the
/// fallback's other regions is well formed. It is the last check that
/// passed.
pub proof fn lemma_lt37_passing_regions_are_sound_together(d: LayoutSpec, f: LayoutSpec)
    requires
        any_kept(passing(d, f)),
    ensures
        desc_wf(merged(d, f, passing(d, f), true)),
{
}

} // verus!
