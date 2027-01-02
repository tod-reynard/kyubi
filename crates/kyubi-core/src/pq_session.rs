// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The post-quantum upgrade of the session with one other device: its steps,
//! and through which session a key may go (D1420).
//!
//! Component 240 of [verification.md](../../../docs/verification.md),
//! properties PQ-1 to PQ-9. The exchange itself is
//! [version 1](../../../docs/plans/post-quantum-sessions-protocol.md).
//!
//! [`step`] says what one message, one wait or one answer of the user does to
//! a [`Pair`], and what the shell does then. [`route`] gives the permit that a
//! room key or another secret needs to go to the device. What the interface
//! may say of a message is [`claim`](crate::pq_claim::claim)'s.
//!
//! The shell keeps the secrets of an offer only while [`Pair::offer`] names
//! it, and the session of an answer while [`Pair::answer`] does. Whatever a
//! step leaves out is deleted in the same write that stores the pair.
use crate::key_pool::AcctId;
use vstd::prelude::*;

verus! {

/// How many offers go out without an answer before the other device has to say
/// hello again, or the user to ask.
pub const MAX_TRIES: u8 = 4;

/// How many messages may be unreadable in a row before the session counts as
/// lost. Each but the last is answered with something the other can read.
pub const MAX_MISSED: u8 = 3;

/// Through which session a message of the exchange goes: the upgraded one that
/// is in use, or any other, an earlier upgraded one among them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via {
    /// The upgraded session that is in use.
    Upgraded,
    /// Another one.
    Other,
}

/// An upgraded session. The number and the side name it for both devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Session {
    /// The number of the offer that led to it.
    pub number: u64,
    /// Whether the offer was this device's.
    pub ours: bool,
    /// Whether the secret of own devices went into its keys.
    pub shared: bool,
}

/// An offer of this device that waits for its answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offered {
    /// Its number.
    pub number: u64,
    /// Whether it said that this device has the secret of own devices.
    pub shared: bool,
}

/// Whether the upgraded session in use counts as lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lost {
    /// It doesn't.
    No,
    /// It does, and the user has not said what to do.
    Asked,
    /// It does, and the two may start over.
    Agreed,
}

/// What this device knows of its session with one other device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pair {
    /// The other device said hello, or offered: it knows the exchange.
    pub greeted: bool,
    /// The upgraded session in use. With one the pair is pinned.
    pub session: Option<Session>,
    /// Whether that one counts as lost.
    pub lost: Lost,
    /// The offer of this device that waits.
    pub offer: Option<Offered>,
    /// The session that the last answer of this device made, until something
    /// is read in it or a newer answer takes its place.
    pub answer: Option<Session>,
    /// The offer of that answer came from outside the session in use, while the
    /// two started over.
    pub outside: bool,
    /// The user said to do without the upgrade here, and has not taken it back.
    pub plain: bool,
    /// The highest number this device gave an offer.
    pub last_ours: u64,
    /// The highest number of an offer that it answered.
    pub last_theirs: u64,
    /// How many offers went out since the last sign that they help.
    pub tries: u8,
    /// How many messages in a row were unreadable.
    pub missed: u8,
}

/// What holds for the pair while a step is decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    /// This device has the secret that the account's own devices share, and
    /// the other is one of them.
    pub shared: bool,
    /// The user said that this pair may do without it.
    pub waived: bool,
    /// A setting: start over without a question when the session is lost.
    pub again_by_itself: bool,
    /// The exchange is on for this device: by the settings, and by the user's
    /// yes where the other device is somebody else's.
    pub on: bool,
}

/// What happened. `now` is the clock in milliseconds, from which an offer gets
/// its number. What was decrypted is given first as [`Input::Read`],
/// [`Input::Finish`] or [`Input::Elsewhere`], and then as what it says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// The other device said hello.
    Hello {
        /// The clock in milliseconds.
        now: u64,
    },
    /// The time has come to try again, to give an offer up or to repeat the
    /// upgrade.
    Due {
        /// The clock in milliseconds.
        now: u64,
    },
    /// An offer came. `peer_first` is [`comes_first`] of the other device's
    /// key, `shared` whether the other says it has the shared secret.
    Offer {
        /// Through which session.
        via: Via,
        /// The offer's number.
        number: u64,
        /// The other device's key is the smaller.
        peer_first: bool,
        /// The other says it has the shared secret.
        shared: bool,
    },
    /// An answer came. `tag` says that its tag is right for the keys computed
    /// from it.
    Answer {
        /// Through which session.
        via: Via,
        /// The offer's number.
        number: u64,
        /// The other says it has the shared secret.
        shared: bool,
        /// The tag is right.
        tag: bool,
    },
    /// Something was decrypted in the session of [`Pair::answer`].
    Finish,
    /// Something was decrypted in the upgraded session in use.
    Read,
    /// Something was decrypted in any other session. `rested` says that this
    /// device sent the other no [`Act::Touch`] and no [`Act::SayLost`] for an
    /// hour.
    Elsewhere {
        /// Nothing of the kind went out for an hour.
        rested: bool,
    },
    /// A message came that no session of this device can read.
    Unreadable {
        /// The clock in milliseconds.
        now: u64,
        /// Nothing of the kind went out for an hour.
        rested: bool,
    },
    /// The other device said that it can't read the upgraded session in use,
    /// and named the last message that this device sent in it.
    Lost {
        /// The clock in milliseconds.
        now: u64,
    },
    /// The user said to start over where the session is lost.
    StartAgain {
        /// The clock in milliseconds.
        now: u64,
    },
    /// The user asked for another try.
    TryAgain {
        /// The clock in milliseconds.
        now: u64,
    },
    /// The user said that keys may go to this device as they did before any
    /// upgrade. That lasts until [`Input::TryAgain`].
    GoOnWithout,
}

/// What the shell does after a step. What it needs for that is stored in the
/// same write as the pair, and only then is anything sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// Nothing.
    Nothing,
    /// Send an offer with this number.
    Offer {
        /// The offer's number.
        number: u64,
        /// Through which session.
        via: Via,
    },
    /// Make a session for the offer with this number and answer it, through the
    /// very session that the offer came through.
    Answer {
        /// The offer's number.
        number: u64,
        /// Through which session.
        via: Via,
    },
    /// Send the stored answer again, byte for byte, through the session that the
    /// offer came through.
    AnswerAgain {
        /// The offer's number.
        number: u64,
        /// Through which session.
        via: Via,
    },
    /// Use the session of this answer from now on, and send something in it.
    Install {
        /// The offer's number.
        number: u64,
    },
    /// Use the session that an answer of this device made.
    Confirm,
    /// Send something empty, through the session that the pair uses.
    Touch {
        /// Through which session.
        via: Via,
    },
    /// Say that a message can't be read, and name it.
    SayLost,
    /// Ask whether to start over.
    AskToStartAgain,
    /// Ask whether to do without the shared secret.
    AskToWaive,
}

/// A pair that knows nothing yet.
pub open spec fn spec_new() -> Pair {
    Pair {
        greeted: false,
        session: None,
        lost: Lost::No,
        offer: None,
        answer: None,
        outside: false,
        plain: false,
        last_ours: 0,
        last_theirs: 0,
        tries: 0,
        missed: 0,
    }
}

/// What holds for every pair that [`step`] made from [`spec_new`].
pub open spec fn spec_sound(pair: Pair) -> bool {
    &&& pair.session is None ==> pair.lost is No
    &&& pair.session is Some ==> pair.greeted && !pair.plain
    &&& pair.plain ==> pair.offer is None && pair.answer is None
    &&& pair.outside ==> pair.answer is Some
    &&& pair.lost is Asked ==> pair.offer is None
    &&& pair.offer is Some ==> pair.offer->0.number <= pair.last_ours
    &&& pair.answer is Some ==> pair.answer->0.number == pair.last_theirs && !pair.answer->0.ours
    &&& pair.tries <= MAX_TRIES
    &&& pair.missed <= MAX_MISSED
}

/// Whether the pair uses an upgraded session that isn't lost.
pub open spec fn spec_upgraded(pair: Pair) -> bool {
    pair.session is Some && pair.lost is No
}

/// Through which session this device speaks.
pub open spec fn spec_way(pair: Pair) -> Via {
    if spec_upgraded(pair) {
        Via::Upgraded
    } else {
        Via::Other
    }
}

/// PQ-7. Whether an offer or an answer that came through this session counts:
/// for a pair that is pinned only through the session in use, and once the two
/// start over only through another.
pub closed spec fn spec_heard(pair: Pair, via: Via) -> bool {
    pair.session is None || match pair.lost {
        Lost::No => via is Upgraded,
        Lost::Asked => false,
        Lost::Agreed => via is Other,
    }
}

/// PQ-8. Whether a session without the shared secret is refused.
pub closed spec fn spec_refuses(policy: Policy, mixed: bool) -> bool {
    policy.shared && !policy.waived && !mixed
}

/// The number of the next offer: the clock, or one more than the last.
pub open spec fn spec_number(pair: Pair, now: u64) -> int {
    if now > pair.last_ours {
        now as int
    } else {
        pair.last_ours + 1
    }
}

/// An offer of this device, which takes the place of an earlier one.
pub closed spec fn spec_offer(pair: Pair, now: u64, policy: Policy) -> (Pair, Act) {
    let number = spec_number(pair, now);
    if number > u64::MAX || pair.tries >= MAX_TRIES || pair.plain || !policy.on {
        (Pair { offer: None, ..pair }, Act::Nothing)
    } else {
        (
            Pair {
                offer: Some(Offered { number: number as u64, shared: policy.shared }),
                last_ours: number as u64,
                tries: (pair.tries + 1) as u8,
                ..pair
            },
            Act::Offer { number: number as u64, via: spec_way(pair) },
        )
    }
}

/// The pair once it uses a new session.
pub open spec fn spec_uses(pair: Pair, session: Session) -> Pair {
    Pair {
        greeted: true,
        session: Some(session),
        last_ours: pair.last_ours,
        last_theirs: pair.last_theirs,
        ..spec_new()
    }
}

/// PQ-7. The session in use counts as lost from now on.
pub closed spec fn spec_lose(pair: Pair, now: u64, policy: Policy) -> (Pair, Act) {
    let over = Pair { offer: None, tries: 0, missed: 0, ..pair };
    if policy.again_by_itself {
        spec_offer(Pair { lost: Lost::Agreed, ..over }, now, policy)
    } else {
        (Pair { lost: Lost::Asked, ..over }, Act::AskToStartAgain)
    }
}

/// PQ-1 to PQ-8. One step.
pub closed spec fn spec_step(pair: Pair, input: Input, policy: Policy) -> (Pair, Act) {
    match input {
        Input::Hello { now } => if pair.session is Some && !(pair.lost is Agreed) {
            (pair, Act::Nothing)
        } else {
            let met = Pair { greeted: true, tries: 0, missed: 0, ..pair };
            if pair.offer is None {
                spec_offer(met, now, policy)
            } else {
                (met, Act::Nothing)
            }
        },
        Input::Due { now } => if pair.greeted && !(pair.lost is Asked) {
            spec_offer(pair, now, policy)
        } else {
            (pair, Act::Nothing)
        },
        Input::Offer { via, number, peer_first, shared } => if !spec_heard(pair, via) {
            (pair, Act::Nothing)
        } else if pair.answer is Some && pair.answer->0.number == number {
            (pair, Act::AnswerAgain { number, via })
        } else if pair.plain || !policy.on || number <= pair.last_theirs || (pair.offer is Some
            && !peer_first) {
            (pair, Act::Nothing)
        } else if spec_refuses(policy, shared) {
            (pair, Act::AskToWaive)
        } else {
            (
                Pair {
                    greeted: true,
                    offer: None,
                    answer: Some(Session { number, ours: false, shared: policy.shared && shared }),
                    outside: pair.session is Some && via is Other,
                    last_theirs: number,
                    ..pair
                },
                Act::Answer { number, via },
            )
        },
        Input::Answer { via, number, shared, tag } => if !spec_heard(pair, via)
            || pair.offer is None || pair.offer->0.number != number {
            (pair, Act::Nothing)
        } else if spec_refuses(policy, pair.offer->0.shared && shared) {
            (Pair { offer: None, ..pair }, Act::AskToWaive)
        } else if tag {
            (
                spec_uses(
                    pair,
                    Session { number, ours: true, shared: pair.offer->0.shared && shared },
                ),
                Act::Install { number },
            )
        } else {
            (Pair { offer: None, ..pair }, Act::Nothing)
        },
        Input::Finish => if pair.answer is Some {
            (spec_uses(pair, pair.answer->0), Act::Confirm)
        } else {
            (pair, Act::Nothing)
        },
        Input::Read => if pair.session is Some {
            (
                Pair {
                    lost: Lost::No,
                    answer: if pair.outside {
                        None
                    } else {
                        pair.answer
                    },
                    outside: false,
                    offer: if pair.lost is No {
                        pair.offer
                    } else {
                        None
                    },
                    tries: 0,
                    missed: 0,
                    ..pair
                },
                Act::Nothing,
            )
        } else {
            (pair, Act::Nothing)
        },
        Input::Elsewhere { rested } => if rested && spec_upgraded(pair) {
            (pair, Act::Touch { via: Via::Upgraded })
        } else {
            (pair, Act::Nothing)
        },
        Input::Unreadable { now, rested } => if !rested || pair.lost is Asked {
            (pair, Act::Nothing)
        } else if !policy.on {
            (pair, Act::Nothing)
        } else if pair.session is None && pair.answer is None && !pair.greeted {
            if pair.missed < MAX_MISSED {
                (Pair { missed: (pair.missed + 1) as u8, ..pair }, Act::SayLost)
            } else {
                (pair, Act::Nothing)
            }
        } else if pair.lost is Agreed || (pair.session is None && pair.answer is None) {
            (pair, Act::SayLost)
        } else if pair.missed < MAX_MISSED {
            (Pair { missed: (pair.missed + 1) as u8, ..pair }, Act::Touch { via: spec_way(pair) })
        } else if pair.session is Some {
            spec_lose(pair, now, policy)
        } else {
            (pair, Act::SayLost)
        },
        Input::Lost { now } => if spec_upgraded(pair) {
            spec_lose(pair, now, policy)
        } else {
            (pair, Act::Nothing)
        },
        Input::StartAgain { now } => if pair.lost is Asked {
            spec_offer(Pair { lost: Lost::Agreed, tries: 0, ..pair }, now, policy)
        } else {
            (pair, Act::Nothing)
        },
        Input::TryAgain { now } => if pair.greeted && !(pair.lost is Asked) {
            spec_offer(Pair { tries: 0, plain: false, ..pair }, now, policy)
        } else {
            (pair, Act::Nothing)
        },
        Input::GoOnWithout => (
            Pair {
                greeted: pair.greeted,
                plain: true,
                last_ours: pair.last_ours,
                last_theirs: pair.last_theirs,
                ..spec_new()
            },
            Act::Nothing,
        ),
    }
}

/// PQ-4. Whether the offer of the device with key `a` counts where both made
/// one: its key is the smaller. A key is its 32 bytes as a big-endian number,
/// in two halves.
pub closed spec fn spec_comes_first(a: (u128, u128), b: (u128, u128)) -> bool {
    a.0 < b.0 || (a.0 == b.0 && a.1 < b.1)
}

/// The pair after several inputs, each under the policy of its time.
pub open spec fn spec_run(pair: Pair, inputs: Seq<(Input, Policy)>) -> Pair
    decreases inputs.len(),
{
    if inputs.len() == 0 {
        pair
    } else {
        let before = spec_run(pair, inputs.drop_last());
        spec_step(before, inputs.last().0, inputs.last().1).0
    }
}

/// Decides what one input does to the pair, and what the shell does then.
///
/// - PQ-1: a pinned pair stays pinned until the user's [`Input::GoOnWithout`].
///   No message undoes it, and only a session that this step installs or
///   confirms takes the place of the one in use.
/// - PQ-2: a session is installed exactly for an answer with a right tag, to
///   the offer that waits, through a session that may be listened to.
/// - PQ-3: an offer is answered anew only if its number is higher than that of
///   every one answered before. The last one gets the same answer again. An
///   offer of this device has a higher number than all of its earlier ones.
/// - PQ-4: while an offer of this device waits, another is answered only if the
///   other device's key comes first, and then this device's is given up.
/// - PQ-5: a device that answered keeps the session until it reads something in
///   it, and uses it from then on. Only a newer answer, a newer session in use
///   or [`Input::GoOnWithout`] takes it away, and [`Input::Read`] one that was
///   made while the two started over.
/// - PQ-6: an offer goes only to a device that said hello or offered, while
///   the exchange is on and the user didn't say to do without, and after
///   [`MAX_TRIES`] without success no more until it says hello, something is
///   read in the session in use, or the user asks.
/// - PQ-7: a session in use counts as lost only after the other device said so
///   and named the last message, or after [`MAX_MISSED`] unreadable ones in a
///   row and one more. The two start over only once the user or the setting
///   agreed. Until then nothing that came through another session has any
///   effect on the pair, and anything read in the one in use ends the matter.
/// - PQ-8: a device that has the shared secret neither answers nor installs a
///   session without it, unless the user waived it, and the pair says of every
///   session whether it is in it.
/// - The function has no precondition and never panics.
pub fn step(pair: Pair, input: Input, policy: Policy) -> (out: (Pair, Act))
    ensures
        out == spec_step(pair, input, policy),
        spec_sound(pair) ==> spec_sound(out.0),
        // PQ-1.
        pair.session is Some && out.0.session is None <==> pair.session is Some
            && input is GoOnWithout,
        out.0.session is Some && out.0.session != pair.session ==> out.1 is Install
            || out.1 is Confirm,
        // PQ-2.
        out.1 is Install <==> {
            &&& input is Answer && input->Answer_tag
            &&& pair.offer is Some && pair.offer->0.number == input->Answer_number
            &&& pair.session is Some ==> !(pair.lost is Asked) && (input->Answer_via is Upgraded
                <==> pair.lost is No)
            &&& policy.shared && !policy.waived ==> pair.offer->0.shared && input->Answer_shared
        },
        out.1 is Install ==> {
            &&& out.1 == (Act::Install { number: input->Answer_number })
            &&& out.0.session == Some(
                Session {
                    number: input->Answer_number,
                    ours: true,
                    shared: pair.offer->0.shared && input->Answer_shared,
                },
            )
            &&& out.0.lost is No && out.0.offer is None && out.0.answer is None
        },
        // PQ-3.
        out.0.last_ours >= pair.last_ours && out.0.last_theirs >= pair.last_theirs,
        out.1 is Answer ==> {
            &&& input is Offer && input->Offer_number == out.1->Answer_number
            &&& input->Offer_via == out.1->Answer_via
            &&& policy.on && !pair.plain
            &&& pair.last_theirs < out.1->Answer_number == out.0.last_theirs
            &&& out.0.answer == Some(
                Session {
                    number: out.1->Answer_number,
                    ours: false,
                    shared: policy.shared && input->Offer_shared,
                },
            )
            &&& out.0.session == pair.session
            &&& out.0.outside <==> pair.session is Some && input->Offer_via is Other
        },
        out.1 is AnswerAgain ==> {
            &&& input is Offer && input->Offer_number == out.1->AnswerAgain_number
            &&& input->Offer_via == out.1->AnswerAgain_via
            &&& out.0 == pair && pair.answer is Some && pair.answer->0.number
                == out.1->AnswerAgain_number
        },
        out.1 is Offer ==> {
            &&& policy.on && !out.0.plain
            &&& pair.last_ours < out.1->Offer_number == out.0.last_ours
            &&& out.0.offer == Some(Offered { number: out.1->Offer_number, shared: policy.shared })
            &&& out.1->Offer_via is Upgraded <==> out.0.session is Some && out.0.lost is No
        },
        // PQ-4.
        pair.offer is Some && out.1 is Answer ==> input->Offer_peer_first && out.0.offer is None,
        // PQ-5.
        out.1 is Confirm <==> input is Finish && pair.answer is Some,
        out.1 is Confirm ==> out.0.session == pair.answer && out.0.lost is No && out.0.offer is None
            && out.0.answer is None,
        pair.answer is Some && out.0.answer != pair.answer ==> out.1 is Answer || out.1 is Install
            || out.1 is Confirm || input is GoOnWithout || (input is Read && pair.outside),
        // PQ-6.
        spec_sound(pair) && out.1 is Offer ==> pair.greeted || input is Hello,
        out.1 is Offer && pair.tries >= MAX_TRIES ==> input is Hello || input is TryAgain || !(
        pair.lost is Agreed) && out.0.lost is Agreed,
        out.0.tries < pair.tries ==> !(input is Due) && !(input is Offer) && !(input is Elsewhere),
        // PQ-7.
        pair.session is Some && pair.lost is No && !(out.0.lost is No) ==> {
            &&& input is Lost || (input is Unreadable && pair.missed >= MAX_MISSED)
            &&& out.0.lost is Agreed <==> policy.again_by_itself
        },
        pair.session is Some && pair.lost is Asked && out.0.lost is Agreed ==> input is StartAgain,
        pair.session is Some && input is Read ==> out.0.lost is No && out.0.missed == 0
            && out.0.session == pair.session && !out.0.outside && (pair.outside
            ==> out.0.answer is None),
        out.1 is AskToStartAgain ==> pair.lost is No && out.0.lost is Asked,
        pair.session is Some && out.0.lost is Asked ==> out.1 is Nothing
            || out.1 is AskToStartAgain,
        pair.session is Some && pair.lost is No && input is Offer && input->Offer_via is Other
            ==> out == (pair, Act::Nothing),
        pair.session is Some && !(pair.lost is Agreed) && input is Hello ==> out == (
            pair,
            Act::Nothing,
        ),
        // PQ-7. What shows the other device that nothing is lost, and what
        // tells it that something is.
        input is Elsewhere ==> out.0 == pair && (out.1 is Touch <==> input->Elsewhere_rested
            && pair.session is Some && pair.lost is No),
        out.1 is SayLost ==> input is Unreadable && policy.on && (pair.session is None
            || pair.lost is Agreed),
        input is Unreadable && input->Unreadable_rested && policy.on && pair.session is None
            && pair.answer is None && pair.lost is No ==> (out.1 is SayLost <==> pair.greeted
            || pair.missed < MAX_MISSED),
        out.1 is Touch ==> (out.1->Touch_via is Upgraded <==> pair.session is Some) && (
        pair.session is Some || pair.answer is Some),
        out.0.missed > pair.missed ==> input is Unreadable && input->Unreadable_rested
            && out.0.missed == pair.missed + 1 && (out.1 is Touch || out.1 is SayLost
            && !pair.greeted),
        // The user's word lasts until the user takes it back.
        input is GoOnWithout ==> out.0.plain && out.1 is Nothing,
        pair.plain && !out.0.plain ==> input is TryAgain || out.1 is Confirm || out.1 is Install,
        // PQ-8.
        policy.shared && !policy.waived && out.1 is Answer ==> out.0.answer->0.shared,
        policy.shared && !policy.waived && out.1 is Install ==> out.0.session->0.shared,
        out.1 is AskToWaive ==> policy.shared && !policy.waived && (input is Offer && out.0 == pair
            || input is Answer && out.0 == (Pair { offer: None, ..pair })),
{
    decide(pair, input, policy)
}

/// Decides what [`step`] does. Its contract is the spec function alone, so
/// that the proof of the clauses there doesn't carry this body with it.
fn decide(pair: Pair, input: Input, policy: Policy) -> (out: (Pair, Act))
    ensures
        out == spec_step(pair, input, policy),
{
    match input {
        Input::Hello { now } => {
            let agreed = matches!(pair.lost, Lost::Agreed);
            if pair.session.is_some() && !agreed {
                (pair, Act::Nothing)
            } else {
                let met = Pair { greeted: true, tries: 0, missed: 0, ..pair };
                if pair.offer.is_none() {
                    make_offer(met, now, policy)
                } else {
                    (met, Act::Nothing)
                }
            }
        },
        Input::Due { now } => if pair.greeted && !is_asked(pair) {
            make_offer(pair, now, policy)
        } else {
            (pair, Act::Nothing)
        },
        Input::Offer { via, number, peer_first, shared } => {
            if !is_heard(pair, via) {
                return (pair, Act::Nothing);
            }
            let same = match pair.answer {
                Some(a) => a.number == number,
                None => false,
            };
            if same {
                (pair, Act::AnswerAgain { number, via })
            } else if pair.plain || !policy.on || number <= pair.last_theirs || (
            pair.offer.is_some() && !peer_first) {
                (pair, Act::Nothing)
            } else if policy.shared && !policy.waived && !shared {
                (pair, Act::AskToWaive)
            } else {
                (
                    Pair {
                        greeted: true,
                        offer: None,
                        answer: Some(
                            Session { number, ours: false, shared: policy.shared && shared },
                        ),
                        outside: pair.session.is_some() && matches!(via, Via::Other),
                        last_theirs: number,
                        ..pair
                    },
                    Act::Answer { number, via },
                )
            }
        },
        Input::Answer { via, number, shared, tag } => {
            if !is_heard(pair, via) {
                return (pair, Act::Nothing);
            }
            let mixed = match pair.offer {
                Some(o) if o.number == number => o.shared && shared,
                _ => return (pair, Act::Nothing),
            };
            if policy.shared && !policy.waived && !mixed {
                (Pair { offer: None, ..pair }, Act::AskToWaive)
            } else if tag {
                (uses(pair, Session { number, ours: true, shared: mixed }), Act::Install { number })
            } else {
                (Pair { offer: None, ..pair }, Act::Nothing)
            }
        },
        Input::Finish => match pair.answer {
            Some(a) => (uses(pair, a), Act::Confirm),
            None => (pair, Act::Nothing),
        },
        Input::Read => if pair.session.is_some() {
            let kept = matches!(pair.lost, Lost::No);
            (
                Pair {
                    lost: Lost::No,
                    offer: if kept {
                        pair.offer
                    } else {
                        None
                    },
                    answer: if pair.outside {
                        None
                    } else {
                        pair.answer
                    },
                    outside: false,
                    tries: 0,
                    missed: 0,
                    ..pair
                },
                Act::Nothing,
            )
        } else {
            (pair, Act::Nothing)
        },
        Input::Elsewhere { rested } => if rested && is_upgraded(pair) {
            (pair, Act::Touch { via: Via::Upgraded })
        } else {
            (pair, Act::Nothing)
        },
        Input::Unreadable { now, rested } => {
            let agreed = matches!(pair.lost, Lost::Agreed);
            if !rested || is_asked(pair) || !policy.on {
                (pair, Act::Nothing)
            } else if pair.session.is_none() && pair.answer.is_none() && !pair.greeted {
                if pair.missed < MAX_MISSED {
                    (Pair { missed: pair.missed + 1, ..pair }, Act::SayLost)
                } else {
                    (pair, Act::Nothing)
                }
            } else if agreed || (pair.session.is_none() && pair.answer.is_none()) {
                (pair, Act::SayLost)
            } else if pair.missed < MAX_MISSED {
                (Pair { missed: pair.missed + 1, ..pair }, Act::Touch { via: way(pair) })
            } else if pair.session.is_some() {
                lose(pair, now, policy)
            } else {
                (pair, Act::SayLost)
            }
        },
        Input::Lost { now } => if is_upgraded(pair) {
            lose(pair, now, policy)
        } else {
            (pair, Act::Nothing)
        },
        Input::StartAgain { now } => if is_asked(pair) {
            make_offer(Pair { lost: Lost::Agreed, tries: 0, ..pair }, now, policy)
        } else {
            (pair, Act::Nothing)
        },
        Input::TryAgain { now } => if pair.greeted && !is_asked(pair) {
            make_offer(Pair { tries: 0, plain: false, ..pair }, now, policy)
        } else {
            (pair, Act::Nothing)
        },
        Input::GoOnWithout => (
            Pair {
                greeted: pair.greeted,
                session: None,
                lost: Lost::No,
                offer: None,
                answer: None,
                outside: false,
                plain: true,
                last_ours: pair.last_ours,
                last_theirs: pair.last_theirs,
                tries: 0,
                missed: 0,
            },
            Act::Nothing,
        ),
    }
}

/// Whether the user is being asked about a lost session.
fn is_asked(pair: Pair) -> (asked: bool)
    ensures
        asked == (pair.lost is Asked),
{
    matches!(pair.lost, Lost::Asked)
}

/// Whether the pair uses an upgraded session that isn't lost.
fn is_upgraded(pair: Pair) -> (upgraded: bool)
    ensures
        upgraded == spec_upgraded(pair),
{
    pair.session.is_some() && matches!(pair.lost, Lost::No)
}

/// Through which session this device speaks.
fn way(pair: Pair) -> (through: Via)
    ensures
        through == spec_way(pair),
{
    if is_upgraded(pair) {
        Via::Upgraded
    } else {
        Via::Other
    }
}

/// Whether an offer or an answer that came through this session counts (PQ-7).
fn is_heard(pair: Pair, via: Via) -> (heard: bool)
    ensures
        heard == spec_heard(pair, via),
{
    pair.session.is_none()
        || matches!(
        (via, pair.lost),
        (Via::Upgraded, Lost::No) | (Via::Other, Lost::Agreed)
    )
}

/// Makes the next offer, if one may go out (PQ-6).
fn make_offer(pair: Pair, now: u64, policy: Policy) -> (out: (Pair, Act))
    ensures
        out == spec_offer(pair, now, policy),
{
    if pair.tries >= MAX_TRIES || pair.plain || !policy.on || (now <= pair.last_ours
        && pair.last_ours == u64::MAX) {
        return (Pair { offer: None, ..pair }, Act::Nothing);
    }
    let number = if now > pair.last_ours {
        now
    } else {
        pair.last_ours + 1
    };
    (
        Pair {
            offer: Some(Offered { number, shared: policy.shared }),
            last_ours: number,
            tries: pair.tries + 1,
            ..pair
        },
        Act::Offer { number, via: way(pair) },
    )
}

/// The session in use counts as lost from now on (PQ-7).
fn lose(pair: Pair, now: u64, policy: Policy) -> (out: (Pair, Act))
    ensures
        out == spec_lose(pair, now, policy),
{
    let over = Pair { offer: None, tries: 0, missed: 0, ..pair };
    if policy.again_by_itself {
        make_offer(Pair { lost: Lost::Agreed, ..over }, now, policy)
    } else {
        (Pair { lost: Lost::Asked, ..over }, Act::AskToStartAgain)
    }
}

/// The pair once it uses a new session.
fn uses(pair: Pair, session: Session) -> (out: Pair)
    ensures
        out == spec_uses(pair, session),
{
    Pair {
        greeted: true,
        session: Some(session),
        lost: Lost::No,
        offer: None,
        answer: None,
        outside: false,
        plain: false,
        last_ours: pair.last_ours,
        last_theirs: pair.last_theirs,
        tries: 0,
        missed: 0,
    }
}

/// The session that a permit is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Through {
    /// This upgraded session, and no other.
    Upgraded(Session),
    /// Whichever session the SDK takes.
    Classical,
}

/// The permission to send one device a room key or another secret over Olm.
/// Only [`route`] makes one, and it cannot be copied. It names the account, the
/// device and the session, and gives the session up only to
/// [`KeyPermit::spend`].
pub struct KeyPermit {
    account: AcctId,
    device: (u128, u128),
    required: bool,
    through: Through,
}

impl KeyPermit {
    /// The account that sends, as a spec value.
    pub closed spec fn spec_account(&self) -> AcctId {
        self.account
    }

    /// The device's Curve25519 key, as a spec value.
    pub closed spec fn spec_device(&self) -> (u128, u128) {
        self.device
    }

    /// Whether the room required an upgraded session, as a spec value.
    pub closed spec fn spec_required(&self) -> bool {
        self.required
    }

    /// The session, as a spec value.
    pub closed spec fn spec_through(&self) -> Through {
        self.through
    }

    /// Spends the permit: the answer is the session to encrypt in, if the
    /// account and the device are those that [`route`] was asked about, and the
    /// pair, as it is now, still allows that session.
    ///
    /// - PQ-9: there is an answer exactly then. Without one nothing is sent.
    /// - No precondition, no panic.
    pub fn spend(self, account: AcctId, device: (u128, u128), now: Pair) -> (through: Option<
        Through,
    >)
        ensures
            through is Some <==> account == self.spec_account() && device == self.spec_device()
                && spec_route(now, self.spec_required()) == Some(self.spec_through()),
            through is Some ==> through->0 == self.spec_through(),
            // Never the old way to a pair that is pinned by now.
            now.session is Some ==> through != Some(Through::Classical),
            now.session is Some && !(now.lost is No) ==> through is None,
    {
        if !self.account.same(account) || self.device.0 != device.0 || self.device.1 != device.1 {
            return None;
        }
        let still = match (now.session, self.through) {
            (Some(used), Through::Upgraded(session)) => matches!(now.lost, Lost::No) && used.number
                == session.number && used.ours == session.ours && used.shared == session.shared,
            (None, Through::Classical) => !self.required,
            _ => false,
        };
        if still {
            Some(self.through)
        } else {
            None
        }
    }
}

/// PQ-9. The session for a secret, if it may go now. `required` says that the
/// room takes nothing less than an upgraded session.
pub closed spec fn spec_route(pair: Pair, required: bool) -> Option<Through> {
    match pair.session {
        Some(session) => if pair.lost is No {
            Some(Through::Upgraded(session))
        } else {
            None
        },
        None => if required {
            None
        } else {
            Some(Through::Classical)
        },
    }
}

/// Decides how a room key, or another secret that goes over Olm, may go to the
/// device. `device` is its Curve25519 key in two halves.
///
/// - PQ-9: for a pinned pair only through the session in use. There is no
///   permit while that one counts as lost. For a pair that isn't pinned it
///   goes as it always did, unless the room requires more.
/// - Without a permit the secret is kept until this changes.
/// - The function has no precondition and never panics.
pub fn route(account: AcctId, device: (u128, u128), pair: Pair, required: bool) -> (permit: Option<
    KeyPermit,
>)
    ensures
        permit is Some ==> permit->0.spec_account() == account && permit->0.spec_device() == device
            && permit->0.spec_required() == required,
        permit is Some <==> spec_route(pair, required) is Some,
        permit is Some ==> Some(permit->0.spec_through()) == spec_route(pair, required),
        // The same case by case.
        pair.session is Some && pair.lost is No ==> permit is Some && permit->0.spec_through()
            == Through::Upgraded(pair.session->0),
        pair.session is Some && !(pair.lost is No) ==> permit is None,
        pair.session is None && !required ==> permit is Some
            && permit->0.spec_through() is Classical,
        pair.session is None && required ==> permit is None,
{
    let through = match pair.session {
        Some(session) if matches!(pair.lost, Lost::No) => Through::Upgraded(session),
        None if !required => Through::Classical,
        _ => return None,
    };
    Some(KeyPermit { account, device, required, through })
}

/// Decides whose offer counts where both devices made one: that of `a` exactly
/// if its key is the smaller (PQ-4). The keys are the devices' Curve25519 keys
/// as big-endian numbers, the first 16 bytes and the last.
pub fn comes_first(a: (u128, u128), b: (u128, u128)) -> (first: bool)
    ensures
        first == spec_comes_first(a, b),
        first <==> a.0 * 0x1_0000_0000_0000_0000_0000_0000_0000_0000 + a.1 < b.0
            * 0x1_0000_0000_0000_0000_0000_0000_0000_0000 + b.1,
{
    a.0 < b.0 || (a.0 == b.0 && a.1 < b.1)
}

/// PQ-1 with PQ-9, over any length of time. Once a pair is pinned, no secret
/// goes to the device through a classical session, whatever arrives in
/// whatever order, until the user says so.
pub proof fn lemma_pq1_no_silent_fallback(pair: Pair, inputs: Seq<(Input, Policy)>, required: bool)
    requires
        pair.session is Some,
        forall|i: int| 0 <= i < inputs.len() ==> !((#[trigger] inputs[i]).0 is GoOnWithout),
    ensures
        spec_run(pair, inputs).session is Some,
        spec_route(spec_run(pair, inputs), required) != Some(Through::Classical),
    decreases inputs.len(),
{
    if inputs.len() > 0 {
        let rest = inputs.drop_last();
        assert forall|i: int| 0 <= i < rest.len() implies !((
        #[trigger] rest[i]).0 is GoOnWithout) by {
            assert(rest[i] == inputs[i]);
        }
        lemma_pq1_no_silent_fallback(pair, rest, required);
        assert(!(inputs.last().0 is GoOnWithout)) by {
            assert(inputs.last() == inputs[inputs.len() - 1]);
        }
    }
}

/// PQ-3, over any length of time. No offer is answered with two keys: once one
/// with a number was answered, nothing that arrives later makes this device
/// answer the same number anew, [`Input::GoOnWithout`] and a lost session among
/// it.
pub proof fn lemma_pq3_one_key_for_an_offer(
    pair: Pair,
    offer: Input,
    policy: Policy,
    inputs: Seq<(Input, Policy)>,
    again: Input,
    later: Policy,
)
    ensures
        ({
            let first = spec_step(pair, offer, policy);
            let second = spec_step(spec_run(first.0, inputs), again, later);
            first.1 is Answer && second.1 is Answer ==> first.1->Answer_number
                < second.1->Answer_number
        }),
{
    lemma_numbers_rise(spec_step(pair, offer, policy).0, inputs);
}

/// The numbers a pair remembers never fall.
proof fn lemma_numbers_rise(pair: Pair, inputs: Seq<(Input, Policy)>)
    ensures
        spec_run(pair, inputs).last_theirs >= pair.last_theirs,
        spec_run(pair, inputs).last_ours >= pair.last_ours,
    decreases inputs.len(),
{
    if inputs.len() > 0 {
        lemma_numbers_rise(pair, inputs.drop_last());
    }
}

/// PQ-4. Two devices that offer at once: exactly one of the two offers is
/// answered, whichever arrives first.
pub proof fn lemma_pq4_one_offer_counts(
    a: Pair,
    b: Pair,
    key_a: (u128, u128),
    key_b: (u128, u128),
    policy: Policy,
)
    requires
        key_a != key_b,
        policy.on && !policy.shared,
        a.session is None && b.session is None,
        a.offer is Some && b.offer is Some,
        a.offer->0.number > b.last_theirs && b.offer->0.number > a.last_theirs,
        spec_sound(a) && spec_sound(b),
    ensures
        ({
            let to_a = Input::Offer {
                via: Via::Other,
                number: b.offer->0.number,
                peer_first: spec_comes_first(key_b, key_a),
                shared: false,
            };
            let to_b = Input::Offer {
                via: Via::Other,
                number: a.offer->0.number,
                peer_first: spec_comes_first(key_a, key_b),
                shared: false,
            };
            let at_a = spec_step(a, to_a, policy);
            let at_b = spec_step(b, to_b, policy);
            &&& at_a.1 is Answer <==> !(at_b.1 is Answer)
            &&& !(at_a.1 is Answer) ==> at_a.0 == a
            &&& !(at_b.1 is Answer) ==> at_b.0 == b
        }),
{
}

/// PQ-5. The one that answered never gives the session up while the other may
/// use it: whatever happens in between, an old offer among it, it reads the
/// first message in it, as long as it doesn't answer a newer offer, install a
/// session of its own or hear from the user. An answer made while the two
/// started over goes when the old session turns out to work.
pub proof fn lemma_pq5_an_answer_is_kept(pair: Pair, input: Input, policy: Policy)
    requires
        pair.answer is Some,
        spec_sound(pair),
        !(input is GoOnWithout) && !(input is Finish) && !(input is Answer),
        input is Read ==> !pair.outside,
        input is Offer ==> input->Offer_number <= pair.last_theirs,
    ensures
        spec_step(pair, input, policy).0.answer == pair.answer,
        spec_step(spec_step(pair, input, policy).0, Input::Finish, policy).0.session == pair.answer,
{
}

/// The whole exchange in values: hello, offer, answer and finish between two
/// devices that know nothing of each other, with an older offer that comes
/// late and a finish that comes after a long time.
pub proof fn lemma_pq_exchange_in_values()
    ensures
        ({
            let plain = Policy { shared: false, waived: false, again_by_itself: false, on: true };
            let other = Via::Other;
            let met = spec_step(spec_new(), Input::Hello { now: 7 }, plain);
            let again = spec_step(met.0, Input::Due { now: 9 }, plain);
            let late = spec_step(again.0, Input::Due { now: 9 }, plain);
            let offer = |number: u64|
                Input::Offer { via: other, number, peer_first: false, shared: false };
            let answer = |number: u64, tag: bool|
                Input::Answer { via: other, number, shared: false, tag };
            let answered = spec_step(spec_new(), offer(9), plain);
            let session = Session { number: 9, ours: true, shared: false };
            let installed = spec_step(again.0, answer(9, true), plain);
            let confirmed = spec_step(answered.0, Input::Finish, plain);
            &&& met.1 == (Act::Offer { number: 7, via: other })
            &&& again.1 == (Act::Offer { number: 9, via: other })
            &&& late.1 == (Act::Offer { number: 10, via: other })
            &&& answered.1 == (Act::Answer { number: 9, via: other })
            &&& spec_step(answered.0, offer(9), plain) == (
                answered.0,
                Act::AnswerAgain { number: 9, via: other },
            )
            // The offer that the other gave up arrives after the newer one.
            &&& spec_step(answered.0, offer(7), plain) == (answered.0, Act::Nothing)
            &&& spec_step(again.0, answer(7, true), plain) == (again.0, Act::Nothing)
            &&& spec_step(again.0, answer(9, false), plain).1 is Nothing
            &&& spec_step(again.0, answer(9, false), plain).0.offer is None
            &&& installed.1 == (Act::Install { number: 9 })
            &&& installed.0.session == Some(session)
            &&& confirmed.1 is Confirm
            &&& confirmed.0.session == Some(
                Session { ours: false, ..session },
            )
            // Until the finish, the one that answered sends as it did before.
            &&& spec_route(answered.0, false) == Some(Through::Classical)
            &&& spec_route(answered.0, true) is None
            &&& spec_route(installed.0, false) == Some(
                Through::Upgraded(session),
            )
            // No offer goes to a device that never said hello.
            &&& spec_step(spec_new(), Input::Due { now: 7 }, plain) == (spec_new(), Act::Nothing)
            &&& spec_step(spec_new(), Input::TryAgain { now: 7 }, plain) == (
                spec_new(),
                Act::Nothing,
            )
        }),
{
}

/// PQ-7 in values: what the other device's loss leads to, and what a few
/// damaged messages do.
pub proof fn lemma_pq7_a_loss_in_values()
    ensures
        ({
            let plain = Policy { shared: false, waived: false, again_by_itself: false, on: true };
            let quiet = Policy { again_by_itself: true, ..plain };
            let session = Session { number: 9, ours: true, shared: false };
            let pinned = Pair { greeted: true, session: Some(session), last_ours: 9, ..spec_new() };
            let damaged = Input::Unreadable { now: 20, rested: true };
            let elsewhere = Input::Elsewhere { rested: true };
            let touch = Act::Touch { via: Via::Upgraded };
            let asked = spec_step(pinned, Input::Lost { now: 20 }, plain);
            let yes = spec_step(asked.0, Input::StartAgain { now: 21 }, plain);
            let answered = spec_step(
                yes.0,
                Input::Offer { via: Via::Other, number: 30, peer_first: true, shared: false },
                plain,
            );
            let one = spec_step(pinned, damaged, plain);
            let two = spec_step(one.0, damaged, plain);
            let three = spec_step(two.0, damaged, plain);
            let four = spec_step(three.0, damaged, plain);
            &&& asked.1 is AskToStartAgain && spec_route(asked.0, false) is None
            &&& spec_step(asked.0, Input::Lost { now: 22 }, plain) == (asked.0, Act::Nothing)
            &&& spec_step(asked.0, Input::Read, plain).0 == pinned
            &&& yes.1 == (Act::Offer { number: 21, via: Via::Other })
            &&& spec_route(yes.0, false) is None
            &&& spec_step(pinned, Input::Lost { now: 20 }, quiet).1 == (Act::Offer {
                number: 20,
                via: Via::Other,
            })
            &&& one.1 == touch && two.1 == touch && three.1 == touch
            &&& four.1 is AskToStartAgain
            &&& spec_step(three.0, Input::Read, plain).0 == pinned
            &&& spec_step(pinned, Input::Hello { now: 20 }, plain) == (pinned, Act::Nothing)
            &&& spec_step(pinned, elsewhere, plain) == (
                pinned,
                touch,
            )
            // A device that has nothing says so at once.
            &&& spec_step(spec_new(), damaged, plain) == (
                Pair { missed: 1, ..spec_new() },
                Act::SayLost,
            )
            // What somebody offered while the two started over is gone once the
            // session in use turns out to work.
            &&& answered.1 is Answer && answered.0.outside
            &&& spec_step(answered.0, Input::Read, plain).0 == Pair {
                last_theirs: 30,
                last_ours: 21,
                ..pinned
            }
            &&& spec_step(answered.0, Input::Finish, plain).0.session == answered.0.answer
        }),
{
}

/// PQ-8 in values: a device with the shared secret, and one in whose name
/// somebody says that it has none.
pub proof fn lemma_pq8_insisting_in_values()
    ensures
        ({
            let insists = Policy { shared: true, waived: false, again_by_itself: false, on: true };
            let waived = Policy { waived: true, ..insists };
            let other = Via::Other;
            let waits = Pair {
                greeted: true,
                offer: Some(Offered { number: 7, shared: true }),
                last_ours: 7,
                ..spec_new()
            };
            let before = Pair { offer: Some(Offered { number: 7, shared: false }), ..waits };
            let none = Input::Answer { via: other, number: 7, shared: false, tag: true };
            let has = Input::Answer { via: other, number: 7, shared: true, tag: true };
            let offer = Input::Offer { via: other, number: 7, peer_first: true, shared: false };
            &&& spec_step(waits, none, insists).1 is AskToWaive
            &&& spec_step(waits, none, insists).0.session is None
            &&& spec_step(waits, has, insists).0.session == Some(
                Session { number: 7, ours: true, shared: true },
            )
            &&& spec_step(waits, none, waived).0.session == Some(
                Session { number: 7, ours: true, shared: false },
            )
            // The secret came to this device after it made the offer.
            &&& spec_step(before, has, insists).1 is AskToWaive
            &&& spec_step(spec_new(), offer, insists) == (spec_new(), Act::AskToWaive)
            &&& spec_step(spec_new(), offer, waived).1 is Answer
        }),
{
}

} // verus!
