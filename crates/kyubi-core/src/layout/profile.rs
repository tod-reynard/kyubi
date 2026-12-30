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
//! [`Layout::split_within`], [`Layout::replace_context_within`],
//! [`Layout::open_thread_tab_within`] and [`Layout::open_in_place_within`])
//! are `open`, `insert`, `split`, `replace_context`, `open_thread_tab` and
//! `open_in_place` behind that check, read against
//! the workspace's own profile: they refuse with
//! [`ProfileError::OtherProfile`] and change nothing when the panel they
//! would make is not admitted, and otherwise do exactly what the edit does
//! (LT-49). The checked loaders ([`Layout::from_nested_within`],
//! [`Layout::prune_within`], [`Layout::apply_layout_within`] and
//! [`Layout::restore_session_within`]) are the loaders followed by the
//! drops of what they made: since D110 (2026-12-18) each panel whose
//! account is not at home, and each panel the shell names as one it cannot
//! show, is dropped as `close` closes a panel, and the rest loads
//! (LT-50). Until then a loader gave no workspace when it made one panel
//! of another profile.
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
//! shell"). The lemmas of LT-50 since D110 say what a load that drops
//! keeps.
#[cfg(verus_only)]
use super::account::*;
use super::arena::{Arena, panel_ref};
#[cfg(verus_only)]
use super::desc::*;
#[cfg(verus_only)]
use super::drops::*;
#[cfg(verus_only)]
use super::edit::*;
#[cfg(verus_only)]
use super::geometry::is_reading_order;
#[cfg(verus_only)]
use super::history::*;
#[cfg(verus_only)]
use super::in_place::*;
#[cfg(verus_only)]
use super::load::*;
#[cfg(verus_only)]
use super::local::first_in_reading;
#[cfg(verus_only)]
use super::model::*;
#[cfg(verus_only)]
use super::moves::*;
#[cfg(verus_only)]
use super::open::*;
#[cfg(verus_only)]
use super::ops::*;
#[cfg(verus_only)]
use super::repair::lemma_frame;
#[cfg(verus_only)]
use super::repair::marks_stay;
#[cfg(verus_only)]
use super::restore::*;
use super::restore::{fresh_layout, merge, region_checks};
#[cfg(verus_only)]
use super::shape::links_survive;
#[cfg(verus_only)]
use super::side::*;
#[cfg(verus_only)]
use super::tiling::{lemma_lt21_first_in_reading_is_unique, lemma_lt21_reading_order_is_unique};
#[cfg(verus_only)]
use super::trace::{CloseTrace, drops_in_order};
#[cfg(verus_only)]
use super::tree::*;
#[cfg(verus_only)]
use super::util::*;
#[cfg(verus_only)]
use super::*;
use super::{
    AcctRef, Axis, ContextKey, Dropped, EditError, Layout, LayoutDesc, LoadError, NodeId, OpenKind,
    PanelAccounts, PanelFacts, PanelId, PanelRef, Region, SessionCase, SessionReport, Side,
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

/// LT-50 (D110): a load drops panel `q` of the arrangement `m` it made:
/// `q` is not a start panel, and its account is not at home in `window`,
/// or the shell named it as one it cannot show (`named`).
pub open spec fn load_drops(
    m: LayoutModel,
    homes: Seq<AccountHome>,
    window: ProfileRef,
    named: spec_fn(PanelId) -> bool,
    q: PanelId,
) -> bool {
    &&& m.info.contains_key(q)
    &&& m.info[q].facts.role !is Start
    &&& (!spec_admits(homes, window, m.info[q].facts.accounts) || named(q))
}

/// LT-50: `victims` are the panels a load drops from `m`, each once,
/// lowest `PanelId` first.
pub open spec fn drop_list(
    m: LayoutModel,
    homes: Seq<AccountHome>,
    window: ProfileRef,
    named: spec_fn(PanelId) -> bool,
    victims: Seq<PanelId>,
) -> bool {
    &&& forall|q: PanelId|
        #![trigger victims.contains(q)]
        #![trigger m.info.contains_key(q)]
        victims.contains(q) <==> load_drops(m, homes, window, named, q)
    &&& forall|i: int, j: int|
        0 <= i < j < victims.len() ==> (#[trigger] victims[i]).spec_raw() < (
        #[trigger] victims[j]).spec_raw()
}

/// LT-50: how many of `victims` are bound to an account that is not at
/// home in `window`.
pub open spec fn other_profile_count(
    m: LayoutModel,
    homes: Seq<AccountHome>,
    window: ProfileRef,
    victims: Seq<PanelId>,
) -> nat {
    victims.filter(|q: PanelId| !spec_admits(homes, window, m.info[q].facts.accounts)).len()
}

/// LT-50: a load drops every panel of the centre of `m`, so a start panel
/// takes the place of the last (D29). A centre that holds a start panel
/// keeps it.
pub open spec fn drops_the_centre(
    m: LayoutModel,
    homes: Seq<AccountHome>,
    window: ProfileRef,
    named: spec_fn(PanelId) -> bool,
) -> bool {
    forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && m.panel_region(q) is Centre ==> load_drops(
            m,
            homes,
            window,
            named,
            q,
        )
}

/// LT-50 (D110), LT-12, WF-15: the visibility dock `r` has after a load
/// took the arrangement `m` to `m2` by dropping panels: hidden when the
/// drops emptied it, shown when it was hidden and focus fell into it, and
/// otherwise as it was loaded. The second case never arises: since
/// 2026-12-23 focus leaves an emptied dock for no hidden one (LT-4, B274),
/// so a load shows no dock that was saved hidden
/// (`lemma_lt50_a_load_shows_no_dock`).
pub open spec fn visibility_after_drops(m: LayoutModel, m2: LayoutModel, r: Region) -> Visibility {
    if m.roots.contains_key(r) && !m2.roots.contains_key(r) {
        Visibility::Hidden
    } else if m2.nodes[m2.focus].region == r && m.dock_visibility[r] is Hidden {
        Visibility::Shown
    } else {
        m.dock_visibility[r]
    }
}

/// LT-50 (D110), LT-12: what a load shows when the drops took its
/// arrangement `m` to `m2` by `close`'s rules: `m2`, with each dock's
/// visibility as [`visibility_after_drops`] gives it and no zoom.
pub open spec fn after_drops(m: LayoutModel, m2: LayoutModel) -> LayoutModel {
    LayoutModel {
        dock_visibility: IMap::new(
            |r: Region| r !is Centre,
            |r: Region| visibility_after_drops(m, m2, r),
        ),
        zoomed: None,
        ..m2
    }
}

/// LT-50 (D110): what a checked loader gives, `l2`, when the loader it
/// checks gave `l`. The panels a load drops ([`load_drops`]) leave, lowest
/// `PanelId` first, as `close` closes a panel ([`drops_in_order`]): a
/// group left empty is removed and its weight goes to its sibling, a dock
/// left empty has no tree and is hidden, the centre's last panel is
/// replaced by a start panel, the links that named a dropped panel or a
/// removed group are repaired, a mark that named a dropped panel is
/// cleared, and focus and the focus history leave a removed group as LT-4
/// says. Then each dock's visibility is set as [`after_drops`] says and
/// there is no zoom (LT-12). Nothing is recorded in the closed-panel list
/// or anywhere else: the histories stay empty. `dropped` counts the panels
/// that left, and among them those whose account is not at home.
pub open spec fn dropped_on_load(
    l: WorkspaceModel,
    l2: WorkspaceModel,
    homes: Seq<AccountHome>,
    window: ProfileRef,
    named: spec_fn(PanelId) -> bool,
    dropped: Dropped,
) -> bool {
    &&& exists|t: CloseTrace, victims: Seq<PanelId>, m2: LayoutModel|
        #![trigger drops_in_order(t, l.now, m2, victims, l.next_panel, l2.next_panel, l.start)]
        {
            &&& drop_list(l.now, homes, window, named, victims)
            &&& drops_in_order(t, l.now, m2, victims, l.next_panel, l2.next_panel, l.start)
            &&& l2.now == after_drops(l.now, m2)
            &&& dropped.panels == victims.len()
            &&& dropped.other_profile == other_profile_count(l.now, homes, window, victims)
        }
    &&& fresh(l2, l.start)
    &&& l2.profile == l.profile
}

/// LT-50: the panels of the arrangement loaded from description `d` that
/// the entries of `unavailable` name. An entry that names no panel of `d`
/// names nothing.
pub open spec fn named_in(d: LayoutSpec, unavailable: Seq<PanelRef>) -> spec_fn(PanelId) -> bool {
    |q: PanelId|
        exists|i: int|
            0 <= i < unavailable.len() && panel_ref_ok(d, #[trigger] unavailable[i]) && panel_of(
                d,
                unavailable[i],
            ) == q
}

/// No panel, as a predicate: `prune_within` names none beyond `prune`'s.
pub open spec fn named_none() -> spec_fn(PanelId) -> bool {
    |q: PanelId| false
}

/// LT-50: the description `restore_session` loaded in `case`: the session,
/// a merge of it with the fallback, or the fallback. Its tables number the
/// restored workspace's panels. A start panel alone has none.
pub open spec fn restored_desc(d: LayoutSpec, f: LayoutSpec, case: SessionCase) -> LayoutSpec {
    match case {
        SessionCase::AsWritten => d,
        SessionCase::Merged => merged(d, f, passing(d, f), false),
        SessionCase::Plain => merged(d, f, passing(d, f), true),
        _ => f,
    }
}

/// LT-50: region `r` of the restored workspace was loaded from the session
/// `d` in `case`, with the session's panel table.
pub open spec fn session_region(
    d: LayoutSpec,
    f: LayoutSpec,
    case: SessionCase,
    r: Region,
) -> bool {
    match case {
        SessionCase::AsWritten => true,
        SessionCase::Merged => kept(passing(d, f), r),
        SessionCase::Plain => kept(passing(d, f), r),
        _ => false,
    }
}

/// LT-50: the panels of the workspace `restore_session` gave in `case`
/// that the entries of `unavailable`, which name panels of the session
/// `d`, name. An entry names a panel only in a region loaded from the
/// session; an entry in a region the fallback replaced, or one that names
/// no panel of the session, names nothing.
pub open spec fn session_named(
    d: LayoutSpec,
    f: LayoutSpec,
    case: SessionCase,
    unavailable: Seq<PanelRef>,
) -> spec_fn(PanelId) -> bool {
    |q: PanelId|
        exists|i: int|
            0 <= i < unavailable.len() && panel_ref_ok(d, #[trigger] unavailable[i])
                && session_region(d, f, case, unavailable[i].region) && panel_of(
                restored_desc(d, f, case),
                unavailable[i],
            ) == q
}

/// LT-50: applying `d` to workspace `w` needs a start panel that the panel
/// counter cannot give: the workspace `apply_layout` makes has its counter
/// spent, and the load drops every panel of its centre.
pub open spec fn apply_spent(
    w: WorkspaceModel,
    d: LayoutSpec,
    homes: Seq<AccountHome>,
    named: spec_fn(PanelId) -> bool,
) -> bool {
    exists|l0: WorkspaceModel| #[trigger]
        applied(w, l0, d) && l0.next_panel >= u64::MAX && drops_the_centre(
            l0.now,
            homes,
            w.profile,
            named,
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

/// What `open_in_place(panel, facts)` leaves when it succeeds and returns
/// `n`, as `open_in_place` states it (LT-57).
pub open spec fn open_in_place_contract(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    panel: PanelId,
    facts: PanelFacts,
    n: PanelId,
) -> bool {
    &&& w.now.info.contains_key(panel)
    &&& opens_in_place(w.now, panel)
    &&& open_in_place_post(w.now, w2.now, panel, n, facts, w.next_panel)
    &&& w2 == pushed(w, w2.now, 1, Seq::empty())
}

/// What `open_thread_tab(from, facts, replaces)` leaves when it succeeds
/// and returns `p`, as `open_thread_tab` states it (LT-43).
pub open spec fn thread_tab_contract(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    from: PanelId,
    facts: PanelFacts,
    replaces: bool,
    p: PanelId,
) -> bool {
    let m = w.now;
    &&& m.info.contains_key(from)
    &&& thread_tab_post(m, w2.now, from, facts, replaces, p, w.next_panel)
    &&& w2 == (if found(m, facts.context) is None {
        pushed(w, w2.now, 1, entry_seq(thread_tab_closes(m, from, facts, replaces)))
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
        if !admits(homes, self.profile, facts.accounts) {
            return Err(ProfileError::OtherProfile);
        }
        match self.insert(facts, group, index) {
            Ok(p) => Ok(p),
            Err(e) => Err(ProfileError::Edit(e)),
        }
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
        if !admits(homes, self.profile, facts.accounts) {
            return Err(ProfileError::OtherProfile);
        }
        match self.split(group, axis, side, facts) {
            Ok(p) => Ok(p),
            Err(e) => Err(ProfileError::Edit(e)),
        }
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
        if !admits(homes, self.profile, facts.accounts) {
            return Err(ProfileError::OtherProfile);
        }
        match self.replace_context(panel, facts) {
            Ok(p) => Ok(p),
            Err(e) => Err(ProfileError::Edit(e)),
        }
    }

    /// Opens the thread with `facts` from timeline `from` as a tab of the
    /// timeline's own group, as [`Layout::open_thread_tab`] does, unless
    /// the panel is bound to an account of another profile than the
    /// workspace's own.
    ///
    /// LT-49: when `facts` are not admitted in the workspace's profile
    /// ([`admits`]) nothing changes and the answer is `OtherProfile`,
    /// before any other refusal, and also when the context is open already.
    /// Otherwise the edit is `open_thread_tab(from, facts, replaces)`, with
    /// its result and its refusals.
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
        replaces: bool,
        homes: &[AccountHome],
    ) -> (r: Result<PanelId, ProfileError>)
        ensures
            match r {
                Ok(p) => spec_admits(homes@, old(self)@.profile, facts.accounts)
                    && thread_tab_contract(old(self)@, final(self)@, from, facts, replaces, p),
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
        if !admits(homes, self.profile, facts.accounts) {
            return Err(ProfileError::OtherProfile);
        }
        match self.open_thread_tab(from, facts, replaces) {
            Ok(p) => Ok(p),
            Err(e) => Err(ProfileError::Edit(e)),
        }
    }

    /// Opens a panel with `facts` in `panel`'s place, as
    /// [`Layout::open_in_place`] does, unless the new panel is bound to an
    /// account of another profile than the workspace's own.
    ///
    /// LT-49, LT-57: when `facts` are not admitted in the workspace's
    /// profile ([`admits`]) nothing changes and the answer is
    /// `OtherProfile`, before any other refusal. Otherwise the edit is
    /// `open_in_place(panel, facts)`, with its result and its refusals.
    ///
    /// # Errors
    ///
    /// `OtherProfile` when the new panel is bound to an account that is
    /// not at home in the workspace's profile; `Edit` with
    /// `open_in_place`'s reason when it refuses. The workspace is unchanged
    /// (LT-2).
    pub fn open_in_place_within(
        &mut self,
        panel: PanelId,
        facts: PanelFacts,
        homes: &[AccountHome],
    ) -> (r: Result<PanelId, ProfileError>)
        ensures
            match r {
                Ok(n) => spec_admits(homes@, old(self)@.profile, facts.accounts)
                    && open_in_place_contract(old(self)@, final(self)@, panel, facts, n),
                Err(ProfileError::OtherProfile) => {
                    &&& !spec_admits(homes@, old(self)@.profile, facts.accounts)
                    &&& final(self)@ == old(self)@
                },
                Err(ProfileError::Edit(e)) => {
                    &&& spec_admits(homes@, old(self)@.profile, facts.accounts)
                    &&& final(self)@ == old(self)@
                    &&& open_in_place_err(old(self)@.now, panel, facts, old(self)@.next_panel, e)
                },
            },
            is_other_profile(r) <==> !spec_admits(homes@, old(self)@.profile, facts.accounts),
            final(self)@.profile == old(self)@.profile,
    {
        if !admits(homes, self.profile, facts.accounts) {
            return Err(ProfileError::OtherProfile);
        }
        match self.open_in_place(panel, facts) {
            Ok(n) => Ok(n),
            Err(e) => Err(ProfileError::Edit(e)),
        }
    }

    /// The workspace a description means, of profile `profile`, as
    /// [`Layout::from_nested`] makes it, without the panels it cannot hold.
    ///
    /// LT-50 (D110): the loader's own refusals come first, and are the
    /// only ones. The workspace `from_nested` makes then loses each panel
    /// whose account is not at home in `profile` ([`admits`]) and each
    /// panel an entry of `unavailable` names, as `close` closes a panel,
    /// lowest `PanelId` first (`dropped_on_load`); a start panel is never
    /// dropped. The rest loads, and what is given holds only accounts at
    /// home in `profile`. [`Dropped`] counts what went.
    ///
    /// # Errors
    ///
    /// `from_nested`'s reason when the description does not load. A panel
    /// of another profile never refuses the description.
    pub fn from_nested_within(
        d: &LayoutDesc,
        start: ContextKey,
        profile: ProfileRef,
        homes: &[AccountHome],
        unavailable: &[PanelRef],
    ) -> (r: Result<(Layout, Dropped), LoadError>)
        ensures
            r is Ok <==> desc_wf(d@),
            r matches Err(e) ==> (e is BadIndex <==> !refs_ok(d@)) && e !is Exhausted,
            r matches Ok((l, dropped)) ==> exists|l0: WorkspaceModel| #[trigger]
                loaded(l0, d@, start) && l0.profile == profile && dropped_on_load(
                    l0,
                    l@,
                    homes@,
                    profile,
                    named_in(d@, unavailable@),
                    dropped,
                ),
            // LT-51. What it gives holds only its profile's accounts.
            r matches Ok((l, dropped)) ==> l@.profile == profile && arrangement_admitted(
                l@.now,
                homes@,
                profile,
            ) && spec_confined(l@, homes@, profile),
            // LT-50, over the description's own entries: no panel that
            // `unavailable` names is there, and a description whose every
            // panel is admitted loses nothing when nothing is named.
            r matches Ok((l, dropped)) ==> forall|i: int|
                0 <= i < unavailable@.len() && panel_ref_ok(d@, #[trigger] unavailable@[i])
                    && entry_facts(d@, unavailable@[i]).role !is Start
                    ==> !l@.now.info.contains_key(panel_of(d@, unavailable@[i])),
            r matches Ok((l, dropped)) ==> (desc_admitted(d@, homes@, profile) && unavailable@.len()
                == 0 ==> loaded(l@, d@, start) && dropped == (Dropped {
                panels: 0,
                other_profile: 0,
            })),
    {
        let (arena, next) = match Arena::load(d) {
            Err(e) => {
                return Err(e);
            },
            Ok(x) => x,
        };
        let ghost m = arena@;
        proof {
            arena.lemma_dock_domains();
            lemma_loaded_unzoomed(m, d@);
        }
        let l0 = fresh_layout(arena, next, start, profile);
        let named = named_list(d, (true, true, true, true), unavailable);
        proof {
            use_type_invariant(&l0);
            lemma_named_all(d@, unavailable@);
        }
        match l0.drop_on_load(homes, &named, Ghost(named_in(d@, unavailable@))) {
            Err(()) => {
                proof {
                    assert(false);
                }
                Err(LoadError::Exhausted)
            },
            Ok((l, dropped)) => {
                proof {
                    lemma_loaded_now_info(m, d@);
                    assert(loaded(l0@, d@, start));
                    lemma_drops_keep(l0@, l@, homes@, profile, named_in(d@, unavailable@), dropped);
                    lemma_named_gone(
                        l0@,
                        l@,
                        d@,
                        homes@,
                        profile,
                        named_in(d@, unavailable@),
                        unavailable@,
                        dropped,
                    );
                    if desc_admitted(d@, homes@, profile) && unavailable@.len() == 0 {
                        lemma_described_admitted(d@, m, homes@, profile);
                        assert forall|q: PanelId|
                            !(#[trigger] load_drops(
                                m,
                                homes@,
                                profile,
                                named_in(d@, unavailable@),
                                q,
                            )) by {
                            if m.info.contains_key(q) {
                                assert(spec_admits(homes@, profile, m.info[q].facts.accounts));
                            }
                        }
                        lemma_after_no_drops(m);
                        assert(loaded(l@, d@, start));
                    }
                }
                Ok((l, dropped))
            },
        }
    }

    /// The workspace a preset means without the panels whose view is
    /// unavailable, of profile `profile`, as [`Layout::prune`] makes it,
    /// without the panels of accounts not at home in `profile`.
    ///
    /// LT-50 (D110): `prune`'s own refusals come first, and are the only
    /// ones. The workspace `prune` makes then loses each panel whose
    /// account is not at home in `profile` ([`admits`]), as `close` closes
    /// a panel, lowest `PanelId` first (`dropped_on_load`); the panels
    /// `unavailable` names went already, by `prune`'s own rule. The rest
    /// loads, and what is given holds only accounts at home in `profile`.
    ///
    /// # Errors
    ///
    /// `prune`'s reason when `prune` refuses. A panel of another profile
    /// never refuses the preset.
    pub fn prune_within(
        d: &LayoutDesc,
        unavailable: &Vec<PanelRef>,
        start: ContextKey,
        profile: ProfileRef,
        homes: &[AccountHome],
    ) -> (r: Result<(Layout, Dropped), LoadError>)
        ensures
            r is Ok <==> desc_wf(d@),
            r matches Err(e) ==> (e is BadIndex <==> !refs_ok(d@)) && e !is Exhausted,
            r matches Ok((l, dropped)) ==> exists|l0: WorkspaceModel| #[trigger]
                pruned(l0, d@, unavailable@, start) && l0.profile == profile && dropped_on_load(
                    l0,
                    l@,
                    homes@,
                    profile,
                    named_none(),
                    dropped,
                ),
            // LT-51.
            r matches Ok((l, dropped)) ==> l@.profile == profile && arrangement_admitted(
                l@.now,
                homes@,
                profile,
            ) && spec_confined(l@, homes@, profile),
            // LT-50, over the description's own tables: every panel it
            // drops is of another profile, and a preset whose every panel
            // that stays is admitted loses nothing more than `prune` takes.
            r matches Ok((l, dropped)) ==> dropped.other_profile == dropped.panels,
            r matches Ok((l, dropped)) ==> (pruned_admitted(d@, unavailable@, homes@, profile) ==> (
            pruned(l@, d@, unavailable@, start) && dropped == (Dropped {
                panels: 0,
                other_profile: 0,
            }))),
    {
        let (arena, next) = match Layout::prune_parts(d, unavailable, start) {
            Err(e) => {
                return Err(e);
            },
            Ok(x) => x,
        };
        let ghost m = arena@;
        proof {
            arena.lemma_dock_domains();
        }
        let l0 = fresh_layout(arena, next, start, profile);
        let named: Vec<PanelId> = Vec::new();
        proof {
            use_type_invariant(&l0);
        }
        match l0.drop_on_load(homes, &named, Ghost(named_none())) {
            Err(()) => {
                proof {
                    let s = choose|s: PanelId| #[trigger]
                        m.info.contains_key(s) && m.info[s].facts.role is Start && m.panel_region(
                            s,
                        ) is Centre;
                    assert(!load_drops(m, homes@, profile, named_none(), s));
                    assert(false);
                }
                Err(LoadError::Exhausted)
            },
            Ok((l, dropped)) => {
                proof {
                    lemma_drops_keep(l0@, l@, homes@, profile, named_none(), dropped);
                    let base = choose|base: LayoutModel| #[trigger]
                        loaded_now(base, d@) && prune_post(
                            base,
                            m,
                            d@,
                            unavailable@,
                            panel_count(d@) as nat,
                            next as nat,
                            start,
                        ) && pruned_in_steps(
                            base,
                            m,
                            d@,
                            unavailable@,
                            panel_count(d@) as nat,
                            next as nat,
                            start,
                        );
                    assert(pruned(l0@, d@, unavailable@, start));
                    if pruned_admitted(d@, unavailable@, homes@, profile) {
                        lemma_lt50_a_pruned_workspace_is_admitted_as_what_stays(
                            l0@,
                            d@,
                            unavailable@,
                            start,
                            homes@,
                            profile,
                        );
                        assert forall|q: PanelId|
                            !(#[trigger] load_drops(m, homes@, profile, named_none(), q)) by {
                            if m.info.contains_key(q) {
                                assert(spec_admits(homes@, profile, m.info[q].facts.accounts));
                            }
                        }
                        lemma_after_no_drops(m);
                        assert(l@.now == m);
                        assert(loaded_now(base, d@) && prune_post(
                            base,
                            l@.now,
                            d@,
                            unavailable@,
                            panel_count(d@) as nat,
                            l@.next_panel,
                            start,
                        ) && pruned_in_steps(
                            base,
                            l@.now,
                            d@,
                            unavailable@,
                            panel_count(d@) as nat,
                            l@.next_panel,
                            start,
                        ));
                        assert(pruned(l@, d@, unavailable@, start));
                    }
                }
                Ok((l, dropped))
            },
        }
    }

    /// The workspace that replaces this one when layout `d` is applied, as
    /// [`Layout::apply_layout`] makes it, without the panels it cannot
    /// hold. The new workspace has this one's profile. This workspace is
    /// not changed.
    ///
    /// LT-50 (D110): the loader's own refusals come first. The workspace
    /// `apply_layout` makes then loses each panel whose account is not at
    /// home in this workspace's profile ([`admits`]), the focused panel it
    /// carried over among them, and each panel of the description that an
    /// entry of `unavailable` names, as `close` closes a panel, lowest
    /// `PanelId` first (`dropped_on_load`). The rest loads.
    ///
    /// # Errors
    ///
    /// `apply_layout`'s reason when the description does not load;
    /// `Exhausted` when every panel of the new centre is dropped and the
    /// panel counter cannot give the start panel that takes their place,
    /// which needs a description of `u64::MAX - 1` panels.
    pub fn apply_layout_within(
        &self,
        d: &LayoutDesc,
        homes: &[AccountHome],
        unavailable: &[PanelRef],
    ) -> (r: Result<(Layout, Dropped), LoadError>)
        ensures
            r is Ok <==> desc_wf(d@) && !apply_spent(self@, d@, homes@, named_in(d@, unavailable@)),
            r matches Err(e) ==> (e is BadIndex <==> !refs_ok(d@)) && (e is NotWellFormed
                ==> !desc_wf(d@)) && (e is Exhausted ==> desc_wf(d@)),
            r matches Ok((l, dropped)) ==> exists|l0: WorkspaceModel| #[trigger]
                applied(self@, l0, d@) && l0.profile == self@.profile && dropped_on_load(
                    l0,
                    l@,
                    homes@,
                    self@.profile,
                    named_in(d@, unavailable@),
                    dropped,
                ),
            // LT-51.
            r matches Ok((l, dropped)) ==> l@.profile == self@.profile && arrangement_admitted(
                l@.now,
                homes@,
                self@.profile,
            ) && spec_confined(l@, homes@, self@.profile),
            // LT-50, over the description's own entries: no panel that
            // `unavailable` names is there, and for a workspace that holds
            // only its profile's accounts a description whose every panel
            // is admitted loses nothing when nothing is named.
            r matches Ok((l, dropped)) ==> forall|i: int|
                0 <= i < unavailable@.len() && panel_ref_ok(d@, #[trigger] unavailable@[i])
                    && entry_facts(d@, unavailable@[i]).role !is Start
                    ==> !l@.now.info.contains_key(panel_of(d@, unavailable@[i])),
            r matches Ok((l, dropped)) ==> (spec_confined(self@, homes@, self@.profile)
                && desc_admitted(d@, homes@, self@.profile) && unavailable@.len() == 0 ==> applied(
                self@,
                l@,
                d@,
            ) && dropped == (Dropped { panels: 0, other_profile: 0 })),
    {
        proof {
            use_type_invariant(self);
        }
        let l0 = match self.apply_layout(d) {
            Err(e) => {
                return Err(e);
            },
            Ok(l) => l,
        };
        proof {
            use_type_invariant(&l0);
            l0.arena.lemma_dock_domains();
            lemma_named_all(d@, unavailable@);
        }
        let named = named_list(d, (true, true, true, true), unavailable);
        match l0.drop_on_load(homes, &named, Ghost(named_in(d@, unavailable@))) {
            Err(()) => {
                proof {
                    assert(applied(self@, l0@, d@));
                    assert(apply_spent(self@, d@, homes@, named_in(d@, unavailable@)));
                }
                Err(LoadError::Exhausted)
            },
            Ok((l, dropped)) => {
                proof {
                    let named_s = named_in(d@, unavailable@);
                    assert(applied(self@, l0@, d@));
                    lemma_drops_keep(l0@, l@, homes@, self@.profile, named_s, dropped);
                    assert(l@.next_panel <= u64::MAX);
                    if apply_spent(self@, d@, homes@, named_s) {
                        let l1 = choose|l1: WorkspaceModel| #[trigger]
                            applied(self@, l1, d@) && l1.next_panel >= u64::MAX && drops_the_centre(
                                l1.now,
                                homes@,
                                self@.profile,
                                named_s,
                            );
                        lemma_named_in_described(d@, unavailable@);
                        lemma_applied_centre(self@, l0@, l1, d@, homes@, self@.profile, named_s);
                        assert(false);
                    }
                    lemma_applied_keeps(self@, l0@, d@);
                    lemma_named_gone(
                        l0@,
                        l@,
                        d@,
                        homes@,
                        self@.profile,
                        named_s,
                        unavailable@,
                        dropped,
                    );
                    if spec_confined(self@, homes@, self@.profile) && desc_admitted(
                        d@,
                        homes@,
                        self@.profile,
                    ) && unavailable@.len() == 0 {
                        let w = self@.now;
                        w.lemma_node(w.focus);
                        w.lemma_tab(w.focus, w.nodes[w.focus].kind->active as int);
                        let f = w.info[w.focused_panel()].facts;
                        if let PanelAccounts::One(a) = f.accounts {
                            assert(arrangement_names(w, a));
                            assert(spec_names(self@, a));
                        }
                        lemma_lt50_an_applied_layout_is_admitted_as_its_parts(
                            self@,
                            l0@,
                            d@,
                            homes@,
                            self@.profile,
                        );
                        let m = l0@.now;
                        assert forall|q: PanelId|
                            !(#[trigger] load_drops(m, homes@, self@.profile, named_s, q)) by {
                            if m.info.contains_key(q) {
                                assert(spec_admits(
                                    homes@,
                                    self@.profile,
                                    m.info[q].facts.accounts,
                                ));
                            }
                        }
                        lemma_after_no_drops(m);
                        assert(l@.now == m);
                        lemma_applied_again(self@, l0@, l@, d@);
                    }
                }
                Ok((l, dropped))
            },
        }
    }

    /// The workspace of a session file, of profile `profile`, and what was
    /// done to it: [`Layout::restore_session`], then the panels it cannot
    /// hold dropped. It never refuses.
    ///
    /// LT-50 (D110): `restore_session` gives a workspace whatever the file
    /// says, and the report of what it repaired. That workspace then loses
    /// each panel whose account is not at home in `profile` ([`admits`]),
    /// whether it came from the session or from the fallback, and each
    /// panel of a region loaded from the session that an entry of
    /// `unavailable` names, as `close` closes a panel, lowest `PanelId`
    /// first (`dropped_on_load`). An entry in a region that was replaced
    /// names nothing. The rest is restored, previews as previews, and what
    /// is given holds only accounts at home in `profile`. The report is
    /// `restore_session`'s, with `dropped` counting what went.
    pub fn restore_session_within(
        d: &LayoutDesc,
        fallback: &LayoutDesc,
        start: ContextKey,
        profile: ProfileRef,
        homes: &[AccountHome],
        unavailable: &[PanelRef],
    ) -> (r: (Layout, SessionReport))
        ensures
            reported(r.1, d@, fallback@),
            exists|l0: WorkspaceModel| #[trigger]
                session_restored(l0, r.1.case, r.1.rejected@, d@, fallback@, start) && l0.profile
                    == profile && dropped_on_load(
                    l0,
                    r.0@,
                    homes@,
                    profile,
                    session_named(d@, fallback@, r.1.case, unavailable@),
                    r.1.dropped,
                ),
            // LT-51.
            r.0@.profile == profile,
            arrangement_admitted(r.0@.now, homes@, profile),
            spec_confined(r.0@, homes@, profile),
            // LT-50, over the session's own entries: a session that is well
            // formed is restored as written but for the drops, and no panel
            // of it that `unavailable` names is there; one whose every
            // panel is admitted loses nothing when nothing is named.
            desc_wf(d@) ==> r.1.case is AsWritten,
            desc_wf(d@) ==> forall|i: int|
                0 <= i < unavailable@.len() && panel_ref_ok(d@, #[trigger] unavailable@[i])
                    && entry_facts(d@, unavailable@[i]).role !is Start
                    ==> !r.0@.now.info.contains_key(panel_of(d@, unavailable@[i])),
            desc_wf(d@) && desc_admitted(d@, homes@, profile) && unavailable@.len() == 0 ==> loaded(
                r.0@,
                d@,
                start,
            ) && r.1.dropped == (Dropped { panels: 0, other_profile: 0 }),
            r.1.dropped.other_profile <= r.1.dropped.panels,
    {
        let (l0, mut rep) = Layout::restore_session(d, fallback, start, profile);
        proof {
            use_type_invariant(&l0);
            l0.arena.lemma_dock_domains();
        }
        let ghost case = rep.case;
        let ghost named_s = session_named(d@, fallback@, case, unavailable@);
        let named = match rep.case {
            SessionCase::AsWritten => {
                proof {
                    lemma_session_list(
                        d@,
                        fallback@,
                        case,
                        unavailable@,
                        d@,
                        (true, true, true, true),
                    );
                }
                named_list(d, (true, true, true, true), unavailable)
            },
            SessionCase::Merged => {
                let (mask, _) = region_checks(d, fallback);
                let main = merge(d, fallback, mask, false);
                proof {
                    lemma_merged_len(d@, fallback@, mask, false);
                    lemma_session_list(d@, fallback@, case, unavailable@, main@, mask);
                }
                named_list(&main, mask, unavailable)
            },
            SessionCase::Plain => {
                let (mask, _) = region_checks(d, fallback);
                let plain = merge(d, fallback, mask, true);
                proof {
                    lemma_lt37_passing_regions_are_sound_together(d@, fallback@);
                    lemma_merged_len(d@, fallback@, mask, true);
                    lemma_session_list(d@, fallback@, case, unavailable@, plain@, mask);
                }
                named_list(&plain, mask, unavailable)
            },
            _ => Vec::new(),
        };
        match l0.drop_on_load(homes, &named, Ghost(named_s)) {
            Err(()) => {
                proof {
                    if !desc_wf(d@) && any_kept(passing(d@, fallback@)) {
                        lemma_lt37_passing_regions_are_sound_together(d@, fallback@);
                    }
                    if case is Start {
                        let p = l0@.now.focused_panel();
                        assert(l0@.now.info.contains_key(p));
                        assert(l0@.now.panel_region(p) is Centre);
                        assert(!load_drops(l0@.now, homes@, profile, named_s, p));
                    }
                    assert(false);
                }
                (
                    Layout::single(start, profile),
                    SessionReport {
                        case: SessionCase::Start,
                        rejected: Vec::new(),
                        dropped_links: Vec::new(),
                        dropped_history: Vec::new(),
                        focus_dropped: true,
                        cleared_marks: Vec::new(),
                        dropped: Dropped { panels: 0, other_profile: 0 },
                    },
                )
            },
            Ok((l, dropped)) => {
                let ghost rep0 = rep;
                rep.dropped = dropped;
                proof {
                    assert(reported(rep0, d@, fallback@));
                    assert(reported(rep, d@, fallback@));
                    lemma_drops_keep(l0@, l@, homes@, profile, named_s, dropped);
                    assert(session_restored(l0@, rep.case, rep.rejected@, d@, fallback@, start));
                    if desc_wf(d@) {
                        assert(loaded(l0@, d@, start));
                        lemma_loaded_now_info(l0@.now, d@);
                        lemma_loaded_unzoomed(l0@.now, d@);
                        assert forall|i: int|
                            0 <= i < unavailable@.len() && panel_ref_ok(
                                d@,
                                #[trigger] unavailable@[i],
                            ) implies named_s(panel_of(d@, unavailable@[i])) by {
                            assert(session_region(d@, fallback@, case, unavailable@[i].region));
                        }
                        lemma_named_gone(
                            l0@,
                            l@,
                            d@,
                            homes@,
                            profile,
                            named_s,
                            unavailable@,
                            dropped,
                        );
                        if desc_admitted(d@, homes@, profile) && unavailable@.len() == 0 {
                            let m = l0@.now;
                            lemma_described_admitted(d@, m, homes@, profile);
                            assert forall|q: PanelId|
                                !(#[trigger] load_drops(m, homes@, profile, named_s, q)) by {
                                if m.info.contains_key(q) {
                                    assert(spec_admits(homes@, profile, m.info[q].facts.accounts));
                                }
                            }
                            lemma_after_no_drops(m);
                            assert(loaded(l@, d@, start));
                        }
                    }
                }
                (l, rep)
            },
        }
    }
}

/// LT-50: one of the first `k` entries of `unavailable` in a region that
/// `mask` names names panel `q` of the arrangement loaded from `rd`.
spec fn named_by(
    rd: LayoutSpec,
    mask: (bool, bool, bool, bool),
    unavailable: Seq<PanelRef>,
    k: int,
    q: PanelId,
) -> bool {
    exists|i: int|
        0 <= i < k && kept(mask, unavailable[i].region) && panel_ref_ok(
            rd,
            #[trigger] unavailable[i],
        ) && panel_of(rd, unavailable[i]) == q
}

/// The panels of the arrangement loaded from `rd` that the entries of
/// `unavailable` in regions `mask` names name (`named_by`).
fn named_list(rd: &LayoutDesc, mask: (bool, bool, bool, bool), unavailable: &[PanelRef]) -> (r: Vec<
    PanelId,
>)
    requires
        sizes_ok(rd@),
    ensures
        forall|q: PanelId| #[trigger]
            r@.contains(q) <==> named_by(rd@, mask, unavailable@, unavailable@.len() as int, q),
{
    let mut out: Vec<PanelId> = Vec::new();
    let mut k: usize = 0;
    while k < unavailable.len()
        invariant
            k <= unavailable@.len(),
            sizes_ok(rd@),
            forall|q: PanelId| #[trigger]
                out@.contains(q) <==> named_by(rd@, mask, unavailable@, k as int, q),
        decreases unavailable@.len() - k,
    {
        let u = unavailable[k];
        let ghost prev = out@;
        let inside = match u.region {
            Region::Centre => mask.0,
            Region::Left => mask.1,
            Region::Right => mask.2,
            Region::Bottom => mask.3,
        };
        let hit = if inside {
            panel_ref(rd, u)
        } else {
            None
        };
        if let Some(q) = hit {
            out.push(q);
            proof {
                lemma_push_contains(prev, q);
            }
        }
        proof {
            assert(unavailable@[k as int] == u);
            assert forall|q: PanelId| #[trigger]
                out@.contains(q) <==> named_by(rd@, mask, unavailable@, k as int + 1, q) by {
                if named_by(rd@, mask, unavailable@, k as int + 1, q) {
                    let i = choose|i: int|
                        0 <= i < k + 1 && kept(mask, unavailable@[i].region) && panel_ref_ok(
                            rd@,
                            #[trigger] unavailable@[i],
                        ) && panel_of(rd@, unavailable@[i]) == q;
                    if i < k {
                        assert(named_by(rd@, mask, unavailable@, k as int, q));
                    }
                }
                if named_by(rd@, mask, unavailable@, k as int, q) {
                    let i = choose|i: int|
                        0 <= i < k && kept(mask, unavailable@[i].region) && panel_ref_ok(
                            rd@,
                            #[trigger] unavailable@[i],
                        ) && panel_of(rd@, unavailable@[i]) == q;
                    assert(named_by(rd@, mask, unavailable@, k as int + 1, q));
                }
                if hit == Some(q) {
                    assert(named_by(rd@, mask, unavailable@, k as int + 1, q));
                }
            }
        }
        k += 1;
    }
    out
}

/// With every region named, `named_by` is `named_in`.
proof fn lemma_named_all(d: LayoutSpec, unavailable: Seq<PanelRef>)
    ensures
        forall|q: PanelId| #[trigger]
            named_by(d, (true, true, true, true), unavailable, unavailable.len() as int, q)
                <==> named_in(d, unavailable)(q),
{
    assert forall|q: PanelId| #[trigger]
        named_by(d, (true, true, true, true), unavailable, unavailable.len() as int, q)
            <==> named_in(d, unavailable)(q) by {
        if named_in(d, unavailable)(q) {
            let i = choose|i: int|
                0 <= i < unavailable.len() && panel_ref_ok(d, #[trigger] unavailable[i])
                    && panel_of(d, unavailable[i]) == q;
            assert(kept((true, true, true, true), unavailable[i].region));
        }
    }
}

/// A region that a merge takes from the session has the session's panel
/// table length.
proof fn lemma_merged_len(d: LayoutSpec, f: LayoutSpec, mask: (bool, bool, bool, bool), plain: bool)
    ensures
        forall|r: Region|
            kept(mask, r) ==> #[trigger] region_desc(merged(d, f, mask, plain), r).panels.len()
                == region_desc(d, r).panels.len(),
{
    assert forall|r: Region| kept(mask, r) implies #[trigger] region_desc(
        merged(d, f, mask, plain),
        r,
    ).panels.len() == region_desc(d, r).panels.len() by {
        assert(region_desc(merged(d, f, mask, plain), r) == merged_region(d, f, mask, plain, r))
            by {
            match r {
                Region::Centre => {},
                Region::Left => {},
                Region::Right => {},
                Region::Bottom => {},
            }
        }
    }
}

/// The panels the entries of `unavailable` name in the restored workspace
/// are `named_by` its description, `rd`, in the regions loaded from the
/// session, `mask` (`session_named`).
proof fn lemma_session_list(
    d: LayoutSpec,
    f: LayoutSpec,
    case: SessionCase,
    unavailable: Seq<PanelRef>,
    rd: LayoutSpec,
    mask: (bool, bool, bool, bool),
)
    requires
        case is AsWritten ==> rd == d && mask == (true, true, true, true),
        case is Merged ==> rd == merged(d, f, passing(d, f), false) && mask == passing(d, f),
        case is Plain ==> rd == merged(d, f, passing(d, f), true) && mask == passing(d, f),
        case is AsWritten || case is Merged || case is Plain,
        forall|r: Region|
            kept(mask, r) ==> #[trigger] region_desc(rd, r).panels.len() == region_desc(
                d,
                r,
            ).panels.len(),
    ensures
        forall|q: PanelId| #[trigger]
            named_by(rd, mask, unavailable, unavailable.len() as int, q) <==> session_named(
                d,
                f,
                case,
                unavailable,
            )(q),
{
    assert(rd == restored_desc(d, f, case));
    assert forall|r: Region| kept(mask, r) <==> #[trigger] session_region(d, f, case, r) by {
        match r {
            Region::Centre => {},
            Region::Left => {},
            Region::Right => {},
            Region::Bottom => {},
        }
    }
    assert forall|q: PanelId| #[trigger]
        named_by(rd, mask, unavailable, unavailable.len() as int, q) <==> session_named(
            d,
            f,
            case,
            unavailable,
        )(q) by {
        if named_by(rd, mask, unavailable, unavailable.len() as int, q) {
            let i = choose|i: int|
                0 <= i < unavailable.len() && kept(mask, unavailable[i].region) && panel_ref_ok(
                    rd,
                    #[trigger] unavailable[i],
                ) && panel_of(rd, unavailable[i]) == q;
            assert(region_desc(rd, unavailable[i].region).panels.len() == region_desc(
                d,
                unavailable[i].region,
            ).panels.len());
            assert(session_region(d, f, case, unavailable[i].region));
        }
        if session_named(d, f, case, unavailable)(q) {
            let i = choose|i: int|
                0 <= i < unavailable.len() && panel_ref_ok(d, #[trigger] unavailable[i])
                    && session_region(d, f, case, unavailable[i].region) && panel_of(
                    restored_desc(d, f, case),
                    unavailable[i],
                ) == q;
            assert(kept(mask, unavailable[i].region));
            assert(region_desc(rd, unavailable[i].region).panels.len() == region_desc(
                d,
                unavailable[i].region,
            ).panels.len());
        }
    }
}

/// The arrangement loaded from a description has no zoom.
proof fn lemma_loaded_unzoomed(m: LayoutModel, d: LayoutSpec)
    requires
        loaded_now(m, d),
    ensures
        m.zoomed is None,
{
}

/// A panel of the description's tables that an entry of `unavailable`
/// names, other than a start panel, is not in what a load that drops it
/// gives (LT-50).
proof fn lemma_named_gone(
    l0: WorkspaceModel,
    l2: WorkspaceModel,
    d: LayoutSpec,
    homes: Seq<AccountHome>,
    window: ProfileRef,
    named: spec_fn(PanelId) -> bool,
    unavailable: Seq<PanelRef>,
    dropped: Dropped,
)
    requires
        l0.wf(),
        sizes_ok(d),
        dropped_on_load(l0, l2, homes, window, named, dropped),
        forall|q: PanelId|
            described(d).info.contains_key(q) && described(d).info[q].facts.role !is Start
                ==> #[trigger] l0.now.info.contains_key(q) && l0.now.info[q].facts == described(
                d,
            ).info[q].facts,
        forall|i: int|
            0 <= i < unavailable.len() && panel_ref_ok(d, #[trigger] unavailable[i]) ==> named(
                panel_of(d, unavailable[i]),
            ),
    ensures
        forall|i: int|
            0 <= i < unavailable.len() && panel_ref_ok(d, #[trigger] unavailable[i]) && entry_facts(
                d,
                unavailable[i],
            ).role !is Start ==> !l2.now.info.contains_key(panel_of(d, unavailable[i])),
{
    lemma_drops_keep(l0, l2, homes, window, named, dropped);
    assert forall|i: int|
        0 <= i < unavailable.len() && panel_ref_ok(d, #[trigger] unavailable[i]) && entry_facts(
            d,
            unavailable[i],
        ).role !is Start implies !l2.now.info.contains_key(panel_of(d, unavailable[i])) by {
        let u = unavailable[i];
        lemma_desc_panel_at(d, u.region, u.index as int);
        let q = panel_of(d, u);
        assert(described(d).info.contains_key(q));
        assert(l0.now.info.contains_key(q));
        assert(load_drops(l0.now, homes, window, named, q));
    }
}

/// Two arrangements loaded from one description are one.
proof fn lemma_loaded_now_unique(m1: LayoutModel, m2: LayoutModel, d: LayoutSpec)
    requires
        desc_wf(d),
        loaded_now(m1, d),
        loaded_now(m2, d),
    ensures
        m1 == m2,
{
    let e = described(d);
    if d.mru is None {
        let (c1, a1, r1, b1) = choose|
            c: Seq<NodeId>,
            l: Seq<NodeId>,
            r: Seq<NodeId>,
            b: Seq<NodeId>,
        |
            #![trigger default_mru(e.focus, c, l, r, b)]
            {
                &&& is_reading_order(e, Region::Centre, c)
                &&& is_reading_order(e, Region::Left, l)
                &&& is_reading_order(e, Region::Right, r)
                &&& is_reading_order(e, Region::Bottom, b)
                &&& m1 == (LayoutModel { mru: default_mru(e.focus, c, l, r, b), ..e })
            };
        let (c2, a2, r2, b2) = choose|
            c: Seq<NodeId>,
            l: Seq<NodeId>,
            r: Seq<NodeId>,
            b: Seq<NodeId>,
        |
            #![trigger default_mru(e.focus, c, l, r, b)]
            {
                &&& is_reading_order(e, Region::Centre, c)
                &&& is_reading_order(e, Region::Left, l)
                &&& is_reading_order(e, Region::Right, r)
                &&& is_reading_order(e, Region::Bottom, b)
                &&& m2 == (LayoutModel { mru: default_mru(e.focus, c, l, r, b), ..e })
            };
        lemma_lt21_reading_order_is_unique(e, Region::Centre, c1, c2);
        lemma_lt21_reading_order_is_unique(e, Region::Left, a1, a2);
        lemma_lt21_reading_order_is_unique(e, Region::Right, r1, r2);
        lemma_lt21_reading_order_is_unique(e, Region::Bottom, b1, b2);
    }
}

/// What `apply_layout` gives holds every panel of the description that is
/// not a start panel, with its facts, and has no zoom.
proof fn lemma_applied_keeps(w: WorkspaceModel, l: WorkspaceModel, d: LayoutSpec)
    requires
        applied(w, l, d),
    ensures
        forall|q: PanelId|
            described(d).info.contains_key(q) && described(d).info[q].facts.role !is Start
                ==> #[trigger] l.now.info.contains_key(q) && l.now.info[q].facts == described(
                d,
            ).info[q].facts,
        l.now.zoomed is None,
{
    let f = w.now.info[w.now.focused_panel()].facts;
    let base = choose|base: LayoutModel| #[trigger]
        loaded_now(base, d) && if carries_focus(w, base) {
            &&& l.next_panel == panel_count(d) + 1
            &&& exists|first: NodeId| #[trigger]
                first_in_reading(base, Region::Centre, first) && summon_post(
                    base,
                    l.now,
                    f,
                    Some((first, usize::MAX)),
                    l.now.focused_panel(),
                    panel_count(d) as nat,
                )
        } else {
            l.now == base && l.next_panel == panel_count(d)
        };
    lemma_loaded_now_info(base, d);
    lemma_loaded_unzoomed(base, d);
    if carries_focus(w, base) {
        let first = choose|first: NodeId| #[trigger]
            first_in_reading(base, Region::Centre, first) && summon_post(
                base,
                l.now,
                f,
                Some((first, usize::MAX)),
                l.now.focused_panel(),
                panel_count(d) as nat,
            );
        let p = l.now.focused_panel();
        let plan = summon_plan(base, f, Some((first, usize::MAX)));
        assert(found(base, f.context) is None);
        assert(made_post(base, l.now, f, plan, p, panel_count(d) as nat));
        assert forall|q: PanelId|
            described(d).info.contains_key(q) && described(
                d,
            ).info[q].facts.role !is Start implies #[trigger] l.now.info.contains_key(q)
            && l.now.info[q].facts == described(d).info[q].facts by {
            match plan {
                OpenPlan::Replace(u) => {
                    assert(base.info[u].facts.role is Start);
                    assert(q != u);
                },
                _ => {},
            }
            assert(l.now.info.contains_key(q));
        }
    }
}

/// The panels an entry of `unavailable` names are panels of the
/// arrangement its description means.
proof fn lemma_named_in_described(d: LayoutSpec, unavailable: Seq<PanelRef>)
    requires
        sizes_ok(d),
    ensures
        forall|q: PanelId| #[trigger]
            named_in(d, unavailable)(q) ==> described(d).info.contains_key(q),
{
    assert forall|q: PanelId| #[trigger] named_in(d, unavailable)(q) implies described(
        d,
    ).info.contains_key(q) by {
        let i = choose|i: int|
            0 <= i < unavailable.len() && panel_ref_ok(d, #[trigger] unavailable[i]) && panel_of(
                d,
                unavailable[i],
            ) == q;
        lemma_desc_panel_at(d, unavailable[i].region, unavailable[i].index as int);
    }
}

/// Two workspaces `apply_layout` may give for one description have one
/// panel counter, and when a load would drop every panel of the centre of
/// the second, it would drop every panel of the centre of the first.
proof fn lemma_applied_centre(
    w: WorkspaceModel,
    l1: WorkspaceModel,
    l2: WorkspaceModel,
    d: LayoutSpec,
    homes: Seq<AccountHome>,
    window: ProfileRef,
    named: spec_fn(PanelId) -> bool,
)
    requires
        desc_wf(d),
        applied(w, l1, d),
        applied(w, l2, d),
        forall|q: PanelId| #[trigger] named(q) ==> described(d).info.contains_key(q),
    ensures
        l1.next_panel == l2.next_panel,
        drops_the_centre(l2.now, homes, window, named) ==> drops_the_centre(
            l1.now,
            homes,
            window,
            named,
        ),
{
    let f = w.now.info[w.now.focused_panel()].facts;
    let b1 = choose|base: LayoutModel| #[trigger]
        loaded_now(base, d) && if carries_focus(w, base) {
            &&& l1.next_panel == panel_count(d) + 1
            &&& exists|first: NodeId| #[trigger]
                first_in_reading(base, Region::Centre, first) && summon_post(
                    base,
                    l1.now,
                    f,
                    Some((first, usize::MAX)),
                    l1.now.focused_panel(),
                    panel_count(d) as nat,
                )
        } else {
            l1.now == base && l1.next_panel == panel_count(d)
        };
    let b2 = choose|base: LayoutModel| #[trigger]
        loaded_now(base, d) && if carries_focus(w, base) {
            &&& l2.next_panel == panel_count(d) + 1
            &&& exists|first: NodeId| #[trigger]
                first_in_reading(base, Region::Centre, first) && summon_post(
                    base,
                    l2.now,
                    f,
                    Some((first, usize::MAX)),
                    l2.now.focused_panel(),
                    panel_count(d) as nat,
                )
        } else {
            l2.now == base && l2.next_panel == panel_count(d)
        };
    lemma_loaded_now_unique(b1, b2, d);
    let base = b1;
    lemma_loaded_now_info(base, d);
    if carries_focus(w, base) {
        let e = described(d);
        assert(e.wf());
        lemma_frame(e, base);
        assert(base.core());
        let x1 = choose|first: NodeId| #[trigger]
            first_in_reading(base, Region::Centre, first) && summon_post(
                base,
                l1.now,
                f,
                Some((first, usize::MAX)),
                l1.now.focused_panel(),
                panel_count(d) as nat,
            );
        let x2 = choose|first: NodeId| #[trigger]
            first_in_reading(base, Region::Centre, first) && summon_post(
                base,
                l2.now,
                f,
                Some((first, usize::MAX)),
                l2.now.focused_panel(),
                panel_count(d) as nat,
            );
        lemma_lt21_first_in_reading_is_unique(base, Region::Centre, x1, x2);
        let p1 = l1.now.focused_panel();
        let p2 = l2.now.focused_panel();
        let plan = summon_plan(base, f, Some((x1, usize::MAX)));
        assert(found(base, f.context) is None);
        assert(made_post(base, l1.now, f, plan, p1, panel_count(d) as nat));
        assert(made_post(base, l2.now, f, plan, p2, panel_count(d) as nat));
        // Where the made panel lands, in both.
        assert(l1.now.panel_region(p1) == l2.now.panel_region(p2)) by {
            match plan {
                OpenPlan::Replace(u) => {},
                OpenPlan::Tab(g) => {},
                OpenPlan::TabAt(g, idx) => {},
                OpenPlan::Beside(g, x, y) => {},
                _ => {},
            }
        }
        if drops_the_centre(l2.now, homes, window, named) {
            assert forall|q: PanelId| #[trigger]
                l1.now.info.contains_key(q) && l1.now.panel_region(q) is Centre implies load_drops(
                l1.now,
                homes,
                window,
                named,
                q,
            ) by {
                if base.info.contains_key(q) {
                    e.lemma_panel(q);
                    let g = base.info[q].group;
                    assert(base.is_group(g));
                    match plan {
                        OpenPlan::Replace(u) => {
                            assert(q != u);
                        },
                        _ => {},
                    }
                    assert(q != p1 && q != p2);
                    assert(l2.now.info.contains_key(q));
                    assert(l1.now.info[q].group == g && l2.now.info[q].group == g);
                    match plan {
                        OpenPlan::Replace(u) => {
                            if g != base.info[u].group {
                                assert(l1.now.nodes[g].region == base.nodes[g].region);
                                assert(l2.now.nodes[g].region == base.nodes[g].region);
                            }
                        },
                        OpenPlan::Tab(h) => {
                            if g != h {
                                assert(l1.now.nodes[g].region == base.nodes[g].region);
                                assert(l2.now.nodes[g].region == base.nodes[g].region);
                            }
                        },
                        OpenPlan::TabAt(h, idx) => {
                            if g != h {
                                assert(l1.now.nodes[g].region == base.nodes[g].region);
                                assert(l2.now.nodes[g].region == base.nodes[g].region);
                            }
                        },
                        _ => {},
                    }
                    assert(l1.now.panel_region(q) == l2.now.panel_region(q));
                    assert(load_drops(l2.now, homes, window, named, q));
                } else {
                    assert(q == p1);
                    assert(l2.now.info.contains_key(p2));
                    assert(load_drops(l2.now, homes, window, named, p2));
                    if named(p1) {
                        assert(described(d).info.contains_key(p1));
                    }
                }
            }
        }
    }
}

/// A workspace with the arrangement and the panel counter of one that
/// `apply_layout` may give, and fresh, is one it may give.
proof fn lemma_applied_again(
    w: WorkspaceModel,
    l0: WorkspaceModel,
    l: WorkspaceModel,
    d: LayoutSpec,
)
    requires
        applied(w, l0, d),
        fresh(l, w.start),
        l.now == l0.now,
        l.next_panel == l0.next_panel,
    ensures
        applied(w, l, d),
{
    let f = w.now.info[w.now.focused_panel()].facts;
    let base = choose|base: LayoutModel| #[trigger]
        loaded_now(base, d) && if carries_focus(w, base) {
            &&& l0.next_panel == panel_count(d) + 1
            &&& exists|first: NodeId| #[trigger]
                first_in_reading(base, Region::Centre, first) && summon_post(
                    base,
                    l0.now,
                    f,
                    Some((first, usize::MAX)),
                    l0.now.focused_panel(),
                    panel_count(d) as nat,
                )
        } else {
            l0.now == base && l0.next_panel == panel_count(d)
        };
    assert(loaded_now(base, d));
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
    replaces: bool,
    p: PanelId,
)
    ensures
        open_contract(w, w2, from, facts, kind, p) ==> w2.profile == w.profile,
        insert_contract(w, w2, facts, group, index, p) ==> w2.profile == w.profile,
        split_contract(w, w2, group, axis, side, facts, p) ==> w2.profile == w.profile,
        replace_context_contract(w, w2, from, facts, p) ==> w2.profile == w.profile,
        thread_tab_contract(w, w2, from, facts, replaces, p) ==> w2.profile == w.profile,
        open_in_place_contract(w, w2, from, facts, p) ==> w2.profile == w.profile,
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
    assert forall|a: AcctRef| #[trigger] spec_names(w2, a) implies spec_names(w, a) || bound_to(
        facts,
        a,
    ) by {
        // A panel of the new arrangement is one of the old one's, with its
        // facts, or the inserted panel, with `facts` (`insert_post`); an
        // arrangement of the undo stack is one it held, or the old one.
        if exists|i: int| 0 <= i < w2.closed.len() && bound_to((#[trigger] w2.closed[i]).facts, a) {
            let i = choose|i: int|
                0 <= i < w2.closed.len() && bound_to((#[trigger] w2.closed[i]).facts, a);
            lemma_closed_all_names(w.closed, Seq::empty(), a, i);
        }
        if exists|i: int| 0 <= i < w2.jumps.len() && bound_to(#[trigger] w2.jumps[i], a) {
            let i = choose|i: int| 0 <= i < w2.jumps.len() && bound_to(#[trigger] w2.jumps[i], a);
            lemma_jumps_after_names(w.jumps, w.jump_at, w2.now, a, i);
        }
        if arrangement_names(w2.now, a) {
            let q = choose|q: PanelId| #[trigger]
                w2.now.info.contains_key(q) && bound_to(w2.now.info[q].facts, a);
            if q != p {
                assert(w.now.info.contains_key(q));
                assert(arrangement_names(w.now, a));
            }
        }
        if exists|i: int| 0 <= i < w2.undo.len() && arrangement_names(#[trigger] w2.undo[i], a) {
            let i = choose|i: int|
                0 <= i < w2.undo.len() && arrangement_names(#[trigger] w2.undo[i], a);
            lemma_push_bounded_names(w.undo, w.now, a, i);
        }
    }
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
    let m = w.now;
    assert forall|a: AcctRef| #[trigger] spec_names(w2, a) implies spec_names(w, a) || bound_to(
        facts,
        a,
    ) by {
        // When the context is open its panel is focused and no panel's
        // facts change. Otherwise the new panel, with `facts`, takes the
        // place of `panel`, which goes to the closed list; every other
        // panel keeps its facts (`replaced_post`).
        if found(m, facts.context) is None {
            if exists|i: int|
                0 <= i < w2.closed.len() && bound_to((#[trigger] w2.closed[i]).facts, a) {
                let i = choose|i: int|
                    0 <= i < w2.closed.len() && bound_to((#[trigger] w2.closed[i]).facts, a);
                let entries = entry_seq(close_entry(m, panel));
                lemma_closed_all_names(w.closed, entries, a, i);
                if exists|k: int|
                    0 <= k < entries.len() && bound_to((#[trigger] entries[k]).facts, a) {
                    assert(m.info.contains_key(panel) && bound_to(m.info[panel].facts, a));
                    assert(arrangement_names(m, a));
                }
            }
            if exists|i: int|
                0 <= i < w2.undo.len() && arrangement_names(#[trigger] w2.undo[i], a) {
                let i = choose|i: int|
                    0 <= i < w2.undo.len() && arrangement_names(#[trigger] w2.undo[i], a);
                lemma_push_bounded_names(w.undo, w.now, a, i);
            }
        }
        if exists|i: int| 0 <= i < w2.jumps.len() && bound_to(#[trigger] w2.jumps[i], a) {
            let i = choose|i: int| 0 <= i < w2.jumps.len() && bound_to(#[trigger] w2.jumps[i], a);
            lemma_jumps_after_names(w.jumps, w.jump_at, w2.now, a, i);
        }
        if arrangement_names(w2.now, a) {
            let q = choose|q: PanelId| #[trigger]
                w2.now.info.contains_key(q) && bound_to(w2.now.info[q].facts, a);
            if found(m, facts.context) is None {
                if q != n {
                    assert(swapped(m, panel, n, facts).info.contains_key(q));
                    assert(m.info.contains_key(q));
                    assert(arrangement_names(m, a));
                }
            } else {
                assert(m.info.contains_key(q));
                assert(m.info[q].facts == w2.now.info[q].facts);
                assert(arrangement_names(m, a));
            }
        }
    }
}

/// LT-49. A thread tab names no new account: every account the workspace
/// names after `open_thread_tab` succeeded it named before, or it is the
/// account the thread's panel is bound to.
pub proof fn lemma_lt49_a_thread_tab_names_no_new_account(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    from: PanelId,
    facts: PanelFacts,
    replaces: bool,
    p: PanelId,
)
    requires
        w.wf(),
        w2.wf(),
        thread_tab_contract(w, w2, from, facts, replaces, p),
    ensures
        forall|a: AcctRef| #[trigger] spec_names(w2, a) ==> spec_names(w, a) || bound_to(facts, a),
{
    let m = w.now;
    let plan = thread_tab_plan(m, from, replaces);
    assert forall|a: AcctRef| #[trigger] spec_names(w2, a) implies spec_names(w, a) || bound_to(
        facts,
        a,
    ) by {
        // When the context is open its panel is focused and no panel's
        // facts change. Otherwise the thread's panel, with `facts`, is made
        // where the plan says, in place of the panel it replaces, which
        // goes to the closed list; every other panel keeps its facts.
        if found(m, facts.context) is None {
            if exists|i: int|
                0 <= i < w2.closed.len() && bound_to((#[trigger] w2.closed[i]).facts, a) {
                let i = choose|i: int|
                    0 <= i < w2.closed.len() && bound_to((#[trigger] w2.closed[i]).facts, a);
                let entries = entry_seq(thread_tab_closes(m, from, facts, replaces));
                lemma_closed_all_names(w.closed, entries, a, i);
                if exists|k: int|
                    0 <= k < entries.len() && bound_to((#[trigger] entries[k]).facts, a) {
                    match plan {
                        OpenPlan::Replace(u) => {
                            assert(m.info.contains_key(u) && bound_to(m.info[u].facts, a));
                            assert(arrangement_names(m, a));
                        },
                        _ => {},
                    }
                }
            }
            if exists|i: int|
                0 <= i < w2.undo.len() && arrangement_names(#[trigger] w2.undo[i], a) {
                let i = choose|i: int|
                    0 <= i < w2.undo.len() && arrangement_names(#[trigger] w2.undo[i], a);
                lemma_push_bounded_names(w.undo, w.now, a, i);
            }
        }
        if exists|i: int| 0 <= i < w2.jumps.len() && bound_to(#[trigger] w2.jumps[i], a) {
            let i = choose|i: int| 0 <= i < w2.jumps.len() && bound_to(#[trigger] w2.jumps[i], a);
            lemma_jumps_after_names(w.jumps, w.jump_at, w2.now, a, i);
        }
        if arrangement_names(w2.now, a) {
            let q = choose|q: PanelId| #[trigger]
                w2.now.info.contains_key(q) && bound_to(w2.now.info[q].facts, a);
            if found(m, facts.context) is None {
                if q != p {
                    match plan {
                        OpenPlan::Replace(u) => {
                            assert(m.info.contains_key(q));
                        },
                        _ => {
                            assert(m.info.contains_key(q));
                        },
                    }
                    assert(arrangement_names(m, a));
                }
            } else {
                assert(m.info.contains_key(q));
                assert(m.info[q].facts == w2.now.info[q].facts);
                assert(arrangement_names(m, a));
            }
        }
    }
}

/// LT-49, LT-57. An open in place names no new account: every account the
/// workspace names after `open_in_place` succeeded it named before, or it
/// is the account the new panel is bound to. The panel that was replaced
/// is not recorded in the closed-panel list; it is still named in what
/// undo brings back.
pub proof fn lemma_lt49_an_in_place_open_names_no_new_account(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    panel: PanelId,
    facts: PanelFacts,
    n: PanelId,
)
    requires
        w.wf(),
        w2.wf(),
        open_in_place_contract(w, w2, panel, facts, n),
    ensures
        forall|a: AcctRef| #[trigger] spec_names(w2, a) ==> spec_names(w, a) || bound_to(facts, a),
{
    let m = w.now;
    lemma_lt57_in_place_in_values(m, w2.now, panel, n, facts, w.next_panel);
    assert(w2.closed == w.closed);
    assert forall|a: AcctRef| #[trigger] spec_names(w2, a) implies spec_names(w, a) || bound_to(
        facts,
        a,
    ) by {
        // Nothing is recorded in the closed list, and the new panel, with
        // `facts`, takes the place of `panel`; every other panel keeps its
        // facts (LT-57).
        if exists|i: int| 0 <= i < w2.undo.len() && arrangement_names(#[trigger] w2.undo[i], a) {
            let i = choose|i: int|
                0 <= i < w2.undo.len() && arrangement_names(#[trigger] w2.undo[i], a);
            lemma_push_bounded_names(w.undo, w.now, a, i);
        }
        if exists|i: int| 0 <= i < w2.jumps.len() && bound_to(#[trigger] w2.jumps[i], a) {
            let i = choose|i: int| 0 <= i < w2.jumps.len() && bound_to(#[trigger] w2.jumps[i], a);
            lemma_jumps_after_names(w.jumps, w.jump_at, w2.now, a, i);
        }
        if arrangement_names(w2.now, a) {
            let q = choose|q: PanelId| #[trigger]
                w2.now.info.contains_key(q) && bound_to(w2.now.info[q].facts, a);
            if q != n {
                assert(m.info.contains_key(q) && q != panel);
                assert(m.info[q].facts == w2.now.info[q].facts);
                assert(arrangement_names(m, a));
            }
        }
    }
}

/// LT-48. A view opened beside a room ([`Layout::open_side`]), one that back
/// or forward brings there ([`Layout::jump_beside`]), and what becomes of a view
/// whose room has gone ([`Layout::settle_side`]), leave the workspace its
/// profile, as their contracts give it.
pub proof fn lemma_lt48_a_view_beside_a_room_keeps_the_profile(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    from: PanelId,
    nav: Option<PanelId>,
    facts: PanelFacts,
    place: SidePlace,
    p: PanelId,
    back: bool,
    room: PanelId,
    view: PanelId,
    s: Settled,
)
    ensures
        open_side_contract(w, w2, from, nav, facts, place, p) ==> w2.profile == w.profile,
        jump_beside_contract(w, w2, back, place, p) ==> w2.profile == w.profile,
        settle_side_contract(w, w2, room, view, nav, s) ==> w2.profile == w.profile,
{
}

/// LT-49, LT-62. A view opened beside a room names no new account: every
/// account the workspace names after `open_side` succeeded it named before, or
/// it is the account the view is bound to. With
/// [`lemma_lt51_an_admitted_panel_keeps_a_workspace_to_its_profile`], a view of
/// an admitted account keeps a window to its profile.
pub proof fn lemma_lt49_a_view_beside_a_room_names_no_new_account(
    w: WorkspaceModel,
    w2: WorkspaceModel,
    from: PanelId,
    nav: Option<PanelId>,
    facts: PanelFacts,
    place: SidePlace,
    p: PanelId,
)
    requires
        w.wf(),
        w2.wf(),
        open_side_contract(w, w2, from, nav, facts, place, p),
    ensures
        forall|a: AcctRef| #[trigger] spec_names(w2, a) ==> spec_names(w, a) || bound_to(facts, a),
{
    let m = w.now;
    let t = side_opener(m, from, nav).unwrap();
    let plan = side_plan(m, t, place);
    assert forall|a: AcctRef| #[trigger] spec_names(w2, a) implies spec_names(w, a) || bound_to(
        facts,
        a,
    ) by {
        if found(m, facts.context) is None {
            if exists|i: int|
                0 <= i < w2.closed.len() && bound_to((#[trigger] w2.closed[i]).facts, a) {
                let i = choose|i: int|
                    0 <= i < w2.closed.len() && bound_to((#[trigger] w2.closed[i]).facts, a);
                let entries = entry_seq(open_closes(m, plan));
                lemma_closed_all_names(w.closed, entries, a, i);
                if exists|k: int|
                    0 <= k < entries.len() && bound_to((#[trigger] entries[k]).facts, a) {
                    if let OpenPlan::Replace(u) = plan {
                        assert(m.info.contains_key(u) && bound_to(m.info[u].facts, a));
                        assert(arrangement_names(m, a));
                    }
                }
            }
            if exists|i: int|
                0 <= i < w2.undo.len() && arrangement_names(#[trigger] w2.undo[i], a) {
                let i = choose|i: int|
                    0 <= i < w2.undo.len() && arrangement_names(#[trigger] w2.undo[i], a);
                lemma_push_bounded_names(w.undo, w.now, a, i);
            }
        }
        if exists|i: int| 0 <= i < w2.jumps.len() && bound_to(#[trigger] w2.jumps[i], a) {
            let i = choose|i: int| 0 <= i < w2.jumps.len() && bound_to(#[trigger] w2.jumps[i], a);
            lemma_jumps_after_names(w.jumps, w.jump_at, w2.now, a, i);
        }
        if arrangement_names(w2.now, a) {
            let q = choose|q: PanelId| #[trigger]
                w2.now.info.contains_key(q) && bound_to(w2.now.info[q].facts, a);
            if q != p || found(m, facts.context) is Some {
                assert(w2.now.info.dom().contains(q));
                assert(m.info.contains_key(q));
                assert(arrangement_names(m, a));
            }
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

/// LT-51. A workspace stays within its own profile through an edit that
/// names no account but the one of an admitted panel: when `w2` has `w`'s
/// profile and names only what `w` named and the account `facts` are bound
/// to, `facts` are admitted in that profile and `w` held only its
/// profile's accounts, `w2` holds only them. With the six lemmas above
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
    let e = described(d);
    if desc_admitted(d, homes, window) {
        lemma_described_admitted(d, e, homes, window);
    }
    if arrangement_admitted(e, homes, window) {
        assert forall|r: Region, i: int|
            0 <= i < region_desc(d, r).panels.len() implies spec_admits(
            homes,
            window,
            (#[trigger] region_desc(d, r).panels[i]).facts.accounts,
        ) by {
            lemma_desc_panel_at(d, r, i);
        }
    }
    if loaded_now(m, d) {
        lemma_loaded_now_info(m, d);
        assert(arrangement_admitted(m, homes, window) == arrangement_admitted(e, homes, window));
    }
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
    let f = w.now.info[w.now.focused_panel()].facts;
    let base = choose|base: LayoutModel| #[trigger]
        loaded_now(base, d) && if carries_focus(w, base) {
            &&& l.next_panel == panel_count(d) + 1
            &&& exists|first: NodeId| #[trigger]
                super::local::first_in_reading(base, Region::Centre, first) && summon_post(
                    base,
                    l.now,
                    f,
                    Some((first, usize::MAX)),
                    l.now.focused_panel(),
                    panel_count(d) as nat,
                )
        } else {
            l.now == base && l.next_panel == panel_count(d)
        };
    lemma_loaded_now_info(base, d);
    let e = described(d);
    reveal(LayoutModel::panels_core);
    assert(e.panels_core());
    if carries_focus(w, base) {
        let first = choose|first: NodeId| #[trigger]
            super::local::first_in_reading(base, Region::Centre, first) && summon_post(
                base,
                l.now,
                f,
                Some((first, usize::MAX)),
                l.now.focused_panel(),
                panel_count(d) as nat,
            );
        let p = l.now.focused_panel();
        let plan = summon_plan(base, f, Some((first, usize::MAX)));
        assert(made_post(base, l.now, f, plan, p, panel_count(d) as nat));
        // The carried panel replaces only a start panel.
        match plan {
            OpenPlan::Replace(u) => {
                assert(base.info[u].facts.role is Start);
            },
            _ => {},
        }
        if arrangement_admitted(l.now, homes, window) {
            assert forall|r: Region, i: int|
                0 <= i < region_desc(d, r).panels.len() implies spec_admits(
                homes,
                window,
                (#[trigger] region_desc(d, r).panels[i]).facts.accounts,
            ) by {
                lemma_desc_panel_at(d, r, i);
                let q = panel_id(panel_base(d, r) + i);
                assert(e.panel_core(q));
                if base.info[q].facts.role !is Start {
                    match plan {
                        OpenPlan::Replace(u) => {
                            assert(q != u);
                            assert(l.now.info.contains_key(q));
                        },
                        _ => {
                            assert(l.now.info.contains_key(q));
                        },
                    }
                    assert(l.now.info[q].facts == base.info[q].facts);
                }
            }
        }
        if desc_admitted(d, homes, window) && spec_admits(homes, window, f.accounts) {
            lemma_described_admitted(d, base, homes, window);
            assert forall|q: PanelId| #[trigger] l.now.info.contains_key(q) implies spec_admits(
                homes,
                window,
                l.now.info[q].facts.accounts,
            ) by {
                if q != p {
                    match plan {
                        OpenPlan::Replace(u) => {
                            assert(base.info.contains_key(q));
                        },
                        _ => {
                            assert(base.info.contains_key(q));
                        },
                    }
                    assert(l.now.info[q].facts == base.info[q].facts);
                }
            }
        }
    } else {
        if arrangement_admitted(l.now, homes, window) {
            assert forall|r: Region, i: int|
                0 <= i < region_desc(d, r).panels.len() implies spec_admits(
                homes,
                window,
                (#[trigger] region_desc(d, r).panels[i]).facts.accounts,
            ) by {
                lemma_desc_panel_at(d, r, i);
            }
        }
        if desc_admitted(d, homes, window) {
            lemma_described_admitted(d, base, homes, window);
        }
    }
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
    if spec_confined(w, homes, window) {
        assert forall|q: PanelId| #[trigger] w.now.info.contains_key(q) implies spec_admits(
            homes,
            window,
            w.now.info[q].facts.accounts,
        ) by {
            match w.now.info[q].facts.accounts {
                PanelAccounts::One(b) => {
                    assert(arrangement_names(w.now, b));
                    assert(spec_names(w, b));
                },
                _ => {},
            }
        }
    }
    if fresh(w, start) && arrangement_admitted(w.now, homes, window) {
        assert forall|b: AcctRef| #[trigger] spec_names(w, b) implies spec_at_home(
            homes,
            b,
            window,
        ) by {
            let q = choose|q: PanelId| #[trigger]
                w.now.info.contains_key(q) && bound_to(w.now.info[q].facts, b);
            assert(spec_admits(homes, window, w.now.info[q].facts.accounts));
        }
    }
    if is_single(w, start) {
        assert forall|b: AcctRef| #[trigger] arrangement_names(w.now, b) implies false by {
            let q = choose|q: PanelId| #[trigger]
                w.now.info.contains_key(q) && bound_to(w.now.info[q].facts, b);
            assert(q == w.now.focused_panel());
        }
        assert(!spec_names(w, a));
        assert forall|b: AcctRef| #[trigger] spec_names(w, b) implies spec_at_home(
            homes,
            b,
            window,
        ) by {
            assert(!arrangement_names(w.now, b));
        }
    }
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
    if w.now.info.contains_key(q) && bound_to(w.now.info[q].facts, a) {
        assert(arrangement_names(w.now, a));
        assert(spec_names(w, a));
    }
    if 0 <= i < w.closed.len() && bound_to(w.closed[i].facts, a) {
        assert(spec_names(w, a));
    }
    if 0 <= i < w.jumps.len() && bound_to(w.jumps[i], a) {
        assert(spec_names(w, a));
    }
    if 0 <= i < w.undo.len() && w.undo[i].info.contains_key(q) && bound_to(
        w.undo[i].info[q].facts,
        a,
    ) {
        assert(arrangement_names(w.undo[i], a));
        assert(spec_names(w, a));
    }
    if 0 <= i < w.redo.len() && w.redo[i].info.contains_key(q) && bound_to(
        w.redo[i].info[q].facts,
        a,
    ) {
        assert(arrangement_names(w.redo[i], a));
        assert(spec_names(w, a));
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

/// An arrangement of the undo stack after `x` was pushed names an account
/// only when one it held did, or `x`.
proof fn lemma_push_bounded_names(undo: Seq<LayoutModel>, x: LayoutModel, a: AcctRef, i: int)
    requires
        0 <= i < push_bounded(undo, x).len(),
        arrangement_names(push_bounded(undo, x)[i], a),
    ensures
        (exists|k: int| 0 <= k < undo.len() && arrangement_names(#[trigger] undo[k], a))
            || arrangement_names(x, a),
{
    if undo.len() >= UNDO_MAX {
        if i < undo.len() - 1 {
            assert(push_bounded(undo, x)[i] == undo[i + 1]);
        }
    } else if i < undo.len() {
        assert(push_bounded(undo, x)[i] == undo[i]);
    }
}

/// An arrangement loaded from a description has the panels the
/// description means.
proof fn lemma_loaded_now_info(m: LayoutModel, d: LayoutSpec)
    requires
        loaded_now(m, d),
    ensures
        m.info == described(d).info,
{
}

/// Entry `i` of region `r`'s panel table is the panel of index
/// `panel_base(d, r) + i` of the arrangement the description means.
proof fn lemma_desc_panel_at(d: LayoutSpec, r: Region, i: int)
    requires
        sizes_ok(d),
        0 <= i < region_desc(d, r).panels.len(),
    ensures
        described(d).info.contains_key(panel_id(panel_base(d, r) + i)),
        described(d).info[panel_id(panel_base(d, r) + i)].facts == region_desc(
            d,
            r,
        ).panels[i].facts,
{
    let k = panel_base(d, r) + i;
    assert(panel_region_of(d, k) == r);
    assert(panel_id(k).spec_raw() == k);
}

/// The panels a description means are admitted when the entries of its
/// tables are, and so are those of an arrangement with the same panels.
/// No index need be in range: every panel the description means is an
/// entry of one of its tables.
proof fn lemma_described_admitted(
    d: LayoutSpec,
    m: LayoutModel,
    homes: Seq<AccountHome>,
    window: ProfileRef,
)
    requires
        m.info == described(d).info,
        desc_admitted(d, homes, window),
    ensures
        arrangement_admitted(m, homes, window),
{
    assert forall|q: PanelId| #[trigger] m.info.contains_key(q) implies spec_admits(
        homes,
        window,
        m.info[q].facts.accounts,
    ) by {
        let k = q.spec_raw() as int;
        let r = panel_region_of(d, k);
        let i = k - panel_base(d, r);
        assert(0 <= i < region_desc(d, r).panels.len());
        assert(m.info[q] == desc_panel(d, k));
        assert(spec_admits(homes, window, region_desc(d, r).panels[i].facts.accounts));
    }
}

/// A merge of two descriptions whose tables hold only admitted panels
/// holds only admitted panels: each region's panels are those of one of
/// them, with their facts.
proof fn lemma_merged_admitted(
    d: LayoutSpec,
    f: LayoutSpec,
    mask: (bool, bool, bool, bool),
    plain: bool,
    homes: Seq<AccountHome>,
    window: ProfileRef,
)
    requires
        desc_admitted(d, homes, window),
        desc_admitted(f, homes, window),
    ensures
        desc_admitted(merged(d, f, mask, plain), homes, window),
{
    let m = merged(d, f, mask, plain);
    assert forall|r: Region, i: int| 0 <= i < region_desc(m, r).panels.len() implies spec_admits(
        homes,
        window,
        (#[trigger] region_desc(m, r).panels[i]).facts.accounts,
    ) by {
        match r {
            Region::Centre => {},
            Region::Left => {},
            Region::Right => {},
            Region::Bottom => {},
        }
        assert(region_desc(m, r) == merged_region(d, f, mask, plain, r));
        if kept(mask, r) {
            assert(region_desc(m, r).panels[i].facts == region_desc(d, r).panels[i].facts);
            assert(spec_admits(homes, window, region_desc(d, r).panels[i].facts.accounts));
        } else {
            assert(region_desc(m, r).panels[i].facts == region_desc(f, r).panels[i].facts);
            assert(spec_admits(homes, window, region_desc(f, r).panels[i].facts.accounts));
        }
    }
}

/// What `restore_session` gives was just made, and every panel of it is
/// admitted when every panel of both descriptions is; a session that is
/// well formed is loaded as written, so its panels are admitted exactly
/// when its tables are.
proof fn lemma_restored_is_admitted_as_its_descriptions(
    l: WorkspaceModel,
    case: SessionCase,
    rejected: Seq<(Region, LoadError)>,
    d: LayoutSpec,
    f: LayoutSpec,
    start: ContextKey,
    homes: Seq<AccountHome>,
    window: ProfileRef,
)
    requires
        session_restored(l, case, rejected, d, f, start),
    ensures
        fresh(l, start) || is_single(l, start),
        desc_admitted(d, homes, window) && desc_admitted(f, homes, window) ==> arrangement_admitted(
            l.now,
            homes,
            window,
        ),
        desc_wf(d) ==> (arrangement_admitted(l.now, homes, window) <==> desc_admitted(
            d,
            homes,
            window,
        )),
{
    let mask = passing(d, f);
    let main = merged(d, f, mask, false);
    let plain = merged(d, f, mask, true);
    let both = desc_admitted(d, homes, window) && desc_admitted(f, homes, window);
    if desc_wf(d) {
        lemma_lt50_a_description_is_admitted_as_its_tables_are(d, l.now, homes, window);
    } else if any_kept(mask) {
        if desc_wf(main) {
            if both {
                lemma_merged_admitted(d, f, mask, false, homes, window);
                lemma_loaded_now_info(l.now, main);
                lemma_described_admitted(main, l.now, homes, window);
            }
        } else if both {
            lemma_merged_admitted(d, f, mask, true, homes, window);
            lemma_loaded_now_info(l.now, plain);
            lemma_described_admitted(plain, l.now, homes, window);
        }
    } else if desc_wf(f) {
        if both {
            lemma_loaded_now_info(l.now, f);
            lemma_described_admitted(f, l.now, homes, window);
        }
    } else {
        assert forall|q: PanelId| #[trigger] l.now.info.contains_key(q) implies spec_admits(
            homes,
            window,
            l.now.info[q].facts.accounts,
        ) by {
            assert(q == l.now.focused_panel());
        }
    }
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

/// LT-50 (D110), in terms of sets: a load that drops keeps exactly the
/// panels it does not drop ([`load_drops`]), each with its facts, its
/// group and its group's region, and with its mark while the panel that
/// opened it stays. Any panel that joins is a start panel, made only when
/// every panel of the centre was dropped. No dock's size changes, and the
/// links are those of the panels and groups that stay. There is no zoom
/// (LT-12). A dock the drops emptied is hidden, a dock that holds focus
/// is shown if it was loaded hidden, and every other dock is as it was
/// loaded (WF-15). A load that changes nothing drops nothing, and a load
/// that drops nothing from a workspace without zoom, whose visibility
/// table holds the docks and nothing else, as every loader's result does,
/// changes nothing. (`wf` asks the table for the three docks only, and the
/// load rebuilds it over the docks, so a `Centre` entry would not stay.)
pub proof fn lemma_lt50_a_load_drops_exactly_what_it_should(
    l: WorkspaceModel,
    l2: WorkspaceModel,
    homes: Seq<AccountHome>,
    window: ProfileRef,
    named: spec_fn(PanelId) -> bool,
    dropped: Dropped,
)
    requires
        l.wf(),
        fresh(l, l.start),
        l.now.zoomed is None,
        dropped_on_load(l, l2, homes, window, named, dropped),
    ensures
        forall|q: PanelId| #[trigger]
            l.now.info.contains_key(q) ==> (l2.now.info.contains_key(q) <==> !load_drops(
                l.now,
                homes,
                window,
                named,
                q,
            )),
        forall|q: PanelId| #[trigger]
            l2.now.info.contains_key(q) && !l.now.info.contains_key(q) ==> l2.now.info[q].facts
                == start_facts(l.start) && drops_the_centre(l.now, homes, window, named),
        survivors_stay(l.now, l2.now),
        marks_stay(l.now, l2.now),
        l2.now.dock_size == l.now.dock_size,
        links_survive(l.now, l2.now),
        l2.now.zoomed is None,
        forall|r: Region|
            #![trigger l2.now.dock_visibility[r]]
            r !is Centre && l.now.roots.contains_key(r) && !l2.now.roots.contains_key(r)
                ==> l2.now.dock_visibility[r] is Hidden,
        forall|r: Region|
            #![trigger l2.now.dock_visibility[r]]
            r !is Centre && l2.now.nodes[l2.now.focus].region == r ==> l2.now.dock_visibility[r]
                == (if l.now.dock_visibility[r] is Hidden {
                Visibility::Shown
            } else {
                l.now.dock_visibility[r]
            }),
        forall|r: Region|
            #![trigger l2.now.dock_visibility[r]]
            r !is Centre && (l2.now.roots.contains_key(r) || !l.now.roots.contains_key(r))
                && l2.now.nodes[l2.now.focus].region != r ==> l2.now.dock_visibility[r]
                == l.now.dock_visibility[r],
        l2 == l ==> dropped.panels == 0,
        (forall|r: Region| #[trigger] l.now.dock_visibility.contains_key(r) <==> r !is Centre) ==> (
        dropped.panels == 0 ==> l2 == l),
{
    lemma_drops_keep(l, l2, homes, window, named, dropped);
    let (t, victims, m2) = choose|t: CloseTrace, victims: Seq<PanelId>, m2: LayoutModel|
        #![trigger drops_in_order(t, l.now, m2, victims, l.next_panel, l2.next_panel, l.start)]
        {
            &&& drop_list(l.now, homes, window, named, victims)
            &&& drops_in_order(t, l.now, m2, victims, l.next_panel, l2.next_panel, l.start)
            &&& l2.now == after_drops(l.now, m2)
            &&& dropped.panels == victims.len()
            &&& dropped.other_profile == other_profile_count(l.now, homes, window, victims)
        };
    assert(m2.wf());
    m2.lemma_region_root(m2.focus);
    if l2 == l && victims.len() > 0 {
        assert(victims.contains(victims[0]));
        assert(load_drops(l.now, homes, window, named, victims[0]));
    }
    if dropped.panels == 0 {
        assert forall|q: PanelId| !(#[trigger] load_drops(l.now, homes, window, named, q)) by {
            if load_drops(l.now, homes, window, named, q) {
                assert(victims.contains(q));
            }
        }
        let docks_only = forall|r: Region| #[trigger]
            l.now.dock_visibility.contains_key(r) <==> r !is Centre;
        if docks_only {
            lemma_after_no_drops(l.now);
            assert(l2.closed =~= l.closed);
            assert(l2.jumps =~= l.jumps);
            assert(l2.undo =~= l.undo);
            assert(l2.redo =~= l.redo);
            assert(l2 == l);
        }
    }
}

/// LT-50 (D110), D29: a load that drops every panel of the centre leaves
/// the centre one tab group, its root, that holds one start panel.
pub proof fn lemma_lt50_an_emptied_centre_gets_a_start_panel(
    l: WorkspaceModel,
    l2: WorkspaceModel,
    homes: Seq<AccountHome>,
    window: ProfileRef,
    named: spec_fn(PanelId) -> bool,
    dropped: Dropped,
)
    requires
        l.wf(),
        fresh(l, l.start),
        dropped_on_load(l, l2, homes, window, named, dropped),
        drops_the_centre(l.now, homes, window, named),
    ensures
        l2.now.roots.contains_key(Region::Centre),
        l2.now.is_group(l2.now.roots[Region::Centre]),
        exists|s: PanelId| #[trigger]
            l2.now.info.contains_key(s) && l2.now.tabs(l2.now.roots[Region::Centre]) == seq![s]
                && l2.now.info[s].facts == start_facts(l.start),
{
    lemma_drops_keep(l, l2, homes, window, named, dropped);
}

/// LT-50 (D110), LT-51: what a load that drops gives holds only accounts at
/// home in `window`, whatever the workspace it started from held.
pub proof fn lemma_lt51_a_load_that_drops_is_within_its_profile(
    l: WorkspaceModel,
    l2: WorkspaceModel,
    homes: Seq<AccountHome>,
    window: ProfileRef,
    named: spec_fn(PanelId) -> bool,
    dropped: Dropped,
)
    requires
        l.wf(),
        fresh(l, l.start),
        dropped_on_load(l, l2, homes, window, named, dropped),
    ensures
        arrangement_admitted(l2.now, homes, window),
        spec_confined(l2, homes, window),
{
    lemma_drops_keep(l, l2, homes, window, named, dropped);
}

} // verus!
