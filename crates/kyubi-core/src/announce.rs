// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Announcements: what the live region says to a screen reader, and when.
//!
//! Component 34 of [verification.md](../../../docs/verification.md),
//! properties AN-1 to AN-11. `kyubi-ui` carries one announcer element, a
//! `Status` node whose `live` property is polite or assertive
//! ([ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#accessibility)).
//! Which events are announced, how they are put together, how often and at
//! which politeness is decided here, over the focused panel's context, the
//! events and the clock (D15), as a synchronous step (D18):
//!
//! - new messages are announced politely, for the focused panel's room
//!   alone, several of them as one announcement, and at most once every two
//!   seconds;
//! - a failed send and a lost Tor connection of the focused panel's account
//!   are announced assertively, at once;
//! - typing notices are never announced.
//!
//! [`Announcer::step`] takes each event as it happens, and is asked again
//! with no event when the time it named has passed or the focus has moved.
//! The element writes what the step says and nothing else; the timer that
//! waits is the shell's.
//!
//! Accounts, rooms and senders are the shell's interned keys, never a Matrix
//! identifier, and the clock is the caller's: every step is given the time
//! in milliseconds, and none reads one.
//!
//! The submodule `rows` holds AN-9: [`new_messages`] says which rows of a
//! batch of timeline changes are new messages to step the announcer with.
//! The submodule `failed` holds AN-10: [`newly_failed`] says which rows of a
//! batch are sends that failed in it.
//! The submodule `tor` holds AN-11: [`TorWatch`] says which of the states an
//! account publishes is a lost Tor connection.
use vstd::prelude::*;

mod failed;
mod rows;
mod tor;

pub use failed::{SendRow, newly_failed};
pub use rows::{CarriedRow, HeldRow, KeyMove, RowDivider, RowOrigin, RowShows, new_messages};
pub use tor::{TorStepped, TorWatch};

verus! {

/// AN-1. Whether a room of an account is the focused panel's: a panel is
/// focused, and its context is that account and that room.
pub closed spec fn spec_room_in_focus(focus: Option<Focus>, account: u64, room: u64) -> bool {
    focus matches Some(panel) && panel.account == account && panel.room == Some(room)
}

/// AN-4. Whether an account is the focused panel's.
pub closed spec fn spec_account_in_focus(focus: Option<Focus>, account: u64) -> bool {
    focus matches Some(panel) && panel.account == account
}

/// AN-2. Whether a polite announcement may be made at `now_ms`: none was
/// made yet, or the last one was made at least [`POLITE_GAP_MS`] earlier. A
/// clock that went back behind the last one makes none due.
pub closed spec fn spec_polite_due(last_polite_ms: Option<u64>, now_ms: u64) -> bool {
    match last_polite_ms {
        None => true,
        Some(last) => now_ms >= last && now_ms - last >= POLITE_GAP_MS,
    }
}

/// AN-3. The messages waiting after one more arrived for a room: one more
/// of that room, from one sender while every message came from the same
/// one; and the new message alone when what waited was for another room.
/// The count stops at the largest number.
pub closed spec fn spec_hold(held: Option<Held>, account: u64, room: u64, sender: u64) -> Held {
    match held {
        Some(waiting) if waiting.account == account && waiting.room == room => Held {
            account,
            room,
            count: if waiting.count < u64::MAX {
                (waiting.count + 1) as u64
            } else {
                waiting.count
            },
            sender: waiting.sender,
            one_sender: waiting.one_sender && waiting.sender == sender,
        },
        _ => Held { account, room, count: 1, sender, one_sender: true },
    }
}

/// AN-3. What waiting messages are announced as: how many, and from whom
/// when one user sent them all.
pub closed spec fn spec_messages(held: Held) -> Announcement {
    Announcement::Messages {
        count: held.count,
        sender: if held.one_sender {
            Some(held.sender)
        } else {
            None
        },
    }
}

/// AN-3, AN-5. The messages waiting once an event is taken in: a message
/// for the focused panel's room joins them, and no other event does.
pub closed spec fn spec_heard(
    held: Option<Held>,
    focus: Option<Focus>,
    event: Option<Heard>,
) -> Option<Held> {
    match event {
        Some(Heard::Message { account, room, sender }) if spec_room_in_focus(
            focus,
            account,
            room,
        ) => Some(spec_hold(held, account, room, sender)),
        _ => held,
    }
}

/// AN-4. The assertive announcement an event makes: a failed send or a lost
/// Tor connection of the focused panel's account.
pub closed spec fn spec_assertive(focus: Option<Focus>, event: Option<Heard>) -> Option<
    Announcement,
> {
    match event {
        Some(Heard::SendFailed { account }) if spec_account_in_focus(focus, account) => Some(
            Announcement::SendFailed,
        ),
        Some(Heard::TorLost { account }) if spec_account_in_focus(focus, account) => Some(
            Announcement::TorLost,
        ),
        _ => None,
    }
}

/// AN-1. The waiting messages that stay when the focus is `focus`: those of
/// the focused panel's room. Messages that waited for another room are
/// dropped, never announced.
pub closed spec fn spec_kept(held: Option<Held>, focus: Option<Focus>) -> Option<Held> {
    match held {
        Some(waiting) if spec_room_in_focus(focus, waiting.account, waiting.room) => held,
        _ => None,
    }
}

/// AN-6. How long until a polite announcement may be made, in
/// milliseconds: nothing when one is due.
pub closed spec fn spec_wait(last_polite_ms: Option<u64>, now_ms: u64) -> u64 {
    match last_polite_ms {
        None => 0,
        Some(last) => if now_ms < last {
            POLITE_GAP_MS
        } else if now_ms - last >= POLITE_GAP_MS {
            0
        } else {
            (POLITE_GAP_MS - (now_ms - last)) as u64
        },
    }
}

/// AN-1 to AN-6. One step of the announcer: what it says, what it keeps,
/// and when it asks to be stepped again. The event is taken in. An
/// assertive announcement is made at once and leaves the waiting messages
/// waiting. Otherwise the waiting messages of the focused room are
/// announced as one when a polite announcement is due, and wait when none
/// is.
pub closed spec fn spec_step(
    state: Waiting,
    focus: Option<Focus>,
    event: Option<Heard>,
    now_ms: u64,
) -> Step {
    let held = spec_kept(spec_heard(state.held, focus, event), focus);
    let assertive = spec_assertive(focus, event);
    if assertive is Some {
        Step {
            state: Waiting { last_polite_ms: state.last_polite_ms, held },
            say: assertive,
            wake_in_ms: if held is Some {
                Some(spec_wait(state.last_polite_ms, now_ms))
            } else {
                None
            },
        }
    } else if held is Some && spec_polite_due(state.last_polite_ms, now_ms) {
        Step {
            state: Waiting { last_polite_ms: Some(now_ms), held: None },
            say: Some(spec_messages(held->0)),
            wake_in_ms: None,
        }
    } else {
        Step {
            state: Waiting { last_polite_ms: state.last_polite_ms, held },
            say: None,
            wake_in_ms: if held is Some {
                Some(spec_wait(state.last_polite_ms, now_ms))
            } else {
                None
            },
        }
    }
}

/// AN-4. How an announcement is spoken: new messages politely, a failed
/// send and a lost Tor connection assertively.
pub closed spec fn spec_politeness(announcement: Announcement) -> Politeness {
    if announcement is Messages {
        Politeness::Polite
    } else {
        Politeness::Assertive
    }
}

/// AN-2. What the announcer keeps after the first `n` steps of a run that
/// began with nothing waiting and nothing said.
pub closed spec fn spec_run(steps: Seq<Asked>, n: nat) -> Waiting
    recommends
        n <= steps.len(),
    decreases n,
{
    if n == 0 {
        Waiting { last_polite_ms: None, held: None }
    } else {
        spec_step(
            spec_run(steps, (n - 1) as nat),
            steps[n - 1].focus,
            steps[n - 1].event,
            steps[n - 1].now_ms,
        ).state
    }
}

/// AN-2. What step `i` of a run says.
pub closed spec fn spec_said(steps: Seq<Asked>, i: int) -> Option<Announcement>
    recommends
        0 <= i < steps.len(),
{
    spec_step(spec_run(steps, i as nat), steps[i].focus, steps[i].event, steps[i].now_ms).say
}

/// AN-2. Whether step `i` of a run makes a polite announcement.
pub closed spec fn spec_polite_at(steps: Seq<Asked>, i: int) -> bool {
    spec_said(steps, i) is Some && spec_said(steps, i)->0 is Messages
}

/// The least time, in milliseconds, between two polite announcements: "at
/// most once every 2 seconds".
pub const POLITE_GAP_MS: u64 = 2000;

/// The context of the focused panel: its account, and its room when it
/// shows one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Focus {
    /// The panel's account, as the shell's interned key.
    pub account: u64,
    /// The panel's room, as the shell's interned key, if it shows one.
    pub room: Option<u64>,
}

/// Something that happened and might be announced.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Heard {
    /// A new message arrived.
    Message {
        /// The account that received it.
        account: u64,
        /// The room it is in.
        room: u64,
        /// Its sender.
        sender: u64,
    },
    /// A message could not be sent.
    SendFailed {
        /// The account that sent it.
        account: u64,
    },
    /// An account lost its connection to Tor.
    TorLost {
        /// The account.
        account: u64,
    },
    /// Someone is typing.
    Typing {
        /// The account that was told.
        account: u64,
        /// The room.
        room: u64,
    },
}

/// The new messages of one room that wait to be announced.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Held {
    /// The account that received them.
    pub account: u64,
    /// The room they are in.
    pub room: u64,
    /// How many wait.
    pub count: u64,
    /// The sender of the first of them.
    pub sender: u64,
    /// Whether one user sent them all.
    pub one_sender: bool,
}

/// What the announcer keeps between steps.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Waiting {
    /// When the last polite announcement was made, if one was.
    pub last_polite_ms: Option<u64>,
    /// The messages that wait to be announced.
    pub held: Option<Held>,
}

/// What the live region says.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Announcement {
    /// New messages arrived in the focused panel's room.
    Messages {
        /// How many.
        count: u64,
        /// Who sent them, when one user sent them all.
        sender: Option<u64>,
    },
    /// A message of the focused panel's account could not be sent.
    SendFailed,
    /// The focused panel's account lost its connection to Tor.
    TorLost,
}

/// How an announcement is spoken: the live region's `live` property.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Politeness {
    /// Spoken when the screen reader is idle.
    Polite,
    /// Spoken at once, before what the screen reader was saying.
    Assertive,
}

/// The answer of one step, as the specification gives it.
pub struct Step {
    /// What the announcer keeps.
    pub state: Waiting,
    /// What the live region says now, if anything.
    pub say: Option<Announcement>,
    /// In how many milliseconds to step again with no event, when messages
    /// wait.
    pub wake_in_ms: Option<u64>,
}

/// What one step of a run was asked: the focused panel's context, the event
/// if there was one, and the time.
pub struct Asked {
    /// The focused panel's context, or `None` when no panel with an account
    /// is focused.
    pub focus: Option<Focus>,
    /// What happened, or `None` for a step the timer or a move of the focus
    /// asked for.
    pub event: Option<Heard>,
    /// The time, in milliseconds on the caller's clock.
    pub now_ms: u64,
}

/// The announcer: when it last spoke politely, and the messages that wait.
/// Its fields are private: it begins with [`Announcer::start`] and moves
/// only by [`Announcer::step`], so no caller sets the time it last spoke.
pub struct Announcer {
    /// What it keeps.
    state: Waiting,
}

/// The answer of [`Announcer::step`].
pub struct Stepped {
    /// The announcer, for the next step.
    pub announcer: Announcer,
    /// What the live region says now, if anything.
    pub say: Option<Announcement>,
    /// In how many milliseconds to step again with no event, when messages
    /// wait. `None` when nothing waits.
    pub wake_in_ms: Option<u64>,
}

impl Announcer {
    /// What the announcer keeps.
    pub closed spec fn waiting(self) -> Waiting {
        self.state
    }

    /// An announcer that has said nothing and holds nothing.
    ///
    /// AN-8: the function has no precondition and never panics.
    pub fn start() -> (announcer: Announcer)
        ensures
            announcer.waiting() == (Waiting { last_polite_ms: None, held: None }),
            forall|steps: Seq<Asked>| announcer.waiting() == #[trigger] spec_run(steps, 0),
    {
        Announcer { state: Waiting { last_polite_ms: None, held: None } }
    }

    /// Takes one step: `focus` is the focused panel's context, `event` what
    /// happened (or `None` when the time a step named has passed, or the
    /// focus moved), and `now_ms` the time.
    ///
    /// - AN-1: new messages are announced for the focused panel's room
    ///   alone; a message for any other room changes nothing, and messages
    ///   that waited for a room the focus has left are dropped.
    /// - AN-2: a polite announcement is made only when none was made in the
    ///   [`POLITE_GAP_MS`] before it.
    /// - AN-3: the messages that waited are announced as one, with their
    ///   number, and with their sender when one user sent them all.
    /// - AN-4: a failed send and a lost Tor connection of the focused
    ///   panel's account are announced at once, whatever was said before,
    ///   and of no other account.
    /// - AN-5: a typing notice is taken as no event.
    /// - AN-6: while messages wait, the step says in how many milliseconds a
    ///   polite announcement is due.
    /// - AN-8: the function has no precondition and never panics.
    #[expect(
        clippy::manual_map,
        reason = "a closure would need a contract of its own for the wake time"
    )]
    pub fn step(self, focus: Option<Focus>, event: Option<Heard>, now_ms: u64) -> (r: Stepped)
        ensures
            r.announcer.waiting() == spec_step(self.waiting(), focus, event, now_ms).state,
            r.say == spec_step(self.waiting(), focus, event, now_ms).say,
            r.wake_in_ms == spec_step(self.waiting(), focus, event, now_ms).wake_in_ms,
    {
        let last = self.state.last_polite_ms;
        let heard = match event {
            Some(Heard::Message { account, room, sender }) => {
                if room_in_focus(focus, account, room) {
                    Some(hold(self.state.held, account, room, sender))
                } else {
                    self.state.held
                }
            },
            _ => self.state.held,
        };
        let held = match heard {
            Some(waiting) => {
                if room_in_focus(focus, waiting.account, waiting.room) {
                    heard
                } else {
                    None
                }
            },
            None => None,
        };
        let assertive = match event {
            Some(Heard::SendFailed { account }) => {
                if account_in_focus(focus, account) {
                    Some(Announcement::SendFailed)
                } else {
                    None
                }
            },
            Some(Heard::TorLost { account }) => {
                if account_in_focus(focus, account) {
                    Some(Announcement::TorLost)
                } else {
                    None
                }
            },
            _ => None,
        };
        match (assertive, held) {
            (Some(said), _) => Stepped {
                announcer: Announcer { state: Waiting { last_polite_ms: last, held } },
                say: Some(said),
                wake_in_ms: match held {
                    Some(_) => Some(wait(last, now_ms)),
                    None => None,
                },
            },
            (None, Some(waiting)) => {
                if polite_due(last, now_ms) {
                    Stepped {
                        announcer: Announcer {
                            state: Waiting { last_polite_ms: Some(now_ms), held: None },
                        },
                        say: Some(
                            Announcement::Messages {
                                count: waiting.count,
                                sender: if waiting.one_sender {
                                    Some(waiting.sender)
                                } else {
                                    None
                                },
                            },
                        ),
                        wake_in_ms: None,
                    }
                } else {
                    Stepped {
                        announcer: Announcer { state: Waiting { last_polite_ms: last, held } },
                        say: None,
                        wake_in_ms: Some(wait(last, now_ms)),
                    }
                }
            },
            (None, None) => Stepped {
                announcer: Announcer { state: Waiting { last_polite_ms: last, held: None } },
                say: None,
                wake_in_ms: None,
            },
        }
    }
}

/// Whether a room of an account is the focused panel's (AN-1).
fn room_in_focus(focus: Option<Focus>, account: u64, room: u64) -> (yes: bool)
    ensures
        yes == spec_room_in_focus(focus, account, room),
{
    match focus {
        Some(panel) => panel.account == account && match panel.room {
            Some(shown) => shown == room,
            None => false,
        },
        None => false,
    }
}

/// Whether an account is the focused panel's (AN-4).
fn account_in_focus(focus: Option<Focus>, account: u64) -> (yes: bool)
    ensures
        yes == spec_account_in_focus(focus, account),
{
    match focus {
        Some(panel) => panel.account == account,
        None => false,
    }
}

/// Whether a polite announcement may be made (AN-2).
fn polite_due(last_polite_ms: Option<u64>, now_ms: u64) -> (due: bool)
    ensures
        due == spec_polite_due(last_polite_ms, now_ms),
{
    match last_polite_ms {
        None => true,
        Some(last) => now_ms >= last && now_ms - last >= POLITE_GAP_MS,
    }
}

/// How long until a polite announcement may be made (AN-6).
fn wait(last_polite_ms: Option<u64>, now_ms: u64) -> (ms: u64)
    ensures
        ms == spec_wait(last_polite_ms, now_ms),
{
    match last_polite_ms {
        None => 0,
        Some(last) => {
            if now_ms < last {
                POLITE_GAP_MS
            } else {
                // Nothing once the gap has passed.
                POLITE_GAP_MS.saturating_sub(now_ms - last)
            }
        },
    }
}

/// The messages waiting after one more arrived for a room (AN-3).
fn hold(held: Option<Held>, account: u64, room: u64, sender: u64) -> (now: Held)
    ensures
        now == spec_hold(held, account, room, sender),
{
    match held {
        Some(waiting) => {
            if waiting.account == account && waiting.room == room {
                Held {
                    account,
                    room,
                    count: if waiting.count < u64::MAX {
                        waiting.count + 1
                    } else {
                        waiting.count
                    },
                    sender: waiting.sender,
                    one_sender: waiting.one_sender && waiting.sender == sender,
                }
            } else {
                Held { account, room, count: 1, sender, one_sender: true }
            }
        },
        None => Held { account, room, count: 1, sender, one_sender: true },
    }
}

/// Says how an announcement is spoken.
///
/// AN-4: new messages politely; a failed send and a lost Tor connection
/// assertively. The function has no precondition and never panics.
pub fn politeness(announcement: Announcement) -> (how: Politeness)
    ensures
        how == spec_politeness(announcement),
        how is Polite <==> announcement is Messages,
{
    match announcement {
        Announcement::Messages { .. } => Politeness::Polite,
        Announcement::SendFailed | Announcement::TorLost => Politeness::Assertive,
    }
}

/// AN-1. Only the focused panel's room. A step announces messages only
/// while a panel that shows a room is focused, and whatever waits after a
/// step waits for that panel's room. A message for any other room is taken
/// as no event, and with no focused panel nothing is said and nothing
/// waits.
pub proof fn lemma_an1_only_the_focused_room(
    state: Waiting,
    focus: Option<Focus>,
    event: Option<Heard>,
    now_ms: u64,
    account: u64,
    room: u64,
    sender: u64,
)
    ensures
        ({
            let step = spec_step(state, focus, event, now_ms);
            let polite = step.say is Some && step.say->0 is Messages;
            &&& polite ==> focus is Some && focus->0.room is Some
            &&& step.state.held is Some ==> focus is Some && focus->0.account
                == step.state.held->0.account && focus->0.room == Some(step.state.held->0.room)
            &&& focus is None ==> step.say is None && step.state.held is None
        }),
        !(focus is Some && focus->0.account == account && focus->0.room == Some(room))
            ==> spec_step(state, focus, Some(Heard::Message { account, room, sender }), now_ms)
            == spec_step(state, focus, None, now_ms),
{
}

/// AN-1. Messages that waited for a room the focus has left are dropped:
/// a step whose focus is elsewhere says nothing of them, and keeps nothing
/// of them. What it announces or keeps is at most the one message it heard
/// itself.
pub proof fn lemma_an1_a_room_left_is_forgotten(
    state: Waiting,
    focus: Option<Focus>,
    event: Option<Heard>,
    now_ms: u64,
)
    requires
        state.held is Some,
        !(focus is Some && focus->0.account == state.held->0.account && focus->0.room == Some(
            state.held->0.room,
        )),
    ensures
        ({
            let step = spec_step(state, focus, event, now_ms);
            &&& step.state.held is Some ==> step.state.held->0.count == 1
            &&& step.say is Some && step.say->0 is Messages ==> step.say->0->count == 1
            &&& event is None ==> step.say is None && step.state.held is None
        }),
{
}

/// AN-2. A polite announcement is made only when it is due: none was made
/// before, or the last was made at least `POLITE_GAP_MS` earlier on the
/// caller's clock. The step that makes it records its time, and no other
/// step changes the time recorded.
pub proof fn lemma_an2_polite_only_when_due(
    state: Waiting,
    focus: Option<Focus>,
    event: Option<Heard>,
    now_ms: u64,
)
    ensures
        ({
            let step = spec_step(state, focus, event, now_ms);
            let polite = step.say is Some && step.say->0 is Messages;
            &&& polite && state.last_polite_ms is Some ==> now_ms - state.last_polite_ms->0
                >= POLITE_GAP_MS
            &&& polite ==> step.state.last_polite_ms == Some(now_ms) && step.state.held is None
            &&& !polite ==> step.state.last_polite_ms == state.last_polite_ms
        }),
{
}

/// What a run keeps of its polite announcements: after `n` steps the time
/// recorded is that of the latest step among them that made one.
proof fn lemma_run_records_the_last_polite(steps: Seq<Asked>, n: nat)
    requires
        n <= steps.len(),
    ensures
        spec_run(steps, n).last_polite_ms is None <==> forall|i: int|
            0 <= i < n ==> !#[trigger] spec_polite_at(steps, i),
        spec_run(steps, n).last_polite_ms is Some ==> exists|i: int|
            #![trigger spec_polite_at(steps, i)]
            0 <= i < n && spec_polite_at(steps, i) && steps[i].now_ms == spec_run(
                steps,
                n,
            ).last_polite_ms->0 && forall|j: int|
                i < j < n ==> !#[trigger] spec_polite_at(steps, j),
    decreases n,
{
    if n > 0 {
        let before = spec_run(steps, (n - 1) as nat);
        let asked = steps[n - 1];
        lemma_run_records_the_last_polite(steps, (n - 1) as nat);
        lemma_an2_polite_only_when_due(before, asked.focus, asked.event, asked.now_ms);
        if !spec_polite_at(steps, n - 1) && before.last_polite_ms is Some {
            // The step said nothing polite, so the latest one stays.
            let last = before.last_polite_ms->0;
            let i = choose|i: int|
                #![trigger spec_polite_at(steps, i)]
                0 <= i < n - 1 && spec_polite_at(steps, i) && steps[i].now_ms == last && forall|
                    j: int,
                |
                    i < j < n - 1 ==> !#[trigger] spec_polite_at(steps, j);
            assert forall|j: int| i < j < n implies !#[trigger] spec_polite_at(steps, j) by {}
        }
    }
}

/// AN-2. At most once every two seconds: in any run of steps that began
/// with nothing said, two polite announcements with none between them are
/// at least `POLITE_GAP_MS` apart on the caller's clock.
pub proof fn lemma_an2_at_most_once_every_two_seconds(steps: Seq<Asked>, i: int, j: int)
    requires
        0 <= i < j < steps.len(),
        spec_polite_at(steps, i),
        spec_polite_at(steps, j),
        forall|k: int| i < k < j ==> !#[trigger] spec_polite_at(steps, k),
    ensures
        steps[j].now_ms - steps[i].now_ms >= POLITE_GAP_MS,
{
    // The time the run keeps before step `j` is that of the latest polite
    // step before it, which is `i`.
    lemma_run_records_the_last_polite(steps, j as nat);
    let last = spec_run(steps, j as nat).last_polite_ms->0;
    let latest = choose|latest: int|
        #![trigger spec_polite_at(steps, latest)]
        0 <= latest < j && spec_polite_at(steps, latest) && steps[latest].now_ms == last && forall|
            k: int,
        |
            latest < k < j ==> !#[trigger] spec_polite_at(steps, k);
}

/// AN-3. Coalescing. A message for the focused panel's room is counted in
/// the step that hears it: it is in the announcement that step makes, or in
/// what waits after it, one more than waited for that room before (or one,
/// when nothing waited for it), up to the largest number. The sender is
/// named exactly while every waiting message came from the same user.
pub proof fn lemma_an3_messages_are_counted_once(
    state: Waiting,
    panel: Focus,
    room: u64,
    sender: u64,
    now_ms: u64,
)
    requires
        panel.room == Some(room),
    ensures
        ({
            let event = Some(Heard::Message { account: panel.account, room, sender });
            let step = spec_step(state, Some(panel), event, now_ms);
            let now = spec_hold(state.held, panel.account, room, sender);
            let same_room = state.held is Some && state.held->0.account == panel.account
                && state.held->0.room == room;
            &&& now.account == panel.account && now.room == room
            &&& same_room ==> (now.count == state.held->0.count + 1 || now.count == u64::MAX) && (
            now.one_sender <==> state.held->0.one_sender && state.held->0.sender == sender)
            &&& !same_room ==> now.count == 1 && now.one_sender && now.sender == sender
            &&& step.say == Some(spec_messages(now)) || step.state.held == Some(now)
            &&& spec_messages(now) == Announcement::Messages {
                count: now.count,
                sender: if now.one_sender {
                    Some(now.sender)
                } else {
                    None
                },
            }
        }),
{
}

/// AN-4. Failures are assertive and immediate. A failed send or a lost Tor
/// connection of the focused panel's account is said in the step that hears
/// it, whenever the last polite announcement was, and leaves the time of
/// that announcement as it was. One of any other account says nothing. Only
/// new messages are polite.
pub proof fn lemma_an4_failures_are_assertive_and_immediate(
    state: Waiting,
    focus: Option<Focus>,
    account: u64,
    now_ms: u64,
)
    ensures
        ({
            let failed = spec_step(state, focus, Some(Heard::SendFailed { account }), now_ms);
            let lost = spec_step(state, focus, Some(Heard::TorLost { account }), now_ms);
            let own = focus is Some && focus->0.account == account;
            &&& own ==> failed.say == Some(Announcement::SendFailed) && lost.say == Some(
                Announcement::TorLost,
            )
            &&& own ==> failed.state.last_polite_ms == state.last_polite_ms
                && lost.state.last_polite_ms == state.last_polite_ms
            &&& !own ==> failed == spec_step(state, focus, None, now_ms) && lost == spec_step(
                state,
                focus,
                None,
                now_ms,
            )
        }),
        spec_politeness(Announcement::SendFailed) is Assertive,
        spec_politeness(Announcement::TorLost) is Assertive,
        forall|said: Announcement| #[trigger] spec_politeness(said) is Polite <==> said is Messages,
{
}

/// AN-5. Typing is never announced: a typing notice is taken as no event,
/// whoever types and wherever, and no announcement names one.
pub proof fn lemma_an5_typing_is_never_announced(
    state: Waiting,
    focus: Option<Focus>,
    account: u64,
    room: u64,
    now_ms: u64,
)
    ensures
        spec_step(state, focus, Some(Heard::Typing { account, room }), now_ms) == spec_step(
            state,
            focus,
            None,
            now_ms,
        ),
{
}

/// AN-6. The wake time. A step names a time to be stepped again exactly
/// when messages wait after it. A step with no event at that time or later,
/// with the focus where it was and a clock that did not go back, announces
/// them.
pub proof fn lemma_an6_what_waits_is_said_when_due(
    state: Waiting,
    focus: Option<Focus>,
    event: Option<Heard>,
    now_ms: u64,
    later_ms: u64,
)
    ensures
        ({
            let step = spec_step(state, focus, event, now_ms);
            let clock_ahead = step.state.last_polite_ms is Some ==> now_ms
                >= step.state.last_polite_ms->0;
            &&& step.wake_in_ms is Some <==> step.state.held is Some
            &&& step.wake_in_ms is Some ==> step.wake_in_ms->0 <= POLITE_GAP_MS
            &&& step.wake_in_ms is Some && later_ms >= now_ms + step.wake_in_ms->0 && clock_ahead
                ==> spec_step(step.state, focus, None, later_ms).say == Some(
                spec_messages(step.state.held->0),
            )
        }),
{
}

} // verus!
