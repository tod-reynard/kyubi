// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Space hierarchy paging: which account may page a space's hierarchy.
//!
//! Component 28 of [verification.md](../../../docs/verification.md),
//! properties SH-1 to SH-4. A space joined by several local accounts could
//! be paged through each of them, and their homeservers could correlate the
//! requests (D11). So a space browser pages `/hierarchy` only through the
//! account of its own context, and learns of the other accounts' membership
//! from their local room lists, without a request. "Browse as" another
//! account re-targets the panel, and from then on that account pages.
//!
//! The spaces module asks [`hierarchy_permit`] before each page it loads
//! and passes the permit to its paging call (D15). Accounts are the layout's
//! interned accounts and a space is the shell's interned key, never a room
//! ID.
use crate::layout::AcctRef;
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

} // verus!
