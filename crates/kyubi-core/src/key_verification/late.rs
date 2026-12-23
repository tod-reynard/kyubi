// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Verification messages whose room key came late: from which of a room's
//! last messages on they are read from the server again.
//!
//! Properties KV-18 to KV-22 of component 25 of
//! [verification.md](../../../../docs/verification.md). matrix-sdk hands a
//! message in a room to its verification machine only while it handles the
//! sync response that brings the message, and only if it decrypts then
//! (Q247, bug B451). One that comes before its key is decrypted later for
//! the timeline alone: a running flow stands still, or the user is never
//! asked.
//!
//! When a room key arrives, the shell gives [`read_from`] the room's last
//! messages, and asks the server again for those from the answer on (D394,
//! D395). The SDK, which then has the key, handles them.
//!
//! It handles every one of them, not only the late one, and that can do
//! harm. The SDK forgets a request that has ended (`garbage_collect` in
//! matrix-sdk-crypto 0.20.1's `verification/machine.rs`), so one it reads
//! again within ten minutes is new to it and the user is asked once more.
//! And a request that is new to it, from a user with whom another flow
//! runs, makes it cancel both (`insert_request`). So a reading begins at a
//! message worth it and brings none that does harm.
use vstd::prelude::*;

verus! {

/// KV-18. Whether a request sent at `sent_ms` is too old for the SDK when
/// its clock says `now_ms`, both in milliseconds since the Unix epoch: more
/// than 600 seconds, with each of the two cut to whole seconds first.
pub closed spec fn spec_too_old(sent_ms: u64, now_ms: u64) -> bool {
    now_ms as int / 1000 - sent_ms as int / 1000 > 600
}

/// KV-18. Whether the SDK takes a request by its time: it is not too old,
/// and at most 300 seconds ahead of the clock, cut to whole seconds alike.
pub closed spec fn spec_in_time(sent_ms: u64, now_ms: u64) -> bool {
    !spec_too_old(sent_ms, now_ms) && sent_ms as int / 1000 - now_ms as int / 1000 <= 300
}

/// KV-19. Whether a message is worth a reading: a key that just came opens
/// it, another user sent it, and it is a step of a flow that runs, or a
/// request to this account that was never seen, with no other flow of its
/// sender beside it, which the SDK would still take.
pub closed spec fn spec_wanted(message: LateMessage, now_ms: u64) -> bool {
    message.opened && !message.own && match message.kind {
        LateKind::Request { to_me, flow, beside } => to_me && flow is Never && !beside
            && spec_in_time(message.sent_ms, now_ms),
        LateKind::Step { flow } => flow is Runs,
        LateKind::Other => false,
    }
}

/// KV-20. Whether a reading that brings a message does harm: it is another
/// user's request to this account, not too old, and either its flow has
/// ended, so the user would be asked again, or it was never seen and another
/// flow of its sender is there, so the SDK would cancel both. Which key
/// opens it does not matter, nor how far ahead of the clock it is.
pub closed spec fn spec_harmful(message: LateMessage, now_ms: u64) -> bool {
    !message.own && match message.kind {
        LateKind::Request { to_me, flow, beside } => to_me && (flow is Ended || (flow is Never
            && beside)) && !spec_too_old(message.sent_ms, now_ms),
        LateKind::Step { .. } => false,
        LateKind::Other => false,
    }
}

/// KV-21. Whether a reading may begin at the message `i`: it is wanted, and
/// neither it nor any message after it is harmful.
pub closed spec fn spec_may_begin(messages: Seq<LateMessage>, now_ms: u64, i: int) -> bool {
    &&& 0 <= i < messages.len()
    &&& spec_wanted(messages[i], now_ms)
    &&& forall|j: int| i <= j < messages.len() ==> !spec_harmful(#[trigger] messages[j], now_ms)
}

/// KV-21. Whether `from` is the answer for `messages`: the first message at
/// which a reading may begin, and `None` when there is none.
pub closed spec fn spec_reads_from(
    messages: Seq<LateMessage>,
    now_ms: u64,
    from: Option<usize>,
) -> bool {
    match from {
        Some(i) => spec_may_begin(messages, now_ms, i as int) && forall|k: int|
            0 <= k < i ==> !#[trigger] spec_may_begin(messages, now_ms, k),
        None => forall|k: int| !#[trigger] spec_may_begin(messages, now_ms, k),
    }
}

/// How the account stands to the verification flow a message belongs to. A
/// flow in a room is named by the event ID of its request.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FlowSeen {
    /// The account has not seen the flow since kyubi started.
    Never,
    /// The SDK holds the flow, and it is neither done nor cancelled.
    Runs,
    /// The flow is over: it was done or cancelled since kyubi started,
    /// whether or not the SDK still remembers it, or the room's messages
    /// show that it is.
    Ended,
}

/// What a message is to a verification.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LateKind {
    /// It asks for a verification: a room message of the type
    /// `m.key.verification.request`.
    Request {
        /// Whether it names the account's own user in `to`.
        to_me: bool,
        /// How the account stands to the flow it begins.
        flow: FlowSeen,
        /// Whether the SDK holds another flow with the same sender that is
        /// not cancelled: one that runs, or one that is done and not yet
        /// forgotten.
        beside: bool,
    },
    /// It takes a flow on or ends it: ready, start, accept, key, mac, done
    /// or cancel.
    Step {
        /// How the account stands to that flow.
        flow: FlowSeen,
    },
    /// Anything else, also a message that is not decrypted.
    Other,
}

/// One of a room's last messages, as the shell reads it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LateMessage {
    /// Whether it was handled before the key that opens it, and the SDK has
    /// not had it with its key since.
    pub opened: bool,
    /// Whether the account's own user ID sent it, from any device. Another
    /// of the user's accounts is not the account's own here, whatever
    /// [`party`](super::party) says of it.
    pub own: bool,
    /// What it is to a verification.
    pub kind: LateKind,
    /// Its `origin_server_ts`, in milliseconds since the Unix epoch.
    pub sent_ms: u64,
}

/// Decides from which of a room's last messages on, `messages`, the oldest
/// first, they are read from the server again now that a room key came;
/// `None` when they are not. `now_ms` is the system clock in milliseconds
/// since the Unix epoch.
///
/// - KV-19: a reading begins at a message that is worth it: one the key
///   opened, from another user, that is a step of a running flow or a
///   request the SDK would take and has not seen.
/// - KV-20: it brings no request that would ask the user again or have the
///   SDK cancel a flow.
/// - KV-21: it begins at the first message for which both hold, and the
///   answer is `None` exactly when they hold for none.
/// - KV-18: times count as the SDK counts them, over whole seconds.
/// - KV-22: an answer stays free of harm as time goes on; and no
///   precondition, no overflow, no panic, for any number of messages.
pub fn read_from(messages: &[LateMessage], now_ms: u64) -> (from: Option<usize>)
    ensures
        spec_reads_from(messages@, now_ms, from),
        // KV-18, KV-19. What a reading begins at, in milliseconds with no
        // division: too old begins 601 seconds after the start of the second
        // it was sent in, and too far ahead 301 seconds after the start of
        // this one.
        from matches Some(i) ==> {
            &&& i < messages@.len()
            &&& messages@[i as int].opened
            &&& !messages@[i as int].own
            &&& match messages@[i as int].kind {
                LateKind::Request { to_me, flow, beside } => {
                    let sent = messages@[i as int].sent_ms as int;
                    let now = now_ms as int;
                    &&& to_me
                    &&& flow == FlowSeen::Never
                    &&& !beside
                    &&& now - sent + sent % 1000 < 601_000
                    &&& sent - now + now % 1000 < 301_000
                },
                LateKind::Step { flow } => flow == FlowSeen::Runs,
                LateKind::Other => false,
            }
        },
        // KV-18, KV-20. Each request a reading brings is one the SDK passes
        // over, or a new one with no other flow beside it.
        from matches Some(i) ==> forall|j: int|
            i <= j < messages@.len() ==> match (#[trigger] messages@[j]).kind {
                LateKind::Request { to_me, flow, beside } => {
                    let sent = messages@[j].sent_ms as int;
                    let now = now_ms as int;
                    ||| messages@[j].own
                    ||| !to_me
                    ||| flow == FlowSeen::Runs
                    ||| flow == FlowSeen::Never && !beside
                    ||| now - sent + sent % 1000 >= 601_000
                },
                _ => true,
            },
        // KV-21. A wanted message is left out only for a harmful one after
        // it.
        ({
            let read = match from {
                Some(i) => i as int,
                None => messages@.len() as int,
            };
            forall|k: int|
                0 <= k < read && spec_wanted(#[trigger] messages@[k], now_ms) ==> exists|j: int|
                    k < j < messages@.len() && spec_harmful(#[trigger] messages@[j], now_ms)
        }),
{
    let now_s = now_ms / 1000;
    let mut from: Option<usize> = None;
    let mut i = messages.len();
    while i > 0
        invariant
            i <= messages@.len(),
            now_s == now_ms / 1000,
            from matches Some(f) ==> i <= f < messages@.len() && spec_wanted(
                messages@[f as int],
                now_ms,
            ),
            forall|k: int|
                i <= k < messages@.len() && (from matches Some(f) ==> k < f) ==> !spec_wanted(
                    #[trigger] messages@[k],
                    now_ms,
                ),
            forall|j: int|
                i <= j < messages@.len() ==> !spec_harmful(#[trigger] messages@[j], now_ms),
        decreases i,
    {
        i -= 1;
        let message = messages[i];
        let sent_s = message.sent_ms / 1000;
        let old = now_s > sent_s + 600;
        let ahead = sent_s > now_s + 300;
        let (wanted, harmful) = match message.kind {
            LateKind::Request { to_me: true, flow: FlowSeen::Never, beside: false } => (
                !old && !ahead,
                false,
            ),
            LateKind::Request { to_me: true, flow: FlowSeen::Never, beside: true }
            | LateKind::Request { to_me: true, flow: FlowSeen::Ended, .. } => (false, !old),
            LateKind::Step { flow: FlowSeen::Runs } => (true, false),
            _ => (false, false),
        };
        if harmful && !message.own {
            return from;
        }
        if wanted && message.opened && !message.own {
            from = Some(i);
        }
    }
    from
}

/// KV-18 in values. The last moment a request is taken and the first it is
/// not, on both sides, with the milliseconds that the cut to whole seconds
/// drops: a request may be 600.999 seconds old and still be taken, and
/// 600.001 seconds old and not be. Also both ends of the clock.
pub proof fn lemma_kv18_the_edges_in_values()
    ensures
        spec_in_time(1_000_000, 1_600_000),
        // Sent as a second begins: 600.999 and 601.000 seconds old.
        spec_in_time(1_000_000, 1_600_999),
        !spec_in_time(1_000_000, 1_601_000),
        // Sent as a second ends: 600.000 and 600.001 seconds old.
        spec_in_time(1_000_999, 1_600_999),
        !spec_in_time(1_000_999, 1_601_000),
        // 300.000, 300.999 and 301.000 ahead of a second's beginning.
        spec_in_time(1_300_000, 1_000_000),
        spec_in_time(1_300_999, 1_000_000),
        !spec_in_time(1_301_000, 1_000_000),
        // 300.000 and 300.001 ahead of a second's end.
        spec_in_time(1_300_999, 1_000_999),
        !spec_in_time(1_301_000, 1_000_999),
        // The two bounds are not each other's.
        spec_in_time(1_000_000, 1_400_000),
        !spec_in_time(1_400_000, 1_000_000),
        // The ends of the clock.
        spec_in_time(0, 0),
        spec_in_time(u64::MAX, u64::MAX),
        !spec_in_time(0, u64::MAX),
        !spec_in_time(u64::MAX, 0),
        // Out of time on the one side is too old, on the other it is not.
        spec_too_old(1_000_000, 1_601_000),
        !spec_too_old(1_301_000, 1_000_000),
{
}

/// KV-18. What the cut to whole seconds can change: nothing for a request
/// at most 600 seconds old or 300 ahead, which is taken, and nothing for one
/// 601 seconds old or 301 ahead, which is not. Only within the second
/// between does the answer depend on where the two moments fall.
pub proof fn lemma_kv18_the_cut_moves_less_than_a_second(sent_ms: u64, now_ms: u64)
    ensures
        -300_000 <= now_ms - sent_ms <= 600_000 ==> spec_in_time(sent_ms, now_ms),
        now_ms - sent_ms >= 601_000 ==> !spec_in_time(sent_ms, now_ms),
        sent_ms - now_ms >= 301_000 ==> !spec_in_time(sent_ms, now_ms),
{
}

/// KV-19 kind by kind. Of a message that a key opened and another user
/// sent, one kind of request is wanted while it is in time, and one kind of
/// step at any time. Nothing is wanted that no key opened or that the
/// account's own user sent.
pub proof fn lemma_kv19_wanted_kind_by_kind(sent_ms: u64, now_ms: u64)
    ensures
        ({
            let request = |to_me: bool, flow: FlowSeen, beside: bool|
                spec_wanted(
                    LateMessage {
                        opened: true,
                        own: false,
                        kind: LateKind::Request { to_me, flow, beside },
                        sent_ms,
                    },
                    now_ms,
                );
            let step = |flow: FlowSeen|
                spec_wanted(
                    LateMessage {
                        opened: true,
                        own: false,
                        kind: LateKind::Step { flow },
                        sent_ms,
                    },
                    now_ms,
                );
            &&& request(true, FlowSeen::Never, false) == spec_in_time(sent_ms, now_ms)
            &&& !request(true, FlowSeen::Never, true)
            &&& !request(true, FlowSeen::Runs, false)
            &&& !request(true, FlowSeen::Runs, true)
            &&& !request(true, FlowSeen::Ended, false)
            &&& !request(true, FlowSeen::Ended, true)
            &&& !request(false, FlowSeen::Never, false)
            &&& !request(false, FlowSeen::Never, true)
            &&& !request(false, FlowSeen::Runs, false)
            &&& !request(false, FlowSeen::Runs, true)
            &&& !request(false, FlowSeen::Ended, false)
            &&& !request(false, FlowSeen::Ended, true)
            &&& step(FlowSeen::Runs)
            &&& !step(FlowSeen::Never)
            &&& !step(FlowSeen::Ended)
            &&& !spec_wanted(
                LateMessage { opened: true, own: false, kind: LateKind::Other, sent_ms },
                now_ms,
            )
        }),
        forall|opened: bool, own: bool, kind: LateKind|
            !opened || own ==> !#[trigger] spec_wanted(
                LateMessage { opened, own, kind, sent_ms },
                now_ms,
            ),
{
}

/// KV-20 kind by kind. Whether or not a key opened it, another user's
/// request to this account does harm in three of its six kinds, until it is
/// too old. No step does, no other message, no request to somebody else and
/// nothing the account's own user sent.
pub proof fn lemma_kv20_harmful_kind_by_kind(opened: bool, sent_ms: u64, now_ms: u64)
    ensures
        ({
            let request = |to_me: bool, flow: FlowSeen, beside: bool|
                spec_harmful(
                    LateMessage {
                        opened,
                        own: false,
                        kind: LateKind::Request { to_me, flow, beside },
                        sent_ms,
                    },
                    now_ms,
                );
            &&& request(true, FlowSeen::Ended, false) == !spec_too_old(sent_ms, now_ms)
            &&& request(true, FlowSeen::Ended, true) == !spec_too_old(sent_ms, now_ms)
            &&& request(true, FlowSeen::Never, true) == !spec_too_old(sent_ms, now_ms)
            &&& !request(true, FlowSeen::Never, false)
            &&& !request(true, FlowSeen::Runs, false)
            &&& !request(true, FlowSeen::Runs, true)
        }),
        forall|flow: FlowSeen, beside: bool|
            !#[trigger] spec_harmful(
                LateMessage {
                    opened,
                    own: false,
                    kind: LateKind::Request { to_me: false, flow, beside },
                    sent_ms,
                },
                now_ms,
            ),
        forall|flow: FlowSeen|
            !#[trigger] spec_harmful(
                LateMessage { opened, own: false, kind: LateKind::Step { flow }, sent_ms },
                now_ms,
            ),
        !spec_harmful(LateMessage { opened, own: false, kind: LateKind::Other, sent_ms }, now_ms),
        forall|kind: LateKind|
            !#[trigger] spec_harmful(LateMessage { opened, own: true, kind, sent_ms }, now_ms),
{
}

/// KV-20. The caution about time is enough: a request to this account whose
/// flow has ended counts as harmful now if there is any later moment at
/// which the SDK would take it, however far ahead of the clock it is now.
pub proof fn lemma_kv20_what_the_sdk_takes_later_is_harmful_now(
    message: LateMessage,
    now_ms: u64,
    later_ms: u64,
)
    requires
        now_ms <= later_ms,
        !message.own,
        message.kind matches LateKind::Request { to_me, flow, .. } && to_me && flow is Ended,
        spec_in_time(message.sent_ms, later_ms),
    ensures
        spec_harmful(message, now_ms),
{
}

/// KV-19, KV-20. No message is both: what a reading is worth is never what
/// forbids it.
pub proof fn lemma_kv20_never_wanted_and_harmful(message: LateMessage, now_ms: u64)
    ensures
        !(spec_wanted(message, now_ms) && spec_harmful(message, now_ms)),
{
}

/// KV-21 in values: lists of messages with the answer for each.
pub proof fn lemma_kv21_the_answer_in_values()
    ensures
        ({
            let now = 1_000_000_000u64;
            let message = |opened: bool, kind: LateKind, sent_ms: u64|
                LateMessage { opened, own: false, kind, sent_ms };
            let ended = LateKind::Request { to_me: true, flow: FlowSeen::Ended, beside: false };
            // Wanted: a step of a running flow, and a new request.
            let step = message(true, LateKind::Step { flow: FlowSeen::Runs }, now);
            let new = message(
                true,
                LateKind::Request { to_me: true, flow: FlowSeen::Never, beside: false },
                now,
            );
            // Harmful: a request that has ended, one that is also 400
            // seconds ahead of the clock, and a new one beside a flow.
            let over = message(false, ended, now);
            let ahead = message(false, ended, 1_000_400_000);
            let beside = message(
                true,
                LateKind::Request { to_me: true, flow: FlowSeen::Never, beside: true },
                now,
            );
            // Neither: a request that ended 700 seconds ago, and a text.
            let past = message(false, ended, 999_300_000);
            let text = message(true, LateKind::Other, now);
            let gives = |messages: Seq<LateMessage>, from: Option<usize>|
                spec_reads_from(messages, now, from);
            &&& gives(seq![], None)
            &&& gives(
                seq![text, over],
                None,
            )
            // The first wanted one, not the last, and only from there.
            &&& gives(seq![step], Some(0))
            &&& gives(seq![text, new, text], Some(1))
            &&& gives(seq![step, text, step], Some(0))
            &&& gives(
                seq![new, step],
                Some(0),
            )
            // A harmful one after it forbids it; one before it does not.
            &&& gives(seq![step, over], None)
            &&& gives(seq![new, text, beside], None)
            &&& gives(seq![step, ahead], None)
            &&& gives(seq![over, step], Some(1))
            &&& gives(
                seq![beside, over, text, new],
                Some(3),
            )
            // One that is too old is no longer in the way.
            &&& gives(
                seq![step, past],
                Some(0),
            )
            // What can still be read is read, though not all that is wanted.
            &&& gives(seq![step, over, text, new, step], Some(3))
            &&& gives(seq![step, over, step, beside], None)
        }),
{
}

/// KV-21 put another way, as one walk back over the list finds it: with
/// `clear` the place after the last harmful message, or 0 if there is none,
/// the answer is the first wanted message at or after `clear`.
pub proof fn lemma_kv21_the_first_wanted_after_the_last_harmful(
    messages: Seq<LateMessage>,
    now_ms: u64,
    clear: int,
    from: Option<usize>,
)
    requires
        0 <= clear <= messages.len() <= usize::MAX,
        clear > 0 ==> spec_harmful(messages[clear - 1], now_ms),
        forall|j: int|
            clear <= j < messages.len() ==> !spec_harmful(#[trigger] messages[j], now_ms),
    ensures
        spec_reads_from(messages, now_ms, from) <==> match from {
            Some(i) => clear <= i < messages.len() && spec_wanted(messages[i as int], now_ms)
                && forall|k: int| clear <= k < i ==> !spec_wanted(#[trigger] messages[k], now_ms),
            None => forall|k: int|
                clear <= k < messages.len() ==> !spec_wanted(#[trigger] messages[k], now_ms),
        },
{
    // From `clear` on, a reading may begin exactly at what is wanted.
    assert forall|k: int| clear <= k < messages.len() implies spec_wanted(
        #[trigger] messages[k],
        now_ms,
    ) == spec_may_begin(messages, now_ms, k) by {}
}

/// KV-21. There is one answer for a list and a moment.
pub proof fn lemma_kv21_one_answer(
    messages: Seq<LateMessage>,
    now_ms: u64,
    one: Option<usize>,
    other: Option<usize>,
)
    requires
        spec_reads_from(messages, now_ms, one),
        spec_reads_from(messages, now_ms, other),
    ensures
        one == other,
{
}

/// KV-22. As time goes on. A request that is too old stays so. One that is
/// in time at two moments is in time at every moment between them, so it
/// comes into its time once at most and leaves it for good.
pub proof fn lemma_kv22_too_old_stays_too_old(sent_ms: u64, now_ms: u64, later_ms: u64)
    requires
        now_ms <= later_ms,
    ensures
        spec_too_old(sent_ms, now_ms) ==> spec_too_old(sent_ms, later_ms),
        forall|between_ms: u64|
            now_ms <= between_ms <= later_ms && spec_in_time(sent_ms, now_ms) && spec_in_time(
                sent_ms,
                later_ms,
            ) ==> #[trigger] spec_in_time(sent_ms, between_ms),
{
}

/// KV-22. An answer outlasts the moment it was given for. The reading comes
/// a little later than the answer, and no message it brings has become
/// harmful by the passing of time alone.
pub proof fn lemma_kv22_a_later_reading_is_as_harmless(
    messages: Seq<LateMessage>,
    now_ms: u64,
    later_ms: u64,
    from: usize,
)
    requires
        now_ms <= later_ms,
        spec_reads_from(messages, now_ms, Some(from)),
    ensures
        forall|j: int|
            from <= j < messages.len() ==> !spec_harmful(#[trigger] messages[j], later_ms),
{
}

} // verus!
