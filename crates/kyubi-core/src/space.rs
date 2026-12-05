// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Space hierarchy paging: which account may page a space's hierarchy.
//!
//! Component 28 of [verification.md](../../../docs/verification.md),
//! properties SH-1 to SH-8. A space joined by several local accounts could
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

/// Where the preview of a space's child comes from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PreviewSource {
    /// The account's own store: nothing is requested.
    Store,
    /// The room summary endpoint of the account's homeserver.
    Summary,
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

} // verus!
