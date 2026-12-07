// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Space hierarchy paging: which account may page a space's hierarchy.
//!
//! Component 28 of [verification.md](../../../docs/verification.md),
//! properties SH-1 to SH-15. A space joined by several local accounts could
//! be paged through each of them, and their homeservers could correlate the
//! requests (D11). So a space browser pages `/hierarchy` only through the
//! account of its own context, and learns of the other accounts' membership
//! from their local room lists, without a request. "Browse as" another
//! account re-targets the panel, and from then on that account pages.
//!
//! The spaces module asks [`hierarchy_permit`] before each page it loads
//! and passes the permit to its paging call (D15). For a subspace it shows
//! in place it asks [`descendant_permit`] with the chain of children that
//! leads there from the panel's own space: the whole tree is paged through
//! the panel's one account (SH-5, SH-6). [`joined_by`] says which local
//! accounts have joined a row's room, from their joined sets alone (SH-7).
//! [`preview_source`] says whether a child's preview is read from the
//! account's own store or asked of its homeserver (SH-8).
//!
//! What a browser does with the rows it shows is decided here too, over the
//! lists it holds as plain data: whether a list is asked for a page
//! ([`may_ask_page`], SH-9), which list holds a room that is to be joined
//! ([`list_holding`], SH-10), what `Collapse` on a row drops
//! ([`collapse_target`], [`dropped_with`], SH-11), whether a row can be
//! removed from the browser's space ([`may_remove`], SH-12), whether a
//! row expands ([`expand_answer`], SH-13), whether a move of the selection
//! asks the browser's own list for a page ([`select_asks_page`], SH-14),
//! and what `Open` and `Join` do with the selected row ([`open_answer`],
//! [`join_answer`], SH-15).
//! Accounts are the layout's interned accounts, a space is the shell's
//! interned key and a room is the shell's cross-account identity, never a
//! room ID.
use crate::layout::AcctRef;
use crate::room_list::Membership;
use vstd::prelude::*;

verus! {

/// SH-1. Whether an account may page a space's hierarchy for a panel: the
/// panel is a space browser whose context is that account and that space.
pub closed spec fn spec_may_page(
    panel: Option<BrowserContext>,
    account: AcctRef,
    space: u64,
) -> bool {
    panel == Some(BrowserContext { account, space })
}

/// SH-3. The context of a space browser after "browse as": the same space,
/// through the chosen account.
pub closed spec fn spec_browse_as(panel: BrowserContext, account: AcctRef) -> BrowserContext {
    BrowserContext { account, space: panel.space }
}

/// SH-5. Whether a chain of links leads from the space `root` down to
/// `space` through pages of `account` alone: an empty chain when `space` is
/// `root` itself; otherwise the first link starts at `root`, each link's
/// child is the next link's parent, the last link ends at `space`, and every
/// link was listed by a page loaded through `account`.
pub closed spec fn spec_chain_leads(
    account: AcctRef,
    root: u64,
    chain: Seq<ChildLink>,
    space: u64,
) -> bool {
    if chain.len() == 0 {
        root == space
    } else {
        &&& chain[0].parent == root
        &&& chain[chain.len() - 1].child == space
        &&& forall|i: int| 0 <= i < chain.len() ==> (#[trigger] chain[i]).listed_by == account
        &&& forall|i: int|
            0 <= i < chain.len() - 1 ==> (#[trigger] chain[i]).child == chain[i + 1].parent
    }
}

/// SH-5. Whether an account may page the hierarchy of `space` for a panel
/// that shows it as a descendant of the panel's own space: the panel is a
/// space browser whose context is that account, and the chain leads from the
/// panel's space to `space` through that account's pages.
pub closed spec fn spec_may_page_descendant(
    panel: Option<BrowserContext>,
    account: AcctRef,
    space: u64,
    chain: Seq<ChildLink>,
) -> bool {
    panel matches Some(context) && context.account == account && spec_chain_leads(
        account,
        context.space,
        chain,
        space,
    )
}

/// SH-7. Whether an account's joined set holds a room.
pub closed spec fn spec_has_joined(entry: JoinedRooms, room: u64) -> bool {
    entry.rooms@.contains(room)
}

/// SH-7. The local accounts that have joined a room: of the accounts
/// listed, those whose joined set holds the room, in the order listed.
pub closed spec fn spec_joined_by(accounts: Seq<JoinedRooms>, room: u64) -> Seq<AcctRef>
    decreases accounts.len(),
{
    if accounts.len() == 0 {
        Seq::empty()
    } else {
        let rest = spec_joined_by(accounts.drop_last(), room);
        if spec_has_joined(accounts.last(), room) {
            rest.push(accounts.last().account)
        } else {
            rest
        }
    }
}

/// SH-8. Whether a child's preview is read from the account's own store:
/// when the account has joined the room, or is banned from it.
pub closed spec fn spec_previews_from_store(membership: Option<Membership>) -> bool {
    membership == Some(Membership::Joined) || membership == Some(Membership::Banned)
}

/// SH-9. Whether a list is asked for its next page: it has more to give
/// and no page of it is being loaded.
pub closed spec fn spec_may_ask_page(paging: ListPaging) -> bool {
    paging == (ListPaging::Idle { end: false }) || paging is Failed
}

/// The list a row stands in, as an answer: the browser's own for `None`,
/// and otherwise the expansion of that number.
pub closed spec fn spec_held_by(list: Option<u64>) -> HeldBy {
    match list {
        None => HeldBy::Own,
        Some(number) => HeldBy::Expansion(number),
    }
}

/// SH-10. The list that holds a room: that of the first row shown that
/// names the room, or nothing when no row does.
pub closed spec fn spec_list_holding(rows: Seq<ShownRow>, room: u64) -> HeldBy
    decreases rows.len(),
{
    if rows.len() == 0 {
        HeldBy::Nothing
    } else if rows[0].room == room {
        spec_held_by(rows[0].list)
    } else {
        spec_list_holding(rows.drop_first(), room)
    }
}

/// SH-11. What `Collapse` on a row drops: the row's own expansion when the
/// row is an expanded subspace; otherwise the expansion whose list holds
/// the row, which then gets the selection; and nothing for a row of the
/// browser's own list that is not expanded.
pub closed spec fn spec_collapse_target(own: Option<u64>, list: Option<u64>) -> Option<
    CollapseTarget,
> {
    match own {
        Some(number) => Some(CollapseTarget { number, selects_parent: false }),
        None => match list {
            Some(number) => Some(CollapseTarget { number, selects_parent: true }),
            None => None,
        },
    }
}

/// SH-11. The expansions dropped among the first `n` when the expansion
/// numbered `target` collapses, by their numbers and in the order listed:
/// the target, and each expansion whose row stands in the list of one
/// dropped before it.
pub closed spec fn spec_dropped(expanded: Seq<Expanded>, target: u64, n: nat) -> Seq<u64>
    decreases n,
{
    if n == 0 || n > expanded.len() {
        Seq::empty()
    } else {
        let before = spec_dropped(expanded, target, (n - 1) as nat);
        let expansion = expanded[n - 1];
        if expansion.number == target || (expansion.parent matches Some(parent) && before.contains(
            parent,
        )) {
            before.push(expansion.number)
        } else {
            before
        }
    }
}

/// SH-12. Whether a row can be removed from the browser's own space: only
/// a row of the browser's own list, which a page of that space listed.
pub closed spec fn spec_may_remove(list: Option<u64>) -> bool {
    list is None
}

/// SH-13. What `Expand` on a row does: only a subspace expands, and one
/// that is shown in place already stays as it is.
pub closed spec fn spec_expand_answer(is_space: bool, expanded: bool) -> ExpandAnswer {
    if !is_space {
        ExpandAnswer::NotASpace
    } else if expanded {
        ExpandAnswer::AlreadyShown
    } else {
        ExpandAnswer::Expand
    }
}

/// SH-14. Whether a move of the selection asks the browser's own list for
/// its next page: no row shown stands after the row the selection rests on.
/// That is the last row shown, any place beyond it, and every place in a
/// browser that shows no row.
pub closed spec fn spec_select_asks_page(selection: usize, shown: usize) -> bool {
    selection + 1 >= shown
}

/// SH-15. What `Open` on the selected row does: nothing without a row; a
/// subspace opens in a browser of its own, whatever the account's
/// membership of it; a room the account has joined opens its timeline; and
/// every other room asks whether to join it first.
pub closed spec fn spec_open_answer(selected: Option<SelectedChild>) -> OpenAnswer {
    match selected {
        None => OpenAnswer::NothingSelected,
        Some(child) => if child.is_space {
            OpenAnswer::Browser
        } else if child.membership == Some(Membership::Joined) {
            OpenAnswer::Timeline
        } else {
            OpenAnswer::AskJoin
        },
    }
}

/// SH-15. What `Join` on the selected row does: nothing without a row; a
/// room or space the account has joined is not joined again; every other
/// one asks whether to join it.
pub closed spec fn spec_join_answer(selected: Option<SelectedChild>) -> JoinAnswer {
    match selected {
        None => JoinAnswer::NothingSelected,
        Some(child) => if child.membership == Some(Membership::Joined) {
            JoinAnswer::AlreadyJoined
        } else {
            JoinAnswer::AskJoin
        },
    }
}

/// One link of the chain a space browser holds from its own space down to a
/// subspace it shows in place: a space, a child that a page of that space's
/// hierarchy listed, and the account the page was loaded through.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ChildLink {
    /// The space whose hierarchy listed the child, as an interned key.
    pub parent: u64,
    /// The child space, as an interned key.
    pub child: u64,
    /// The account whose page listed the child.
    pub listed_by: AcctRef,
}

/// The rooms one local account has joined, as the shell's cross-account
/// room identities: one identity for one room, whichever account sees it.
pub struct JoinedRooms {
    /// The account.
    pub account: AcctRef,
    /// The identities of the rooms and spaces it has joined, read from its
    /// local room list.
    pub rooms: Vec<u64>,
}

/// The context of a space browser panel: an account and a space.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct BrowserContext {
    /// The panel's account.
    pub account: AcctRef,
    /// The space the panel shows, as an interned key.
    pub space: u64,
}

/// The permission to load one page of a space's hierarchy through an
/// account. Its fields are private and it cannot be copied: the only way to
/// one is [`hierarchy_permit`], and the paging call takes it by value.
pub struct HierarchyPermit {
    /// The account the page is loaded through.
    account: AcctRef,
    /// The space whose hierarchy is paged.
    space: u64,
}

impl View for HierarchyPermit {
    type V = BrowserContext;

    closed spec fn view(&self) -> BrowserContext {
        BrowserContext { account: self.account, space: self.space }
    }
}

impl HierarchyPermit {
    /// The account the page is loaded through.
    pub fn account(&self) -> (account: AcctRef)
        ensures
            account == self@.account,
    {
        self.account
    }

    /// The space whose hierarchy is paged.
    pub fn space(&self) -> (space: u64)
        ensures
            space == self@.space,
    {
        self.space
    }
}

/// Where the paging of one list of a space browser stands: the browser's
/// own space's list, or that of a subspace it shows in place.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ListPaging {
    /// No page is being loaded; `end` says whether the last page was
    /// reached.
    Idle {
        /// Whether the list has no further page.
        end: bool,
    },
    /// A page is being loaded.
    Loading,
    /// The last page asked for failed.
    Failed,
}

/// A subspace a space browser shows in place.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Expanded {
    /// The number its own list is paged under.
    pub number: u64,
    /// The list that holds its row: the number of the expansion whose page
    /// listed it, or `None` for the browser's own space.
    pub parent: Option<u64>,
}

/// One row a space browser shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ShownRow {
    /// The list that holds the row: the number of the expansion whose page
    /// listed it, or `None` for the browser's own space.
    pub list: Option<u64>,
    /// The row's room, as the browsing account's interned key.
    pub room: u64,
}

/// Which list of a space browser holds a room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HeldBy {
    /// No row shown names the room.
    Nothing,
    /// The browser's own space's list.
    Own,
    /// The list of the expansion of this number.
    Expansion(u64),
}

/// What `Collapse` on a row drops.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CollapseTarget {
    /// The expansion that collapses, by its number.
    pub number: u64,
    /// Whether the selection moves to that expansion's own row: the row
    /// `Collapse` ran on was one of its children and is gone.
    pub selects_parent: bool,
}

/// What `Expand` on a row does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ExpandAnswer {
    /// The row's subspace is shown in place.
    Expand,
    /// It is shown in place already: nothing changes.
    AlreadyShown,
    /// The row is no subspace: nothing expands.
    NotASpace,
}

/// Where the preview of a space's child comes from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PreviewSource {
    /// The account's own store: nothing is requested.
    Store,
    /// The room summary endpoint of the account's homeserver.
    Summary,
}

/// The row a space browser's selection rests on, as `Open` and `Join` read
/// it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SelectedChild {
    /// Whether the row's room is a space.
    pub is_space: bool,
    /// The browsing account's membership of the room, or `None` for a room
    /// its client does not hold.
    pub membership: Option<Membership>,
}

/// What `Open` on a space browser's selected row does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OpenAnswer {
    /// No row is selected: nothing opens.
    NothingSelected,
    /// The row is a subspace: it opens in a space browser of its own.
    Browser,
    /// The row is a room the account has joined: its timeline opens.
    Timeline,
    /// The row is a room the account has not joined: the browser asks
    /// whether to join it, and opens nothing.
    AskJoin,
}

/// What `Join` on a space browser's selected row does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum JoinAnswer {
    /// No row is selected: nothing is joined.
    NothingSelected,
    /// The account has joined the row's room already: it is not joined
    /// again.
    AlreadyJoined,
    /// The browser asks whether to join the row's room.
    AskJoin,
}

/// Decides whether `account` may load a page of the hierarchy of `space`
/// for a panel, whose space-browser context is `panel`, or `None` for a
/// panel that is no space browser or names no single account.
///
/// - SH-1: a permit is issued exactly when the panel's context is that
///   account and that space, and it names them.
/// - SH-2: so for one panel at most one account gets a permit, and a panel
///   without a space-browser context gets none.
/// - SH-4: the function has no precondition and never panics.
pub fn hierarchy_permit(panel: Option<BrowserContext>, account: AcctRef, space: u64) -> (permit:
    Option<HierarchyPermit>)
    ensures
// SH-1. Only the panel's own account, for the panel's own space.

        permit is Some <==> spec_may_page(panel, account, space),
        permit is Some <==> (panel matches Some(context) && context.account == account
            && context.space == space),
        permit matches Some(issued) ==> issued@ == (BrowserContext { account, space }) && panel
            == Some(issued@),
        // SH-2. No context, no permit.
        panel is None ==> permit is None,
{
    match panel {
        Some(context) => {
            if context.account.same(account) && context.space == space {
                Some(HierarchyPermit { account, space })
            } else {
                None
            }
        },
        None => None,
    }
}

/// Decides the context of a space browser after "browse as": the same
/// space, through the chosen account.
///
/// SH-3: from then on only the chosen account may page for the panel. The
/// function has no precondition and never panics.
pub fn browse_as(panel: BrowserContext, account: AcctRef) -> (next: BrowserContext)
    ensures
        next == spec_browse_as(panel, account),
        next.account == account,
        next.space == panel.space,
{
    BrowserContext { account, space: panel.space }
}

/// Decides whether `account` may load a page of the hierarchy of `space`
/// for a panel that shows `space` in place, as a descendant of the panel's
/// own space. `panel` is the panel's space-browser context, or `None`.
/// `chain` is what the browser holds from its own space down to `space`:
/// each link a child that a page listed, with the account whose page it was.
/// An empty chain asks about the panel's own space.
///
/// - SH-5: a permit is issued exactly when the panel's context is that
///   account and the chain leads from the panel's space to `space`, link to
///   link, through pages that account loaded. It names that account and
///   `space`.
/// - SH-6: so every page of the tree a panel shows is loaded through the
///   panel's one account, a link another account's page listed never grants
///   a permit, and a panel without a space-browser context gets none.
/// - SH-4: the function has no precondition and never panics.
pub fn descendant_permit(
    panel: Option<BrowserContext>,
    account: AcctRef,
    space: u64,
    chain: &[ChildLink],
) -> (permit: Option<HierarchyPermit>)
    ensures
        permit is Some <==> spec_may_page_descendant(panel, account, space, chain@),
        permit matches Some(issued) ==> issued@ == (BrowserContext { account, space }) && (
        panel matches Some(context) && context.account == account),
        // The panel's own space is the empty chain: SH-1's answer.
        chain@.len() == 0 ==> (permit is Some <==> spec_may_page(panel, account, space)),
        // SH-6. No context, no permit; and no permit over another account's
        // page.
        panel is None ==> permit is None,
        (exists|i: int| 0 <= i < chain@.len() && (#[trigger] chain@[i]).listed_by != account)
            ==> permit is None,
{
    match panel {
        Some(context) => {
            if context.account.same(account) && chain_leads(account, context.space, chain, space) {
                Some(HierarchyPermit { account, space })
            } else {
                None
            }
        },
        None => None,
    }
}

/// Whether a chain of links leads from the space `root` down to `space`
/// through pages of `account` alone (SH-5).
fn chain_leads(account: AcctRef, root: u64, chain: &[ChildLink], space: u64) -> (leads: bool)
    ensures
        leads == spec_chain_leads(account, root, chain@, space),
{
    let n = chain.len();
    if n == 0 {
        return root == space;
    }
    // The parent the next link must have: the root, then each link's child.

    let mut expected = root;
    let mut i: usize = 0;
    while i < n
        invariant
            n == chain@.len(),
            0 < n,
            i <= n,
            forall|j: int| 0 <= j < i ==> (#[trigger] chain@[j]).listed_by == account,
            forall|j: int| 0 <= j < i - 1 ==> (#[trigger] chain@[j]).child == chain@[j + 1].parent,
            i == 0 ==> expected == root,
            i > 0 ==> expected == chain@[i - 1].child && chain@[0].parent == root,
        decreases n - i,
    {
        let link = chain[i];
        if link.parent != expected || !link.listed_by.same(account) {
            proof {
                // The link at `i` breaks the chain: it starts elsewhere than
                // the link before it ends, or another account listed it.
                if link.parent != expected && i > 0 {
                    assert(chain@[i - 1].child != chain@[(i - 1) + 1].parent);
                }
            }
            return false;
        }
        expected = link.child;
        i += 1;
    }
    expected == space
}

/// Whether a list of room identities holds `room`.
fn holds_room(rooms: &[u64], room: u64) -> (r: bool)
    ensures
        r == rooms@.contains(room),
{
    let mut j: usize = 0;
    while j < rooms.len()
        invariant
            j <= rooms@.len(),
            forall|k: int| 0 <= k < j ==> rooms@[k] != room,
        decreases rooms@.len() - j,
    {
        if rooms[j] == room {
            return true;
        }
        j += 1;
    }
    false
}

/// Decides which local accounts a space browser's row shows as joined: of
/// `accounts`, the profile's accounts in registry order with the rooms each
/// has joined, those whose joined set holds `room`. The identities are the
/// shell's and compare rooms across accounts.
///
/// SH-7: the answer names exactly the accounts whose joined set holds the
/// room, once for each entry, in the order they were listed. It is computed
/// from the lists alone, so no account's homeserver is asked (D11). The
/// function has no precondition and never panics.
pub fn joined_by(accounts: &[JoinedRooms], room: u64) -> (joined: Vec<AcctRef>)
    ensures
        joined@ == spec_joined_by(accounts@, room),
        joined@.len() <= accounts@.len(),
{
    let mut out: Vec<AcctRef> = Vec::new();
    let mut i: usize = 0;
    proof {
        assert(accounts@.take(0) =~= Seq::<JoinedRooms>::empty());
    }
    while i < accounts.len()
        invariant
            i <= accounts@.len(),
            out@ == spec_joined_by(accounts@.take(i as int), room),
            out@.len() <= i,
        decreases accounts@.len() - i,
    {
        let entry = &accounts[i];
        proof {
            let next = accounts@.take(i + 1);
            assert(next.drop_last() =~= accounts@.take(i as int));
            assert(next.last() == accounts@[i as int]);
        }
        if holds_room(entry.rooms.as_slice(), room) {
            out.push(entry.account);
        }
        i += 1;
    }
    proof {
        assert(accounts@.take(accounts@.len() as int) =~= accounts@);
    }
    out
}

/// Decides where the preview of a space's child comes from, given the
/// account's membership of the room, or `None` for a room its client does
/// not hold.
///
/// SH-8: the account's own store exactly for a room it has joined or is
/// banned from, so that nothing is requested for a room the account already
/// holds; the summary endpoint for every other room. The function has no
/// precondition and never panics.
pub fn preview_source(membership: Option<Membership>) -> (source: PreviewSource)
    ensures
        source is Store <==> spec_previews_from_store(membership),
        membership == Some(Membership::Joined) ==> source is Store,
        membership == Some(Membership::Banned) ==> source is Store,
        membership is None ==> source is Summary,
{
    if let Some(known) = membership {
        if matches!(known, Membership::Joined | Membership::Banned) {
            PreviewSource::Store
        } else {
            PreviewSource::Summary
        }
    } else {
        PreviewSource::Summary
    }
}

/// Decides whether a list of a space browser is asked for its next page,
/// from where its paging stands.
///
/// SH-9: only a list that has more to give and is not loading. While a
/// page of it is being loaded none is asked, so one list never has two
/// pages on their way; a list at its end is not asked again; and a list
/// whose last page failed may be asked again. Which account may load the
/// page is the permit's matter (SH-1, SH-5). The function has no
/// precondition and never panics.
pub fn may_ask_page(paging: ListPaging) -> (asks: bool)
    ensures
        asks == spec_may_ask_page(paging),
        paging is Loading ==> !asks,
        paging == (ListPaging::Idle { end: true }) ==> !asks,
        paging == (ListPaging::Idle { end: false }) ==> asks,
        paging is Failed ==> asks,
{
    matches!(paging, ListPaging::Idle { end: false } | ListPaging::Failed)
}

/// Decides which list of a space browser holds `room`, from the rows the
/// browser shows, in their order. A join of the room goes through that
/// list, whose page names the servers to join over.
///
/// SH-10: the list of the first row shown that names the room: the
/// browser's own, or that of the expansion whose page listed the row.
/// Where no row names the room the answer is nothing, and nothing is
/// joined. The function has no precondition and never panics.
pub fn list_holding(rows: &[ShownRow], room: u64) -> (held: HeldBy)
    ensures
        held == spec_list_holding(rows@, room),
        held is Nothing <==> forall|i: int|
            0 <= i < rows@.len() ==> (#[trigger] rows@[i]).room != room,
        !(held is Nothing) ==> exists|i: int|
            0 <= i < rows@.len() && (#[trigger] rows@[i]).room == room && held == spec_held_by(
                rows@[i].list,
            ) && forall|j: int| 0 <= j < i ==> (#[trigger] rows@[j]).room != room,
{
    let mut at: usize = 0;
    proof {
        assert(rows@.subrange(0, rows@.len() as int) =~= rows@);
    }
    while at < rows.len()
        invariant
            at <= rows@.len(),
            forall|j: int| 0 <= j < at ==> (#[trigger] rows@[j]).room != room,
            spec_list_holding(rows@, room) == spec_list_holding(
                rows@.subrange(at as int, rows@.len() as int),
                room,
            ),
        decreases rows@.len() - at,
    {
        let row = rows[at];
        proof {
            let rest = rows@.subrange(at as int, rows@.len() as int);
            assert(rest[0] == rows@[at as int]);
            assert(rest.drop_first() =~= rows@.subrange(at + 1, rows@.len() as int));
        }
        if row.room == room {
            return match row.list {
                None => HeldBy::Own,
                Some(number) => HeldBy::Expansion(number),
            };
        }
        at += 1;
    }
    proof {
        assert(rows@.subrange(at as int, rows@.len() as int) =~= Seq::<ShownRow>::empty());
    }
    HeldBy::Nothing
}

/// Decides what `Collapse` on the selected row drops. `own` is the number
/// of the row's own expansion, when the row is a subspace shown in place,
/// and `list` the list that holds the row: an expansion's number, or `None`
/// for the browser's own space.
///
/// SH-11: an expanded subspace collapses itself, and the selection stays
/// on its row. Any other row shown in place collapses the expansion that
/// lists it, and the selection moves to that expansion's row. A row of the
/// browser's own list that is not expanded collapses nothing. The function
/// has no precondition and never panics.
pub fn collapse_target(own: Option<u64>, list: Option<u64>) -> (target: Option<CollapseTarget>)
    ensures
        target == spec_collapse_target(own, list),
        target is None <==> own is None && list is None,
        own matches Some(number) ==> target == Some(
            CollapseTarget { number, selects_parent: false },
        ),
        own is None ==> (list matches Some(number) ==> target == Some(
            CollapseTarget { number, selects_parent: true },
        )),
{
    match (own, list) {
        (Some(number), _) => Some(CollapseTarget { number, selects_parent: false }),
        (None, Some(number)) => Some(CollapseTarget { number, selects_parent: true }),
        (None, None) => None,
    }
}

/// Decides which expansions of a space browser are dropped when the one
/// numbered `target` collapses. `expanded` holds the browser's expansions
/// in the order they were made, so each stands after the one that lists
/// its row.
///
/// SH-11: the answer names, in that order, the target and every expansion
/// whose row stands in the list of one dropped before it: the whole of
/// what is shown under the target, and nothing else. The function has no
/// precondition and never panics.
pub fn dropped_with(expanded: &[Expanded], target: u64) -> (dropped: Vec<u64>)
    ensures
        dropped@ == spec_dropped(expanded@, target, expanded@.len()),
        dropped@.len() <= expanded@.len(),
{
    let mut dropped: Vec<u64> = Vec::new();
    let mut at: usize = 0;
    while at < expanded.len()
        invariant
            at <= expanded@.len(),
            dropped@ == spec_dropped(expanded@, target, at as nat),
            dropped@.len() <= at,
        decreases expanded@.len() - at,
    {
        let expansion = expanded[at];
        let under = match expansion.parent {
            Some(parent) => holds_room(dropped.as_slice(), parent),
            None => false,
        };
        if expansion.number == target || under {
            dropped.push(expansion.number);
        }
        at += 1;
    }
    dropped
}

/// Decides whether the selected row can be removed from the browser's own
/// space. `list` is the list that holds the row: an expansion's number, or
/// `None` for the browser's own space.
///
/// SH-12: only a row of the browser's own list. A row shown in place is a
/// child of a subspace, which the edit of the browser's space does not
/// name. The function has no precondition and never panics.
pub fn may_remove(list: Option<u64>) -> (may: bool)
    ensures
        may == spec_may_remove(list),
        may <==> list is None,
{
    list.is_none()
}

/// Decides what `Expand` on the selected row does, from whether the row is
/// a space and whether it is shown in place already.
///
/// SH-13: only a subspace expands, and only once: a row that is no space
/// expands nothing, and a subspace shown in place stays as it is. The
/// function has no precondition and never panics.
pub fn expand_answer(is_space: bool, expanded: bool) -> (answer: ExpandAnswer)
    ensures
        answer == spec_expand_answer(is_space, expanded),
        answer is Expand <==> is_space && !expanded,
        !is_space ==> answer is NotASpace,
{
    if !is_space {
        ExpandAnswer::NotASpace
    } else if expanded {
        ExpandAnswer::AlreadyShown
    } else {
        ExpandAnswer::Expand
    }
}

/// Decides whether a move of a space browser's selection asks the browser's
/// own list for its next page. `selection` is where the selection rests
/// after the move, counted from zero over the rows shown, and `shown` is
/// how many rows the browser shows, the rows of its expansions included.
///
/// SH-14: a page is asked exactly when no row shown stands after the
/// selection: it rests on the last row, or beyond it, or the browser shows
/// no row. While a row stands after it nothing is asked. The list asked is
/// the browser's own, also when the last row stands in a subspace's list,
/// and whether that list is asked at all is SH-9's answer. The function has
/// no precondition and never panics.
pub fn select_asks_page(selection: usize, shown: usize) -> (asks: bool)
    ensures
        asks == spec_select_asks_page(selection, shown),
        asks <==> selection + 1 >= shown,
        shown == 0 ==> asks,
        selection + 1 < shown ==> !asks,
{
    shown == 0 || selection >= shown - 1
}

/// Whether a membership is that of an account that has joined (SH-15).
fn has_joined(membership: Option<Membership>) -> (joined: bool)
    ensures
        joined == (membership == Some(Membership::Joined)),
{
    matches!(membership, Some(Membership::Joined))
}

/// Decides what `Open` on a space browser's selected row does. `selected`
/// is the row the selection rests on, or `None` when the browser shows no
/// row.
///
/// SH-15: without a row nothing opens. A subspace opens in a space browser
/// of its own, whatever the account's membership of it. A room opens its
/// timeline exactly when the account has joined it. Every other room, one
/// the account's client does not hold included, asks whether to join it and
/// opens nothing: no timeline opens for a room the account has not joined,
/// and no answer joins a room. The function has no precondition and never
/// panics.
pub fn open_answer(selected: Option<SelectedChild>) -> (answer: OpenAnswer)
    ensures
        answer == spec_open_answer(selected),
        answer is NothingSelected <==> selected is None,
        selected matches Some(child) ==> (answer is Browser <==> child.is_space),
        answer is Timeline <==> (selected matches Some(child) && !child.is_space && child.membership
            == Some(Membership::Joined)),
        answer is AskJoin <==> (selected matches Some(child) && !child.is_space && child.membership
            != Some(Membership::Joined)),
{
    match selected {
        None => OpenAnswer::NothingSelected,
        Some(child) => {
            if child.is_space {
                OpenAnswer::Browser
            } else if has_joined(child.membership) {
                OpenAnswer::Timeline
            } else {
                OpenAnswer::AskJoin
            }
        },
    }
}

/// Decides what `Join` on a space browser's selected row does. `selected`
/// is the row the selection rests on, or `None` when the browser shows no
/// row.
///
/// SH-15: without a row nothing is joined. A room or subspace the account
/// has joined is not joined again. Every other one asks whether to join it:
/// the join itself waits for the user's confirmation. The function has no
/// precondition and never panics.
pub fn join_answer(selected: Option<SelectedChild>) -> (answer: JoinAnswer)
    ensures
        answer == spec_join_answer(selected),
        answer is NothingSelected <==> selected is None,
        answer is AlreadyJoined <==> (selected matches Some(child) && child.membership == Some(
            Membership::Joined,
        )),
        answer is AskJoin <==> (selected matches Some(child) && child.membership != Some(
            Membership::Joined,
        )),
{
    match selected {
        None => JoinAnswer::NothingSelected,
        Some(child) => {
            if has_joined(child.membership) {
                JoinAnswer::AlreadyJoined
            } else {
                JoinAnswer::AskJoin
            }
        },
    }
}

/// SH-1. Only the panel's account: an account may page a space's hierarchy
/// for a panel exactly when the panel's context is that account and that
/// space. Another account that has joined the space may not.
pub proof fn lemma_sh1_only_the_panels_account(
    panel: Option<BrowserContext>,
    account: AcctRef,
    space: u64,
)
    ensures
        spec_may_page(panel, account, space) <==> (panel matches Some(context) && context.account
            == account && context.space == space),
        !spec_may_page(None, account, space),
{
}

/// SH-2. One account a panel: whatever the panel's context, at most one
/// account may page for it, and for one space only. So one panel never
/// pages the same hierarchy through two accounts.
pub proof fn lemma_sh2_at_most_one_account(
    panel: Option<BrowserContext>,
    first: AcctRef,
    first_space: u64,
    second: AcctRef,
    second_space: u64,
)
    ensures
        spec_may_page(panel, first, first_space) && spec_may_page(panel, second, second_space)
            ==> first == second && first_space == second_space,
{
}

/// SH-3. Browse as: after the panel is re-targeted to an account, that
/// account may page the panel's space and no other account may.
pub proof fn lemma_sh3_browse_as_retargets(
    panel: BrowserContext,
    chosen: AcctRef,
    account: AcctRef,
    space: u64,
)
    ensures
        spec_browse_as(panel, chosen) == (BrowserContext { account: chosen, space: panel.space }),
        spec_may_page(Some(spec_browse_as(panel, chosen)), account, space) <==> account == chosen
            && space == panel.space,
{
}

/// SH-5. A descendant is paged over the panel's own chain: an account may
/// page a descendant exactly when it is the panel's account and the chain
/// leads from the panel's space to the descendant through its own pages.
/// The empty chain is the panel's own space, where SH-1 answers. A chain
/// that is not empty starts at the panel's space, ends at the descendant,
/// joins link to link, and holds no link that another account's page listed.
pub proof fn lemma_sh5_a_descendant_is_paged_over_the_panels_chain(
    panel: Option<BrowserContext>,
    account: AcctRef,
    space: u64,
    chain: Seq<ChildLink>,
    i: int,
)
    ensures
        spec_may_page_descendant(panel, account, space, chain) <==> (panel matches Some(context)
            && context.account == account && spec_chain_leads(
            account,
            context.space,
            chain,
            space,
        )),
        spec_may_page_descendant(panel, account, space, Seq::empty()) <==> spec_may_page(
            panel,
            account,
            space,
        ),
        !spec_may_page_descendant(None, account, space, chain),
        spec_may_page_descendant(panel, account, space, chain) && chain.len() > 0 ==> {
            &&& chain[0].parent == panel->Some_0.space
            &&& chain[chain.len() - 1].child == space
            &&& 0 <= i < chain.len() ==> chain[i].listed_by == account
            &&& 0 <= i < chain.len() - 1 ==> chain[i].child == chain[i + 1].parent
        },
        0 <= i < chain.len() && chain[i].listed_by != account ==> !spec_may_page_descendant(
            panel,
            account,
            space,
            chain,
        ),
{
}

/// SH-6. One account for the whole tree: whatever the panel's context, and
/// whichever spaces and chains are asked about, at most one account may
/// page for the panel, its own or a descendant's hierarchy alike. So one
/// panel never pages any part of a tree through two accounts.
pub proof fn lemma_sh6_one_account_for_the_whole_tree(
    panel: Option<BrowserContext>,
    first: AcctRef,
    first_space: u64,
    first_chain: Seq<ChildLink>,
    second: AcctRef,
    second_space: u64,
    second_chain: Seq<ChildLink>,
)
    ensures
        spec_may_page_descendant(panel, first, first_space, first_chain)
            && spec_may_page_descendant(panel, second, second_space, second_chain) ==> first
            == second,
        spec_may_page(panel, first, first_space) && spec_may_page_descendant(
            panel,
            second,
            second_space,
            second_chain,
        ) ==> first == second,
{
}

/// SH-7. Exactly the accounts that joined, in the order listed. An entry
/// whose joined set holds the room has its account in the answer, and every
/// account in the answer is that of such an entry. The answer for the first
/// `k` entries is the start of the answer for all of them, so the accounts
/// come in the order they were listed, and it never holds more accounts than
/// were listed.
pub proof fn lemma_sh7_exactly_the_accounts_that_joined(
    accounts: Seq<JoinedRooms>,
    room: u64,
    k: int,
    account: AcctRef,
)
    ensures
        spec_has_joined(accounts[k], room) <==> accounts[k].rooms@.contains(room),
        0 <= k < accounts.len() && spec_has_joined(accounts[k], room) ==> spec_joined_by(
            accounts,
            room,
        ).contains(accounts[k].account),
        spec_joined_by(accounts, room).contains(account) ==> exists|j: int|
            0 <= j < accounts.len() && (#[trigger] accounts[j]).account == account
                && spec_has_joined(accounts[j], room),
        0 <= k <= accounts.len() ==> spec_joined_by(accounts.take(k), room).is_prefix_of(
            spec_joined_by(accounts, room),
        ),
        spec_joined_by(accounts, room).len() <= accounts.len(),
    decreases accounts.len(),
{
    if accounts.len() > 0 {
        let rest = accounts.drop_last();
        let last = accounts.last();
        let before = spec_joined_by(rest, room);
        let all = spec_joined_by(accounts, room);
        lemma_sh7_exactly_the_accounts_that_joined(rest, room, k, account);
        // Every entry that joined is named.
        if 0 <= k < accounts.len() && spec_has_joined(accounts[k], room) {
            if k == accounts.len() - 1 {
                assert(all == before.push(last.account));
                assert(all[all.len() - 1] == last.account);
            } else {
                assert(rest[k] == accounts[k]);
                assert(before.contains(accounts[k].account));
                let at = choose|at: int|
                    0 <= at < before.len() && before[at] == accounts[k].account;
                assert(all[at] == accounts[k].account);
            }
        }
        // Every account named is that of an entry that joined.

        if all.contains(account) {
            let at = choose|at: int| 0 <= at < all.len() && all[at] == account;
            if at < before.len() {
                assert(before[at] == account);
                assert(before.contains(account));
                let j = choose|j: int|
                    0 <= j < rest.len() && (#[trigger] rest[j]).account == account
                        && spec_has_joined(rest[j], room);
                assert(accounts[j] == rest[j]);
            } else {
                assert(accounts[accounts.len() - 1] == last);
            }
        }
        // The answer for a prefix is a prefix of the answer.

        if 0 <= k <= accounts.len() {
            if k == accounts.len() {
                assert(accounts.take(k) =~= accounts);
            } else {
                assert(accounts.take(k) =~= rest.take(k));
                assert(before.is_prefix_of(all));
            }
        }
    } else {
        if 0 <= k <= accounts.len() {
            assert(accounts.take(k) =~= accounts);
        }
    }
}

/// SH-8. A preview comes from the store for a joined room and a banned one,
/// and from the summary endpoint for a room the client does not hold, has
/// left, is invited to or has knocked on.
pub proof fn lemma_sh8_the_store_answers_for_a_joined_or_banned_room(membership: Option<Membership>)
    ensures
        spec_previews_from_store(membership) <==> membership == Some(Membership::Joined)
            || membership == Some(Membership::Banned),
        !spec_previews_from_store(None),
        !spec_previews_from_store(Some(Membership::Left)),
        !spec_previews_from_store(Some(Membership::Invited)),
        !spec_previews_from_store(Some(Membership::Knocked)),
{
}

/// SH-9. A page is asked only of a list that has more and is not loading.
pub proof fn lemma_sh9_no_page_while_one_loads(paging: ListPaging)
    ensures
        spec_may_ask_page(paging) <==> paging == (ListPaging::Idle { end: false })
            || paging is Failed,
        !spec_may_ask_page(ListPaging::Loading),
        !spec_may_ask_page(ListPaging::Idle { end: true }),
{
}

/// SH-10. The list of the first row that names the room: no list where no
/// row names it; and where one does, the list of the first such row, the
/// browser's own or an expansion's.
pub proof fn lemma_sh10_the_first_row_that_names_the_room(rows: Seq<ShownRow>, room: u64)
    ensures
        spec_list_holding(rows, room) is Nothing <==> forall|i: int|
            0 <= i < rows.len() ==> (#[trigger] rows[i]).room != room,
        !(spec_list_holding(rows, room) is Nothing) ==> exists|i: int|
            0 <= i < rows.len() && (#[trigger] rows[i]).room == room && spec_list_holding(
                rows,
                room,
            ) == spec_held_by(rows[i].list) && forall|j: int|
                0 <= j < i ==> (#[trigger] rows[j]).room != room,
        spec_held_by(None) is Own,
        forall|number: u64| #[trigger] spec_held_by(Some(number)) == HeldBy::Expansion(number),
    decreases rows.len(),
{
    if rows.len() > 0 {
        let rest = rows.drop_first();
        lemma_sh10_the_first_row_that_names_the_room(rest, room);
        if rows[0].room == room {
            assert(forall|j: int| 0 <= j < 0 ==> (#[trigger] rows[j]).room != room);
        } else {
            assert forall|i: int| 0 <= i < rest.len() implies rest[i] == rows[i + 1] by {}
            if spec_list_holding(rows, room) is Nothing {
                assert forall|i: int| 0 <= i < rows.len() implies (#[trigger] rows[i]).room
                    != room by {
                    if i > 0 {
                        assert(rest[i - 1].room != room);
                    }
                }
            } else {
                let k = choose|k: int|
                    0 <= k < rest.len() && (#[trigger] rest[k]).room == room && spec_list_holding(
                        rest,
                        room,
                    ) == spec_held_by(rest[k].list) && forall|j: int|
                        0 <= j < k ==> (#[trigger] rest[j]).room != room;
                assert(rows[k + 1].room == room);
                assert forall|j: int| 0 <= j < k + 1 implies (#[trigger] rows[j]).room != room by {
                    if j > 0 {
                        assert(rest[j - 1].room != room);
                    }
                }
            }
        }
    }
}

/// What is dropped among the first `m` expansions is dropped among the
/// first `n`, for `m` up to `n` (SH-11).
proof fn lemma_dropped_grows(expanded: Seq<Expanded>, target: u64, m: nat, n: nat, number: u64)
    requires
        m <= n <= expanded.len(),
        spec_dropped(expanded, target, m).contains(number),
    ensures
        spec_dropped(expanded, target, n).contains(number),
    decreases n,
{
    if m < n {
        lemma_dropped_grows(expanded, target, m, (n - 1) as nat, number);
        let before = spec_dropped(expanded, target, (n - 1) as nat);
        let now = spec_dropped(expanded, target, n);
        let at = choose|at: int| 0 <= at < before.len() && before[at] == number;
        assert(now[at] == number);
    }
}

/// Every number dropped among the first `n` expansions is that of one of
/// them: the target, or an expansion whose parent was dropped before it
/// (SH-11).
proof fn lemma_dropped_come_from_the_target(expanded: Seq<Expanded>, target: u64, n: nat)
    requires
        n <= expanded.len(),
    ensures
        forall|number: u64| #[trigger]
            spec_dropped(expanded, target, n).contains(number) ==> exists|j: int|
                0 <= j < n && (#[trigger] expanded[j]).number == number && (number == target || (
                expanded[j].parent matches Some(parent) && spec_dropped(
                    expanded,
                    target,
                    j as nat,
                ).contains(parent))),
        spec_dropped(expanded, target, n).len() <= n,
    decreases n,
{
    if n > 0 {
        let before = spec_dropped(expanded, target, (n - 1) as nat);
        let now = spec_dropped(expanded, target, n);
        lemma_dropped_come_from_the_target(expanded, target, (n - 1) as nat);
        assert forall|number: u64| #[trigger] now.contains(number) implies exists|j: int|
            0 <= j < n && (#[trigger] expanded[j]).number == number && (number == target || (
            expanded[j].parent matches Some(parent) && spec_dropped(
                expanded,
                target,
                j as nat,
            ).contains(parent))) by {
            let at = choose|at: int| 0 <= at < now.len() && now[at] == number;
            if at < before.len() {
                assert(before[at] == number);
                assert(before.contains(number));
            } else {
                // The entry added last: this expansion's own number.
                assert(expanded[n - 1].number == number);
            }
        }
    }
}

/// SH-11. Collapsing drops what is under the target, and nothing else. The
/// target is dropped where it is listed. An expansion whose row stands in
/// the list of one dropped before it is dropped with it. Every expansion
/// dropped is the target or stands in the list of one dropped before it,
/// so an expansion that is not under the target stays. `Collapse` on an
/// expanded subspace names that subspace and keeps the selection, and on
/// any other row shown in place names the expansion that lists the row.
pub proof fn lemma_sh11_collapsing_drops_what_is_under_the_target(
    expanded: Seq<Expanded>,
    target: u64,
    i: int,
    number: u64,
)
    ensures
        0 <= i < expanded.len() && expanded[i].number == target ==> spec_dropped(
            expanded,
            target,
            expanded.len(),
        ).contains(target),
        0 <= i < expanded.len() && (expanded[i].parent matches Some(parent) && spec_dropped(
            expanded,
            target,
            i as nat,
        ).contains(parent)) ==> spec_dropped(expanded, target, expanded.len()).contains(
            expanded[i].number,
        ),
        spec_dropped(expanded, target, expanded.len()).contains(number) ==> exists|j: int|
            0 <= j < expanded.len() && (#[trigger] expanded[j]).number == number && (number
                == target || (expanded[j].parent matches Some(parent) && spec_dropped(
                expanded,
                target,
                j as nat,
            ).contains(parent))),
        spec_dropped(expanded, target, expanded.len()).len() <= expanded.len(),
        forall|own: u64, list: Option<u64>| #[trigger]
            spec_collapse_target(Some(own), list) == Some(
                CollapseTarget { number: own, selects_parent: false },
            ),
        forall|list: u64| #[trigger]
            spec_collapse_target(None, Some(list)) == Some(
                CollapseTarget { number: list, selects_parent: true },
            ),
        spec_collapse_target(None, None) is None,
{
    lemma_dropped_come_from_the_target(expanded, target, expanded.len());
    if 0 <= i < expanded.len() {
        let upto = spec_dropped(expanded, target, (i + 1) as nat);
        let before = spec_dropped(expanded, target, i as nat);
        if expanded[i].number == target || (expanded[i].parent matches Some(parent)
            && before.contains(parent)) {
            assert(upto[before.len() as int] == expanded[i].number);
            lemma_dropped_grows(
                expanded,
                target,
                (i + 1) as nat,
                expanded.len(),
                expanded[i].number,
            );
        }
    }
}

/// SH-12, SH-13. Only a row of the browser's own list is removed from its
/// space, and only a subspace that is not shown in place expands.
pub proof fn lemma_sh12_sh13_what_a_row_takes(list: Option<u64>, is_space: bool, expanded: bool)
    ensures
        spec_may_remove(list) <==> list is None,
        spec_expand_answer(is_space, expanded) is Expand <==> is_space && !expanded,
        !is_space ==> spec_expand_answer(is_space, expanded) is NotASpace,
        is_space && expanded ==> spec_expand_answer(is_space, expanded) is AlreadyShown,
{
}

/// SH-14. The last row asks for a page: the selection asks exactly when no
/// row shown stands after it. So the last row asks, a browser that shows
/// no row asks wherever its selection is, no row before the last asks, and
/// a selection that asks still asks from any later place.
pub proof fn lemma_sh14_the_last_row_asks_for_a_page(selection: usize, shown: usize, later: usize)
    ensures
        spec_select_asks_page(selection, shown) <==> selection + 1 >= shown,
        spec_select_asks_page(selection, 0),
        shown > 0 ==> spec_select_asks_page((shown - 1) as usize, shown),
        selection + 1 < shown ==> !spec_select_asks_page(selection, shown),
        spec_select_asks_page(selection, shown) && later >= selection ==> spec_select_asks_page(
            later,
            shown,
        ),
{
}

/// SH-15. What `Open` and `Join` do with the selected row. Without a row
/// both do nothing. `Open` gives a subspace a browser whatever the
/// membership, a room its timeline exactly when the account has joined it,
/// and asks to join every other room. `Join` refuses exactly what the
/// account has joined and asks for everything else, a subspace included. So
/// where `Open` asks to join, `Join` asks too.
pub proof fn lemma_sh15_what_open_and_join_do(is_space: bool, membership: Option<Membership>)
    ensures
        spec_open_answer(None) is NothingSelected,
        spec_join_answer(None) is NothingSelected,
        spec_open_answer(Some(SelectedChild { is_space: true, membership })) is Browser,
        spec_open_answer(Some(SelectedChild { is_space: false, membership })) is Timeline
            <==> membership == Some(Membership::Joined),
        spec_open_answer(Some(SelectedChild { is_space: false, membership })) is AskJoin
            <==> membership != Some(Membership::Joined),
        spec_open_answer(Some(SelectedChild { is_space: false, membership: None })) is AskJoin,
        spec_join_answer(Some(SelectedChild { is_space, membership })) is AlreadyJoined
            <==> membership == Some(Membership::Joined),
        spec_join_answer(Some(SelectedChild { is_space, membership })) is AskJoin <==> membership
            != Some(Membership::Joined),
        spec_open_answer(Some(SelectedChild { is_space, membership })) is AskJoin
            ==> spec_join_answer(Some(SelectedChild { is_space, membership })) is AskJoin,
{
}

} // verus!
