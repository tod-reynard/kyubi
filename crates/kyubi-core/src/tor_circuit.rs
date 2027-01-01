// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What the picture of an account's Tor circuits says (D1350): which stops are
//! drawn for a circuit, what stands there when none is drawn, and when the helper
//! is asked.
//!
//! Component 227 of [verification.md](../../../docs/verification.md),
//! properties TR-1 to TR-10. No address, country or name comes in here: a relay
//! is its place in the list that the helper sent (D1351).
//!
//! - [`stops`]: the stops of one circuit, from this computer to the homeserver;
//! - [`said`]: what an account's page says of its circuits;
//! - [`asks_now`]: whether the page asks the helper at this moment.
use crate::account_state::AccountState;
use crate::egress::NetworkPolicy;
use vstd::prelude::*;

verus! {

/// The most hops of a circuit that is drawn. The longest that arti 0.49.0
/// makes for a stream has five, with the onion service's side as one.
pub const HOPS_MAX: usize = 8;

/// How long the page waits after a question that was answered before it asks
/// again, in milliseconds.
pub const ASK_EVERY_MS: u64 = 3_000;

/// How old an answer may be and still be shown, in milliseconds, and how long the
/// page waits for one before it asks again.
pub const STALE_MS: u64 = 10_000;

/// One hop of a circuit, as the helper names it (D1351).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Hop {
    /// A relay that kyubi's Tor chose.
    Relay,
    /// The first relay, where the user's own bridges are in use. Its address
    /// stays in the helper.
    Bridge,
    /// Everything that the onion service chose, as one hop.
    Onion,
}

/// What a stop of the picture is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StopKind {
    /// This computer.
    Computer,
    /// The entry relay.
    Entry,
    /// The user's bridge, in the entry relay's place.
    Bridge,
    /// A relay between two others.
    Middle,
    /// The last relay that kyubi's Tor chose on the way to an onion service,
    /// where the two ways meet.
    Meeting,
    /// The relay from which the way leaves Tor.
    Exit,
    /// The relays that the onion service chose, which nobody here can see.
    OnionRelays,
    /// The homeserver.
    Homeserver {
        /// Whether it is reached as an onion service.
        onion: bool,
    },
}

/// One stop of the picture.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Stop {
    /// What it is.
    pub kind: StopKind,
    /// The place in the helper's list of the hop it stands for. This computer
    /// and the homeserver stand for none.
    pub hop: Option<usize>,
}

/// The helper's last answer about an account.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Answer {
    /// Which run of the account's actor was asked about.
    pub run: u64,
    /// How many circuits it has in use.
    pub circuits: usize,
    /// How many milliseconds ago the helper gave it, or more, never less.
    pub age_ms: u64,
}

/// What an account's page says of its Tor circuits.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Said {
    /// Nothing, not even a heading: the account does not go through Tor.
    Nothing,
    /// That kyubi cannot see the circuits of the user's own Tor.
    Unseen,
    /// That the account is not connected.
    NotConnected,
    /// That the helper is being asked.
    Asking,
    /// That no circuit is in use now.
    NoneInUse,
    /// The circuits of the last answer.
    Circuits,
}

/// How many relays of a circuit kyubi's Tor chose, a bridge among them: all its
/// hops but an onion service's at the end.
pub closed spec fn spec_chosen(hops: Seq<Hop>) -> int {
    if hops.len() > 0 && hops.last() is Onion {
        hops.len() - 1
    } else {
        hops.len() as int
    }
}

/// TR-1. Whether these are the hops of a circuit: at least two relays and at
/// most [`HOPS_MAX`] hops, a bridge nowhere but first and an onion service
/// nowhere but last.
pub closed spec fn spec_is_circuit(hops: Seq<Hop>) -> bool {
    &&& spec_chosen(hops) >= 2
    &&& hops.len() <= HOPS_MAX
    &&& forall|i: int| 0 <= i < hops.len() && #[trigger] hops[i] is Bridge ==> i == 0
    &&& forall|i: int| 0 <= i < hops.len() && #[trigger] hops[i] is Onion ==> i == hops.len() - 1
}

/// TR-3, TR-4. What the stop of the hop at place `i` of a circuit is.
pub closed spec fn spec_kind(hops: Seq<Hop>, i: int) -> StopKind {
    if hops[i] is Onion {
        StopKind::OnionRelays
    } else if i == 0 {
        if hops[i] is Bridge {
            StopKind::Bridge
        } else {
            StopKind::Entry
        }
    } else if i < spec_chosen(hops) - 1 {
        StopKind::Middle
    } else if spec_chosen(hops) < hops.len() {
        StopKind::Meeting
    } else {
        StopKind::Exit
    }
}

/// TR-2. The stops of a circuit: this computer, one stop for each hop in the
/// circuit's order, and the homeserver.
pub closed spec fn spec_stops(hops: Seq<Hop>) -> Seq<Stop> {
    Seq::new(
        hops.len() + 2,
        |k: int|
            if k == 0 {
                Stop { kind: StopKind::Computer, hop: None }
            } else if k <= hops.len() {
                Stop { kind: spec_kind(hops, k - 1), hop: Some((k - 1) as usize) }
            } else {
                Stop {
                    kind: StopKind::Homeserver { onion: spec_chosen(hops) < hops.len() },
                    hop: None,
                }
            },
    )
}

/// TR-6. Whether an account in this state can have a connection: every one whose
/// client exists. A rejected token or a server that kyubi can't use ends neither
/// the actor nor the client.
pub closed spec fn spec_may_connect(state: AccountState) -> bool {
    match state {
        AccountState::Starting
        | AccountState::Syncing
        | AccountState::Offline
        | AccountState::Error
        | AccountState::Unsupported
        | AccountState::SoftLoggedOut
        | AccountState::SignedOut => true,
        AccountState::Locked
        | AccountState::WaitingForTor
        | AccountState::Paused
        | AccountState::Stopped => false,
    }
}

/// TR-7, TR-9. Whether an answer says what is in use now: it is about this very
/// run, and not too old.
pub closed spec fn spec_counts(answer: Answer, run: u64) -> bool {
    answer.run == run && answer.age_ms <= STALE_MS
}

/// TR-5 to TR-7, TR-9. What an account's page says of its circuits.
pub closed spec fn spec_said(
    policy: NetworkPolicy,
    state: AccountState,
    unsettled: bool,
    run: u64,
    answer: Option<Answer>,
) -> Said {
    match policy {
        NetworkPolicy::Direct | NetworkPolicy::Proxy => Said::Nothing,
        NetworkPolicy::TorExternal => Said::Unseen,
        NetworkPolicy::Tor => if unsettled || !spec_may_connect(state) {
            Said::NotConnected
        } else {
            match answer {
                Some(last) => if !spec_counts(last, run) {
                    Said::Asking
                } else if last.circuits == 0 {
                    Said::NoneInUse
                } else {
                    Said::Circuits
                },
                None => Said::Asking,
            }
        },
    }
}

/// TR-8. Whether what the page says comes from the helper.
pub closed spec fn spec_from_helper(said: Said) -> bool {
    match said {
        Said::Asking | Said::NoneInUse | Said::Circuits => true,
        Said::Nothing | Said::Unseen | Said::NotConnected => false,
    }
}

/// TR-10. Whether the next question is due: there was none, or the time after the
/// last one is over, which is longer while that one has no answer.
pub closed spec fn spec_due(since_ms: Option<u64>, out: bool) -> bool {
    match since_ms {
        Some(since) => since >= if out {
            STALE_MS
        } else {
            ASK_EVERY_MS
        },
        None => true,
    }
}

/// TR-8, TR-10. Whether the helper is asked now.
pub closed spec fn spec_asks_now(
    says: Said,
    watched: bool,
    since_ms: Option<u64>,
    out: bool,
) -> bool {
    watched && spec_from_helper(says) && spec_due(since_ms, out)
}

/// Decides the stops that are drawn for one circuit, one under the other, from
/// this computer to the homeserver, from its hops in order.
///
/// - TR-1: there is no picture exactly for a list that no circuit has, or that
///   is longer than [`HOPS_MAX`].
/// - TR-2: this computer is first, the homeserver last, and between them each
///   hop has one stop, in its order, which says its place in `hops`.
/// - TR-3: the first hop is the entry relay or the bridge. The last is the exit
///   where there is no onion service, and every other relay is a middle one.
/// - TR-4: to an onion service there is no exit: the last relay before it is
///   where the ways meet, and the homeserver is an onion one.
///
/// The function has no precondition and never panics.
pub fn stops(hops: &[Hop]) -> (shown: Option<Vec<Stop>>)
    ensures
        shown is Some <==> spec_is_circuit(hops@),
        shown is Some ==> shown->0@ == spec_stops(hops@),
        // TR-1.
        hops@.len() < 2 || hops@.len() > 8 ==> shown is None,
        hops@.len() == 2 && hops@[1] is Onion ==> shown is None,
        forall|i: int| 0 < i < hops@.len() && #[trigger] hops@[i] is Bridge ==> shown is None,
        forall|i: int| 0 <= i < hops@.len() - 1 && #[trigger] hops@[i] is Onion ==> shown is None,
        // TR-2.
        shown is Some ==> shown->0@.len() == hops@.len() + 2,
        shown is Some ==> shown->0@[0] == (Stop { kind: StopKind::Computer, hop: None }),
        shown is Some ==> forall|k: int|
            0 < k <= hops@.len() ==> (#[trigger] shown->0@[k]).hop == Some((k - 1) as usize),
        shown is Some ==> shown->0@.last().hop is None,
        // TR-3, TR-4.
        shown is Some ==> (shown->0@[1].kind is Bridge <==> hops@[0] is Bridge),
        shown is Some ==> (shown->0@[1].kind is Entry <==> hops@[0] is Relay),
        shown is Some ==> forall|k: int|
            0 <= k < shown->0@.len() ==> ((#[trigger] shown->0@[k]).kind is Exit <==> k
                == hops@.len() && hops@.last() is Relay),
        shown is Some ==> forall|k: int|
            0 <= k < shown->0@.len() ==> ((#[trigger] shown->0@[k]).kind is Meeting <==> k
                == hops@.len() - 1 && hops@.last() is Onion),
        shown is Some ==> shown->0@.last().kind == (StopKind::Homeserver {
            onion: hops@.last() is Onion,
        }),
{
    let n = hops.len();
    if n == 0 || n > HOPS_MAX {
        return None;
    }
    let onion = matches!(hops[n - 1], Hop::Onion);
    let chosen = if onion {
        n - 1
    } else {
        n
    };
    if chosen < 2 {
        return None;
    }
    let mut list = Vec::new();
    list.push(Stop { kind: StopKind::Computer, hop: None });
    let mut i: usize = 0;
    while i < n
        invariant
            i <= n,
            n == hops@.len(),
            onion == (hops@.last() is Onion),
            chosen == spec_chosen(hops@),
            forall|j: int| 0 <= j < i && #[trigger] hops@[j] is Bridge ==> j == 0,
            forall|j: int| 0 <= j < i && #[trigger] hops@[j] is Onion ==> j == n - 1,
            list@ =~= spec_stops(hops@).take(i + 1),
        decreases n - i,
    {
        let hop = hops[i];
        if (matches!(hop, Hop::Onion) && i < n - 1) || (matches!(hop, Hop::Bridge) && i > 0) {
            return None;
        }
        let kind = match hop {
            Hop::Onion => StopKind::OnionRelays,
            Hop::Bridge => StopKind::Bridge,
            Hop::Relay => if i == 0 {
                StopKind::Entry
            } else if i < chosen - 1 {
                StopKind::Middle
            } else if onion {
                StopKind::Meeting
            } else {
                StopKind::Exit
            },
        };
        list.push(Stop { kind, hop: Some(i) });
        i += 1;
    }
    list.push(Stop { kind: StopKind::Homeserver { onion }, hop: None });
    Some(list)
}

/// Decides what an account's page says of its Tor circuits: from its network
/// policy, its state, whether its actor is being replaced or was left stopped
/// (`unsettled`), which run of its actor it has now, and the helper's last
/// answer about it.
///
/// - TR-5: nothing for an account that is not under a Tor policy, and under
///   `tor-external` that kyubi cannot see the circuits, whatever else holds.
/// - TR-6: under `tor`, that the account is not connected exactly while it is
///   unsettled or in a state in which it has no client, or no Tor.
/// - TR-7: else, that the helper is asked while there is no answer about this
///   very run, and that none is in use, or the circuits, only by such an answer.
///   So after "New Tor circuit" an old circuit is never shown.
/// - TR-9: an answer older than [`STALE_MS`] is as none.
///
/// The function has no precondition and never panics.
pub fn said(
    policy: NetworkPolicy,
    state: AccountState,
    unsettled: bool,
    run: u64,
    answer: Option<Answer>,
) -> (says: Said)
    ensures
        says == spec_said(policy, state, unsettled, run, answer),
        // TR-5.
        says is Nothing <==> policy is Direct || policy is Proxy,
        says is Unseen <==> policy is TorExternal,
        // TR-6.
        says is NotConnected <==> policy is Tor && (unsettled || state is Locked
            || state is WaitingForTor || state is Paused || state is Stopped),
        // TR-7, TR-9.
        says is NoneInUse ==> answer is Some && answer->0.run == run && answer->0.circuits == 0
            && answer->0.age_ms <= 10_000,
        says is Circuits ==> policy is Tor && answer is Some && answer->0.run == run
            && answer->0.circuits > 0 && answer->0.age_ms <= 10_000,
        says is Asking ==> answer is None || answer->0.run != run || answer->0.age_ms > 10_000,
{
    match policy {
        NetworkPolicy::Direct | NetworkPolicy::Proxy => return Said::Nothing,
        NetworkPolicy::TorExternal => return Said::Unseen,
        NetworkPolicy::Tor => {},
    }
    let connects = match state {
        AccountState::Starting
        | AccountState::Syncing
        | AccountState::Offline
        | AccountState::Error
        | AccountState::Unsupported
        | AccountState::SoftLoggedOut
        | AccountState::SignedOut => true,
        AccountState::Locked
        | AccountState::WaitingForTor
        | AccountState::Paused
        | AccountState::Stopped => false,
    };
    if unsettled || !connects {
        return Said::NotConnected;
    }
    match answer {
        Some(last) if last.run == run && last.age_ms <= STALE_MS => if last.circuits == 0 {
            Said::NoneInUse
        } else {
            Said::Circuits
        },
        _ => Said::Asking,
    }
}

/// Decides whether the page asks the helper at this moment: from what it says,
/// whether it is on screen in the window in front (`watched`), how many
/// milliseconds ago the last question about this run left, if one did, and
/// whether that question has no answer yet (`out`).
///
/// - TR-8: never for a page that is not watched, or that says what does not come
///   from the helper.
/// - TR-10: else exactly when there was no question yet, [`ASK_EVERY_MS`] passed
///   since one that was answered, or [`STALE_MS`] since one that was not. So an
///   answer that is lost does not end the asking.
///
/// The function has no precondition and never panics.
pub fn asks_now(says: Said, watched: bool, since_ms: Option<u64>, out: bool) -> (asks: bool)
    ensures
        asks == spec_asks_now(says, watched, since_ms, out),
        // TR-8.
        !watched ==> !asks,
        says is Nothing || says is Unseen || says is NotConnected ==> !asks,
        // TR-10.
        asks && since_ms is Some && !out ==> since_ms->0 >= 3_000,
        asks && since_ms is Some && out ==> since_ms->0 >= 10_000,
        watched && (says is Asking || says is NoneInUse || says is Circuits) && !asks
            ==> since_ms is Some && since_ms->0 < if out {
            10_000u64
        } else {
            3_000
        },
{
    let from_helper = match says {
        Said::Asking | Said::NoneInUse | Said::Circuits => true,
        Said::Nothing | Said::Unseen | Said::NotConnected => false,
    };
    let due = match since_ms {
        Some(since) => since >= if out {
            STALE_MS
        } else {
            ASK_EVERY_MS
        },
        None => true,
    };
    watched && from_helper && due
}

/// The hops of a circuit as it is built: the first relay or a bridge, `more`
/// relays after it, and an onion service or none.
pub closed spec fn spec_built(bridge: bool, more: nat, onion: bool) -> Seq<Hop> {
    seq![
        if bridge {
            Hop::Bridge
        } else {
            Hop::Relay
        },
    ] + Seq::new(more, |i: int| Hop::Relay) + if onion {
        seq![Hop::Onion]
    } else {
        seq![]
    }
}

/// TR-1. The lists that have a picture are those that can be built: a first
/// relay or a bridge, one relay more at least, and an onion service or none, in
/// eight hops at most.
pub proof fn lemma_tr1_what_is_built_is_drawn(hops: Seq<Hop>, bridge: bool, more: nat, onion: bool)
    ensures
        spec_is_circuit(spec_built(bridge, more, onion)) <==> more >= 1 && 1 + more + (if onion {
            1int
        } else {
            0
        }) <= 8,
        spec_is_circuit(hops) ==> hops == spec_built(
            hops[0] is Bridge,
            (hops.len() - if hops.last() is Onion {
                2int
            } else {
                1
            }) as nat,
            hops.last() is Onion,
        ),
{
}

/// TR-1 to TR-4. The picture in values: three relays; a bridge before two
/// relays; the shortest way; three relays to an onion service; and a bridge and
/// one relay to one.
pub proof fn lemma_tr3_pictures_in_values()
    ensures
        ({
            let relay = Hop::Relay;
            let computer = Stop { kind: StopKind::Computer, hop: None };
            let open = Stop { kind: StopKind::Homeserver { onion: false }, hop: None };
            let onion = Stop { kind: StopKind::Homeserver { onion: true }, hop: None };
            &&& spec_is_circuit(seq![relay, relay, relay])
            &&& spec_stops(seq![relay, relay, relay]) == seq![
                computer,
                Stop { kind: StopKind::Entry, hop: Some(0) },
                Stop { kind: StopKind::Middle, hop: Some(1) },
                Stop { kind: StopKind::Exit, hop: Some(2) },
                open,
            ]
            &&& spec_is_circuit(seq![Hop::Bridge, relay, relay])
            &&& spec_stops(seq![Hop::Bridge, relay, relay]) == seq![
                computer,
                Stop { kind: StopKind::Bridge, hop: Some(0) },
                Stop { kind: StopKind::Middle, hop: Some(1) },
                Stop { kind: StopKind::Exit, hop: Some(2) },
                open,
            ]
            &&& spec_is_circuit(seq![relay, relay])
            &&& spec_stops(seq![relay, relay]) == seq![
                computer,
                Stop { kind: StopKind::Entry, hop: Some(0) },
                Stop { kind: StopKind::Exit, hop: Some(1) },
                open,
            ]
            &&& spec_is_circuit(seq![relay, relay, relay, Hop::Onion])
            &&& spec_stops(seq![relay, relay, relay, Hop::Onion]) == seq![
                computer,
                Stop { kind: StopKind::Entry, hop: Some(0) },
                Stop { kind: StopKind::Middle, hop: Some(1) },
                Stop { kind: StopKind::Meeting, hop: Some(2) },
                Stop { kind: StopKind::OnionRelays, hop: Some(3) },
                onion,
            ]
            &&& spec_is_circuit(seq![Hop::Bridge, relay, Hop::Onion])
            &&& spec_stops(seq![Hop::Bridge, relay, Hop::Onion]) == seq![
                computer,
                Stop { kind: StopKind::Bridge, hop: Some(0) },
                Stop { kind: StopKind::Meeting, hop: Some(1) },
                Stop { kind: StopKind::OnionRelays, hop: Some(2) },
                onion,
            ]
        }),
{
}

/// TR-4. The same relays with an onion service behind them: every stop before
/// the last relay stays, the exit becomes where the ways meet, and the service's
/// relays and its onion homeserver follow.
pub proof fn lemma_tr4_an_onion_service_takes_the_exit_away(hops: Seq<Hop>)
    requires
        spec_is_circuit(hops),
        hops.last() is Relay,
        hops.len() < 8,
    ensures
        ({
            let n = hops.len() as int;
            let open = spec_stops(hops);
            let onion = spec_stops(hops.push(Hop::Onion));
            &&& spec_is_circuit(hops.push(Hop::Onion))
            &&& onion.len() == open.len() + 1
            &&& forall|k: int| 0 <= k < n ==> #[trigger] onion[k] == open[k]
            &&& open[n] == Stop { kind: StopKind::Exit, hop: Some((n - 1) as usize) }
            &&& onion[n] == Stop { kind: StopKind::Meeting, hop: Some((n - 1) as usize) }
            &&& onion[n + 1] == Stop { kind: StopKind::OnionRelays, hop: Some(n as usize) }
            &&& open.last().kind == StopKind::Homeserver { onion: false }
            &&& onion.last().kind == StopKind::Homeserver { onion: true }
        }),
{
}

/// TR-7. D1350's promise: an answer about another run of the actor, earlier or
/// later and whatever it holds, is as none at all, so what an actor before this
/// one used is never shown; and no circuit is shown for an account that does not
/// use kyubi's own Tor, whatever was answered.
pub proof fn lemma_tr7_no_circuit_of_another_run(
    policy: NetworkPolicy,
    state: AccountState,
    unsettled: bool,
    run: u64,
    last: Answer,
)
    ensures
        last.run != run ==> spec_said(policy, state, unsettled, run, Some(last)) == spec_said(
            policy,
            state,
            unsettled,
            run,
            None,
        ),
        !(spec_said(policy, state, unsettled, run, None) is Circuits),
        !(spec_said(policy, state, unsettled, run, None) is NoneInUse),
        !(policy is Tor) ==> !(spec_said(policy, state, unsettled, run, Some(last)) is Circuits),
{
}

/// TR-7. "New Tor circuit" in values: a syncing account of run 4 shows its two
/// circuits; while its actor is replaced it is not connected; run 5 asks, though
/// the answer about run 4 is still there; and then shows what it was told.
pub proof fn lemma_tr7_a_new_circuit_in_values()
    ensures
        ({
            let tor = NetworkPolicy::Tor;
            let sync = AccountState::Syncing;
            let old = Some(Answer { run: 4, circuits: 2, age_ms: 900 });
            let none = Some(Answer { run: 5, circuits: 0, age_ms: 0 });
            let new = Some(Answer { run: 5, circuits: 1, age_ms: 0 });
            &&& spec_said(tor, sync, false, 4, old) is Circuits
            &&& spec_said(tor, sync, true, 4, old) is NotConnected
            &&& spec_said(tor, AccountState::Starting, false, 5, old) is Asking
            &&& spec_said(tor, sync, false, 5, old) is Asking
            &&& spec_said(tor, sync, false, 5, none) is NoneInUse
            &&& spec_said(tor, sync, false, 5, new) is Circuits
        }),
{
}

/// TR-6. Connected or not, in values, for an account with a fresh answer that
/// has one circuit: a signed-out one still shows it, since its client lives on
/// and may hold a connection, and one that is paused does not.
pub proof fn lemma_tr6_states_in_values()
    ensures
        ({
            let tor = NetworkPolicy::Tor;
            let last = Some(Answer { run: 1, circuits: 1, age_ms: 0 });
            &&& spec_said(tor, AccountState::Starting, false, 1, last) is Circuits
            &&& spec_said(tor, AccountState::Offline, false, 1, last) is Circuits
            &&& spec_said(tor, AccountState::Error, false, 1, last) is Circuits
            &&& spec_said(tor, AccountState::Unsupported, false, 1, last) is Circuits
            &&& spec_said(tor, AccountState::SoftLoggedOut, false, 1, last) is Circuits
            &&& spec_said(tor, AccountState::SignedOut, false, 1, last) is Circuits
            &&& spec_said(tor, AccountState::Paused, false, 1, last) is NotConnected
            &&& spec_said(tor, AccountState::WaitingForTor, false, 1, last) is NotConnected
        }),
{
}

/// TR-8. In the account's own terms: a watched page that has not asked yet asks
/// exactly about a settled account over kyubi's own Tor that is not locked,
/// waiting for Tor, paused or stopped. No answer, whatever it holds, has a say in
/// whom the helper is asked about.
pub proof fn lemma_tr8_whom_the_helper_is_asked_about(
    policy: NetworkPolicy,
    state: AccountState,
    unsettled: bool,
    run: u64,
    answer: Option<Answer>,
)
    ensures
        spec_asks_now(spec_said(policy, state, unsettled, run, answer), true, None, false)
            <==> policy is Tor && !unsettled && !(state is Locked || state is WaitingForTor
            || state is Paused || state is Stopped),
{
}

/// TR-9. An answer grows old: shown at ten seconds and not a moment later, when
/// the page says that it asks, as with no answer. An answer that is not shown for
/// its age is not shown when it is older still.
pub proof fn lemma_tr9_an_answer_grows_old(
    policy: NetworkPolicy,
    state: AccountState,
    unsettled: bool,
    run: u64,
    young: Answer,
    old: Answer,
)
    ensures
        ({
            let tor = NetworkPolicy::Tor;
            let sync = AccountState::Syncing;
            let at = |age_ms: u64| Some(Answer { run: 1, circuits: 1, age_ms });
            &&& spec_said(tor, sync, false, 1, at(10_000)) is Circuits
            &&& spec_said(tor, sync, false, 1, at(10_001)) is Asking
        }),
        young.run == old.run && young.circuits == old.circuits && young.age_ms <= old.age_ms ==> {
            let before = spec_said(policy, state, unsettled, run, Some(young));
            let after = spec_said(policy, state, unsettled, run, Some(old));
            after == before || after == spec_said(policy, state, unsettled, run, None)
        },
{
}

/// TR-10. When the next question leaves, in values: at once where there was none;
/// three seconds after one that was answered; and ten after one that was not.
pub proof fn lemma_tr10_questions_in_values()
    ensures
        spec_asks_now(Said::Asking, true, None, false),
        !spec_asks_now(Said::Circuits, true, Some(2_999), false),
        spec_asks_now(Said::Circuits, true, Some(3_000), false),
        spec_asks_now(Said::NoneInUse, true, Some(3_000), false),
        !spec_asks_now(Said::Asking, true, Some(9_999), true),
        spec_asks_now(Said::Asking, true, Some(10_000), true),
        !spec_asks_now(Said::Asking, false, None, false),
        !spec_asks_now(Said::NotConnected, true, Some(60_000), false),
{
}

/// TR-9, TR-10. The asking never ends by itself: where a watched page lets go of
/// an answer for its age, the question after it is due or has left already, for
/// the answer is no older than its question.
pub proof fn lemma_tr10_an_old_answer_has_its_question_due(
    state: AccountState,
    run: u64,
    last: Answer,
    since_ms: u64,
    out: bool,
)
    requires
        last.run == run,
        last.age_ms > STALE_MS,
        since_ms >= last.age_ms,
    ensures
        ({
            let says = spec_said(NetworkPolicy::Tor, state, false, run, Some(last));
            says is NotConnected || (says is Asking && spec_asks_now(
                says,
                true,
                Some(since_ms),
                out,
            ))
        }),
{
}

} // verus!
