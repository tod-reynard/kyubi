// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Profiles hold accounts (D37): the edits that bring a panel into a
//! window never bring an account's panel into a window of another profile
//! (LT-44 to LT-46).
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
//! [`Layout::open_within`] and [`Layout::transfer_within`] are `open` and
//! `transfer` behind that check: they refuse with
//! [`ProfileError::OtherProfile`] and change nothing when a panel they
//! would make or move is not admitted, and otherwise do exactly what `open`
//! and `transfer` do. `transfer_within` is the only public way to move a
//! panel between windows.
//!
//! The lemmas of LT-45 say what that buys over a run: an `open` or a
//! `transfer` names no account its workspace did not name before, apart
//! from those of the panels it was handed, so a workspace that holds only
//! its profile's accounts (in its panels, its closed-panel and jump lists
//! and what undo or redo could bring back) still does after an admitted
//! edit. LT-46 says the same of `close_account` once an account has moved
//! to another profile. These lemmas are stated over the contracts of
//! `open`, `transfer` and `close_account` as those functions give them, and
//! nothing else in the crate depends on them.
#[cfg(verus_only)]
use super::account::*;
#[cfg(verus_only)]
use super::edit::*;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::open::*;
#[cfg(verus_only)]
use super::ops::*;
#[cfg(verus_only)]
use super::transfer::*;
use super::transfer::{TransferItem, Transferred};
#[cfg(verus_only)]
use super::util::*;
#[cfg(verus_only)]
use super::*;
use super::{AcctRef, Dest, EditError, Layout, OpenKind, PanelAccounts, PanelFacts, PanelId};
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
/// profile's accounts: every account it names is at home there.
pub open spec fn spec_confined(
    w: WorkspaceModel,
    homes: Seq<AccountHome>,
    window: ProfileRef,
) -> bool {
    forall|a: AcctRef| #[trigger] spec_names(w, a) ==> spec_at_home(homes, a, window)
}

/// LT-45. One of the panels `item` names in arrangement `m` is bound to
/// account `a`.
pub open spec fn item_names(m: LayoutModel, item: TransferItem, a: AcctRef) -> bool {
    exists|i: int|
        0 <= i < item_panels(m, item).len() && bound_to(
            m.info[#[trigger] item_panels(m, item)[i]].facts,
            a,
        )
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

/// What `transfer(item, to, dest)` leaves in the source `s2` and the
/// destination `d2` when it succeeds, as `transfer` states it (LT-25):
/// `panels` are the old and new IDs it returns, `group` the destination's
/// group, and `lost_thread_place` its flag.
pub open spec fn transfer_contract(
    s: WorkspaceModel,
    d: WorkspaceModel,
    s2: WorkspaceModel,
    d2: WorkspaceModel,
    item: TransferItem,
    dest: Dest,
    panels: Seq<(PanelId, PanelId)>,
    group: NodeId,
    lost_thread_place: bool,
) -> bool {
    let olds = item_panels(s.now, item);
    let news = new_ids(panels);
    let facts = facts_seq(s.now, olds);
    &&& item_ok(s.now, item)
    &&& panels.len() == olds.len()
    &&& forall|i: int| 0 <= i < olds.len() ==> (#[trigger] panels[i]).0 == olds[i]
    &&& closed_set_post(
        s.now,
        s2.now,
        olds,
        item_region(s.now, item),
        s.next_panel,
        s2.next_panel,
        s.start,
    )
    &&& arrived(d.now, d2.now, facts, news, group, d.next_panel)
    &&& (item matches TransferItem::Group(g) ==> !d.now.nodes.contains_key(group) && d2.now.tabs(
        group,
    ) == news && d2.now.nodes[group].kind->active == s.now.nodes[g].kind->active)
    &&& forall|l: Link| #[trigger]
        d2.now.links.contains(l) ==> d.now.links.contains(l) || carried(
            s.now.links,
            olds,
            news,
        ).contains(l)
    &&& forall|l: Link| #[trigger]
        carried(s.now.links, olds, news).contains(l) ==> d2.now.links.contains(l)
    &&& lost_thread_place == lost_place(s.now, s2.now)
    &&& s2 == transferred(s, s2.now, s2.next_panel)
    &&& d2 == transferred(d, d2.now, d.next_panel + olds.len())
    &&& transfer_frame(s, d, s2, d2, item, dest, news, group)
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
    /// A panel the edit would make or move is bound to an account that is
    /// not at home in the window's profile (D37).
    OtherProfile,
    /// The edit itself was refused, for the reason given.
    Edit(EditError),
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

/// Whether every one of `facts` is admitted.
fn all_admitted(homes: &[AccountHome], window: ProfileRef, facts: &[PanelFacts]) -> (r: bool)
    ensures
        r == spec_all_admitted(homes@, window, facts@),
{
    let mut at: usize = 0;
    while at < facts.len()
        invariant
            forall|i: int|
                0 <= i < at ==> spec_admits(homes@, window, (#[trigger] facts@[i]).accounts),
        decreases facts.len() - at,
    {
        if !admits(homes, window, facts[at].accounts) {
            return false;
        }
        at += 1;
    }
    true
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
    /// Opens the context of `facts` from panel `from` in a window of
    /// profile `window`, as [`Layout::open`] does, unless the panel is
    /// bound to an account of another profile.
    ///
    /// LT-44: when `facts` are not admitted ([`admits`]) nothing changes
    /// and the answer is `OtherProfile`, before any other refusal.
    /// Otherwise the edit is `open(from, facts, kind)`, with its result and
    /// its refusals.
    ///
    /// # Errors
    ///
    /// `OtherProfile` when the panel is bound to an account that is not at
    /// home in `window`; `Edit` with `open`'s reason when `open` refuses.
    /// The workspace is unchanged (LT-2).
    pub fn open_within(
        &mut self,
        from: PanelId,
        facts: PanelFacts,
        kind: OpenKind,
        homes: &[AccountHome],
        window: ProfileRef,
    ) -> (r: Result<PanelId, ProfileError>)
        ensures
            match r {
                Ok(p) => spec_admits(homes@, window, facts.accounts) && open_contract(
                    old(self)@,
                    final(self)@,
                    from,
                    facts,
                    kind,
                    p,
                ),
                Err(ProfileError::OtherProfile) => {
                    &&& !spec_admits(homes@, window, facts.accounts)
                    &&& final(self)@ == old(self)@
                },
                Err(ProfileError::Edit(e)) => {
                    &&& spec_admits(homes@, window, facts.accounts)
                    &&& final(self)@ == old(self)@
                    &&& open_err(old(self)@.now, from, facts, kind, old(self)@.next_panel, e)
                },
            },
    {
        if !admits(homes, window, facts.accounts) {
            return Err(ProfileError::OtherProfile);
        }
        match self.open(from, facts, kind) {
            Ok(p) => Ok(p),
            Err(e) => Err(ProfileError::Edit(e)),
        }
    }

    /// Moves a panel or a whole tab group to the workspace `to` of a window
    /// of profile `window`, as `transfer` does (LT-25), unless a panel it
    /// would move is bound to an account of another profile. It is the one
    /// public edit that moves a panel between windows.
    ///
    /// LT-44: when the item can leave and one of its panels is not
    /// admitted in `window` ([`admits`]), nothing changes in either
    /// workspace and the answer is `OtherProfile`. So on success every
    /// panel that arrived is bound to no account, to all of them, or to an
    /// account at home in the destination's profile. Otherwise the edit is
    /// the transfer of LT-25, with its result and its refusals.
    ///
    /// # Errors
    ///
    /// `Edit` with `Stale`, `NotTabGroup` or `StartPanel` when the item
    /// cannot leave; then `OtherProfile`; then `Edit` with the transfer's
    /// other reasons, in its order. Both workspaces are unchanged (LT-2).
    pub fn transfer_within(
        &mut self,
        item: TransferItem,
        to: &mut Layout,
        dest: Dest,
        homes: &[AccountHome],
        window: ProfileRef,
    ) -> (r: Result<Transferred, ProfileError>)
        ensures
            match r {
                Ok(t) => {
                    &&& spec_all_admitted(
                        homes@,
                        window,
                        facts_seq(old(self)@.now, item_panels(old(self)@.now, item)),
                    )
                    &&& transfer_contract(
                        old(self)@,
                        old(to)@,
                        final(self)@,
                        final(to)@,
                        item,
                        dest,
                        t.panels@,
                        t.group,
                        t.lost_thread_place,
                    )
                },
                Err(ProfileError::OtherProfile) => {
                    &&& final(self)@ == old(self)@
                    &&& final(to)@ == old(to)@
                    &&& item_refusal(old(self)@.now, item) is None
                    &&& !spec_all_admitted(
                        homes@,
                        window,
                        facts_seq(old(self)@.now, item_panels(old(self)@.now, item)),
                    )
                },
                Err(ProfileError::Edit(e)) => {
                    &&& final(self)@ == old(self)@
                    &&& final(to)@ == old(to)@
                    &&& transfer_err(
                        old(self)@.now,
                        old(self)@.next_panel,
                        old(to)@.now,
                        old(to)@.next_panel,
                        item,
                        dest,
                        e,
                    )
                    &&& item_refusal(old(self)@.now, item) is None ==> spec_all_admitted(
                        homes@,
                        window,
                        facts_seq(old(self)@.now, item_panels(old(self)@.now, item)),
                    )
                },
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        // When the item cannot leave, `transfer` says why.
        let admitted = match self.arena.item_victims(item) {
            Ok((victims, _active)) => {
                let facts = self.arena.facts_of(&victims);
                proof {
                    assert(facts@ =~= facts_seq(self@.now, item_panels(self@.now, item)));
                }
                all_admitted(homes, window, facts.as_slice())
            },
            Err(_) => true,
        };
        if !admitted {
            return Err(ProfileError::OtherProfile);
        }
        match self.transfer(item, to, dest) {
            Ok(t) => Ok(t),
            Err(e) => Err(ProfileError::Edit(e)),
        }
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

/// LT-45. A transfer names no new account. The source names nothing it did
/// not name before. The destination names only what it named before and
/// the accounts the moved panels are bound to.
pub proof fn lemma_lt45_a_transfer_names_no_new_account(
    s: WorkspaceModel,
    d: WorkspaceModel,
    s2: WorkspaceModel,
    d2: WorkspaceModel,
    item: TransferItem,
    dest: Dest,
    panels: Seq<(PanelId, PanelId)>,
    group: NodeId,
    lost_thread_place: bool,
)
    requires
        s.wf(),
        d.wf(),
        s2.wf(),
        d2.wf(),
        transfer_contract(s, d, s2, d2, item, dest, panels, group, lost_thread_place),
    ensures
        forall|a: AcctRef| #[trigger] spec_names(s2, a) ==> spec_names(s, a),
        forall|a: AcctRef| #[trigger]
            spec_names(d2, a) ==> spec_names(d, a) || item_names(s.now, item, a),
{
    // A panel of the source is one it had, with its facts, or a start
    // panel, which names no account (`closed_set_post`). A panel of the
    // destination is one it had, or a moved one with the facts it had in
    // the source (`arrived`). Neither keeps an undo or redo stack.
    assert forall|a: AcctRef| #[trigger] spec_names(s2, a) implies spec_names(s, a) by {
        if exists|i: int| 0 <= i < s2.jumps.len() && bound_to(#[trigger] s2.jumps[i], a) {
            let i = choose|i: int| 0 <= i < s2.jumps.len() && bound_to(#[trigger] s2.jumps[i], a);
            lemma_jumps_after_names(s.jumps, s.jump_at, s2.now, a, i);
        }
    }
    assert forall|a: AcctRef| #[trigger] spec_names(d2, a) implies spec_names(d, a) || item_names(
        s.now,
        item,
        a,
    ) by {
        if exists|i: int| 0 <= i < d2.jumps.len() && bound_to(#[trigger] d2.jumps[i], a) {
            let i = choose|i: int| 0 <= i < d2.jumps.len() && bound_to(#[trigger] d2.jumps[i], a);
            lemma_jumps_after_names(d.jumps, d.jump_at, d2.now, a, i);
        }
    }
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

/// LT-45. Both windows stay within their profiles through an admitted
/// transfer: the destination, when every moved panel is admitted there,
/// and the source, whatever its profile is.
pub proof fn lemma_lt45_a_transfer_keeps_both_windows_to_their_profiles(
    s: WorkspaceModel,
    d: WorkspaceModel,
    s2: WorkspaceModel,
    d2: WorkspaceModel,
    item: TransferItem,
    dest: Dest,
    panels: Seq<(PanelId, PanelId)>,
    group: NodeId,
    lost_thread_place: bool,
    homes: Seq<AccountHome>,
    window: ProfileRef,
    source_window: ProfileRef,
)
    requires
        s.wf(),
        d.wf(),
        s2.wf(),
        d2.wf(),
        transfer_contract(s, d, s2, d2, item, dest, panels, group, lost_thread_place),
        spec_all_admitted(homes, window, facts_seq(s.now, item_panels(s.now, item))),
    ensures
        spec_confined(d, homes, window) ==> spec_confined(d2, homes, window),
        spec_confined(s, homes, source_window) ==> spec_confined(s2, homes, source_window),
{
    lemma_lt45_a_transfer_names_no_new_account(
        s,
        d,
        s2,
        d2,
        item,
        dest,
        panels,
        group,
        lost_thread_place,
    );
    if spec_confined(d, homes, window) {
        assert forall|a: AcctRef| #[trigger] spec_names(d2, a) implies spec_at_home(
            homes,
            a,
            window,
        ) by {
            if !spec_names(d, a) {
                let olds = item_panels(s.now, item);
                let i = choose|i: int|
                    0 <= i < olds.len() && bound_to(s.now.info[#[trigger] olds[i]].facts, a);
                assert(facts_seq(s.now, olds)[i] == s.now.info[olds[i]].facts);
            }
        }
    }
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
