// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a save keeps, said a second time (LT-53, LT-54).
//!
//! The second independent mutation pass (2026-12-14) found four rules of
//! `describe`'s specification that only one spec function stated: that a
//! start panel is never left out, that a dock the previews emptied is
//! saved hidden, that the previews leave lowest `PanelId` first, and that
//! a description lists no link twice. Each lemma here states one of them
//! over the workspace's own panels or the description's own entries. None
//! of their conclusions names `left_out`, `leaves_out`,
//! `saved_visibility` or `describes`' clause on the links, so a wrong
//! reading of one of those is false of a lemma here.
#[cfg(verus_only)]
use super::desc::*;
#[cfg(verus_only)]
use super::describe::*;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::*;
use vstd::prelude::*;

verus! {

/// Region `r` holds a panel of `m`.
pub open spec fn holds_a_panel(m: LayoutModel, r: Region) -> bool {
    exists|p: PanelId| #[trigger] m.info.contains_key(p) && m.panel_region(p) == r
}

/// Region `r` holds a panel of `m` that carries no preview mark.
pub open spec fn holds_a_panel_without_preview_mark(m: LayoutModel, r: Region) -> bool {
    exists|p: PanelId| #[trigger]
        m.info.contains_key(p) && m.panel_region(p) == r && !is_preview_mark(m.info[p].opened_by)
}

/// LT-53, panel by panel, in the panels' own marks and roles. A start
/// panel is never left out: it is saved with its facts and its group, and
/// without its preview mark when it carried one. A panel that carries a
/// preview mark and is not a start panel is not saved. A panel that
/// carries no preview mark is saved.
pub proof fn lemma_lt53_previews_leave_and_start_panels_stay(w: WorkspaceModel, s: LayoutModel)
    requires
        w.wf(),
        saved(w, s),
    ensures
        forall|p: PanelId| #[trigger]
            w.now.info.contains_key(p) && w.now.info[p].facts.role is Start ==> s.info.contains_key(
                p,
            ) && s.info[p].facts == w.now.info[p].facts && s.info[p].group == w.now.info[p].group
                && (is_preview_mark(w.now.info[p].opened_by) ==> s.info[p].opened_by is None),
        forall|p: PanelId| #[trigger]
            w.now.info.contains_key(p) && is_preview_mark(w.now.info[p].opened_by)
                && w.now.info[p].facts.role !is Start ==> !s.info.contains_key(p),
        forall|p: PanelId| #[trigger]
            w.now.info.contains_key(p) && !is_preview_mark(w.now.info[p].opened_by)
                ==> s.info.contains_key(p),
{
}

/// LT-53, for the description: every panel that carries no preview mark,
/// and every start panel, has an entry with its facts in the table of the
/// region that holds it.
pub proof fn lemma_lt53_every_kept_panel_is_described(w: WorkspaceModel, d: LayoutSpec, p: PanelId)
    requires
        w.wf(),
        describes(w, d),
        w.now.info.contains_key(p),
        !is_preview_mark(w.now.info[p].opened_by) || w.now.info[p].facts.role is Start,
    ensures
        exists|i: int|
            0 <= i < region_desc(d, w.now.panel_region(p)).panels.len() && (#[trigger] region_desc(
                d,
                w.now.panel_region(p),
            ).panels[i]).facts == w.now.info[p].facts,
{
}

/// LT-53, dock by dock, in the dock's own panels. Dock `r` is saved with
/// a tree exactly when it holds a panel that carries no preview mark. A
/// dock whose every panel carries a preview mark is saved hidden. A dock
/// that holds no panel keeps its visibility. A dock that keeps a panel
/// keeps its visibility too, except that a hidden one that holds the
/// saved focus is saved shown (WF-15).
pub proof fn lemma_lt53_the_docks_a_save_keeps(w: WorkspaceModel, s: LayoutModel, r: Region)
    requires
        w.wf(),
        saved(w, s),
        r !is Centre,
    ensures
        s.roots.contains_key(r) <==> holds_a_panel_without_preview_mark(w.now, r),
        holds_a_panel(w.now, r) && !holds_a_panel_without_preview_mark(w.now, r)
            ==> s.dock_visibility[r] is Hidden,
        !holds_a_panel(w.now, r) ==> s.dock_visibility[r] == w.now.dock_visibility[r],
        holds_a_panel_without_preview_mark(w.now, r) ==> s.dock_visibility[r] == (
        if w.now.dock_visibility[r] is Hidden && s.nodes[s.focus].region == r {
            Visibility::Shown
        } else {
            w.now.dock_visibility[r]
        }),
{
}

/// LT-53, for the description: a dock whose every panel carries a preview
/// mark is written without a root and hidden.
pub proof fn lemma_lt53_an_emptied_dock_is_described_hidden(
    w: WorkspaceModel,
    d: LayoutSpec,
    r: Region,
)
    requires
        w.wf(),
        describes(w, d),
        r !is Centre,
        holds_a_panel(w.now, r),
        !holds_a_panel_without_preview_mark(w.now, r),
    ensures
        region_desc(d, r).root is None,
        region_desc(d, r).visibility is Hidden,
{
}

/// LT-53, the order the previews leave in, by what it decides. When a
/// save puts a start panel `q` in the centre, every panel of the centre
/// was a preview, and the one that left last is the one with the highest
/// `PanelId`, `last`: the start panel stands alone in the group `last`
/// stood in, and that group is the centre's root. Were the previews taken
/// in another order, the start panel would stand in another preview's
/// group.
pub proof fn lemma_lt53_the_start_panel_stands_where_the_highest_preview_stood(
    w: WorkspaceModel,
    s: LayoutModel,
    q: PanelId,
    last: PanelId,
)
    requires
        w.wf(),
        saved(w, s),
        s.info.contains_key(q),
        !w.now.info.contains_key(q),
        w.now.info.contains_key(last),
        w.now.panel_region(last) is Centre,
        forall|p: PanelId| #[trigger]
            w.now.info.contains_key(p) && w.now.panel_region(p) is Centre ==> p.spec_raw()
                <= last.spec_raw(),
    ensures
        s.info[q].group == w.now.info[last].group,
        s.is_group(w.now.info[last].group),
        s.tabs(w.now.info[last].group) == seq![q],
        s.roots[Region::Centre] == w.now.info[last].group,
{
}

/// LT-54: a description lists no link twice, by what its entries mean. No
/// two entries of the link list name the same link of the arrangement, so
/// each link of the saved arrangement is written once.
pub proof fn lemma_lt54_no_link_is_described_twice(w: WorkspaceModel, d: LayoutSpec, i: int, j: int)
    requires
        describes(w, d),
        0 <= i < j < d.links.len(),
    ensures
        link_of(d, d.links[i]) != link_of(d, d.links[j]),
{
}

} // verus!
