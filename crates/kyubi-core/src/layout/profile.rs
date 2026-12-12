// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Profiles hold accounts (D37, D79): a workspace holds its window's
//! profile, and the edits and loaders that add a panel add no account's
//! panel to a workspace of another profile (LT-44 to LT-46 and LT-48 to
//! LT-51).
//!
//! A window belongs to one profile and shows only that profile's accounts.
//! The layout sees an account as an [`AcctRef`] and a profile as a
//! [`ProfileRef`], both interned by the shell, and the registry's answer to
//! "which profile is this account in" as a list of [`AccountHome`] rows.
//! [`admits`] says whether a panel may be in a window of a profile: a panel
//! bound to one account, only in a window of that account's profile; a
//! panel that names no account or all of them, anywhere, since "all
//! accounts" in a window means all accounts of its profile.
//!
//! A [`Layout`] holds the profile of its window from the moment it is made
//! (LT-48), and no edit changes it. No edit moves a panel from one
//! workspace to another: the `transfer` of LT-25 is withdrawn (D79).
//!
//! The checked edits ([`Layout::open_within`], [`Layout::insert_within`],
//! [`Layout::split_within`], [`Layout::replace_context_within`] and
//! [`Layout::open_thread_tab_within`]) are `open`, `insert`, `split`,
//! `replace_context` and `open_thread_tab` behind that check, read against
//! the workspace's own profile: they refuse with
//! [`ProfileError::OtherProfile`] and change nothing when the panel they
//! would make is not admitted, and otherwise do exactly what the edit does
//! (LT-49). The checked loaders ([`Layout::from_nested_within`],
//! [`Layout::prune_within`], [`Layout::apply_layout_within`] and
//! [`Layout::restore_session_within`]) are the loaders followed by the
//! check of what they made: they give no workspace, with
//! [`ProfileLoadError::OtherProfile`], when the workspace the loader makes
//! holds a panel that is not admitted (LT-50).
//!
//! The lemmas of LT-45, LT-49 and LT-51 say what that buys over a run: a
//! checked edit names no account its workspace did not name before, apart
//! from the one of the panel it was handed, so a workspace that holds only
//! its profile's accounts (in its panels, its closed-panel and jump lists
//! and what undo or redo could bring back) still does after it; and a
//! workspace a checked loader gives holds only its profile's accounts.
//! LT-46 says the same of `close_account` once an account has moved to
//! another profile. These lemmas are stated over the contracts of the
//! edits as those functions give them, and nothing else in the crate
//! depends on them. They hold of a workspace that is edited through the
//! checked forms: the unchecked edits and loaders are still public
//! (TODO.md, "The owner's answers to Q145 and Q195 in the core and the
//! shell").
#[cfg(verus_only)]
use super::account::*;
#[cfg(verus_only)]
use super::desc::*;
#[cfg(verus_only)]
use super::edit::*;
#[cfg(verus_only)]
use super::history::*;
#[cfg(verus_only)]
use super::load::*;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::moves::*;
#[cfg(verus_only)]
use super::open::*;
#[cfg(verus_only)]
use super::ops::*;
#[cfg(verus_only)]
use super::restore::*;
#[cfg(verus_only)]
use super::tree::*;
#[cfg(verus_only)]
use super::util::*;
#[cfg(verus_only)]
use super::*;
use super::{
    AcctRef, Axis, ContextKey, EditError, Layout, LayoutDesc, LoadError, NodeId, OpenKind,
    PanelAccounts, PanelFacts, PanelId, PanelRef, SessionReport, Side,
};
use vstd::prelude::*;

verus! {

/// LT-44. Account `a` is at home in profile `window`: the registry's rows
/// list it, and every row that lists it names that profile. An account the
/// rows do not list, or list under two profiles, is at home nowhere.
pub open spec fn spec_at_home(homes: Seq<AccountHome>, a: AcctRef, window: ProfileRef) -> bool {
    &&& exists|i: int| 0 <= i < homes.len() && (#[trigger] homes[i]).account == a
    &&& forall|i: int|
        0 <= i < homes.len() && (#[trigger] homes[i]).account == a ==> homes[i].profile == window
}

/// LT-44. A panel whose context names `accounts` may be in a window of
/// profile `window`: a panel bound to one account only when that account
/// is at home there, and every other panel always.
pub open spec fn spec_admits(
    homes: Seq<AccountHome>,
    window: ProfileRef,
    accounts: PanelAccounts,
) -> bool {
    accounts matches PanelAccounts::One(a) ==> spec_at_home(homes, a, window)
}

/// LT-44. Every one of `facts` is admitted.
pub open spec fn spec_all_admitted(
    homes: Seq<AccountHome>,
    window: ProfileRef,
    facts: Seq<PanelFacts>,
) -> bool {
    forall|i: int|
        0 <= i < facts.len() ==> spec_admits(homes, window, (#[trigger] facts[i]).accounts)
}

/// LT-45. Some panel of arrangement `m` is bound to account `a`.
pub open spec fn arrangement_names(m: LayoutModel, a: AcctRef) -> bool {
    exists|q: PanelId| #[trigger] m.info.contains_key(q) && bound_to(m.info[q].facts, a)
}

/// LT-45. The workspace names account `a`: one of its panels is bound to
/// it, or an entry of its closed-panel list or of its jump list, or a
/// panel of an arrangement that undo or redo could bring back.
pub open spec fn spec_names(w: WorkspaceModel, a: AcctRef) -> bool {
    ||| arrangement_names(w.now, a)
    ||| exists|i: int| 0 <= i < w.closed.len() && bound_to((#[trigger] w.closed[i]).facts, a)
    ||| exists|i: int| 0 <= i < w.jumps.len() && bound_to(#[trigger] w.jumps[i], a)
    ||| exists|i: int| 0 <= i < w.undo.len() && arrangement_names(#[trigger] w.undo[i], a)
    ||| exists|i: int| 0 <= i < w.redo.len() && arrangement_names(#[trigger] w.redo[i], a)
}

/// LT-45. The workspace of a window of profile `window` holds only that
/// profile's accounts: every account it names is at home there. Since
/// LT-48 the profile asked about is the workspace's own, `w.profile`.
pub open spec fn spec_confined(
    w: WorkspaceModel,
    homes: Seq<AccountHome>,
    window: ProfileRef,
) -> bool {
    forall|a: AcctRef| #[trigger] spec_names(w, a) ==> spec_at_home(homes, a, window)
}

/// LT-50. Every panel of arrangement `m` may be in a window of profile
/// `window`.
pub open spec fn arrangement_admitted(
    m: LayoutModel,
    homes: Seq<AccountHome>,
    window: ProfileRef,
) -> bool {
    forall|q: PanelId| #[trigger]
        m.info.contains_key(q) ==> spec_admits(homes, window, m.info[q].facts.accounts)
}

/// LT-50. Every panel in the tables of description `d` may be in a window
/// of profile `window`.
pub open spec fn desc_admitted(d: LayoutSpec, homes: Seq<AccountHome>, window: ProfileRef) -> bool {
    forall|r: Region, i: int|
        0 <= i < region_desc(d, r).panels.len() ==> spec_admits(
            homes,
            window,
            (#[trigger] region_desc(d, r).panels[i]).facts.accounts,
        )
}

/// LT-50. Every panel of description `d` that `unavailable` does not prune
/// may be in a window of profile `window`.
pub open spec fn pruned_admitted(
    d: LayoutSpec,
    unavailable: Seq<PanelRef>,
    homes: Seq<AccountHome>,
    window: ProfileRef,
) -> bool {
    forall|q: PanelId| #[trigger]
        described(d).info.contains_key(q) && !pruned_upto(
            d,
            described(d),
            unavailable,
            unavailable.len() as int,
            q,
        ) ==> spec_admits(homes, window, described(d).info[q].facts.accounts)
}

/// LT-49. The answer of a checked edit is the profile's refusal.
pub open spec fn is_other_profile<T>(r: Result<T, ProfileError>) -> bool {
    match r {
        Err(ProfileError::OtherProfile) => true,
        _ => false,
    }
}

/// LT-50. The answer of a checked loader is the profile's refusal.
pub open spec fn load_is_other_profile<T>(r: Result<T, ProfileLoadError>) -> bool {
    match r {
        Err(ProfileLoadError::OtherProfile) => true,
        _ => false,
    }
}

/// What `open(from, facts, kind)` leaves when it succeeds and returns `p`,
/// as `open` states it (LT-16, LT-19, LT-20, LT-29, LT-30).
pub open spec fn open_contract(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    from: PanelId,
    facts: PanelFacts,
    kind: OpenKind,
    p: PanelId,
) -> bool {
    let m = w.now;
    let plan = open_plan(m, from, facts, kind);
    &&& m.info.contains_key(from)
    &&& open_post(m, w2.now, from, facts, kind, p, w.next_panel)
    &&& w2 == (if creates(plan) {
        pushed(w, w2.now, 1, entry_seq(open_closes(m, plan)))
    } else {
        replaced(w, w2.now)
    })
}

/// What `insert(facts, group, index)` leaves when it succeeds and returns
/// `p`, as `insert` states it (LT-3).
pub open spec fn insert_contract(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    facts: PanelFacts,
    group: NodeId,
    index: int,
    p: PanelId,
) -> bool {
    &&& w.now.is_group(group)
    &&& insert_post(w.now, w2.now, group, index, p, facts, w.next_panel)
    &&& insert_frame(w.now, w2.now, group, p)
    &&& w2 == pushed(w, w2.now, 1, Seq::empty())
}

/// What `split(group, axis, side, facts)` leaves when it succeeds and
/// returns `p`, as `split` states it (LT-3).
pub open spec fn split_contract(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    group: NodeId,
    axis: Axis,
    side: Side,
    facts: PanelFacts,
    p: PanelId,
) -> bool {
    &&& w.now.is_group(group)
    &&& split_post(w.now, w2.now, group, p, facts, w.next_panel)
    &&& split_frame(w.now, w2.now, group, p, axis, side)
    &&& w2 == pushed(w, w2.now, 1, Seq::empty())
}

/// Why `split(group, axis, side, facts)` refuses with `e`, as `split`
/// states it.
pub open spec fn split_refusal(
    w: WorkspaceModel,
    group: NodeId,
    axis: Axis,
    facts: PanelFacts,
    e: EditError,
) -> bool {
    &&& split_err(w.now, group, facts, w.next_panel, e)
    &&& (w.now.is_group(group) && facts.role !is Start && w.next_panel < u64::MAX ==> beside_err(
        w.now,
        group,
        axis,
        e,
    ))
}

/// What `replace_context(panel, facts)` leaves when it succeeds and
/// returns `n`, as `replace_context` states it (LT-31).
pub open spec fn replace_context_contract(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    panel: PanelId,
    facts: PanelFacts,
    n: PanelId,
) -> bool {
    &&& w.now.info.contains_key(panel)
    &&& replace_context_post(w.now, w2.now, panel, facts, n, w.next_panel)
    &&& w2 == (if found(w.now, facts.context) is None {
        pushed(w, w2.now, 1, entry_seq(close_entry(w.now, panel)))
    } else {
        replaced(w, w2.now)
    })
}

/// What `open_thread_tab(from, facts)` leaves when it succeeds and returns
/// `p`, as `open_thread_tab` states it (LT-43).
pub open spec fn thread_tab_contract(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    from: PanelId,
    facts: PanelFacts,
    p: PanelId,
) -> bool {
    let m = w.now;
    &&& m.info.contains_key(from)
    &&& thread_tab_post(m, w2.now, from, facts, p, w.next_panel)
    &&& w2 == (if found(m, facts.context) is None {
        pushed(w, w2.now, 1, entry_seq(thread_tab_closes(m, from, facts)))
    } else {
        replaced(w, w2.now)
    })
}

/// What `close_account(a)` leaves when it succeeds, as `close_account`
/// states it (LT-32).
pub open spec fn close_account_contract(w: WorkspaceModel, w2: WorkspaceModel, a: AcctRef) -> bool {
    &&& close_account_post(w.now, w2.now, a, w.next_panel, w2.next_panel, w.start)
    &&& w2 == account_closed(w, w2.now, a, w2.next_panel)
}

/// A profile as the shell interns it from a profile's name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ProfileRef {
    raw: u32,
}

impl ProfileRef {
    /// The interned value, as a spec value.
    pub closed spec fn spec_raw(&self) -> u32 {
        self.raw
    }

    /// Wraps an interned value.
    pub fn new(raw: u32) -> (r: ProfileRef)
        ensures
            r.spec_raw() == raw,
    {
        ProfileRef { raw }
    }

    /// Whether two profiles are the same.
    pub(crate) fn same(self, other: ProfileRef) -> (r: bool)
        ensures
            r == (self == other),
    {
        self.raw == other.raw
    }

    /// The interned value.
    pub fn raw(self) -> (r: u32)
        ensures
            r == self.spec_raw(),
    {
        self.raw
    }
}

/// One row of the registry as the layout reads it: the profile an account
/// belongs to (D37).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct AccountHome {
    /// The account.
    pub account: AcctRef,
    /// The profile the registry names for it.
    pub profile: ProfileRef,
}

/// Why an edit behind the profile check was refused. Nothing changed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProfileError {
    /// The panel the edit would make is bound to an account that is not at
    /// home in the workspace's profile (D37, D79).
    OtherProfile,
    /// The edit itself was refused, for the reason given.
    Edit(EditError),
}

/// Why a loader behind the profile check gave no workspace.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProfileLoadError {
    /// The workspace the loader makes holds a panel bound to an account
    /// that is not at home in the workspace's profile (D79).
    OtherProfile,
    /// The loader itself refused, for the reason given.
    Load(LoadError),
}

/// Whether account `a` is at home in profile `window`.
fn at_home(homes: &[AccountHome], a: AcctRef, window: ProfileRef) -> (r: bool)
    ensures
        r == spec_at_home(homes@, a, window),
{
    let mut listed = false;
    let mut at: usize = 0;
    while at < homes.len()
        invariant
            at <= homes.len(),
            listed ==> exists|i: int| 0 <= i < at && (#[trigger] homes@[i]).account == a,
            !listed ==> forall|i: int| 0 <= i < at ==> (#[trigger] homes@[i]).account != a,
            forall|i: int|
                0 <= i < at && (#[trigger] homes@[i]).account == a ==> homes@[i].profile == window,
        decreases homes.len() - at,
    {
        let home = homes[at];
        if home.account.same(a) {
            if !home.profile.same(window) {
                return false;
            }
            listed = true;
        }
        at += 1;
    }
    listed
}

/// Decides whether a panel whose context names `accounts` may be in a
/// window of profile `window`, from the registry's rows.
///
/// LT-44: a panel bound to one account is admitted exactly when the rows
/// list that account and every row that lists it names `window`; a panel
/// that names no account, or all of them, is always admitted. So an
/// account the rows do not list, or list under two profiles, is admitted
/// nowhere. The function has no precondition and never panics.
pub fn admits(homes: &[AccountHome], window: ProfileRef, accounts: PanelAccounts) -> (r: bool)
    ensures
        r == spec_admits(homes@, window, accounts),
        accounts is NoAccount || accounts is All ==> r,
        accounts matches PanelAccounts::One(a) ==> (r <==> spec_at_home(homes@, a, window)),
{
    match accounts {
        PanelAccounts::One(a) => at_home(homes, a, window),
        PanelAccounts::NoAccount | PanelAccounts::All => true,
    }
}

impl Layout {
    /// The profile of the window this workspace belongs to (LT-48): the one
    /// it was made with. No edit changes it.
    pub fn profile(&self) -> (r: ProfileRef)
        ensures
            r == self@.profile,
    {
        self.profile
    }

    /// Opens the context of `facts` from panel `from`, as [`Layout::open`]
    /// does, unless the panel is bound to an account of another profile
    /// than the workspace's own.
    ///
    /// LT-49: when `facts` are not admitted in the workspace's profile
    /// ([`admits`]) nothing changes and the answer is `OtherProfile`,
    /// before any other refusal, and also when the context is open already
    /// and `open` would only focus its panel. Otherwise the edit is
    /// `open(from, facts, kind)`, with its result and its refusals.
    ///
    /// # Errors
    ///
    /// `OtherProfile` when the panel is bound to an account that is not at
    /// home in the workspace's profile; `Edit` with `open`'s reason when
    /// `open` refuses. The workspace is unchanged (LT-2).
    pub fn open_within(
        &mut self,
        from: PanelId,
        facts: PanelFacts,
        kind: OpenKind,
        homes: &[AccountHome],
    ) -> (r: Result<PanelId, ProfileError>)
        ensures
            match r {
                Ok(p) => spec_admits(homes@, old(self)@.profile, facts.accounts) && open_contract(
                    old(self)@,
                    final(self)@,
                    from,
                    facts,
                    kind,
                    p,
                ),
                Err(ProfileError::OtherProfile) => {
                    &&& !spec_admits(homes@, old(self)@.profile, facts.accounts)
                    &&& final(self)@ == old(self)@
                },
                Err(ProfileError::Edit(e)) => {
                    &&& spec_admits(homes@, old(self)@.profile, facts.accounts)
                    &&& final(self)@ == old(self)@
                    &&& open_err(old(self)@.now, from, facts, kind, old(self)@.next_panel, e)
                },
            },
            // LT-49, by what was asked: the profile's refusal is the answer
            // exactly when the panel is not admitted.
            is_other_profile(r) <==> !spec_admits(homes@, old(self)@.profile, facts.accounts),
            // LT-48.
            final(self)@.profile == old(self)@.profile,
    {
        if !admits(homes, self.profile, facts.accounts) {
            return Err(ProfileError::OtherProfile);
        }
        match self.open(from, facts, kind) {
            Ok(p) => Ok(p),
            Err(e) => Err(ProfileError::Edit(e)),
        }
    }

    /// Opens a new panel with `facts` as tab `index` of `group`, as
    /// [`Layout::insert`] does, unless the panel is bound to an account of
    /// another profile than the workspace's own.
    ///
    /// LT-49: when `facts` are not admitted in the workspace's profile
    /// ([`admits`]) nothing changes and the answer is `OtherProfile`,
    /// before any other refusal. Otherwise the edit is
    /// `insert(facts, group, index)`, with its result and its refusals.
    ///
    /// # Errors
    ///
    /// `OtherProfile` when the panel is bound to an account that is not at
    /// home in the workspace's profile; `Edit` with `insert`'s reason when
    /// `insert` refuses. The workspace is unchanged (LT-2).
    pub fn insert_within(
        &mut self,
        facts: PanelFacts,
        group: NodeId,
        index: usize,
        homes: &[AccountHome],
    ) -> (r: Result<PanelId, ProfileError>)
        ensures
            match r {
                Ok(p) => spec_admits(homes@, old(self)@.profile, facts.accounts) && insert_contract(
                    old(self)@,
                    final(self)@,
                    facts,
                    group,
                    index as int,
                    p,
                ),
                Err(ProfileError::OtherProfile) => {
                    &&& !spec_admits(homes@, old(self)@.profile, facts.accounts)
                    &&& final(self)@ == old(self)@
                },
                Err(ProfileError::Edit(e)) => {
                    &&& spec_admits(homes@, old(self)@.profile, facts.accounts)
                    &&& final(self)@ == old(self)@
                    &&& insert_err(
                        old(self)@.now,
                        group,
                        index as int,
                        facts,
                        old(self)@.next_panel,
                        e,
                    )
                },
            },
            is_other_profile(r) <==> !spec_admits(homes@, old(self)@.profile, facts.accounts),
            final(self)@.profile == old(self)@.profile,
    {
        // A stub (D77): the code and its proof are the verus-prover's. It
        // reads its arguments so that the build without Verus has no
        // unused one.
        let _ = (self.profile, facts, group, index, homes);
        Err(ProfileError::OtherProfile)
    }

    /// Puts a new tab group holding a new panel with `facts` beside
    /// `group`, as [`Layout::split`] does, unless the panel is bound to an
    /// account of another profile than the workspace's own.
    ///
    /// LT-49: when `facts` are not admitted in the workspace's profile
    /// ([`admits`]) nothing changes and the answer is `OtherProfile`,
    /// before any other refusal. Otherwise the edit is
    /// `split(group, axis, side, facts)`, with its result and its
    /// refusals.
    ///
    /// # Errors
    ///
    /// `OtherProfile` when the panel is bound to an account that is not at
    /// home in the workspace's profile; `Edit` with `split`'s reason when
    /// `split` refuses. The workspace is unchanged (LT-2).
    pub fn split_within(
        &mut self,
        group: NodeId,
        axis: Axis,
        side: Side,
        facts: PanelFacts,
        homes: &[AccountHome],
    ) -> (r: Result<PanelId, ProfileError>)
        ensures
            match r {
                Ok(p) => spec_admits(homes@, old(self)@.profile, facts.accounts) && split_contract(
                    old(self)@,
                    final(self)@,
                    group,
                    axis,
                    side,
                    facts,
                    p,
                ),
                Err(ProfileError::OtherProfile) => {
                    &&& !spec_admits(homes@, old(self)@.profile, facts.accounts)
                    &&& final(self)@ == old(self)@
                },
                Err(ProfileError::Edit(e)) => {
                    &&& spec_admits(homes@, old(self)@.profile, facts.accounts)
                    &&& final(self)@ == old(self)@
                    &&& split_refusal(old(self)@, group, axis, facts, e)
                },
            },
            is_other_profile(r) <==> !spec_admits(homes@, old(self)@.profile, facts.accounts),
            final(self)@.profile == old(self)@.profile,
    {
        // A stub (D77), as `insert_within`'s.
        let _ = (self.profile, group, axis, side, facts, homes);
        Err(ProfileError::OtherProfile)
    }

    /// Replaces `panel` by a new panel with `facts`, as
    /// [`Layout::replace_context`] does, unless the new panel is bound to
    /// an account of another profile than the workspace's own.
    ///
    /// LT-49: when `facts` are not admitted in the workspace's profile
    /// ([`admits`]) nothing changes and the answer is `OtherProfile`,
    /// before any other refusal, and also when a panel already shows the
    /// context and `replace_context` would only focus it. Otherwise the
    /// edit is `replace_context(panel, facts)`, with its result and its
    /// refusals.
    ///
    /// # Errors
    ///
    /// `OtherProfile` when the new panel is bound to an account that is
    /// not at home in the workspace's profile; `Edit` with
    /// `replace_context`'s reason when it refuses. The workspace is
    /// unchanged (LT-2).
    pub fn replace_context_within(
        &mut self,
        panel: PanelId,
        facts: PanelFacts,
        homes: &[AccountHome],
    ) -> (r: Result<PanelId, ProfileError>)
        ensures
            match r {
                Ok(n) => spec_admits(homes@, old(self)@.profile, facts.accounts)
                    && replace_context_contract(old(self)@, final(self)@, panel, facts, n),
                Err(ProfileError::OtherProfile) => {
                    &&& !spec_admits(homes@, old(self)@.profile, facts.accounts)
                    &&& final(self)@ == old(self)@
                },
                Err(ProfileError::Edit(e)) => {
                    &&& spec_admits(homes@, old(self)@.profile, facts.accounts)
                    &&& final(self)@ == old(self)@
                    &&& replace_context_err(old(self)@.now, panel, facts, old(self)@.next_panel, e)
                },
            },
            is_other_profile(r) <==> !spec_admits(homes@, old(self)@.profile, facts.accounts),
            final(self)@.profile == old(self)@.profile,
    {
        // A stub (D77), as `insert_within`'s.
        let _ = (self.profile, panel, facts, homes);
        Err(ProfileError::OtherProfile)
    }

    /// Opens the thread with `facts` from timeline `from` as a tab of the
    /// timeline's own group, as [`Layout::open_thread_tab`] does, unless
    /// the panel is bound to an account of another profile than the
    /// workspace's own.
    ///
    /// LT-49: when `facts` are not admitted in the workspace's profile
    /// ([`admits`]) nothing changes and the answer is `OtherProfile`,
    /// before any other refusal, and also when the context is open already.
    /// Otherwise the edit is `open_thread_tab(from, facts)`, with its
    /// result and its refusals.
    ///
    /// # Errors
    ///
    /// `OtherProfile` when the panel is bound to an account that is not at
    /// home in the workspace's profile; `Edit` with `open_thread_tab`'s
    /// reason when it refuses. The workspace is unchanged (LT-2).
    pub fn open_thread_tab_within(
        &mut self,
        from: PanelId,
        facts: PanelFacts,
        homes: &[AccountHome],
    ) -> (r: Result<PanelId, ProfileError>)
        ensures
            match r {
                Ok(p) => spec_admits(homes@, old(self)@.profile, facts.accounts)
                    && thread_tab_contract(old(self)@, final(self)@, from, facts, p),
                Err(ProfileError::OtherProfile) => {
                    &&& !spec_admits(homes@, old(self)@.profile, facts.accounts)
                    &&& final(self)@ == old(self)@
                },
                Err(ProfileError::Edit(e)) => {
                    &&& spec_admits(homes@, old(self)@.profile, facts.accounts)
                    &&& final(self)@ == old(self)@
                    &&& thread_tab_err(old(self)@.now, from, facts, old(self)@.next_panel, e)
                },
            },
            is_other_profile(r) <==> !spec_admits(homes@, old(self)@.profile, facts.accounts),
            final(self)@.profile == old(self)@.profile,
    {
        // A stub (D77), as `insert_within`'s.
        let _ = (self.profile, from, facts, homes);
        Err(ProfileError::OtherProfile)
    }

    /// The workspace a description means, of profile `profile`, as
    /// [`Layout::from_nested`] makes it, unless it holds a panel bound to
    /// an account of another profile.
    ///
    /// LT-50: the loader's own refusals come first. A description that
    /// loads is then refused with `OtherProfile` exactly when one of its
    /// panels is not admitted in `profile` ([`admits`]); otherwise the
    /// result is `from_nested`'s, and it holds only accounts at home in
    /// `profile`.
    ///
    /// # Errors
    ///
    /// `Load` with `from_nested`'s reason when the description does not
    /// load; `OtherProfile` when it loads and one of its panels is bound
    /// to an account that is not at home in `profile`.
    pub fn from_nested_within(
        d: &LayoutDesc,
        start: ContextKey,
        profile: ProfileRef,
        homes: &[AccountHome],
    ) -> (r: Result<Layout, ProfileLoadError>)
        ensures
            match r {
                Ok(l) => {
                    &&& desc_wf(d@)
                    &&& loaded(l@, d@, start)
                    &&& l@.profile == profile
                    &&& arrangement_admitted(l@.now, homes@, profile)
                },
                Err(ProfileLoadError::Load(e)) => {
                    &&& !desc_wf(d@)
                    &&& (e is BadIndex <==> !refs_ok(d@))
                    &&& e !is Exhausted
                },
                Err(ProfileLoadError::OtherProfile) => {
                    &&& desc_wf(d@)
                    &&& !arrangement_admitted(described(d@), homes@, profile)
                },
            },
            // LT-50, over the description's own tables.
            r is Ok <==> desc_wf(d@) && desc_admitted(d@, homes@, profile),
            // LT-51. What it gives holds only its profile's accounts.
            r matches Ok(l) ==> spec_confined(l@, homes@, profile),
    {
        // A stub (D77), as `insert_within`'s.
        let _ = (d, start, profile, homes);
        Err(ProfileLoadError::OtherProfile)
    }

    /// The workspace a preset means without the panels whose view is
    /// unavailable, of profile `profile`, as [`Layout::prune`] makes it,
    /// unless it holds a panel bound to an account of another profile.
    ///
    /// LT-50: the loader's own refusals come first. A description that
    /// `prune` loads is then refused with `OtherProfile` exactly when a
    /// panel that stays is not admitted in `profile` ([`admits`]): a panel
    /// that `unavailable` prunes is not asked about. Otherwise the result
    /// is `prune`'s, and it holds only accounts at home in `profile`.
    ///
    /// # Errors
    ///
    /// `Load` with `prune`'s reason when `prune` refuses; `OtherProfile`
    /// when it would not and a panel that stays is bound to an account
    /// that is not at home in `profile`.
    pub fn prune_within(
        d: &LayoutDesc,
        unavailable: &Vec<PanelRef>,
        start: ContextKey,
        profile: ProfileRef,
        homes: &[AccountHome],
    ) -> (r: Result<Layout, ProfileLoadError>)
        ensures
            match r {
                Ok(l) => {
                    &&& desc_wf(d@)
                    &&& pruned(l@, d@, unavailable@, start)
                    &&& l@.profile == profile
                    &&& arrangement_admitted(l@.now, homes@, profile)
                },
                Err(ProfileLoadError::Load(e)) => {
                    &&& (e is BadIndex <==> !refs_ok(d@))
                    &&& (e is NotWellFormed ==> !desc_wf(d@))
                    &&& (e is Exhausted ==> desc_wf(d@))
                },
                Err(ProfileLoadError::OtherProfile) => {
                    &&& desc_wf(d@)
                    &&& exists|l: WorkspaceModel| #[trigger]
                        pruned(l, d@, unavailable@, start) && !arrangement_admitted(
                            l.now,
                            homes@,
                            profile,
                        )
                },
            },
            // LT-50, over the description's own tables.
            r is Ok ==> pruned_admitted(d@, unavailable@, homes@, profile),
            load_is_other_profile(r) ==> !pruned_admitted(d@, unavailable@, homes@, profile),
            // LT-51.
            r matches Ok(l) ==> spec_confined(l@, homes@, profile),
    {
        // A stub (D77), as `insert_within`'s.
        let _ = (d, unavailable, start, profile, homes);
        Err(ProfileLoadError::OtherProfile)
    }

    /// The workspace that replaces this one when layout `d` is applied, as
    /// [`Layout::apply_layout`] makes it, unless it holds a panel bound to
    /// an account of another profile than this workspace's. The new
    /// workspace has this one's profile. This workspace is not changed.
    ///
    /// LT-50: the loader's own refusals come first. A description that
    /// loads is then refused with `OtherProfile` exactly when the
    /// workspace `apply_layout` makes holds a panel that is not admitted
    /// in this workspace's profile ([`admits`]): a panel of the
    /// description, or the focused panel carried over. Otherwise the
    /// result is `apply_layout`'s.
    ///
    /// # Errors
    ///
    /// `Load` with `apply_layout`'s reason when the description does not
    /// load; `OtherProfile` when it loads and the new workspace would hold
    /// a panel bound to an account that is not at home in this workspace's
    /// profile.
    pub fn apply_layout_within(&self, d: &LayoutDesc, homes: &[AccountHome]) -> (r: Result<
        Layout,
        ProfileLoadError,
    >)
        ensures
            match r {
                Ok(l) => {
                    &&& desc_wf(d@)
                    &&& applied(self@, l@, d@)
                    &&& l@.profile == self@.profile
                    &&& arrangement_admitted(l@.now, homes@, self@.profile)
                },
                Err(ProfileLoadError::Load(e)) => {
                    &&& !desc_wf(d@)
                    &&& (e is BadIndex <==> !refs_ok(d@))
                    &&& e !is Exhausted
                },
                Err(ProfileLoadError::OtherProfile) => {
                    &&& desc_wf(d@)
                    &&& exists|l: WorkspaceModel| #[trigger]
                        applied(self@, l, d@) && !arrangement_admitted(l.now, homes@, self@.profile)
                },
            },
            // LT-50, over the description's own tables: its panels are
            // all asked about, and for a workspace that holds only its
            // profile's accounts nothing else is.
            r is Ok ==> desc_admitted(d@, homes@, self@.profile),
            spec_confined(self@, homes@, self@.profile) ==> (r is Ok <==> desc_wf(d@)
                && desc_admitted(d@, homes@, self@.profile)),
            // LT-51.
            r matches Ok(l) ==> spec_confined(l@, homes@, self@.profile),
    {
        // A stub (D77), as `insert_within`'s.
        let _ = (self.profile, d, homes);
        Err(ProfileLoadError::OtherProfile)
    }

    /// The workspace of a session file, of profile `profile`, and what was
    /// done to it, as [`Layout::restore_session`] gives them, unless the
    /// workspace holds a panel bound to an account of another profile.
    ///
    /// LT-50: `restore_session` gives a workspace whatever the file says.
    /// That workspace is refused with `OtherProfile` exactly when one of
    /// its panels is not admitted in `profile` ([`admits`]), whether the
    /// panel came from the session or from the fallback; no region is
    /// repaired for it and nothing is reported. A panel of a region that
    /// `restore_session` did not use is not asked about.
    ///
    /// # Errors
    ///
    /// `OtherProfile` when the workspace `restore_session` gives holds a
    /// panel bound to an account that is not at home in `profile`. It
    /// never answers `Load`.
    pub fn restore_session_within(
        d: &LayoutDesc,
        fallback: &LayoutDesc,
        start: ContextKey,
        profile: ProfileRef,
        homes: &[AccountHome],
    ) -> (r: Result<(Layout, SessionReport), ProfileLoadError>)
        ensures
            match r {
                Ok(x) => {
                    &&& session_restored(x.0@, x.1.case, x.1.rejected@, d@, fallback@, start)
                    &&& reported(x.1, d@, fallback@)
                    &&& x.0@.profile == profile
                    &&& arrangement_admitted(x.0@.now, homes@, profile)
                },
                Err(ProfileLoadError::Load(_)) => false,
                Err(ProfileLoadError::OtherProfile) => exists|
                    l: WorkspaceModel,
                    case: SessionCase,
                    rejected: Seq<(Region, LoadError)>,
                | #[trigger]
                    session_restored(l, case, rejected, d@, fallback@, start)
                        && !arrangement_admitted(l.now, homes@, profile),
            },
            // LT-50, over the two descriptions' own tables: when every
            // panel of both is admitted, nothing is refused.
            desc_admitted(d@, homes@, profile) && desc_admitted(fallback@, homes@, profile)
                ==> r is Ok,
            // A session that is well formed is refused for its own panels
            // alone.
            desc_wf(d@) ==> (r is Ok <==> desc_admitted(d@, homes@, profile)),
            // LT-51.
            r matches Ok(x) ==> spec_confined(x.0@, homes@, profile),
    {
        // A stub (D77), as `insert_within`'s.
        let _ = (d, fallback, start, profile, homes);
        Err(ProfileLoadError::OtherProfile)
    }
}

/// LT-44. Who is at home where: an account is at home in at most one
/// profile; an account no row lists is at home nowhere; and a panel that
/// names no account, or all of them, is admitted in every window.
pub proof fn lemma_lt44_an_account_has_one_home(
    homes: Seq<AccountHome>,
    a: AcctRef,
    p: ProfileRef,
    q: ProfileRef,
)
    ensures
        spec_at_home(homes, a, p) && spec_at_home(homes, a, q) ==> p == q,
        (forall|i: int| 0 <= i < homes.len() ==> (#[trigger] homes[i]).account != a)
            ==> !spec_at_home(homes, a, p),
        spec_admits(homes, p, PanelAccounts::NoAccount),
        spec_admits(homes, p, PanelAccounts::All),
        spec_admits(homes, p, PanelAccounts::One(a)) <==> spec_at_home(homes, a, p),
{
}

/// LT-44 in values, for four accounts and two profiles. The rows list
/// `a` under `p`, `b` under `q` and `c` under both, and do not list `e`.
/// A panel of `a` is admitted in a window of `p` and not in one of `q`; a
/// panel of `b`, in one of `q`; a panel of `c`, listed twice, in neither;
/// a panel of `e`, not listed, in neither; and a panel that names no
/// account, or all of them, in both.
pub proof fn lemma_lt44_who_is_admitted_in_values(
    a: AcctRef,
    b: AcctRef,
    c: AcctRef,
    e: AcctRef,
    p: ProfileRef,
    q: ProfileRef,
)
    requires
        a != b,
        a != c,
        b != c,
        e != a,
        e != b,
        e != c,
        p != q,
    ensures
        ({
            let homes = seq![
                AccountHome { account: a, profile: p },
                AccountHome { account: b, profile: q },
                AccountHome { account: c, profile: p },
                AccountHome { account: c, profile: q },
            ];
            &&& spec_admits(homes, p, PanelAccounts::One(a))
            &&& !spec_admits(homes, q, PanelAccounts::One(a))
            &&& spec_admits(homes, q, PanelAccounts::One(b))
            &&& !spec_admits(homes, p, PanelAccounts::One(b))
            &&& !spec_admits(homes, p, PanelAccounts::One(c))
            &&& !spec_admits(homes, q, PanelAccounts::One(c))
            &&& !spec_admits(homes, p, PanelAccounts::One(e))
            &&& !spec_admits(homes, q, PanelAccounts::One(e))
            &&& spec_admits(homes, p, PanelAccounts::NoAccount)
            &&& spec_admits(homes, q, PanelAccounts::All)
        }),
{
}

/// LT-48. No edit changes the profile. Each workspace that an edit's
/// contract names is made from the old one by one of these functions, and
/// each gives a workspace of the old one's profile.
pub proof fn lemma_lt48_no_edit_changes_the_profile(
    w: WorkspaceModel,
    now: LayoutModel,
    n: nat,
    entries: Seq<ClosedPanel>,
    split: NodeId,
    a: AcctRef,
    created: bool,
)
    ensures
        pushed(w, now, n, entries).profile == w.profile,
        replaced(w, now).profile == w.profile,
        resized(w, now, split).profile == w.profile,
        pushed_many(w, now, n, entries).profile == w.profile,
        undone(w, now).profile == w.profile,
        redone(w, now).profile == w.profile,
        reopened(w, now, created, entries).profile == w.profile,
        jumped(w, now, n, created, entries).profile == w.profile,
        account_closed(w, now, a, n).profile == w.profile,
{
}

/// LT-48. The edits that add a panel, and `close_account`, leave the
/// workspace its profile, as their contracts give it.
pub proof fn lemma_lt48_an_adding_edit_keeps_the_profile(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    from: PanelId,
    facts: PanelFacts,
    kind: OpenKind,
    group: NodeId,
    index: int,
    axis: Axis,
    side: Side,
    a: AcctRef,
    p: PanelId,
)
    ensures
        open_contract(w, w2, from, facts, kind, p) ==> w2.profile == w.profile,
        insert_contract(w, w2, facts, group, index, p) ==> w2.profile == w.profile,
        split_contract(w, w2, group, axis, side, facts, p) ==> w2.profile == w.profile,
        replace_context_contract(w, w2, from, facts, p) ==> w2.profile == w.profile,
        thread_tab_contract(w, w2, from, facts, p) ==> w2.profile == w.profile,
        close_account_contract(w, w2, a) ==> w2.profile == w.profile,
{
}

/// LT-45. An open names no new account: every account the workspace names
/// after `open` succeeded, in a panel, in the closed-panel or the jump
/// list, or in an arrangement undo or redo holds, it named before, or it
/// is the account the opened panel is bound to.
pub proof fn lemma_lt45_an_open_names_no_new_account(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    from: PanelId,
    facts: PanelFacts,
    kind: OpenKind,
    p: PanelId,
)
    requires
        w.wf(),
        w2.wf(),
        open_contract(w, w2, from, facts, kind, p),
    ensures
        forall|a: AcctRef| #[trigger] spec_names(w2, a) ==> spec_names(w, a) || bound_to(facts, a),
{
    let m = w.now;
    let plan = open_plan(m, from, facts, kind);
    assert forall|a: AcctRef| #[trigger] spec_names(w2, a) implies spec_names(w, a) || bound_to(
        facts,
        a,
    ) by {
        // A panel of the new arrangement is one of the old one's, with its
        // facts, or the opened panel, with `facts` (`open_post`); an
        // arrangement of the undo stack is one it held, or the old one.
        if exists|i: int| 0 <= i < w2.closed.len() && bound_to((#[trigger] w2.closed[i]).facts, a) {
            let i = choose|i: int|
                0 <= i < w2.closed.len() && bound_to((#[trigger] w2.closed[i]).facts, a);
            if creates(plan) {
                lemma_closed_all_names(w.closed, entry_seq(open_closes(m, plan)), a, i);
            }
        } else if exists|i: int| 0 <= i < w2.jumps.len() && bound_to(#[trigger] w2.jumps[i], a) {
            let i = choose|i: int| 0 <= i < w2.jumps.len() && bound_to(#[trigger] w2.jumps[i], a);
            lemma_jumps_after_names(w.jumps, w.jump_at, w2.now, a, i);
        }
    }
}

/// LT-49. An insert names no new account: every account the workspace
/// names after `insert` succeeded it named before, or it is the account
/// the new panel is bound to.
pub proof fn lemma_lt49_an_insert_names_no_new_account(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    facts: PanelFacts,
    group: NodeId,
    index: int,
    p: PanelId,
)
    requires
        w.wf(),
        w2.wf(),
        insert_contract(w, w2, facts, group, index, p),
    ensures
        forall|a: AcctRef| #[trigger] spec_names(w2, a) ==> spec_names(w, a) || bound_to(facts, a),
{
}

/// LT-49. A split names no new account: every account the workspace names
/// after `split` succeeded it named before, or it is the account the new
/// panel is bound to.
pub proof fn lemma_lt49_a_split_names_no_new_account(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    group: NodeId,
    axis: Axis,
    side: Side,
    facts: PanelFacts,
    p: PanelId,
)
    requires
        w.wf(),
        w2.wf(),
        split_contract(w, w2, group, axis, side, facts, p),
    ensures
        forall|a: AcctRef| #[trigger] spec_names(w2, a) ==> spec_names(w, a) || bound_to(facts, a),
{
}

/// LT-49. A replaced context names no new account: every account the
/// workspace names after `replace_context` succeeded it named before, or
/// it is the account the new panel is bound to. The panel that was
/// replaced is still named, in the closed-panel list and in what undo
/// brings back.
pub proof fn lemma_lt49_a_replaced_context_names_no_new_account(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    panel: PanelId,
    facts: PanelFacts,
    n: PanelId,
)
    requires
        w.wf(),
        w2.wf(),
        replace_context_contract(w, w2, panel, facts, n),
    ensures
        forall|a: AcctRef| #[trigger] spec_names(w2, a) ==> spec_names(w, a) || bound_to(facts, a),
{
}

/// LT-49. A thread tab names no new account: every account the workspace
/// names after `open_thread_tab` succeeded it named before, or it is the
/// account the thread's panel is bound to.
pub proof fn lemma_lt49_a_thread_tab_names_no_new_account(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    from: PanelId,
    facts: PanelFacts,
    p: PanelId,
)
    requires
        w.wf(),
        w2.wf(),
        thread_tab_contract(w, w2, from, facts, p),
    ensures
        forall|a: AcctRef| #[trigger] spec_names(w2, a) ==> spec_names(w, a) || bound_to(facts, a),
{
}

/// LT-45. A window stays within its profile through an admitted open: a
/// workspace that held only its profile's accounts holds only them after
/// an `open` of a panel that is admitted there.
pub proof fn lemma_lt45_an_open_keeps_a_window_to_its_profile(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    from: PanelId,
    facts: PanelFacts,
    kind: OpenKind,
    p: PanelId,
    homes: Seq<AccountHome>,
    window: ProfileRef,
)
    requires
        w.wf(),
        w2.wf(),
        open_contract(w, w2, from, facts, kind, p),
        spec_admits(homes, window, facts.accounts),
        spec_confined(w, homes, window),
    ensures
        spec_confined(w2, homes, window),
{
    lemma_lt45_an_open_names_no_new_account(w, w2, from, facts, kind, p);
}

/// LT-51. A workspace stays within its own profile through an edit that
/// names no account but the one of an admitted panel: when `w2` has `w`'s
/// profile and names only what `w` named and the account `facts` are bound
/// to, `facts` are admitted in that profile and `w` held only its
/// profile's accounts, `w2` holds only them. With the five lemmas above
/// and `lemma_lt48_an_adding_edit_keeps_the_profile`, that is every
/// checked edit that succeeded.
pub proof fn lemma_lt51_an_admitted_panel_keeps_a_workspace_to_its_profile(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    facts: PanelFacts,
    homes: Seq<AccountHome>,
)
    requires
        w2.profile == w.profile,
        forall|a: AcctRef| #[trigger] spec_names(w2, a) ==> spec_names(w, a) || bound_to(facts, a),
        spec_admits(homes, w.profile, facts.accounts),
        spec_confined(w, homes, w.profile),
    ensures
        spec_confined(w2, homes, w2.profile),
{
}

/// LT-50. A description is admitted as its tables are: the arrangement a
/// description means holds exactly the panels of its four tables, so
/// every panel of it is admitted exactly when every entry of the tables
/// is, and the same holds of an arrangement loaded from it. The
/// description's indices are in range, so that its tables can be numbered.
pub proof fn lemma_lt50_a_description_is_admitted_as_its_tables_are(
    d: LayoutSpec,
    m: LayoutModel,
    homes: Seq<AccountHome>,
    window: ProfileRef,
)
    requires
        refs_ok(d),
    ensures
        arrangement_admitted(described(d), homes, window) <==> desc_admitted(d, homes, window),
        loaded_now(m, d) ==> (arrangement_admitted(m, homes, window) <==> desc_admitted(
            d,
            homes,
            window,
        )),
        // With nothing to prune, `pruned_admitted` asks about every panel.
        pruned_admitted(d, Seq::empty(), homes, window) <==> desc_admitted(d, homes, window),
{
}

/// LT-50. What `prune` makes is admitted as the panels that stay are:
/// every workspace `prune` could give for `d` and `unavailable` holds
/// admitted panels only exactly when every panel of `d` that is not pruned
/// is admitted. So the answer does not turn on which workspace it is, and
/// a panel that is pruned is not asked about.
pub proof fn lemma_lt50_a_pruned_workspace_is_admitted_as_what_stays(
    l: WorkspaceModel,
    d: LayoutSpec,
    unavailable: Seq<PanelRef>,
    start: ContextKey,
    homes: Seq<AccountHome>,
    window: ProfileRef,
)
    requires
        desc_wf(d),
        pruned(l, d, unavailable, start),
    ensures
        arrangement_admitted(l.now, homes, window) <==> pruned_admitted(
            d,
            unavailable,
            homes,
            window,
        ),
{
}

/// LT-50. What `apply_layout` makes is admitted as the description and the
/// carried panel are. Every panel of the description is in it, apart from
/// a start panel that the carried panel replaced, and a start panel names
/// no account; so when every panel of what it makes is admitted, every
/// panel of the description is. And every panel of it is the description's
/// or the focused panel of `w`, carried over; so when those are admitted,
/// every panel of it is.
pub proof fn lemma_lt50_an_applied_layout_is_admitted_as_its_parts(
    w: WorkspaceModel,
    l: WorkspaceModel,
    d: LayoutSpec,
    homes: Seq<AccountHome>,
    window: ProfileRef,
)
    requires
        w.wf(),
        desc_wf(d),
        applied(w, l, d),
    ensures
        arrangement_admitted(l.now, homes, window) ==> desc_admitted(d, homes, window),
        desc_admitted(d, homes, window) && spec_admits(
            homes,
            window,
            w.now.info[w.now.focused_panel()].facts.accounts,
        ) ==> arrangement_admitted(l.now, homes, window),
{
}

/// LT-51. A workspace that was just made names what its arrangement does:
/// its histories are empty, so it holds only its profile's accounts
/// exactly when every panel of its arrangement is admitted. A workspace
/// of one start panel names no account, so it is within every profile.
pub proof fn lemma_lt51_a_fresh_workspace_is_confined_as_its_panels_are(
    w: WorkspaceModel,
    start: ContextKey,
    homes: Seq<AccountHome>,
    window: ProfileRef,
    a: AcctRef,
)
    ensures
        fresh(w, start) ==> (spec_confined(w, homes, window) <==> arrangement_admitted(
            w.now,
            homes,
            window,
        )),
        spec_confined(w, homes, window) ==> arrangement_admitted(w.now, homes, window),
        is_single(w, start) ==> !spec_names(w, a) && spec_confined(w, homes, window),
{
}

/// LT-51, by where an account is named. In a workspace within a profile,
/// the account of a panel on screen is at home there, and so is the
/// account of an entry of the closed-panel list, of an entry of the jump
/// list, and of a panel of an arrangement that undo or redo could bring
/// back: `reopen_closed`, `jump`, `undo` and `redo` make panels from those.
pub proof fn lemma_lt51_within_its_profile_by_where_an_account_is_named(
    w: WorkspaceModel,
    homes: Seq<AccountHome>,
    window: ProfileRef,
    a: AcctRef,
    q: PanelId,
    i: int,
)
    requires
        spec_confined(w, homes, window),
    ensures
        w.now.info.contains_key(q) && bound_to(w.now.info[q].facts, a) ==> spec_at_home(
            homes,
            a,
            window,
        ),
        0 <= i < w.closed.len() && bound_to(w.closed[i].facts, a) ==> spec_at_home(
            homes,
            a,
            window,
        ),
        0 <= i < w.jumps.len() && bound_to(w.jumps[i], a) ==> spec_at_home(homes, a, window),
        0 <= i < w.undo.len() && w.undo[i].info.contains_key(q) && bound_to(
            w.undo[i].info[q].facts,
            a,
        ) ==> spec_at_home(homes, a, window),
        0 <= i < w.redo.len() && w.redo[i].info.contains_key(q) && bound_to(
            w.redo[i].info[q].facts,
            a,
        ) ==> spec_at_home(homes, a, window),
{
}

/// LT-46. A closed account is named nowhere: after `close_account(a)` the
/// workspace does not name `a`, and names no account it did not name
/// before.
pub proof fn lemma_lt46_a_closed_account_is_named_nowhere(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    a: AcctRef,
)
    requires
        w.wf(),
        w2.wf(),
        close_account_contract(w, w2, a),
    ensures
        !spec_names(w2, a),
        forall|b: AcctRef| #[trigger] spec_names(w2, b) ==> spec_names(w, b),
{
    assert forall|b: AcctRef| #[trigger] spec_names(w2, b) implies spec_names(w, b) && b != a by {
        lemma_close_account_names(w, w2, a, b);
    }
}

/// What `close_account(a)` leaves names account `b` only if the workspace
/// named it before, and `b` is not `a`.
proof fn lemma_close_account_names(w: WorkspaceModel, w2: WorkspaceModel, a: AcctRef, b: AcctRef)
    requires
        w.wf(),
        w2.wf(),
        close_account_contract(w, w2, a),
        spec_names(w2, b),
    ensures
        spec_names(w, b),
        b != a,
{
    // A panel that stays has its facts, which are not bound to `a`, and a
    // panel that joins is a start panel, which names no account
    // (`close_account_post`). The undo and redo stacks are empty.
    let jumps = keep(w.jumps, facts_not_of(a));
    let at = keep(w.jumps.take(w.jump_at as int), facts_not_of(a)).len();
    if exists|i: int| 0 <= i < w2.closed.len() && bound_to((#[trigger] w2.closed[i]).facts, b) {
        let i = choose|i: int|
            0 <= i < w2.closed.len() && bound_to((#[trigger] w2.closed[i]).facts, b);
        lemma_keep_contains(w.closed, entry_not_of(a), w2.closed[i]);
    } else if exists|i: int| 0 <= i < w2.jumps.len() && bound_to(#[trigger] w2.jumps[i], b) {
        let i = choose|i: int| 0 <= i < w2.jumps.len() && bound_to(#[trigger] w2.jumps[i], b);
        lemma_keep_prefix_len(w.jumps, facts_not_of(a), w.jump_at as int);
        lemma_jumps_after_names(jumps, at as nat, w2.now, b, i);
        if exists|k: int| 0 <= k < jumps.len() && bound_to(#[trigger] jumps[k], b) {
            let k = choose|k: int| 0 <= k < jumps.len() && bound_to(#[trigger] jumps[k], b);
            lemma_keep_contains(w.jumps, facts_not_of(a), jumps[k]);
        }
    }
}

/// LT-46. Moving an account keeps a window to its profile: when the
/// registry moves account `a` to another profile, the rows `after` differ
/// from the rows `before` for `a` alone, and a window that held only its
/// profile's accounts under `before` holds only them under `after` once
/// `close_account(a)` ran in it.
pub proof fn lemma_lt46_moving_an_account_keeps_a_window_to_its_profile(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    a: AcctRef,
    before: Seq<AccountHome>,
    after: Seq<AccountHome>,
    window: ProfileRef,
)
    requires
        w.wf(),
        w2.wf(),
        close_account_contract(w, w2, a),
        spec_confined(w, before, window),
        forall|b: AcctRef|
            b != a ==> (#[trigger] spec_at_home(after, b, window) == spec_at_home(
                before,
                b,
                window,
            )),
    ensures
        spec_confined(w2, after, window),
{
    assert forall|b: AcctRef| #[trigger] spec_names(w2, b) implies spec_at_home(
        after,
        b,
        window,
    ) by {
        lemma_close_account_names(w, w2, a, b);
    }
}

/// The focused panel of a well-formed arrangement is one of its panels.
proof fn lemma_focused_panel_is_live(m: LayoutModel)
    requires
        m.wf(),
    ensures
        m.info.contains_key(m.focused_panel()),
{
    reveal(LayoutModel::tree_wf);
}

/// An entry of the jump list after an edit that left arrangement `now`
/// names an account only when an entry of the list before did, or a panel
/// of `now`.
pub(crate) proof fn lemma_jumps_after_names(
    jumps: Seq<PanelFacts>,
    at: nat,
    now: LayoutModel,
    a: AcctRef,
    i: int,
)
    requires
        now.wf(),
        at <= jumps.len(),
        0 <= i < jumps_after(jumps, at, now).len(),
        bound_to(jumps_after(jumps, at, now)[i], a),
    ensures
        (exists|k: int| 0 <= k < jumps.len() && bound_to(#[trigger] jumps[k], a))
            || arrangement_names(now, a),
{
    lemma_focused_panel_is_live(now);
}

/// An entry of the closed list after `entries` were recorded names an
/// account only when an entry before did, or one of `entries`.
proof fn lemma_closed_all_names(
    closed: Seq<ClosedPanel>,
    entries: Seq<ClosedPanel>,
    a: AcctRef,
    i: int,
)
    requires
        0 <= i < closed_all(closed, entries).len(),
        bound_to(closed_all(closed, entries)[i].facts, a),
    ensures
        (exists|k: int| 0 <= k < closed.len() && bound_to((#[trigger] closed[k]).facts, a)) || (
        exists|k: int| 0 <= k < entries.len() && bound_to((#[trigger] entries[k]).facts, a)),
    decreases entries.len(),
{
    if entries.len() > 0 {
        let rest = entries.drop_last();
        if i > 0 {
            lemma_closed_all_names(closed, rest, a, i - 1);
        }
    }
}

/// `keep` over a prefix keeps no more than over the whole sequence.
proof fn lemma_keep_prefix_len<T>(s: Seq<T>, pred: spec_fn(T) -> bool, k: int)
    requires
        0 <= k <= s.len(),
    ensures
        keep(s.take(k), pred).len() <= keep(s, pred).len(),
    decreases s.len(),
{
    if k == s.len() {
        assert(s.take(k) =~= s);
    } else {
        let t = s.drop_last();
        lemma_keep_prefix_len(t, pred, k);
        assert(t.take(k) =~= s.take(k));
    }
}

} // verus!
