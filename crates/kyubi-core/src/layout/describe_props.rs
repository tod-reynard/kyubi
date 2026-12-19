// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a save keeps, said a second time (LT-53, LT-54).
//!
//! Since D110 (2026-12-18) a save keeps the arrangement as it is, previews
//! as previews, less its zoom. `describes` says so through `saved` and a
//! renumbering of nodes and panels. The lemmas here say it again over the
//! workspace's own panels, groups and docks and the description's own
//! entries, and none of their conclusions names `saved`, `unzoomed`,
//! `same_up_to_renumbering` or `describes`' clause on the links, so a wrong
//! reading of one of those is false of a lemma here.
//!
//! The lemmas of 2026-12-14 stated the rule of D110's predecessor: that a
//! start panel was never left out, that a dock the previews emptied was
//! saved hidden, and that the previews left lowest `PanelId` first. They
//! are withdrawn with that rule; `lemma_lt53_the_docks_a_save_keeps` is
//! stated again for the new one.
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

/// Entry `i` of region `x`'s panel table in description `d` describes
/// panel `p` of arrangement `m`, mark and all: `x` is the region that holds
/// `p`, the entry has `p`'s facts, and it gives the mark `p` carries, of
/// the same kind, naming an entry in the region of `p`'s opener with the
/// opener's facts. A panel without a mark has an entry without one.
pub open spec fn entry_describes(
    m: LayoutModel,
    d: LayoutSpec,
    x: Region,
    i: int,
    p: PanelId,
) -> bool {
    let e = region_desc(d, x).panels[i];
    &&& 0 <= i < region_desc(d, x).panels.len()
    &&& x == m.panel_region(p)
    &&& e.facts == m.info[p].facts
    &&& match m.info[p].opened_by {
        None => e.thread_of is None && e.preview_of is None,
        Some((o, OpenedAs::Preview)) => {
            &&& e.thread_of is None
            &&& e.preview_of is Some
            &&& e.preview_of.unwrap().region == m.panel_region(o)
            &&& entry_facts(d, e.preview_of.unwrap()) == m.info[o].facts
        },
        Some((o, OpenedAs::Thread)) => {
            &&& e.preview_of is None
            &&& e.thread_of is Some
            &&& e.thread_of.unwrap().region == m.panel_region(o)
            &&& entry_facts(d, e.thread_of.unwrap()) == m.info[o].facts
        },
    }
}

/// LT-53, panel by panel (D110). Every panel of the workspace has an entry
/// in the table of the region that holds it, with its facts and its mark:
/// a preview is described as the preview of an entry with its navigation
/// panel's facts, and a thread panel as the thread panel of an entry with
/// its timeline's facts. No panel is left out for its mark, and no mark is
/// turned into another or dropped.
pub proof fn lemma_lt53_every_panel_is_described_with_its_mark(
    w: WorkspaceModel,
    d: LayoutSpec,
    p: PanelId,
)
    requires
        w.wf(),
        describes(w, d),
        w.now.info.contains_key(p),
    ensures
        exists|i: int| #[trigger] entry_describes(w.now, d, w.now.panel_region(p), i, p),
{
}

/// LT-53, entry by entry (D110). Every entry of a description's panel
/// tables describes a panel of the workspace, mark and all: a save adds no
/// panel, no start panel among them, and gives no panel a mark it did not
/// carry.
pub proof fn lemma_lt53_every_entry_is_a_panel(w: WorkspaceModel, d: LayoutSpec, x: Region, i: int)
    requires
        w.wf(),
        describes(w, d),
        0 <= i < region_desc(d, x).panels.len(),
    ensures
        exists|p: PanelId| #[trigger]
            w.now.info.contains_key(p) && entry_describes(w.now, d, x, i, p),
{
}

/// LT-53, dock by dock, in the docks' own terms (D110). Each dock is
/// described with a tree exactly when it has one, with its own visibility
/// and its own size. No dock is hidden or shown by a save.
pub proof fn lemma_lt53_the_docks_a_save_keeps(w: WorkspaceModel, d: LayoutSpec, r: Region)
    requires
        w.wf(),
        describes(w, d),
        r !is Centre,
    ensures
        region_desc(d, r).root is Some <==> w.now.roots.contains_key(r),
        region_desc(d, r).visibility == w.now.dock_visibility[r],
        region_desc(d, r).size as nat == w.now.dock_size[r],
{
}

/// LT-53, focus in the description's own entries (D110). The described
/// focus is a tab group of the region that holds the focused group, and
/// its active tab is an entry that describes the focused panel, mark and
/// all: a window saved while a preview has focus comes back with focus on
/// that preview (D99), not on another tab.
pub proof fn lemma_lt53_focus_stays_on_the_focused_panel(w: WorkspaceModel, d: LayoutSpec)
    requires
        w.wf(),
        describes(w, d),
    ensures
        d.focus.region == w.now.nodes[w.now.focus].region,
        region_desc(d, d.focus.region).nodes[d.focus.index as int] is Tabs,
        ({
            let g = region_desc(d, d.focus.region).nodes[d.focus.index as int];
            &&& g->active < g->panels.len()
            &&& entry_describes(
                w.now,
                d,
                d.focus.region,
                g->panels[g->active as int] as int,
                w.now.focused_panel(),
            )
        }),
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
