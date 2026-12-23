// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! A space's own room order (D450): where a change of the navigator's order
//! goes, when the way back to the usual order is offered, and which order a
//! space shows while the account carries changes out and reports them.
//!
//! Component 113 of [verification.md](../../../docs/verification.md),
//! properties SO-1 to SO-8. Which orders there are, and which settings file
//! the usual order is written to, are [`crate::room_order`]'s.
//!
//! - [`change_place`]: the space, or a settings file;
//! - [`offers_usual`]: whether the way back is offered;
//! - [`SpaceOrder`]: the state of one space of one account.
//!
//! No space is named here: the shell keeps one [`SpaceOrder`] for each.
#[cfg(verus_only)]
use crate::room_order::spec_write_scope;
use crate::room_order::{RoomOrder, WriteScope, write_scope};
use vstd::prelude::*;

verus! {

/// Where a change of the navigator's order goes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ChangePlace {
    /// The browsed space's own value, through the account.
    Space,
    /// The usual order, in this settings file.
    File(WriteScope),
}

/// What the status line says after an answer of the account.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OrderNotice {
    /// Nothing.
    Nothing,
    /// The newest change was refused; the shell adds the account's reason.
    Refused,
    /// The change is saved, but something else decides the order.
    Overruled,
}

/// What a [`SpaceOrder`] notes, as the specification reads it.
pub ghost struct SpaceOrderModel {
    /// The space's own value: as last reported, or as the newest change the
    /// account accepted since left it.
    pub own: Option<RoomOrder>,
    /// The order that applies to the space, noted with `own`. `None` where
    /// it is not known.
    pub applies: Option<RoomOrder>,
    /// The newest change while its answer is awaited: its ticket, and the
    /// value asked for, `None` for the way back.
    pub waiting: Option<(u64, Option<RoomOrder>)>,
    /// The value of an accepted change of which no report has said yet which
    /// order applies.
    pub unsaid: Option<RoomOrder>,
    /// The last ticket given.
    pub last: u64,
}

/// The order of one space of one account (D450). Its fields are private: it
/// starts from [`SpaceOrder::unknown`] and changes only by its own steps.
///
/// A ticket belongs to the state that gave it. The shell keeps one state for
/// each space as long as it waits for answers to its changes, and a state it
/// makes anew takes no answer meant for an earlier one.
pub struct SpaceOrder {
    /// The space's own value.
    own: Option<RoomOrder>,
    /// The order that applies to the space.
    applies: Option<RoomOrder>,
    /// The newest change, while its answer is awaited.
    waiting: Option<(u64, Option<RoomOrder>)>,
    /// An accepted value no report has judged yet.
    unsaid: Option<RoomOrder>,
    /// The last ticket given.
    last: u64,
}

impl View for SpaceOrder {
    type V = SpaceOrderModel;

    closed spec fn view(&self) -> SpaceOrderModel {
        SpaceOrderModel {
            own: self.own,
            applies: self.applies,
            waiting: self.waiting,
            unsaid: self.unsaid,
            last: self.last,
        }
    }
}

/// SO-1. Where a change of the order goes: to the space while its tab is
/// shown, and otherwise to the file RO-8 names.
pub closed spec fn spec_change_place(
    on_space: bool,
    set_in_account: bool,
    set_in_profile: bool,
) -> ChangePlace {
    if on_space {
        ChangePlace::Space
    } else {
        ChangePlace::File(spec_write_scope(set_in_account, set_in_profile))
    }
}

/// SO-3. The space's own value as shown: what the newest change asks for
/// while its answer is awaited, and otherwise what is noted.
pub closed spec fn spec_own(m: SpaceOrderModel) -> Option<RoomOrder> {
    match m.waiting {
        Some(newest) => newest.1,
        None => m.own,
    }
}

/// SO-2. Whether the way back is offered: on a space's tab, while the space
/// has an own value as shown.
pub closed spec fn spec_offers_usual(space: Option<SpaceOrderModel>) -> bool {
    match space {
        Some(m) => spec_own(m) is Some,
        None => false,
    }
}

/// SO-3. The order a space shows, given the usual one.
pub closed spec fn spec_shown(m: SpaceOrderModel, usual: RoomOrder) -> RoomOrder {
    let order = match m.waiting {
        Some(newest) => newest.1,
        None => if m.own is Some {
            m.applies
        } else {
            None
        },
    };
    match order {
        Some(order) => order,
        None => usual,
    }
}

/// SO-3. The state before the account has said anything.
pub closed spec fn spec_unknown() -> SpaceOrderModel {
    SpaceOrderModel { own: None, applies: None, waiting: None, unsaid: None, last: 0 }
}

/// SO-4. The state after a change is asked for: the change, under the next
/// ticket, takes the place of one still waiting.
pub closed spec fn spec_pressed(m: SpaceOrderModel, wanted: Option<RoomOrder>) -> SpaceOrderModel {
    let ticket = if m.last == u64::MAX {
        0
    } else {
        (m.last + 1) as u64
    };
    SpaceOrderModel { waiting: Some((ticket, wanted)), last: ticket, ..m }
}

/// SO-5 and SO-7. The state after an answer, and what the status line says.
pub closed spec fn spec_answered(m: SpaceOrderModel, ticket: u64, accepted: bool) -> (
    SpaceOrderModel,
    OrderNotice,
) {
    match m.waiting {
        None => (m, OrderNotice::Nothing),
        Some(newest) => if newest.0 != ticket {
            (m, OrderNotice::Nothing)
        } else if !accepted {
            (SpaceOrderModel { waiting: None, ..m }, OrderNotice::Refused)
        } else if m.own != newest.1 {
            // No report has the change yet: the space is taken to have it.
            (
                SpaceOrderModel {
                    own: newest.1,
                    applies: newest.1,
                    waiting: None,
                    unsaid: newest.1,
                    ..m
                },
                OrderNotice::Nothing,
            )
        } else if m.own is Some && m.applies is Some && m.applies != m.own {
            (SpaceOrderModel { waiting: None, unsaid: None, ..m }, OrderNotice::Overruled)
        } else {
            // The note stays open where no report has closed it: none has
            // said which order applies, or what is noted is an earlier
            // change to the same value.
            let open = m.applies is None || m.unsaid == m.own;
            (
                SpaceOrderModel {
                    waiting: None,
                    unsaid: if open {
                        m.own
                    } else {
                        None
                    },
                    ..m
                },
                OrderNotice::Nothing,
            )
        },
    }
}

/// SO-6 and SO-7. The state after a report, and whether the status line says
/// that something else decides the order over the space's own value.
pub closed spec fn spec_reported(
    m: SpaceOrderModel,
    own: Option<RoomOrder>,
    applies: Option<RoomOrder>,
) -> (SpaceOrderModel, bool) {
    let judged = m.unsaid is Some && own == m.unsaid && applies is Some;
    let unsaid = if judged {
        None
    } else {
        m.unsaid
    };
    (SpaceOrderModel { own, applies, unsaid, ..m }, judged && applies != own)
}

/// Whether two values are the same order, or both none.
fn same_value(a: Option<RoomOrder>, b: Option<RoomOrder>) -> (same: bool)
    ensures
        same == (a == b),
{
    matches!(
        (a, b),
        (None, None)
            | (Some(RoomOrder::Recent), Some(RoomOrder::Recent))
            | (Some(RoomOrder::Name), Some(RoomOrder::Name))
            | (Some(RoomOrder::Space), Some(RoomOrder::Space))
    )
}

/// Decides where a change of the navigator's order goes, by its button or by
/// `navigator::SetSort`. `on_space` says whether the navigator shows a
/// space's tab; the other two are the arguments of
/// [`write_scope`].
///
/// SO-1: to the space exactly when its tab is shown, whatever the files set;
/// on every other tab to the account's file when it sets the usual order and
/// to the profile's otherwise. The function has no precondition and never
/// panics.
pub fn change_place(on_space: bool, set_in_account: bool, set_in_profile: bool) -> (place:
    ChangePlace)
    ensures
        place == spec_change_place(on_space, set_in_account, set_in_profile),
        on_space ==> place is Space,
        !on_space && set_in_account ==> place == ChangePlace::File(WriteScope::Account),
        !on_space && !set_in_account ==> place == ChangePlace::File(WriteScope::Profile),
{
    if on_space {
        ChangePlace::Space
    } else {
        ChangePlace::File(write_scope(set_in_account, set_in_profile))
    }
}

/// Decides whether the way back (`navigator::UseUsualOrder`) is offered.
/// `space` is the state of the space whose tab is shown, and `None` on any
/// other tab.
///
/// SO-2: exactly when a space's tab is shown and the space has an own value
/// as shown (SO-3), so not again while a way back waits for its answer. The
/// function has no precondition and never panics.
pub fn offers_usual(space: Option<&SpaceOrder>) -> (offered: bool)
    ensures
        offered == spec_offers_usual(
            match space {
                Some(state) => Some(state@),
                None => None,
            },
        ),
        space is None ==> !offered,
        // SO-2. The newest change, while it waits, decides alone.
        space matches Some(state) ==> (state@.waiting matches Some(newest) ==> (offered
            <==> newest.1 is Some)),
        space matches Some(state) ==> (state@.waiting is None ==> (offered
            <==> state@.own is Some)),
{
    match space {
        Some(state) => state.own().is_some(),
        None => false,
    }
}

impl SpaceOrder {
    /// The state of a space of which the account has said nothing yet: it
    /// has no own value and shows the usual order (SO-3).
    pub fn unknown() -> (state: SpaceOrder)
        ensures
            state@ == spec_unknown(),
            state@.own is None && state@.applies is None && state@.waiting is None
                && state@.unsaid is None && state@.last == 0,
    {
        SpaceOrder { own: None, applies: None, waiting: None, unsaid: None, last: 0 }
    }

    /// Decides the order the space's tab lists its rooms in. `usual` is the
    /// account's usual order as it is now.
    ///
    /// SO-3: while a change waits for its answer, the order it asks for, or
    /// the usual one for a way back; otherwise the order that applies, where
    /// the space has an own value and that order is known, and the usual one
    /// where not. The function has no precondition and never panics.
    pub fn shown(&self, usual: RoomOrder) -> (order: RoomOrder)
        ensures
            order == spec_shown(self@, usual),
            // SO-3. A change that waits is shown, whatever is noted.
            self@.waiting matches Some(newest) ==> (newest.1 matches Some(wanted) ==> order
                == wanted),
            self@.waiting matches Some(newest) ==> (newest.1 is None ==> order == usual),
            // SO-3. A space with no own value follows the usual order,
            // whatever was reported to apply.
            self@.waiting is None && self@.own is None ==> order == usual,
            // SO-3. An own value shows the order that applies, its own or
            // not.
            self@.waiting is None && self@.own is Some ==> (self@.applies matches Some(decided)
                ==> order == decided),
            self@.waiting is None && self@.applies is None ==> order == usual,
    {
        let order = match self.waiting {
            Some((_, wanted)) => wanted,
            None => if self.own.is_some() {
                self.applies
            } else {
                None
            },
        };
        order.unwrap_or(usual)
    }

    /// The space's own value as shown, `None` where it has none.
    ///
    /// SO-3: what the newest change asks for while it waits for its answer,
    /// and otherwise what is noted. It can differ from the order shown, where
    /// something else decides. The function has no precondition and never
    /// panics.
    pub fn own(&self) -> (own: Option<RoomOrder>)
        ensures
            own == spec_own(self@),
            self@.waiting matches Some(newest) ==> own == newest.1,
            self@.waiting is None ==> own == self@.own,
    {
        match self.waiting {
            Some((_, wanted)) => wanted,
            None => self.own,
        }
    }

    /// Notes a change the user asks for: an order for the space to have as
    /// its own, or `None`, the way back. The shell sends the change to the
    /// account and gives the answer back with the ticket.
    ///
    /// SO-4: the change is shown from now on (SO-3) and takes the place of
    /// one that still waits. Its ticket differs from the one before it; after
    /// the largest `u64` the count starts again at 0. The function has no
    /// precondition and never panics.
    pub fn press(&mut self, wanted: Option<RoomOrder>) -> (ticket: u64)
        ensures
            final(self)@ == spec_pressed(old(self)@, wanted),
            ticket == final(self)@.last,
            // SO-4. The change waits under its ticket, which is new.
            final(self)@.waiting == Some((ticket, wanted)),
            old(self)@.last < u64::MAX ==> ticket == old(self)@.last + 1,
            old(self)@.last == u64::MAX ==> ticket == 0,
            ticket != old(self)@.last,
            // SO-4. What the account said stays noted.
            final(self)@.own == old(self)@.own && final(self)@.applies == old(self)@.applies
                && final(self)@.unsaid == old(self)@.unsaid,
    {
        let ticket = if self.last == u64::MAX {
            0
        } else {
            self.last + 1
        };
        self.waiting = Some((ticket, wanted));
        self.last = ticket;
        ticket
    }

    /// Notes the account's answer to the change of `ticket`, and decides what
    /// the status line says. An account that has stopped refuses.
    ///
    /// - SO-5: the answer counts exactly when its ticket is that of the
    ///   newest change and that change still waits; any other changes
    ///   nothing and says nothing. Refused, the change is dropped, so that
    ///   the space shows what is noted, and the notice says so. Accepted,
    ///   its value is the space's own, and is shown until a report says
    ///   otherwise.
    /// - SO-7: `Overruled` exactly when a report that already has the
    ///   accepted value says that another order applies.
    ///
    /// The function has no precondition and never panics.
    pub fn answer(&mut self, ticket: u64, accepted: bool) -> (notice: OrderNotice)
        ensures
            (final(self)@, notice) == spec_answered(old(self)@, ticket, accepted),
            // SO-5. An answer nobody waits for.
            old(self)@.waiting is None ==> notice is Nothing && final(self)@ == old(self)@,
            old(self)@.waiting matches Some(newest) ==> (newest.0 != ticket ==> notice is Nothing
                && final(self)@ == old(self)@),
            // SO-5. The newest change is refused: back to what is noted.
            old(self)@.waiting matches Some(newest) ==> (newest.0 == ticket && !accepted ==> {
                &&& notice is Refused
                &&& final(self)@.waiting is None
                &&& final(self)@.own == old(self)@.own
                &&& final(self)@.applies == old(self)@.applies
                &&& final(self)@.unsaid == old(self)@.unsaid
            }),
            // SO-5. The newest change is accepted: it is the own value, and
            // what is known to apply is kept only where it was reported for
            // that value.
            old(self)@.waiting matches Some(newest) ==> (newest.0 == ticket && accepted ==> {
                &&& !(notice is Refused)
                &&& final(self)@.waiting is None
                &&& final(self)@.own == newest.1
                &&& old(self)@.own == newest.1 ==> final(self)@.applies == old(self)@.applies
                &&& old(self)@.own != newest.1 ==> final(self)@.applies == newest.1
                    && final(self)@.unsaid == newest.1 && notice is Nothing
            }),
            // SO-7. Overruled over an own value that a report already has,
            // where it names another order; never a way back.
            notice is Overruled <==> accepted && (old(self)@.waiting matches Some(newest)
                && newest.0 == ticket && newest.1 is Some && old(self)@.own == newest.1 && old(
                self,
            )@.applies is Some && old(self)@.applies != newest.1),
            notice is Overruled ==> final(self)@.unsaid is None,
            final(self)@.last == old(self)@.last,
    {
        let Some((newest, wanted)) = self.waiting else {
            return OrderNotice::Nothing;
        };
        if newest != ticket {
            return OrderNotice::Nothing;
        }
        self.waiting = None;
        if !accepted {
            return OrderNotice::Refused;
        }
        if !same_value(self.own, wanted) {
            // No report has the change yet: the space is taken to have it.
            self.own = wanted;
            self.applies = wanted;
            self.unsaid = wanted;
            return OrderNotice::Nothing;
        }
        if self.own.is_some() && self.applies.is_some() && !same_value(self.applies, self.own) {
            self.unsaid = None;
            return OrderNotice::Overruled;
        }
        let open = self.applies.is_none() || same_value(self.unsaid, self.own);
        self.unsaid = if open {
            self.own
        } else {
            None
        };
        OrderNotice::Nothing
    }

    /// Notes a report of the account: the space's own value, `None` where it
    /// has none, and the order that applies to the space, `None` where the
    /// account could not find it out. Decides whether the status line now
    /// says that something else decides the order.
    ///
    /// - SO-6: a report is noted whole and takes the place of what was noted;
    ///   a change that waits goes on waiting, and is shown.
    /// - SO-7: true exactly when the report has the value of a change the
    ///   account accepted, names another order as the one that applies, and
    ///   no report or answer has said yet which order applies over that
    ///   change.
    ///
    /// The function has no precondition and never panics.
    pub fn report(&mut self, own: Option<RoomOrder>, applies: Option<RoomOrder>) -> (overruled:
        bool)
        ensures
            (final(self)@, overruled) == spec_reported(old(self)@, own, applies),
            // SO-6. The report is noted whole, and nothing else changes.
            final(self)@.own == own && final(self)@.applies == applies,
            final(self)@.waiting == old(self)@.waiting && final(self)@.last == old(self)@.last,
            // SO-7. Only over an own value, once, and only while a change
            // has not been spoken of.
            overruled ==> own is Some && applies is Some && applies != own,
            overruled ==> old(self)@.unsaid == own && final(self)@.unsaid is None,
            old(self)@.unsaid is None ==> !overruled && final(self)@.unsaid is None,
            // SO-7. A report of another value, or of no order, leaves it for
            // a later one.
            own != old(self)@.unsaid || applies is None ==> !overruled && final(self)@.unsaid
                == old(self)@.unsaid,
    {
        let judged = self.unsaid.is_some() && same_value(own, self.unsaid) && applies.is_some();
        self.own = own;
        self.applies = applies;
        if judged {
            self.unsaid = None;
        }
        judged && !same_value(applies, own)
    }
}

/// SO-3 to SO-5, in values: two quick presses before any report, by D450's
/// sentences. The usual order is the recent one. In turn:
///
/// - before anything is reported the space shows the usual order, whichever
///   it is;
/// - a change shows at once, and a second one in its place;
/// - the answer to the first counts for nothing, either way;
/// - the second is refused: back to what was noted, nothing, until the
///   report of the first, which was accepted before it;
/// - the second is accepted: it stays on screen before any report, and a
///   second answer to it is nobody's.
pub proof fn lemma_so5_two_presses_in_values()
    ensures
        ({
            let (recent, name, space) = (RoomOrder::Recent, RoomOrder::Name, RoomOrder::Space);
            let start = spec_unknown();
            let one = spec_pressed(start, Some(name));
            let two = spec_pressed(one, Some(space));
            let refused = spec_answered(two, 2, false).0;
            let kept = spec_answered(two, 2, true).0;
            &&& spec_shown(start, recent) == recent
            &&& spec_shown(start, name) == name
            &&& spec_own(start) is None
            &&& spec_shown(one, recent) == name
            &&& spec_own(one) == Some(name)
            &&& spec_shown(two, recent) == space
            &&& spec_own(two) == Some(space)
            &&& spec_answered(two, 1, true) == (two, OrderNotice::Nothing)
            &&& spec_answered(two, 1, false) == (two, OrderNotice::Nothing)
            &&& spec_answered(two, 2, false).1 is Refused
            &&& spec_shown(refused, recent) == recent
            &&& spec_own(refused) is None
            &&& spec_shown(spec_reported(refused, Some(name), Some(name)).0, recent) == name
            &&& spec_answered(two, 2, true).1 is Nothing
            &&& spec_shown(kept, recent) == space
            &&& spec_own(kept) == Some(space)
            &&& spec_answered(kept, 2, false) == (kept, OrderNotice::Nothing)
        }),
{
}

/// SO-3, SO-5 and SO-6, in values: the way back of a space sorted by name,
/// while the usual order is the recent one. In turn:
///
/// - an own order stays whatever the usual one is, equal to it or not, and
///   the way back is offered for it;
/// - while the value is taken away, and after, the usual order shows, and
///   the way back is not offered;
/// - once the account has reported it too, a change of the usual order
///   shows before the account has caught up;
/// - refused, the space has its order again.
pub proof fn lemma_so6_the_way_back_in_values()
    ensures
        ({
            let (recent, name, space) = (RoomOrder::Recent, RoomOrder::Name, RoomOrder::Space);
            let sorted = spec_reported(spec_unknown(), Some(name), Some(name)).0;
            let back = spec_pressed(sorted, None);
            let gone = spec_answered(back, 1, true).0;
            let refused = spec_answered(back, 1, false).0;
            &&& spec_shown(sorted, recent) == name
            &&& spec_shown(sorted, name) == name
            &&& spec_own(sorted) == Some(name)
            &&& spec_offers_usual(Some(sorted))
            &&& spec_shown(back, recent) == recent
            &&& spec_shown(back, space) == space
            &&& spec_own(back) is None
            &&& !spec_offers_usual(Some(back))
            &&& spec_answered(back, 1, true).1 is Nothing
            &&& spec_shown(gone, recent) == recent
            &&& spec_own(gone) is None
            &&& spec_shown(spec_reported(gone, None, Some(recent)).0, space) == space
            &&& spec_answered(back, 1, false).1 is Refused
            &&& spec_shown(refused, recent) == name
            &&& spec_own(refused) == Some(name)
        }),
{
}

/// SO-6 and SO-7, in values: a space whose reported order is by name is given
/// the space's order (ticket 1), and reports arrive in every place around
/// the answer. The usual order is the recent one. In turn:
///
/// - a report made before the change, before the answer: the change is
///   still shown;
/// - the same report after the answer (`older`) is shown, until the change's
///   own report, which still says that something else decides;
/// - the change's own report says that by name still applies (`told`): said
///   once, and the list shows it;
/// - that report before the answer (`early`): said with the answer, once;
/// - the change applies (`settled`): nothing is said, then or when a policy
///   comes later;
/// - what applies could not be found out (`unread`): the usual order,
///   nothing is said, and the next report that knows says it;
/// - the same value asked for again (ticket 2): the change's report still
///   says it, unless one has said that the value applies.
pub proof fn lemma_so7_reports_around_an_answer_in_values()
    ensures
        ({
            let (recent, name, space) = (RoomOrder::Recent, RoomOrder::Name, RoomOrder::Space);
            let sorted = spec_reported(spec_unknown(), Some(name), Some(name)).0;
            let asked = spec_pressed(sorted, Some(space));
            let kept = spec_answered(asked, 1, true).0;
            let older = spec_reported(kept, Some(name), Some(name)).0;
            let told = spec_reported(kept, Some(space), Some(name)).0;
            let early = spec_reported(asked, Some(space), Some(name)).0;
            let settled = spec_reported(kept, Some(space), Some(space)).0;
            let unread = spec_reported(kept, Some(space), None).0;
            let twice = spec_answered(spec_pressed(kept, Some(space)), 2, true).0;
            let again = spec_answered(spec_pressed(settled, Some(space)), 2, true).0;
            &&& spec_reported(asked, Some(name), Some(name)) == (asked, false)
            &&& spec_shown(asked, recent) == space
            &&& !spec_reported(kept, Some(name), Some(name)).1
            &&& spec_shown(older, recent) == name
            &&& spec_reported(older, Some(space), Some(name)).1
            &&& spec_reported(kept, Some(space), Some(name)).1
            &&& spec_shown(told, recent) == name
            &&& spec_own(told) == Some(space)
            &&& !spec_reported(told, Some(space), Some(name)).1
            &&& !spec_reported(asked, Some(space), Some(name)).1
            &&& spec_shown(early, recent) == space
            &&& spec_answered(early, 1, true).1 is Overruled
            &&& spec_shown(spec_answered(early, 1, true).0, recent) == name
            &&& !spec_reported(spec_answered(early, 1, true).0, Some(space), Some(name)).1
            &&& !spec_reported(kept, Some(space), Some(space)).1
            &&& !spec_reported(settled, Some(space), Some(name)).1
            &&& !spec_reported(kept, Some(space), None).1
            &&& spec_shown(unread, recent) == recent
            &&& spec_reported(unread, Some(space), Some(name)).1
            &&& spec_reported(twice, Some(space), Some(name)).1
            &&& !spec_reported(again, Some(space), Some(name)).1
        }),
{
}

} // verus!
