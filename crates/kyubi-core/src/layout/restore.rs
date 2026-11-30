// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The lenient loader of the session (LT-37): `restore_session` loads each
//! region of a description that passes its own check and takes every other
//! region from a fallback description, so a damaged session file still
//! gives a well-formed workspace.
//!
//! Everything is decided on descriptions. [`merged`] is the description
//! that has some regions of the session and the rest of the fallback, and
//! the strict loader says whether a description is well formed. A region
//! passes its own check when the fallback with that one region swapped in,
//! without links, is well formed.
use super::arena::Arena;
#[cfg(verus_only)]
use super::desc::*;
use super::desc::{LayoutDesc, LinkDesc, NodeDesc, NodeRef, PanelDesc, RegionDesc};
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
use super::{ContextKey, Layout, Region};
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

/// The mask that names region `r` alone.
pub open spec fn only(r: Region) -> (bool, bool, bool, bool) {
    (r is Centre, r is Left, r is Right, r is Bottom)
}

/// A panel of region `own` as a merge takes it: its thread mark is kept
/// only when the timeline it names is in a region that comes from the same
/// description, since an index into a swapped table names another panel.
pub open spec fn merged_panel(
    p: PanelDesc,
    own: Region,
    mask: (bool, bool, bool, bool),
) -> PanelDesc {
    PanelDesc {
        facts: p.facts,
        group: p.group,
        thread_of: match p.thread_of {
            Some(t) => if kept(mask, t.region) == kept(mask, own) {
                Some(t)
            } else {
                None
            },
            None => None,
        },
    }
}

/// Region `x`, which is region `own`, as a merge takes it.
pub open spec fn strip_region(
    x: RegionSpec,
    own: Region,
    mask: (bool, bool, bool, bool),
) -> RegionSpec {
    RegionSpec {
        nodes: x.nodes,
        root: x.root,
        panels: Seq::new(x.panels.len(), |i: int| merged_panel(x.panels[i], own, mask)),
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

/// The focus a merge falls back to: the first tab group of its centre's
/// node table.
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

/// LT-37: the description that has the session `d`'s regions that `mask`
/// names and the fallback `f`'s other regions.
///
/// A thread mark that would cross from one description's tables into the
/// other's is cleared. The links are the session's links with both ends in
/// regions the mask names. Focus is the session's if its region is named;
/// else the first entry of the session's focus history in a named region;
/// else the first tab group of the centre's table. The focus history is
/// the session's without the entries in regions that were replaced.
///
/// With `plain`, the merge has no links and no focus history, and focus is
/// the first tab group of the centre's table.
pub open spec fn merged(
    d: LayoutSpec,
    f: LayoutSpec,
    mask: (bool, bool, bool, bool),
    plain: bool,
) -> LayoutSpec {
    let centre = merged_region(d, f, mask, Region::Centre);
    let mru = merged_mru(d, mask);
    LayoutSpec {
        centre,
        left: merged_region(d, f, mask, Region::Left),
        right: merged_region(d, f, mask, Region::Right),
        bottom: merged_region(d, f, mask, Region::Bottom),
        links: if plain {
            Seq::empty()
        } else {
            keep(d.links, link_kept_pred(mask))
        },
        focus: if plain {
            fallback_focus(centre)
        } else if kept(mask, d.focus.region) {
            d.focus
        } else if mru.len() > 0 {
            mru[0]
        } else {
            fallback_focus(centre)
        },
        mru: if plain || mru.len() == 0 {
            None
        } else {
            Some(mru)
        },
    }
}

/// LT-37: region `r` of the session passes its own check: the fallback
/// with that one region swapped in, without links, is well formed.
pub open spec fn passes(d: LayoutSpec, f: LayoutSpec, r: Region) -> bool {
    desc_wf(merged(d, f, only(r), true))
}

/// The regions of the session that pass their own check.
pub open spec fn passing(d: LayoutSpec, f: LayoutSpec) -> (bool, bool, bool, bool) {
    (
        passes(d, f, Region::Centre),
        passes(d, f, Region::Left),
        passes(d, f, Region::Right),
        passes(d, f, Region::Bottom),
    )
}

/// The rejection list names region `r`.
pub open spec fn rejects(rejected: Seq<(Region, LoadError)>, r: Region) -> bool {
    exists|i: int| 0 <= i < rejected.len() && (#[trigger] rejected[i]).0 == r
}

/// LT-37: what `restore_session` returns.
///
/// A session that is well formed as written is loaded as written, and
/// nothing is rejected. Otherwise the workspace is the first of these that
/// is well formed: the merge of
/// the session's passing regions with the fallback's other regions; that
/// merge without links, with its fallback focus; the fallback alone; a
/// single start panel. In the first two cases the rejection list names
/// exactly the regions that failed their own check, and so came from the
/// fallback. In the last two it names every region.
pub open spec fn session_restored(
    l: WorkspaceModel,
    rejected: Seq<(Region, LoadError)>,
    d: LayoutSpec,
    f: LayoutSpec,
    start: ContextKey,
) -> bool {
    let mask = passing(d, f);
    let main = merged(d, f, mask, false);
    let plain = merged(d, f, mask, true);
    if desc_wf(d) {
        loaded(l, d, start) && rejected.len() == 0
    } else if desc_wf(main) {
        loaded(l, main, start) && forall|r: Region| rejects(rejected, r) <==> !kept(mask, r)
    } else if desc_wf(plain) {
        loaded(l, plain, start) && forall|r: Region| rejects(rejected, r) <==> !kept(mask, r)
    } else if desc_wf(f) {
        loaded(l, f, start) && forall|r: Region| rejects(rejected, r)
    } else {
        is_single(l, start) && forall|r: Region| rejects(rejected, r)
    }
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
fn copy_region(x: &RegionDesc, own: Region, mask: (bool, bool, bool, bool)) -> (out: RegionDesc)
    ensures
        out@ == strip_region(x@, own, mask),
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
    let side = in_mask(mask, own);
    let mut panels: Vec<PanelDesc> = Vec::new();
    let mut k: usize = 0;
    while k < x.panels.len()
        invariant
            k <= x.panels@.len(),
            panels@.len() == k,
            side == kept(mask, own),
            forall|j: int|
                0 <= j < k ==> #[trigger] panels@[j] == merged_panel(x.panels@[j], own, mask),
        decreases x.panels@.len() - k,
    {
        let p = get(&x.panels, k);
        let thread_of = match p.thread_of {
            Some(t) => if in_mask(mask, t.region) == side {
                Some(t)
            } else {
                None
            },
            None => None,
        };
        panels.push(PanelDesc { facts: p.facts, group: p.group, thread_of });
        k += 1;
    }
    let out = RegionDesc { nodes, root: x.root, panels, size: x.size, visibility: x.visibility };
    proof {
        assert(out@.nodes =~= x@.nodes);
        assert(out@.panels =~= strip_region(x@, own, mask).panels);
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

/// LT-37: the merge of the session `d` and the fallback `f`.
#[expect(clippy::many_single_char_names, reason = "the names are those of the specification, `merged`")]
fn merge(d: &LayoutDesc, f: &LayoutDesc, mask: (bool, bool, bool, bool), plain: bool) -> (out:
    LayoutDesc)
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
    );
    let left = copy_region(
        if mask.1 {
            &d.left
        } else {
            &f.left
        },
        Region::Left,
        mask,
    );
    let right = copy_region(
        if mask.2 {
            &d.right
        } else {
            &f.right
        },
        Region::Right,
        mask,
    );
    let bottom = copy_region(
        if mask.3 {
            &d.bottom
        } else {
            &f.bottom
        },
        Region::Bottom,
        mask,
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
    let focus = if plain {
        fallback
    } else if in_mask(mask, d.focus.region) {
        d.focus
    } else if mru.is_empty() {
        fallback
    } else {
        get(&mru, 0)
    };
    let history = if plain || mru.is_empty() {
        None
    } else {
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

/// Whether region `r` of the session passes its own check (LT-37), and
/// the reason if it does not.
fn region_check(d: &LayoutDesc, f: &LayoutDesc, r: Region) -> (res: Option<LoadError>)
    ensures
        res is None <==> passes(d@, f@, r),
{
    let mask = match r {
        Region::Centre => (true, false, false, false),
        Region::Left => (false, true, false, false),
        Region::Right => (false, false, true, false),
        Region::Bottom => (false, false, false, true),
    };
    let solo = merge(d, f, mask, true);
    Arena::load(&solo).err()
}

/// A workspace with the arrangement `arena` and empty histories.
fn fresh_layout(arena: Arena, next_panel: u64, start: ContextKey) -> (l: Layout)
    requires
        arena.repr_ok(),
        arena@.wf(),
        arena@.panels_below(next_panel as nat),
    ensures
        l@.now == arena@,
        l@.next_panel == next_panel,
        fresh(l@, start),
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
        _retired: Ghost(ISet::empty()),
    }
}

/// LT-37: checks each region of the session on its own. Returns the
/// regions that pass, the rejection list of those that fail, and each
/// region's reason, if any, in the order centre, left, right, bottom.
#[expect(clippy::type_complexity, reason = "the three results are read once, by the caller")]
fn region_checks(d: &LayoutDesc, fallback: &LayoutDesc) -> (r: (
    (bool, bool, bool, bool),
    Vec<(Region, LoadError)>,
    (Option<LoadError>, Option<LoadError>, Option<LoadError>, Option<LoadError>),
))
    ensures
        r.0 == passing(d@, fallback@),
        forall|x: Region| rejects(r.1@, x) <==> !kept(r.0, x),
{
    let mut rejected: Vec<(Region, LoadError)> = Vec::new();
    let centre = region_check(d, fallback, Region::Centre);
    let left = region_check(d, fallback, Region::Left);
    let right = region_check(d, fallback, Region::Right);
    let bottom = region_check(d, fallback, Region::Bottom);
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
    let mask = (centre.is_none(), left.is_none(), right.is_none(), bottom.is_none());
    proof {
        assert(mask == passing(d@, fallback@));
        assert forall|r: Region| rejects(rejected@, r) <==> !kept(mask, r) by {
            if rejects(rejected@, r) {
                let i = choose|i: int| 0 <= i < rejected@.len() && (#[trigger] rejected@[i]).0 == r;
            }
            if !kept(mask, r) {
                let i = match r {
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
                assert(rejected@[i].0 == r);
            }
        }
    }
    (mask, rejected, (centre, left, right, bottom))
}

/// The rejection list that names every region, with each region's own
/// reason when its check gave one.
#[expect(
    clippy::vec_init_then_push,
    reason = "`vec!` expands to a call that Verus's API-safety check rejects"
)]
fn all_regions(
    reasons: (Option<LoadError>, Option<LoadError>, Option<LoadError>, Option<LoadError>),
) -> (all: Vec<(Region, LoadError)>)
    ensures
        forall|x: Region| rejects(all@, x),
{
    let (centre, left, right, bottom) = reasons;
    let mut all: Vec<(Region, LoadError)> = Vec::new();
    all.push((Region::Centre, centre.unwrap_or(LoadError::NotWellFormed)));
    all.push((Region::Left, left.unwrap_or(LoadError::NotWellFormed)));
    all.push((Region::Right, right.unwrap_or(LoadError::NotWellFormed)));
    all.push((Region::Bottom, bottom.unwrap_or(LoadError::NotWellFormed)));
    proof {
        assert forall|r: Region| rejects(all@, r) by {
            let i = match r {
                Region::Centre => 0int,
                Region::Left => 1int,
                Region::Right => 2int,
                Region::Bottom => 3int,
            };
            assert(all@[i].0 == r);
        }
    }
    all
}

impl Layout {
    /// The workspace of a session file, whatever the file says (LT-37). A
    /// session that is well formed is loaded as written. Otherwise each
    /// region of `d` that passes its own check is loaded as written,
    /// and each region that fails is replaced by the same region of
    /// `fallback`. A link with an end in a replaced region is dropped, and
    /// so are the focus-history entries in it; focus falls back to the
    /// first remaining entry, else to the first tab group of the centre's
    /// table. Returns the workspace and the rejected regions, each with
    /// the reason its check gave.
    ///
    /// When what is left is still not well formed, the links and the focus
    /// history are dropped too; failing that the workspace is `fallback`'s
    /// alone, and failing that a single start panel, and then every region
    /// is listed as rejected.
    pub fn restore_session(d: &LayoutDesc, fallback: &LayoutDesc, start: ContextKey) -> (r: (
        Layout,
        Vec<(Region, LoadError)>,
    ))
        ensures
            session_restored(r.0@, r.1@, d@, fallback@, start),
    {
        hide(merged);
        hide(desc_wf);
        hide(loaded_now);
        hide(fresh);
        hide(passes);
        hide(kept);
        hide(rejects);
        if let Ok((arena, next)) = Arena::load(d) {
            return (fresh_layout(arena, next, start), Vec::new());
        }
        let (mask, rejected, reasons) = region_checks(d, fallback);
        let main = merge(d, fallback, mask, false);
        if let Ok((arena, next)) = Arena::load(&main) {
            return (fresh_layout(arena, next, start), rejected);
        }
        let plain = merge(d, fallback, mask, true);
        if let Ok((arena, next)) = Arena::load(&plain) {
            return (fresh_layout(arena, next, start), rejected);
        }
        // Nothing of the session is kept: every region is the fallback's.

        let all = all_regions(reasons);
        if let Ok((arena, next)) = Arena::load(fallback) {
            return (fresh_layout(arena, next, start), all);
        }
        (Layout::single(start), all)
    }
}

} // verus!
