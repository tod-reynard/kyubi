// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Docks and the centre's edits (docs/verification.md, component 61;
//! D160): whether an edit meant for the centre's tab groups may run on a
//! group. [`Layout`] itself refuses nothing for a dock's sake: the shell
//! asks [`Layout::centre_answer`] first.
#[cfg(verus_only)]
use super::ContextKey;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::sidebar::*;
use super::{Layout, NodeId, Region};
use vstd::prelude::*;

verus! {

/// What the shell does with an edit meant for the centre's tab groups, by
/// the group it would run on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CentreAnswer {
    /// Run the edit. The layout's own rules still decide whether it
    /// succeeds.
    Run,
    /// Do nothing, and say that the group is in this dock. Never the
    /// centre.
    Dock(Region),
}

/// DK-1 and DK-2. A live tab group outside the centre is its dock's;
/// anything else is not.
pub closed spec fn spec_centre_answer(m: LayoutModel, group: NodeId) -> CentreAnswer {
    if m.is_group(group) && m.region_of(group) !is Centre {
        CentreAnswer::Dock(m.region_of(group))
    } else {
        CentreAnswer::Run
    }
}

impl Layout {
    /// Whether an edit meant for the centre's tab groups may run on
    /// `group`, asked before the shell runs it: closing its active tab, the
    /// group, its other tabs or its region's other groups, splitting it,
    /// splitting a tab out of it, or collapsing it. Nothing changes here.
    ///
    /// - DK-1: a tab group of a dock is answered by that dock.
    /// - DK-2: everything else runs, an ID that names no live tab group
    ///   included: the layout refuses it (LT-10).
    /// - DK-3: asked about the focused group, the answer is `Run` exactly
    ///   when focus is in the centre.
    /// - DK-5: there is no precondition, and nothing panics.
    pub fn centre_answer(&self, group: NodeId) -> (r: CentreAnswer)
        ensures
            r == spec_centre_answer(self@.now, group),
            // DK-1 and DK-2, region by region.
            self@.now.is_group(group) ==> match self@.now.region_of(group) {
                Region::Centre => r is Run,
                Region::Left => r == CentreAnswer::Dock(Region::Left),
                Region::Right => r == CentreAnswer::Dock(Region::Right),
                Region::Bottom => r == CentreAnswer::Dock(Region::Bottom),
            },
            // DK-2. A stale ID runs, and so does a split's.
            !self@.now.is_group(group) ==> r is Run,
            // DK-3. Focus is always on a live tab group.
            group == self@.now.focus ==> (r is Run <==> self@.now.region_of(self@.now.focus)
                == Region::Centre),
    {
        proof {
            use_type_invariant(self);
        }
        if !self.arena.is_group(group) {
            return CentreAnswer::Run;
        }
        match self.arena.region(group) {
            Region::Centre => CentreAnswer::Run,
            dock => CentreAnswer::Dock(dock),
        }
    }
}

/// DK-4. The navigator's sidebar (SB-1) is a dock's group like any other:
/// no edit that asks here runs on it, so the close key does not reach the
/// answer that hides its dock (SB-4).
pub proof fn lemma_dk4_the_sidebar_is_a_docks(m: LayoutModel, navigator: ContextKey)
    requires
        m.wf(),
    ensures
        spec_sidebar(m, navigator) matches Some(g) ==> spec_centre_answer(m, g)
            == CentreAnswer::Dock(Region::Left),
{
    lemma_sb1_the_left_docks_only_panel(m, navigator);
}

} // verus!
