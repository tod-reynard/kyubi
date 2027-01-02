// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a Matrix link opens, and the action of a link in a panel whose
//! network policy is not known.
//!
//! Component 13 of [verification.md](../../../../docs/verification.md), "Link
//! actions", properties LA-8 to LA-12. A link that [`link_action`] opens in
//! the app (LA-1) names a room or a user. The account's actor reads the
//! link with the Matrix URI parser and collects, from what its client
//! already holds and without a request, the rooms the link's identifier
//! names: the room with that ID, the rooms that carry that alias, or the
//! direct rooms with that user, each with whether the account has joined
//! it. [`link_opens`] then says what happens (D15):
//!
//! - a room the account has joined is opened, the first of them in the
//!   order given, and the answer says whether the link names an event to
//!   select there (LA-8);
//! - where it has joined none, the user is asked before a join or a new
//!   chat, and the join or the chat is answered only once the user has
//!   confirmed it (LA-9);
//! - the link's `action` and its routing servers change nothing (LA-10).
//!
//! A link to a user that the user follows shows that person instead, and
//! [`link_shows`] tells the two apart (LA-12, D714). [`link_opens`] still
//! answers for one who is to be written to.
//!
//! [`link_action_for`] is [`link_action`] for a panel: where the shell does
//! not know the panel's network policy, the strictest one answers (LA-11).
use super::NetworkPolicy;
use super::link::{LinkAction, LinkFacts, link_action};
#[cfg(verus_only)]
use super::link::{
    LinkModel, lemma_la1_matrix_links_stay_in_the_app,
    lemma_la6_require_tor_copies_what_it_would_confirm, spec_link_action,
};
use crate::ids::{MatrixUri, UriKind};
use vstd::prelude::*;

verus! {

/// LA-8. Whether the account has joined one of the rooms held for a link.
pub closed spec fn spec_any_joined(held: Seq<HeldRoom>) -> bool {
    exists|i: int| 0 <= i < held.len() && (#[trigger] held[i]).joined
}

/// LA-8. Whether `i` is the place of the first room the account has joined.
pub closed spec fn spec_first_joined(held: Seq<HeldRoom>, i: int) -> bool {
    0 <= i < held.len() && held[i].joined && forall|j: int|
        0 <= j < i ==> !(#[trigger] held[j]).joined
}

/// LA-8, LA-9. What a Matrix link opens: the first joined room held for
/// it; without one, a question, or after the user's confirmation the join
/// or the chat.
pub closed spec fn spec_link_opens(
    kind: UriKind,
    event: bool,
    held: Seq<HeldRoom>,
    confirmed: bool,
) -> LinkOpens {
    if spec_any_joined(held) {
        let i = choose|i: int| spec_first_joined(held, i);
        LinkOpens::Room { room: held[i].room, event }
    } else if kind is User {
        if confirmed {
            LinkOpens::Chat
        } else {
            LinkOpens::AskChat
        }
    } else if confirmed {
        LinkOpens::Join
    } else {
        LinkOpens::AskJoin
    }
}

/// LA-11. The action of a link in a panel: the action under the panel's
/// policy, and under the strictest policy where the panel's is not known.
pub closed spec fn spec_link_action_for(link: LinkModel, policy: PanelPolicy) -> LinkAction {
    match policy {
        PanelPolicy::Known { policy, require_tor } => spec_link_action(link, policy, require_tor),
        PanelPolicy::Unknown => spec_link_action(link, NetworkPolicy::Tor, true),
    }
}

/// A room the account's client holds that a link's identifier names.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct HeldRoom {
    /// The room, as an interned key.
    pub room: u64,
    /// Whether the account has joined it.
    pub joined: bool,
}

/// What a Matrix link opens.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LinkOpens {
    /// Open this room, which the account has joined.
    Room {
        /// The room, as an interned key.
        room: u64,
        /// Whether the link names an event to select in the room.
        event: bool,
    },
    /// The account has not joined the room: ask the user before joining.
    /// Nothing starts.
    AskJoin,
    /// The account has no joined direct room with the user: ask the user
    /// before starting a chat. Nothing starts.
    AskChat,
    /// The user confirmed: join the room the link names.
    Join,
    /// The user confirmed: start a direct chat with the user the link
    /// names.
    Chat,
}

/// What the shell knows of a panel's network policy.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PanelPolicy {
    /// The policy of the panel's account and the resolved
    /// `network.tor.required`.
    Known {
        /// The account's network policy.
        policy: NetworkPolicy,
        /// The resolved `network.tor.required`.
        require_tor: bool,
    },
    /// The shell does not know them.
    Unknown,
}

/// Decides what a Matrix link opens. `held` holds the rooms the account's
/// client holds that the link's identifier names, in the client's order:
/// the room with the link's room ID, the rooms that carry its alias, or the
/// direct rooms with its user. `confirmed` says whether the user was asked
/// about this link and agreed.
///
/// - LA-8: where the account has joined one of the rooms, the first of
///   them is opened, whatever `confirmed` says, and the answer says whether
///   the link names an event to select there. Nothing else opens a room.
/// - LA-9: where it has joined none, nothing starts without asking. The
///   answer is a question, `AskJoin` for a room and `AskChat` for a user,
///   and it is `Join` or `Chat` only when the user has confirmed.
/// - LA-10: the answer reads the link's kind and whether it names an
///   event. Its `action` and its routing servers change nothing, so
///   `action=join` joins nothing by itself.
/// - LA-7: the function has no precondition and never panics.
pub fn link_opens(uri: &MatrixUri, held: &[HeldRoom], confirmed: bool) -> (r: LinkOpens)
    ensures
        r == spec_link_opens(uri@.kind, uri@.event is Some, held@, confirmed),
        // LA-8. A joined room opens, the first, and nothing else does.
        r is Room <==> exists|i: int| 0 <= i < held@.len() && (#[trigger] held@[i]).joined,
        r matches LinkOpens::Room { room, event } ==> (event <==> uri@.event is Some) && exists|
            i: int,
        |
            0 <= i < held@.len() && (#[trigger] held@[i]).joined && held@[i].room == room && forall|
                j: int,
            |
                0 <= j < i ==> !(#[trigger] held@[j]).joined,
        // LA-9. A join or a chat never starts without asking.
        r is Join || r is Chat ==> confirmed,
        !confirmed && !(r is Room) ==> r is AskJoin || r is AskChat,
        r is Chat || r is AskChat ==> uri@.kind is User,
        r is Join || r is AskJoin ==> !(uri@.kind is User),
{
    let mut at: usize = 0;
    while at < held.len()
        invariant
            at <= held@.len(),
            forall|j: int| 0 <= j < at ==> !(#[trigger] held@[j]).joined,
        decreases held@.len() - at,
    {
        if held[at].joined {
            proof {
                assert(spec_first_joined(held@, at as int));
                lemma_the_first_joined_is_one(held@, at as int);
            }
            return LinkOpens::Room { room: held[at].room, event: uri.event().is_some() };
        }
        at += 1;
    }
    match (uri.kind(), confirmed) {
        (UriKind::User, true) => LinkOpens::Chat,
        (UriKind::User, false) => LinkOpens::AskChat,
        (_, true) => LinkOpens::Join,
        (_, false) => LinkOpens::AskJoin,
    }
}

/// What following a Matrix link shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LinkShows {
    /// The person it names, in a view of them.
    Person,
    /// The room it names, or the event there: what [`link_opens`] answers.
    Room,
}

/// Decides what a Matrix link that the user follows shows (D714).
///
/// LA-12: a link to a user shows that person, and every other link a room.
/// So following a link neither opens nor starts a chat with anybody, and
/// asks about none, whatever rooms the account holds and whatever the
/// link's `action` says.
pub fn link_shows(uri: &MatrixUri) -> (r: LinkShows)
    ensures
        r is Person <==> uri@.kind is User,
{
    match uri.kind() {
        UriKind::User => LinkShows::Person,
        _ => LinkShows::Room,
    }
}

/// Decides what a click on a link does in a panel, from what the shell
/// knows of the panel's network policy.
///
/// LA-11: with the policy known, the answer is [`link_action`]'s under it.
/// With the policy not known, it is the answer under the strictest policy,
/// `tor` with `network.tor.required` on: a Matrix link still opens in the
/// app, and no link is confirmed, so none reaches the browser. LA-7: the
/// function has no precondition and never panics.
pub fn link_action_for(link: &LinkFacts, policy: PanelPolicy) -> (r: LinkAction)
    ensures
        r == spec_link_action_for(link@, policy),
        policy matches PanelPolicy::Known { policy: known, require_tor } ==> r == spec_link_action(
            link@,
            known,
            require_tor,
        ),
        policy is Unknown ==> !(r is Confirm) && (r is OpenInApp <==> link.matrix),
{
    proof {
        lemma_la6_require_tor_copies_what_it_would_confirm(link@, NetworkPolicy::Tor);
        lemma_la1_matrix_links_stay_in_the_app(link@, NetworkPolicy::Tor, true);
    }
    match policy {
        PanelPolicy::Known { policy, require_tor } => link_action(link, policy, require_tor),
        PanelPolicy::Unknown => link_action(link, NetworkPolicy::Tor, true),
    }
}

/// There is one first joined room: the place chosen for it is the place
/// the search found (LA-8).
proof fn lemma_the_first_joined_is_one(held: Seq<HeldRoom>, i: int)
    requires
        spec_first_joined(held, i),
    ensures
        spec_any_joined(held),
        (choose|k: int| spec_first_joined(held, k)) == i,
{
    let k = choose|k: int| spec_first_joined(held, k);
    assert(spec_first_joined(held, k));
    if k < i {
        assert(!held[k].joined);
    }
    if i < k {
        assert(!held[i].joined);
    }
}

/// LA-8. A joined room opens: where the account has joined one of the
/// rooms held for a link, the answer is that room whatever the link's kind
/// and whether or not the user confirmed anything, and a room opens in no
/// other case.
pub proof fn lemma_la8_a_joined_room_opens(
    kind: UriKind,
    event: bool,
    held: Seq<HeldRoom>,
    confirmed: bool,
    i: int,
)
    requires
        0 <= i < held.len(),
        held[i].joined,
        forall|j: int| 0 <= j < i ==> !(#[trigger] held[j]).joined,
    ensures
        spec_link_opens(kind, event, held, confirmed) == (LinkOpens::Room {
            room: held[i].room,
            event,
        }),
        forall|other: Seq<HeldRoom>|
            (forall|j: int| 0 <= j < other.len() ==> !(#[trigger] other[j]).joined) ==> !(
            #[trigger] spec_link_opens(kind, event, other, confirmed) is Room),
{
    assert(spec_first_joined(held, i));
    lemma_the_first_joined_is_one(held, i);
}

/// LA-9. Nothing starts without asking: where the account has joined none
/// of the rooms held for a link, the answer is a question until the user
/// has confirmed, the question and what follows it are about a chat for a
/// link to a user and about a join for a link to a room, and a join or a
/// chat is answered in no other case.
pub proof fn lemma_la9_nothing_starts_without_asking(
    kind: UriKind,
    event: bool,
    held: Seq<HeldRoom>,
    confirmed: bool,
)
    ensures
        spec_link_opens(kind, event, held, confirmed) is Join || spec_link_opens(
            kind,
            event,
            held,
            confirmed,
        ) is Chat ==> confirmed && forall|j: int|
            0 <= j < held.len() ==> !(#[trigger] held[j]).joined,
        !(spec_link_opens(kind, event, held, false) is Join),
        !(spec_link_opens(kind, event, held, false) is Chat),
        (forall|j: int| 0 <= j < held.len() ==> !(#[trigger] held[j]).joined) ==> spec_link_opens(
            kind,
            event,
            held,
            confirmed,
        ) == (if kind is User {
            if confirmed {
                LinkOpens::Chat
            } else {
                LinkOpens::AskChat
            }
        } else if confirmed {
            LinkOpens::Join
        } else {
            LinkOpens::AskJoin
        }),
{
    if spec_any_joined(held) {
        let i = choose|i: int| 0 <= i < held.len() && (#[trigger] held[i]).joined;
        assert(held[i].joined);
    }
}

/// LA-11. A panel whose policy is not known gets the strictest answer: no
/// confirmation, so no link reaches the browser; a Matrix link, and no
/// other, opens in the app; and for every policy the panel might have, the
/// answer is that policy's own, except that what it would confirm is
/// copied.
pub proof fn lemma_la11_an_unknown_policy_is_the_strictest(
    link: LinkModel,
    policy: NetworkPolicy,
    require_tor: bool,
)
    ensures
        !(spec_link_action_for(link, PanelPolicy::Unknown) is Confirm),
        spec_link_action_for(link, PanelPolicy::Unknown) is OpenInApp <==> link.matrix,
        spec_link_action_for(link, PanelPolicy::Known { policy, require_tor }) == spec_link_action(
            link,
            policy,
            require_tor,
        ),
        spec_link_action(link, policy, require_tor) is Confirm ==> spec_link_action_for(
            link,
            PanelPolicy::Unknown,
        ) == LinkAction::CopyOnly,
        !(spec_link_action(link, policy, require_tor) is Confirm) ==> spec_link_action_for(
            link,
            PanelPolicy::Unknown,
        ) == spec_link_action(link, policy, require_tor),
{
    lemma_la6_require_tor_copies_what_it_would_confirm(link, policy);
    lemma_la6_require_tor_copies_what_it_would_confirm(link, NetworkPolicy::Tor);
    lemma_la1_matrix_links_stay_in_the_app(link, NetworkPolicy::Tor, true);
    super::link::lemma_la7_the_answer_is_a_function_of_the_link(link, policy, require_tor);
}

} // verus!
