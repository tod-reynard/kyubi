// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The message a reply answers: when it is looked for, what came of it, and
//! what is shown over the reply (D690, D691, D692), and whether the reply
//! notifies the person it answers (D695).
//!
//! Component 139 of [verification.md](../../../docs/verification.md), "The
//! message a reply answers", properties RP-1 to RP-14. The shell keeps one
//! [`Replied`] for each message that a reply or a draft of one account
//! answers, until the account stops, and asks:
//!
//! - [`Replied::step`] for everything that happens to one: what the device
//!   holds, its turn on screen, a press of *Try again*, the homeserver's
//!   answer, the account's return, a deletion and a key. It answers whether
//!   the homeserver is asked for the message now.
//! - [`quotes_to_ask`] after a layout, with the rows of one list, the rows on
//!   screen and the messages that already wait for a turn: which messages
//!   take the account's next turn (D332). [`still_to_ask`] when that turn
//!   reaches one of them: whether it is still on screen and unasked.
//! - [`quote_shown`] for what the quote over a reply shows, and
//! - [`draft_step`] for whether a stored draft that answers the message can be
//!   sent.
//! - [`reply_bell`] for what the bell in the composer's reply bar says, and,
//!   when the reply is sent, for whether it mentions the person it answers.
//!
//! No text, name or identifier comes here: a message is a number the shell
//! gave it.
use crate::key_pool::{ConfirmRead, Provenance, RowAction, RowStanding, asks_first};
#[cfg(verus_only)]
use crate::key_pool::{
    OwnDecryption, PoolConfirm, PoolResult, UtdReason,
    lemma_ks33_a_row_waits_exactly_while_nothing_shows_it, spec_asks_first, spec_row_provenance,
    spec_row_standing,
};
use crate::timeline_list::Screen;
use vstd::prelude::*;

verus! {

/// RP-1 to RP-6. One step: the stage after an input, and whether the
/// homeserver is asked now.
pub closed spec fn spec_step(stage: Stage, input: Input) -> (Stage, bool) {
    match stage {
        // Nothing brings a deleted message back.
        Stage::Deleted => (Stage::Deleted, false),
        _ => match input {
            Input::Deleted => (Stage::Deleted, false),
            Input::Device(Some(found)) | Input::Answer(Answer::Found(found)) => (
                spec_found(stage, found),
                false,
            ),
            Input::Device(None) => if stage is Looking {
                (Stage::NotAsked, false)
            } else {
                (stage, false)
            },
            Input::Key => if stage is Undecryptable {
                (Stage::Readable, false)
            } else {
                (stage, false)
            },
            Input::Turn { busy } => if stage is NotAsked && !busy {
                (Stage::Asked { again: false }, true)
            } else {
                (stage, false)
            },
            Input::Press { busy } => if (stage is NotAsked || stage is Failed) && !busy {
                (Stage::Asked { again: false }, true)
            } else if stage is Failed {
                (Stage::NotAsked, false)
            } else {
                (stage, false)
            },
            Input::Online => match stage {
                Stage::Asked { .. } => (Stage::Asked { again: true }, false),
                Stage::Failed => (Stage::NotAsked, false),
                _ => (stage, false),
            },
            Input::Answer(Answer::Refused) => if stage is Asked {
                (Stage::Refused, false)
            } else {
                (stage, false)
            },
            Input::Answer(Answer::Failed) => match stage {
                Stage::Asked { again: true } => (Stage::NotAsked, false),
                Stage::Asked { again: false } => (Stage::Failed, false),
                _ => (stage, false),
            },
        },
    }
}

/// RP-5, RP-6. The stage once the message was found, from a stage that is not
/// `Deleted`: as it was found, but a message that can be read already stays
/// so.
closed spec fn spec_found(stage: Stage, found: Found) -> Stage {
    match found {
        Found::Deleted => Stage::Deleted,
        Found::Readable => Stage::Readable,
        Found::Undecryptable => if stage is Readable {
            Stage::Readable
        } else {
            Stage::Undecryptable
        },
    }
}

/// RP-1 to RP-6. The stage after a run of inputs, from the start of the
/// account's run.
pub closed spec fn spec_run(inputs: Seq<Input>) -> Stage
    decreases inputs.len(),
{
    if inputs.len() == 0 {
        Stage::Looking
    } else {
        spec_step(spec_run(inputs.drop_last()), inputs.last()).0
    }
}

/// RP-1 to RP-6. Whether input `i` of a run has the homeserver asked.
pub closed spec fn spec_asks(inputs: Seq<Input>, i: int) -> bool {
    spec_step(spec_run(inputs.take(i)), inputs[i]).1
}

/// RP-1. How often a run has the homeserver asked.
pub closed spec fn spec_requests(inputs: Seq<Input>) -> nat
    decreases inputs.len(),
{
    if inputs.len() == 0 {
        0
    } else {
        spec_requests(inputs.drop_last()) + if spec_asks(inputs, inputs.len() - 1) {
            1nat
        } else {
            0nat
        }
    }
}

/// RP-1. How often *Try again* was pressed in a run.
pub open spec fn presses(inputs: Seq<Input>) -> nat
    decreases inputs.len(),
{
    if inputs.len() == 0 {
        0
    } else {
        presses(inputs.drop_last()) + if inputs.last() is Press {
            1nat
        } else {
            0nat
        }
    }
}

/// RP-1. How often the account came back online in a run.
pub open spec fn returns(inputs: Seq<Input>) -> nat
    decreases inputs.len(),
{
    if inputs.len() == 0 {
        0
    } else {
        returns(inputs.drop_last()) + if inputs.last() is Online {
            1nat
        } else {
            0nat
        }
    }
}

/// RP-1. How many of a run's requests ended in a failure, as reported.
pub open spec fn failures(inputs: Seq<Input>) -> nat
    decreases inputs.len(),
{
    if inputs.len() == 0 {
        0
    } else {
        failures(inputs.drop_last()) + if inputs.last() == Input::Answer(Answer::Failed) {
            1nat
        } else {
            0nat
        }
    }
}

/// RP-5, RP-6. Whether an input says that the message was found as `found`,
/// on the device or by the homeserver.
pub open spec fn found_as(input: Input, found: Found) -> bool {
    input == Input::Device(Some(found)) || input == Input::Answer(Answer::Found(found))
}

/// RP-5. Whether an input says that the message is deleted.
pub open spec fn says_deleted(input: Input) -> bool {
    input is Deleted || found_as(input, Found::Deleted)
}

/// RP-6. Whether some input of a run says that the message is deleted.
pub open spec fn was_deleted(inputs: Seq<Input>) -> bool {
    exists|i: int| 0 <= i < inputs.len() && says_deleted(#[trigger] inputs[i])
}

/// RP-6. Whether a run found the message as one the account can read, or as
/// one it cannot decrypt and a key for it came after that.
pub open spec fn was_readable(inputs: Seq<Input>) -> bool {
    ||| exists|i: int| 0 <= i < inputs.len() && found_as(#[trigger] inputs[i], Found::Readable)
    ||| exists|i: int, k: int|
        0 <= i < k < inputs.len() && found_as(#[trigger] inputs[i], Found::Undecryptable)
            && #[trigger] inputs[k] is Key
}

/// RP-7. The numbers to ask for among the first `n` rows: walking down the
/// list, the message a row answers joins them when the row is on screen,
/// nobody has asked for the message, it does not wait for a turn, and it is
/// not among them yet.
pub closed spec fn spec_quotes_to_ask(
    rows: Seq<Option<Quoted>>,
    screen: Option<Screen>,
    waiting: Seq<u64>,
    n: nat,
) -> Seq<u64>
    decreases n,
{
    if n == 0 {
        Seq::empty()
    } else {
        let above = spec_quotes_to_ask(rows, screen, waiting, (n - 1) as nat);
        match (rows[n - 1], screen) {
            (Some(quoted), Some(seen)) => if seen.first < n <= seen.end && quoted.stage is NotAsked
                && !waiting.contains(quoted.number) && !above.contains(quoted.number) {
                above.push(quoted.number)
            } else {
                above
            },
            _ => above,
        }
    }
}

/// RP-7, RP-8. Whether the row at place `i` is on screen and answers message
/// `number`, which nobody has asked for.
pub open spec fn unasked_at(
    rows: Seq<Option<Quoted>>,
    screen: Option<Screen>,
    i: int,
    number: u64,
) -> bool {
    &&& 0 <= i < rows.len()
    &&& screen is Some
    &&& screen->0.first <= i < screen->0.end
    &&& rows[i] == Some(Quoted { number, stage: Stage::NotAsked })
}

/// RP-7. Whether a row on screen that answers message `one` stands above every
/// row on screen that answers message `other`, both unasked.
pub open spec fn comes_first(
    rows: Seq<Option<Quoted>>,
    screen: Option<Screen>,
    one: u64,
    other: u64,
) -> bool {
    exists|i: int| #[trigger]
        unasked_at(rows, screen, i, one) && forall|j: int| #[trigger]
            unasked_at(rows, screen, j, other) ==> i < j
}

/// RP-8. Whether some row on screen answers message `number`, which nobody
/// has asked for.
pub closed spec fn spec_still_to_ask(
    rows: Seq<Option<Quoted>>,
    screen: Option<Screen>,
    number: u64,
) -> bool {
    spec_quotes_to_ask(rows, screen, Seq::empty(), rows.len()).contains(number)
}

/// RP-9. What the quote shows: that the message was deleted before anything
/// else, then that its sender is ignored, then what came of the looking.
pub closed spec fn spec_quote_shown(
    stage: Stage,
    ignored: bool,
    standing: RowStanding,
) -> QuoteShown {
    if stage is Deleted {
        QuoteShown::Deleted
    } else if ignored {
        QuoteShown::Ignored
    } else {
        match stage {
            Stage::Looking | Stage::NotAsked | Stage::Asked { .. } => QuoteShown::Loading,
            Stage::Readable => QuoteShown::Own,
            Stage::Undecryptable => if standing is Pooled {
                QuoteShown::Pooled
            } else {
                QuoteShown::Undecryptable
            },
            Stage::Deleted => QuoteShown::Deleted,
            Stage::Refused => QuoteShown::Refused,
            Stage::Failed => QuoteShown::Failed,
        }
    }
}

/// RP-11. What becomes of a stored draft that answers the message.
pub closed spec fn spec_draft_step(
    quote: QuoteShown,
    confirm: ConfirmRead,
    confirmed: bool,
) -> DraftStep {
    match quote {
        QuoteShown::Loading => DraftStep::Wait,
        QuoteShown::Own | QuoteShown::Undecryptable => DraftStep::Send,
        QuoteShown::Pooled => if spec_asks_first(RowAction::Reply, Provenance::Pooled, confirm)
            && !confirmed {
            DraftStep::AskFirst
        } else {
            DraftStep::Send
        },
        QuoteShown::Deleted
        | QuoteShown::Ignored
        | QuoteShown::Refused
        | QuoteShown::Failed => DraftStep::Refuse,
    }
}

/// RP-13. What the bell of a reply says: the choice, for a message known to
/// be somebody else's.
pub closed spec fn spec_reply_bell(own: Option<bool>, notify: bool) -> ReplyBell {
    match own {
        Some(false) => if notify {
            ReplyBell::Notifies
        } else {
            ReplyBell::Silent
        },
        // One's own message, and one of which it is not known.
        _ => ReplyBell::Hidden,
    }
}

/// How a message was found, on the device or by the homeserver.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Found {
    /// The account's own client shows it: it was never encrypted, or that
    /// client decrypted it.
    Readable,
    /// It is encrypted and the account's own client cannot decrypt it: in
    /// matrix-sdk 0.20.1 an `m.room.encrypted` event that is not redacted.
    Undecryptable,
    /// It was deleted: a redacted event, whatever its type.
    Deleted,
}

/// What came of a request to the homeserver for a message.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// The homeserver sent the message.
    Found(Found),
    /// The homeserver answered that the message does not exist or that the
    /// account may not see it: 404 `M_NOT_FOUND` or 403 `M_FORBIDDEN`.
    Refused,
    /// Anything else: no connection, a time-out, another error, an answer
    /// that is another event than the one asked for, or a request that ended
    /// without an answer.
    Failed,
}

/// Where the looking for one message stands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// The device has not said yet whether it holds the message.
    Looking,
    /// The device does not hold it, and the homeserver may be asked: nobody
    /// has asked it, or the account came back online after a request that
    /// failed.
    NotAsked,
    /// The homeserver was asked and has not answered.
    Asked {
        /// Whether the account came back online since, so that the
        /// homeserver may be asked once more if this request fails.
        again: bool,
    },
    /// It was found, and the account's own client shows it.
    Readable,
    /// It was found, and the account's own client cannot decrypt it.
    Undecryptable,
    /// It was deleted.
    Deleted,
    /// The homeserver says it does not exist, or the account may not see it.
    Refused,
    /// The request failed.
    Failed,
}

/// What happens to the looking for one message.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// What the device holds of it: a loaded row of a panel or the messages
    /// the account keeps; `None` where neither has it or the store could not
    /// be read. It may come at any time and more than once, as when a panel
    /// loads the message later.
    Device(Option<Found>),
    /// It is on screen ([`still_to_ask`]), and its account's turn (D332) has
    /// reached it.
    Turn {
        /// Whether another request of the account for a message that a reply
        /// answers is out, read from the request itself.
        busy: bool,
    },
    /// The user pressed *Try again* for it.
    Press {
        /// As for `Turn`.
        busy: bool,
    },
    /// What came of the request for it. Each request gets exactly one.
    Answer(Answer),
    /// The account came back online: its state stepped into `Syncing` from
    /// another ([`switches_on`](crate::send_queue::switches_on)).
    Online,
    /// The homeserver's sync reported that it was deleted.
    Deleted,
    /// A key came, and the account's own client decrypted it.
    Key,
}

/// The looking for one message that a reply or a draft of one account
/// answers.
pub struct Replied {
    stage: Stage,
}

/// The message a row answers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Quoted {
    /// The number the shell gave the message, one number a message in one
    /// account.
    pub number: u64,
    /// Where the looking for it stands ([`Replied::stage`]).
    pub stage: Stage,
}

/// What the quote over a reply shows (D691).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum QuoteShown {
    /// The message is being loaded.
    Loading,
    /// Its sender and its content, as the account's own client has it.
    Own,
    /// Its sender and the content another account's keys decrypted, marked as
    /// the key pool's.
    Pooled,
    /// Its sender, and that it cannot be decrypted.
    Undecryptable,
    /// That it was deleted, and nothing else.
    Deleted,
    /// That it is from somebody the account ignores, without the name.
    Ignored,
    /// That it does not exist, or the account may not see it.
    Refused,
    /// That it could not be loaded, with *Try again*.
    Failed,
}

/// What becomes of a stored draft that answers a message, when the user
/// sends it (D692).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DraftStep {
    /// It is sent, as the reply it is.
    Send,
    /// The user is asked first, since another account's keys decrypted the
    /// message (D46).
    AskFirst,
    /// It is not sent yet: the message is being loaded.
    Wait,
    /// It is not sent. What the quote shows says why.
    Refuse,
}

/// What the bell of a reply says, and with it whether the reply by itself
/// mentions the person it answers (D695): it does for `Notifies` and for
/// nothing else. A mention typed in the text stays, whatever the bell says.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReplyBell {
    /// No bell is shown, and the reply mentions nobody by itself.
    Hidden,
    /// The bell is on: the reply mentions the person it answers.
    Notifies,
    /// The bell is off: the reply mentions nobody by itself.
    Silent,
}

impl View for Replied {
    type V = Stage;

    closed spec fn view(&self) -> Stage {
        self.stage
    }
}

impl Replied {
    /// A message that something of the account answers for the first time in
    /// its run. The shell then looks for it on the device.
    pub fn looking() -> (replied: Replied)
        ensures
            replied@ == Stage::Looking,
            replied@ == spec_run(Seq::empty()),
    {
        Replied { stage: Stage::Looking }
    }

    /// Where the looking stands.
    pub fn stage(&self) -> (stage: Stage)
        ensures
            stage == self@,
    {
        self.stage
    }

    /// Takes in what happened, and answers whether the homeserver is asked
    /// for the message now. On `true` the shell sends one request in the same
    /// step, and gives what comes of it as [`Input::Answer`].
    ///
    /// - RP-1, RP-3: it asks exactly for a message on screen whose turn came,
    ///   or on a press, where the device does not hold the message, nothing
    ///   came of it yet or the last request failed, and no other request is
    ///   out.
    /// - RP-2: never while the request for this message is out.
    /// - RP-4: after a failure the account's return allows one more request,
    ///   which waits for a turn; also a return while the request was out.
    /// - RP-5: `Deleted` is final.
    /// - RP-6: what was found stays, but for a key that came and a deletion;
    ///   a refusal ends the asking.
    /// - RP-12: no precondition, never panics.
    #[must_use = "`true` is a request that has to be sent"]
    pub fn step(&mut self, input: Input) -> (ask: bool)
        ensures
            final(self)@ == spec_step(old(self)@, input).0,
            ask == spec_step(old(self)@, input).1,
            // RP-1, RP-3. When it asks, and never otherwise.
            ask <==> (old(self)@ is NotAsked && (input == (Input::Turn { busy: false }) || input
                == (Input::Press { busy: false }))) || (old(self)@ is Failed && input == (
            Input::Press { busy: false })),
            ask ==> final(self)@ == (Stage::Asked { again: false }),
            // RP-4. A failure, and the account's return before and after it.
            old(self)@ == (Stage::Asked { again: false }) && input == Input::Answer(Answer::Failed)
                ==> final(self)@ == Stage::Failed,
            old(self)@ == (Stage::Asked { again: true }) && input == Input::Answer(Answer::Failed)
                ==> final(self)@ == Stage::NotAsked,
            old(self)@ is Asked && input is Online ==> final(self)@ == (Stage::Asked {
                again: true,
            }),
            old(self)@ is Failed && input is Online ==> final(self)@ == Stage::NotAsked,
            // RP-4. A press that finds another request out keeps its right.
            old(self)@ is Failed && input == (Input::Press { busy: true }) ==> final(self)@
                == Stage::NotAsked,
            // RP-5. Deleted, from any stage and for good.
            old(self)@ is Deleted || says_deleted(input) ==> final(self)@ == Stage::Deleted,
            final(self)@ is Deleted ==> old(self)@ is Deleted || says_deleted(input),
            // RP-6. Found, from any stage but `Deleted`.
            !(old(self)@ is Deleted) && found_as(input, Found::Readable) ==> final(self)@
                == Stage::Readable,
            !(old(self)@ is Deleted) && !(old(self)@ is Readable) && found_as(
                input,
                Found::Undecryptable,
            ) ==> final(self)@ == Stage::Undecryptable,
            old(self)@ is Undecryptable && input is Key ==> final(self)@ == Stage::Readable,
            old(self)@ is Asked && input == Input::Answer(Answer::Refused) ==> final(self)@
                == Stage::Refused,
            old(self)@ is Looking && input == Input::Device(None) ==> final(self)@
                == Stage::NotAsked,
            // RP-6. What changes nothing: a turn, a press, a return, a failure
            // or a refusal for a message that was found, deleted or refused,
            // and a device that holds nothing once it was asked.
            (old(self)@ is Readable || old(self)@ is Undecryptable || old(self)@ is Refused) && (
            input is Turn || input is Press || input is Online || input == Input::Answer(
                Answer::Failed,
            ) || input == Input::Answer(Answer::Refused)) ==> final(self)@ == old(self)@,
            !(old(self)@ is Looking) && input == Input::Device(None) ==> final(self)@ == old(self)@,
            !(old(self)@ is Asked) && (input == Input::Answer(Answer::Failed) || input
                == Input::Answer(Answer::Refused)) ==> final(self)@ == old(self)@,
            // RP-2, RP-4. While the request is out, a press or a turn leaves
            // nothing behind.
            old(self)@ is Asked && (input is Turn || input is Press) ==> final(self)@ == old(self)@,
            // RP-6. A key is for a message that was found undecryptable, and
            // what can be read stays so.
            !(old(self)@ is Undecryptable) && input is Key ==> final(self)@ == old(self)@,
            old(self)@ is Readable && found_as(input, Found::Undecryptable) ==> final(self)@ == old(
                self,
            )@,
            // RP-3. Before the device was looked at, only what says something
            // of the message itself counts.
            old(self)@ is Looking && (input is Turn || input is Press || input is Online
                || input is Key) ==> final(self)@ == Stage::Looking,
    {
        let (stage, ask) = match (self.stage, input) {
            (Stage::Deleted, _) | (_, Input::Deleted) => (Stage::Deleted, false),
            (stage, Input::Device(Some(found)) | Input::Answer(Answer::Found(found))) => {
                (stage_found(stage, found), false)
            },
            (Stage::NotAsked | Stage::Failed, Input::Press { busy: false })
            | (Stage::NotAsked, Input::Turn { busy: false }) => (
                Stage::Asked { again: false },
                true,
            ),
            (Stage::Looking, Input::Device(None))
            | (Stage::Failed, Input::Press { busy: true } | Input::Online)
            | (Stage::Asked { again: true }, Input::Answer(Answer::Failed)) => (
                Stage::NotAsked,
                false,
            ),
            (Stage::Asked { .. }, Input::Online) => (Stage::Asked { again: true }, false),
            (Stage::Asked { .. }, Input::Answer(Answer::Refused)) => (Stage::Refused, false),
            (Stage::Asked { again: false }, Input::Answer(Answer::Failed)) => (
                Stage::Failed,
                false,
            ),
            (Stage::Undecryptable, Input::Key) => (Stage::Readable, false),
            (stage, _) => (stage, false),
        };
        self.stage = stage;
        ask
    }
}

/// RP-5, RP-6. The stage of a message that was not deleted, once it was found
/// as `found`.
fn stage_found(stage: Stage, found: Found) -> (next: Stage)
    ensures
        next == spec_found(stage, found),
{
    match (stage, found) {
        (_, Found::Deleted) => Stage::Deleted,
        (_, Found::Readable) | (Stage::Readable, Found::Undecryptable) => Stage::Readable,
        (_, Found::Undecryptable) => Stage::Undecryptable,
    }
}

/// RP-7. Whether the row at place `at` answers a message that nobody has asked
/// for, and is on screen: that message's number.
fn unasked_row(rows: &[Option<Quoted>], screen: Option<Screen>, at: usize) -> (number: Option<u64>)
    requires
        at < rows@.len(),
    ensures
        match number {
            Some(n) => unasked_at(rows@, screen, at as int, n),
            None => rows@[at as int] matches Some(quoted) ==> !unasked_at(
                rows@,
                screen,
                at as int,
                quoted.number,
            ),
        },
{
    match (rows[at], screen) {
        (Some(Quoted { number, stage: Stage::NotAsked }), Some(seen)) if seen.first <= at && at
            < seen.end => Some(number),
        _ => None,
    }
}

/// Decides which messages take the account's next turn, from the rows of one
/// list, each with the message it answers if it is a reply; the rows on
/// `screen`, `None` while the list has not been laid out with these rows or
/// was not drawn in the latest frame; and the messages of the account that
/// already wait for a turn. For a composer on screen the list is one row, on
/// screen.
///
/// - RP-7: exactly the messages that a row on screen answers, that nobody has
///   asked for and that do not wait, each once, in the order of the rows.
/// - RP-12: no precondition, never panics: a `screen` that ends before it
///   begins or past the last row is read as the rows it holds.
pub fn quotes_to_ask(rows: &[Option<Quoted>], screen: Option<Screen>, waiting: &[u64]) -> (numbers:
    Vec<u64>)
    ensures
        numbers@ == spec_quotes_to_ask(rows@, screen, waiting@, rows@.len()),
        // RP-7. Which they are.
        forall|number: u64| #[trigger]
            numbers@.contains(number) <==> !waiting@.contains(number) && exists|i: int|
                unasked_at(rows@, screen, i, number),
        // RP-7. Each once.
        numbers@.no_duplicates(),
        // RP-7. In the order of the rows.
        forall|a: int, b: int|
            0 <= a < b < numbers@.len() ==> comes_first(
                rows@,
                screen,
                #[trigger] numbers@[a],
                #[trigger] numbers@[b],
            ),
{
    let mut numbers: Vec<u64> = Vec::new();
    for at in 0..rows.len()
        invariant
            numbers@ == spec_quotes_to_ask(rows@, screen, waiting@, at as nat),
    {
        match unasked_row(rows, screen, at) {
            Some(number) if !waiting.contains(&number) && !numbers.contains(&number) => {
                numbers.push(number);
            },
            _ => {},
        }
    }
    proof {
        lemma_among_the_first(rows@, screen, waiting@, rows@.len());
    }
    numbers
}

/// Decides whether message `number` is still to be asked for when its
/// account's turn reaches it, from the rows of one list and the rows on
/// `screen` as they are then. The shell gives [`Input::Turn`] only where a
/// list of the account, or a composer on screen, answers `true`.
///
/// - RP-8: exactly when a row on screen answers it and nobody has asked for
///   it, so a message that was scrolled past while it waited is not asked
///   for.
/// - RP-12: no precondition, never panics.
pub fn still_to_ask(rows: &[Option<Quoted>], screen: Option<Screen>, number: u64) -> (wanted: bool)
    ensures
        wanted == spec_still_to_ask(rows@, screen, number),
        wanted <==> exists|i: int| unasked_at(rows@, screen, i, number),
{
    proof {
        lemma_among_the_first(rows@, screen, Seq::empty(), rows@.len());
    }
    for at in 0..rows.len()
        invariant
            forall|i: int| 0 <= i < at ==> !unasked_at(rows@, screen, i, number),
            spec_still_to_ask(rows@, screen, number) <==> exists|i: int|
                unasked_at(rows@, screen, i, number),
    {
        if unasked_row(rows, screen, at) == Some(number) {
            return true;
        }
    }
    false
}

/// Decides what the quote over a reply shows (D691), from where the looking
/// stands, whether the account ignores the message's sender (`false` while
/// the sender is not known), and how the message stands in the key pool:
/// [`row_standing`](crate::key_pool::row_standing)'s answer (KS-33), which is
/// `Own` for a message the pool did not take. It is read only for a message
/// the account cannot decrypt.
///
/// - RP-9: deleted before everything, ignored before all but that, then what
///   came of the looking. Text of another account's keys is shown only for a
///   message that stands as pooled, and never as the account's own.
/// - RP-10: *Try again* belongs to [`QuoteShown::Failed`] and to nothing
///   else.
/// - RP-12: no precondition, never panics.
pub fn quote_shown(stage: Stage, ignored: bool, standing: RowStanding) -> (quote: QuoteShown)
    ensures
        quote == spec_quote_shown(stage, ignored, standing),
        // RP-9. D691's table, line by line.
        quote is Deleted <==> stage is Deleted,
        quote is Ignored <==> ignored && !(stage is Deleted),
        quote is Loading <==> !ignored && (stage is Looking || stage is NotAsked || stage is Asked),
        quote is Own <==> !ignored && stage is Readable,
        quote is Pooled <==> !ignored && stage is Undecryptable && standing is Pooled,
        quote is Undecryptable <==> !ignored && stage is Undecryptable && (standing is Own
            || standing is Hidden || standing is Waiting),
        quote is Refused <==> !ignored && stage is Refused,
        // RP-10.
        quote is Failed <==> !ignored && stage is Failed,
{
    match (stage, standing) {
        (Stage::Deleted, _) => QuoteShown::Deleted,
        _ if ignored => QuoteShown::Ignored,
        (Stage::Looking | Stage::NotAsked | Stage::Asked { .. }, _) => QuoteShown::Loading,
        (Stage::Readable, _) => QuoteShown::Own,
        (Stage::Undecryptable, RowStanding::Pooled) => QuoteShown::Pooled,
        (Stage::Undecryptable, _) => QuoteShown::Undecryptable,
        (Stage::Refused, _) => QuoteShown::Refused,
        (Stage::Failed, _) => QuoteShown::Failed,
    }
}

/// Decides what becomes of a stored draft that answers a message (D692), when
/// the user sends it: from what the quote of the message shows now
/// ([`quote_shown`]), what reading the room's `key_pool.confirm` gave
/// ([`ConfirmRead::Unresolved`] where nobody reads it, which asks as KS-24
/// does), and whether the user has confirmed answering this message.
///
/// - RP-11: it waits while the message is being loaded; it is sent as the
///   reply it is where the message was found, decrypted or not, but asks
///   first where another account's keys decrypted it; it is refused where
///   the message was deleted, refused or could not be loaded, or its sender
///   is ignored. It is never sent as no reply.
/// - RP-12: no precondition, never panics.
pub fn draft_step(quote: QuoteShown, confirm: ConfirmRead, confirmed: bool) -> (step: DraftStep)
    ensures
        step == spec_draft_step(quote, confirm, confirmed),
        // RP-11, told by what the composer shows.
        step is Wait <==> quote is Loading,
        step is Refuse <==> quote is Deleted || quote is Ignored || quote is Refused
            || quote is Failed,
        step is AskFirst <==> quote is Pooled && !confirmed && confirm != ConfirmRead::Value(
            PoolConfirm::Allow,
        ),
        step is Send <==> quote is Own || quote is Undecryptable || quote is Pooled && (confirmed
            || confirm == ConfirmRead::Value(PoolConfirm::Allow)),
{
    match quote {
        QuoteShown::Loading => DraftStep::Wait,
        QuoteShown::Pooled if !confirmed && asks_first(
            RowAction::Reply,
            Provenance::Pooled,
            confirm,
        ) => DraftStep::AskFirst,
        QuoteShown::Own | QuoteShown::Undecryptable | QuoteShown::Pooled => DraftStep::Send,
        QuoteShown::Deleted
        | QuoteShown::Ignored
        | QuoteShown::Refused
        | QuoteShown::Failed => DraftStep::Refuse,
    }
}

/// Decides what the bell of a reply says (D695), from whether the message it
/// answers is the sending account's own (`None` while that is not known, as
/// while a stored draft's message is looked for) and the choice made for this
/// reply, which starts as the setting has it. The composer draws the answer,
/// and the account adds the mention exactly for [`ReplyBell::Notifies`], so
/// that both say the same.
///
/// Mentions typed in the text are no input. They are the draft's and stay,
/// whatever the bell says.
///
/// - RP-13: no bell, and no mention, for one's own message and while it is not
///   known whose it is; else the choice.
/// - RP-14: turning the bell changes who is mentioned exactly where a bell is
///   shown.
/// - RP-12: no precondition, never panics.
pub fn reply_bell(own: Option<bool>, notify: bool) -> (bell: ReplyBell)
    ensures
        bell == spec_reply_bell(own, notify),
        // RP-13. Each answer, and when it is given.
        bell is Hidden <==> own is None || own == Some(true),
        bell is Notifies <==> own == Some(false) && notify,
        bell is Silent <==> own == Some(false) && !notify,
{
    match (own, notify) {
        (Some(false), true) => ReplyBell::Notifies,
        (Some(false), false) => ReplyBell::Silent,
        (Some(true) | None, _) => ReplyBell::Hidden,
    }
}

/// RP-7. What `spec_quotes_to_ask` holds after `n` rows: the messages of the
/// rows on screen among them that nobody asked for and that do not wait, each
/// once, and each before those whose first such row comes later.
proof fn lemma_among_the_first(
    rows: Seq<Option<Quoted>>,
    screen: Option<Screen>,
    waiting: Seq<u64>,
    n: nat,
)
    requires
        n <= rows.len(),
    ensures
        ({
            let numbers = spec_quotes_to_ask(rows, screen, waiting, n);
            &&& forall|number: u64| #[trigger]
                numbers.contains(number) <==> !waiting.contains(number) && exists|i: int|
                    i < n && unasked_at(rows, screen, i, number)
            &&& numbers.no_duplicates()
            &&& forall|a: int, b: int|
                0 <= a < b < numbers.len() ==> first_among(
                    rows,
                    screen,
                    n,
                    #[trigger] numbers[a],
                    #[trigger] numbers[b],
                )
        }),
        n == rows.len() ==> forall|one: u64, other: u64|
            first_among(rows, screen, n, one, other) ==> #[trigger] comes_first(
                rows,
                screen,
                one,
                other,
            ),
    decreases n,
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    if n > 0 {
        let last = (n - 1) as nat;
        let above = spec_quotes_to_ask(rows, screen, waiting, last);
        let numbers = spec_quotes_to_ask(rows, screen, waiting, n);
        lemma_among_the_first(rows, screen, waiting, last);
        assert forall|number: u64| #[trigger]
            numbers.contains(number) <==> !waiting.contains(number) && exists|i: int|
                i < n && unasked_at(rows, screen, i, number) by {
            // The row that this step adds, for the numbers it answers.
            if unasked_at(rows, screen, last as int, number) && !waiting.contains(number) {
                assert(above.contains(number) || numbers == above.push(number));
            }
        }
        assert forall|a: int, b: int| 0 <= a < b < numbers.len() implies first_among(
            rows,
            screen,
            n,
            #[trigger] numbers[a],
            #[trigger] numbers[b],
        ) by {
            assert(above.contains(above[a]));
        }
    }
}

/// RP-7. `comes_first` among the first `n` rows.
closed spec fn first_among(
    rows: Seq<Option<Quoted>>,
    screen: Option<Screen>,
    n: nat,
    one: u64,
    other: u64,
) -> bool {
    exists|i: int| #[trigger]
        unasked_at(rows, screen, i, one) && i < n && forall|j: int|
            j < n && #[trigger] unasked_at(rows, screen, j, other) ==> i < j
}

/// RP-1 to RP-6. One more input in a run: its stage, whether it asks, and how
/// many requests the run has then.
broadcast proof fn lemma_one_more(inputs: Seq<Input>, input: Input)
    ensures
        #![trigger spec_run(inputs.push(input))]
        #![trigger spec_requests(inputs.push(input))]
        #![trigger spec_asks(inputs.push(input), inputs.len() as int)]
        spec_run(inputs.push(input)) == spec_step(spec_run(inputs), input).0,
        spec_asks(inputs.push(input), inputs.len() as int) == spec_step(spec_run(inputs), input).1,
        spec_requests(inputs.push(input)) == spec_requests(inputs) + if spec_step(
            spec_run(inputs),
            input,
        ).1 {
            1nat
        } else {
            0nat
        },
{
    assert(inputs.push(input).take(inputs.len() as int) =~= inputs);
}

/// RP-1 to RP-6. The stage after the first `n + 1` inputs of a run.
proof fn lemma_stage_after(inputs: Seq<Input>, n: int)
    requires
        0 <= n < inputs.len(),
    ensures
        spec_run(inputs.take(n + 1)) == spec_step(spec_run(inputs.take(n)), inputs[n]).0,
{
    assert(inputs.take(n + 1).drop_last() =~= inputs.take(n));
}

/// RP-1, RP-2. From a request at `i` on: until a request failed, the stage
/// allows none; and until the user pressed or the account came back online,
/// it allows none but at a press.
proof fn lemma_after_a_request(inputs: Seq<Input>, i: int, n: int)
    requires
        0 <= i < n <= inputs.len(),
        spec_asks(inputs, i),
    ensures
        ({
            let stage = spec_run(inputs.take(n));
            &&& !(stage is Looking)
            &&& stage is NotAsked || stage is Failed ==> exists|k: int|
                i < k < n && #[trigger] inputs[k] == Input::Answer(Answer::Failed)
            &&& stage is NotAsked || stage == (Stage::Asked { again: true }) ==> exists|k: int|
                i < k < n && (#[trigger] inputs[k] is Press || inputs[k] is Online)
        }),
    decreases n,
{
    lemma_stage_after(inputs, n - 1);
    if n > i + 1 {
        lemma_after_a_request(inputs, i, n - 1);
    }
}

/// RP-3. Before a stage that allows a request, or that comes of one, the
/// device said that it does not hold the message.
proof fn lemma_the_device_was_asked(inputs: Seq<Input>, n: int)
    requires
        0 <= n <= inputs.len(),
        ({
            let stage = spec_run(inputs.take(n));
            stage is NotAsked || stage is Asked || stage is Failed || stage is Refused
        }),
    ensures
        exists|k: int| 0 <= k < n && #[trigger] inputs[k] == Input::Device(None),
    decreases n,
{
    if n > 0 {
        lemma_stage_after(inputs, n - 1);
        if inputs[n - 1] != Input::Device(None) {
            lemma_the_device_was_asked(inputs, n - 1);
        }
    }
}

/// RP-6. Whether some input of a run found the message undecryptable.
closed spec fn was_undecryptable(inputs: Seq<Input>) -> bool {
    exists|i: int| 0 <= i < inputs.len() && found_as(#[trigger] inputs[i], Found::Undecryptable)
}

/// RP-5, RP-6. What one more input adds to what a run said of the message.
proof fn lemma_one_more_said(inputs: Seq<Input>)
    requires
        inputs.len() > 0,
    ensures
        ({
            let before = inputs.drop_last();
            let last = inputs.last();
            &&& was_deleted(inputs) <==> was_deleted(before) || says_deleted(last)
            &&& was_undecryptable(inputs) <==> was_undecryptable(before) || found_as(
                last,
                Found::Undecryptable,
            )
            &&& was_readable(inputs) <==> was_readable(before) || found_as(last, Found::Readable)
                || (last is Key && was_undecryptable(before))
        }),
{
    let before = inputs.drop_last();
    assert(forall|i: int| 0 <= i < before.len() ==> before[i] == #[trigger] inputs[i]);
}

/// RP-5, RP-6. The stage of a run, told by what was said of the message.
proof fn lemma_told_by_what_was_said(inputs: Seq<Input>)
    ensures
        spec_run(inputs) is Deleted <==> was_deleted(inputs),
        spec_run(inputs) is Readable <==> !was_deleted(inputs) && was_readable(inputs),
        spec_run(inputs) is Undecryptable <==> !was_deleted(inputs) && !was_readable(inputs)
            && was_undecryptable(inputs),
    decreases inputs.len(),
{
    if inputs.len() > 0 {
        lemma_told_by_what_was_said(inputs.drop_last());
        lemma_one_more_said(inputs);
    }
}

/// RP-6. A message that was found, deleted or refused stays so.
proof fn lemma_settled_stays(inputs: Seq<Input>, m: int, n: int)
    requires
        0 <= m <= n <= inputs.len(),
        spec_settled(spec_run(inputs.take(m))),
    ensures
        spec_settled(spec_run(inputs.take(n))),
    decreases n - m,
{
    if m < n {
        lemma_settled_stays(inputs, m, n - 1);
        lemma_stage_after(inputs, n - 1);
    }
}

/// RP-6. A stage from which nobody is asked any more.
closed spec fn spec_settled(stage: Stage) -> bool {
    stage is Readable || stage is Undecryptable || stage is Deleted || stage is Refused
}

/// RP-1. The requests of a run, and one more where the stage allows it with no
/// press and no return to come, or with no failure to come.
proof fn lemma_requests_and_what_is_left(inputs: Seq<Input>)
    ensures
        ({
            let stage = spec_run(inputs);
            let by_a_turn = stage is Looking || stage is NotAsked || stage == (Stage::Asked {
                again: true,
            });
            let no_failure = stage is Looking || stage is NotAsked || stage is Failed;
            &&& spec_requests(inputs) + (if by_a_turn {
                1nat
            } else {
                0nat
            }) <= 1 + presses(inputs) + returns(inputs)
            &&& spec_requests(inputs) + (if no_failure {
                1nat
            } else {
                0nat
            }) <= 1 + failures(inputs)
        }),
    decreases inputs.len(),
{
    if inputs.len() > 0 {
        lemma_requests_and_what_is_left(inputs.drop_last());
        lemma_one_more(inputs.drop_last(), inputs.last());
    }
}

/// RP-1. Once: over any run of inputs the homeserver is asked at most once,
/// and once more for each press and each return of the account. It is also
/// asked at most once more than its requests failed, so what was found or
/// refused is never asked for again.
pub proof fn lemma_rp1_once(inputs: Seq<Input>)
    ensures
        spec_requests(inputs) <= 1 + presses(inputs) + returns(inputs),
        spec_requests(inputs) <= 1 + failures(inputs),
{
    lemma_requests_and_what_is_left(inputs);
}

/// RP-1. A failure alone brings no further request: between two requests,
/// or with the second, the user pressed or the account came back online.
pub proof fn lemma_rp1_a_failure_alone_brings_no_request(inputs: Seq<Input>, i: int, j: int)
    requires
        0 <= i < j < inputs.len(),
        spec_asks(inputs, i),
        spec_asks(inputs, j),
    ensures
        exists|k: int| i < k <= j && (#[trigger] inputs[k] is Press || inputs[k] is Online),
{
    lemma_after_a_request(inputs, i, j);
}

/// RP-2. Never two at once: between two requests the first one failed.
pub proof fn lemma_rp2_never_two_at_once(inputs: Seq<Input>, i: int, j: int)
    requires
        0 <= i < j < inputs.len(),
        spec_asks(inputs, i),
        spec_asks(inputs, j),
    ensures
        exists|k: int| i < k < j && #[trigger] inputs[k] == Input::Answer(Answer::Failed),
{
    lemma_after_a_request(inputs, i, j);
}

/// RP-3. What a request needs: the message is on screen and its turn came, or
/// the user pressed; no other request is out; and the device was looked at
/// before and did not hold the message.
pub proof fn lemma_rp3_a_request_needs(inputs: Seq<Input>, i: int)
    requires
        0 <= i < inputs.len(),
        spec_asks(inputs, i),
    ensures
        inputs[i] == (Input::Turn { busy: false }) || inputs[i] == (Input::Press { busy: false }),
        exists|k: int| 0 <= k < i && #[trigger] inputs[k] == Input::Device(None),
{
    lemma_the_device_was_asked(inputs, i);
}

/// RP-4. No stage is a dead end but what was found, deleted or refused: once
/// the device was looked at and holds nothing, a message on screen is asked
/// for at its turn; one whose request failed at a press, and at its turn
/// after the account came back online, before the failure or after it.
pub proof fn lemma_rp4_there_is_a_way_on(inputs: Seq<Input>)
    ensures
        ({
            let turn = Input::Turn { busy: false };
            let press = Input::Press { busy: false };
            let failed = Input::Answer(Answer::Failed);
            let n = inputs.len() as int;
            &&& spec_run(inputs) is Looking ==> spec_asks(
                inputs.push(Input::Device(None)).push(turn),
                n + 1,
            )
            &&& spec_run(inputs) is NotAsked ==> spec_asks(inputs.push(turn), n)
            &&& spec_run(inputs) is Failed ==> spec_asks(inputs.push(press), n)
            &&& spec_run(inputs) is Failed ==> spec_asks(
                inputs.push(Input::Online).push(turn),
                n + 1,
            )
            &&& spec_run(inputs) is Asked ==> spec_asks(
                inputs.push(Input::Online).push(failed).push(turn),
                n + 2,
            )
            &&& spec_run(inputs) is Asked ==> spec_asks(inputs.push(failed).push(press), n + 1)
        }),
{
    broadcast use lemma_one_more;

}

/// RP-5. Deleted is final, whatever came before and comes after: a run's
/// stage is `Deleted` exactly when one of its inputs said so, and none after
/// that input asks.
pub proof fn lemma_rp5_deleted_is_final(inputs: Seq<Input>)
    ensures
        spec_run(inputs) is Deleted <==> was_deleted(inputs),
        forall|i: int, j: int|
            0 <= i <= j < inputs.len() && says_deleted(#[trigger] inputs[i])
                ==> !#[trigger] spec_asks(inputs, j),
{
    lemma_told_by_what_was_said(inputs);
    assert forall|i: int, j: int|
        0 <= i <= j < inputs.len() && says_deleted(
            #[trigger] inputs[i],
        ) implies !#[trigger] spec_asks(inputs, j) by {
        if i < j {
            assert(says_deleted(inputs.take(j)[i]));
            lemma_told_by_what_was_said(inputs.take(j));
        }
    }
}

/// RP-6. What was found stays, told by all that happened and in no order but
/// that of a key: a message that was not deleted can be read exactly when it
/// was found so, or a key came after it was found; and it is one the account
/// cannot decrypt exactly when it was only ever found as that.
pub proof fn lemma_rp6_what_was_found_stays(inputs: Seq<Input>)
    ensures
        spec_run(inputs) is Readable <==> !was_deleted(inputs) && was_readable(inputs),
        spec_run(inputs) is Undecryptable <==> !was_deleted(inputs) && !was_readable(inputs)
            && exists|i: int|
            0 <= i < inputs.len() && found_as(#[trigger] inputs[i], Found::Undecryptable),
{
    lemma_told_by_what_was_said(inputs);
}

/// RP-6. The homeserver is never asked again for a message that was found, on
/// the device or by the homeserver, or that it refused when it was asked.
pub proof fn lemma_rp6_found_or_refused_is_not_asked_again(inputs: Seq<Input>, i: int, j: int)
    requires
        0 <= i < j < inputs.len(),
        (exists|found: Found| found_as(inputs[i], found)) || (inputs[i] == Input::Answer(
            Answer::Refused,
        ) && spec_run(inputs.take(i)) is Asked),
    ensures
        !spec_asks(inputs, j),
{
    lemma_stage_after(inputs, i);
    lemma_settled_stays(inputs, i + 1, j);
}

/// RP-1 to RP-6. Whether a run ends at `stage` with this many requests made.
pub open spec fn ends_at(inputs: Seq<Input>, stage: Stage, requests: nat) -> bool {
    spec_run(inputs) == stage && spec_requests(inputs) == requests
}

/// RP-1, RP-3, RP-5 by example: when the homeserver is asked at all, and a
/// deletion.
pub proof fn lemma_rp1_rp3_rp5_by_example()
    ensures
        ({
            let turn = Input::Turn { busy: false };
            let press = Input::Press { busy: false };
            let nothing = Input::Device(None);
            let sent = Input::Answer(Answer::Found(Found::Readable));
            // The timeline holds the message already: nobody is asked.
            &&& ends_at(
                seq![Input::Device(Some(Found::Readable)), turn, press],
                Stage::Readable,
                0,
            )
            // Its turn comes before the device has answered: it waits.
            &&& ends_at(
                seq![turn, press, Input::Online],
                Stage::Looking,
                0,
            )
            // Never on screen: nobody is asked, also when the account comes
            // back online.
            &&& ends_at(
                seq![nothing, Input::Online, Input::Online],
                Stage::NotAsked,
                0,
            )
            // Another message's request is out.
            &&& ends_at(
                seq![nothing, Input::Turn { busy: true }],
                Stage::NotAsked,
                0,
            )
            // Asked once, for every list that shows it.
            &&& ends_at(
                seq![nothing, turn, turn, press, sent, turn],
                Stage::Readable,
                1,
            )
            // An answer that was on its way when the message was deleted.
            &&& ends_at(
                seq![nothing, turn, Input::Deleted, sent, press],
                Stage::Deleted,
                1,
            )
            // The homeserver sends it as deleted.
            &&& ends_at(
                seq![nothing, turn, Input::Answer(Answer::Found(Found::Deleted)), Input::Key],
                Stage::Deleted,
                1,
            )
        }),
{
    broadcast use lemma_one_more;

    let turn = Input::Turn { busy: false };
    let press = Input::Press { busy: false };
    let nothing = Input::Device(None);
    let sent = Input::Answer(Answer::Found(Found::Readable));
    assert(seq![Input::Device(Some(Found::Readable)), turn, press] =~= Seq::<Input>::empty().push(
        Input::Device(Some(Found::Readable)),
    ).push(turn).push(press));
    assert(seq![turn, press, Input::Online] =~= Seq::<Input>::empty().push(turn).push(press).push(
        Input::Online,
    ));
    assert(seq![nothing, Input::Online, Input::Online] =~= Seq::<Input>::empty().push(nothing).push(
        Input::Online,
    ).push(Input::Online));
    assert(seq![nothing, Input::Turn { busy: true }] =~= Seq::<Input>::empty().push(nothing).push(
        Input::Turn { busy: true },
    ));
    assert(seq![nothing, turn, turn, press, sent, turn] =~= Seq::<Input>::empty().push(
        nothing,
    ).push(turn).push(turn).push(press).push(sent).push(turn));
    assert(seq![nothing, turn, Input::Deleted, sent, press] =~= Seq::<Input>::empty().push(
        nothing,
    ).push(turn).push(Input::Deleted).push(sent).push(press));
    assert(seq![nothing, turn, Input::Answer(Answer::Found(Found::Deleted)), Input::Key] =~= Seq::<
        Input,
    >::empty().push(nothing).push(turn).push(Input::Answer(Answer::Found(Found::Deleted))).push(
        Input::Key,
    ));
}

/// RP-1, RP-4 by example: what follows a failure.
pub proof fn lemma_rp1_rp4_by_example()
    ensures
        ({
            let turn = Input::Turn { busy: false };
            let press = Input::Press { busy: false };
            let nothing = Input::Device(None);
            let failed = Input::Answer(Answer::Failed);
            let sent = Input::Answer(Answer::Found(Found::Readable));
            // A failure waits for the user.
            &&& ends_at(seq![nothing, turn, failed, turn, turn], Stage::Failed, 1)
            &&& ends_at(
                seq![nothing, turn, failed, press, sent],
                Stage::Readable,
                2,
            )
            // The account's return: one more request, however often it
            // returned meanwhile.
            &&& ends_at(
                seq![nothing, turn, failed, Input::Online, Input::Online, turn, failed, turn],
                Stage::Failed,
                2,
            )
            // It returned while the request was out.
            &&& ends_at(
                seq![nothing, turn, Input::Online, failed, turn, failed, turn],
                Stage::Failed,
                2,
            )
            // A press while the request is out is no second one, and leaves
            // nothing behind.
            &&& ends_at(
                seq![nothing, turn, press, failed, turn],
                Stage::Failed,
                1,
            )
            // A press while another message's request is out: its turn comes.
            &&& ends_at(
                seq![nothing, turn, failed, Input::Press { busy: true }, turn],
                Stage::Asked { again: false },
                2,
            )
        }),
{
    broadcast use lemma_one_more;

    let turn = Input::Turn { busy: false };
    let press = Input::Press { busy: false };
    let nothing = Input::Device(None);
    let failed = Input::Answer(Answer::Failed);
    let sent = Input::Answer(Answer::Found(Found::Readable));
    assert(seq![nothing, turn, failed, turn, turn] =~= Seq::<Input>::empty().push(nothing).push(
        turn,
    ).push(failed).push(turn).push(turn));
    assert(seq![nothing, turn, failed, press, sent] =~= Seq::<Input>::empty().push(nothing).push(
        turn,
    ).push(failed).push(press).push(sent));
    assert(seq![nothing, turn, failed, Input::Online, Input::Online, turn, failed, turn] =~= Seq::<
        Input,
    >::empty().push(nothing).push(turn).push(failed).push(Input::Online).push(Input::Online).push(
        turn,
    ).push(failed).push(turn));
    assert(seq![nothing, turn, Input::Online, failed, turn, failed, turn] =~= Seq::<
        Input,
    >::empty().push(nothing).push(turn).push(Input::Online).push(failed).push(turn).push(
        failed,
    ).push(turn));
    assert(seq![nothing, turn, press, failed, turn] =~= Seq::<Input>::empty().push(nothing).push(
        turn,
    ).push(press).push(failed).push(turn));
    assert(seq![nothing, turn, failed, Input::Press { busy: true }, turn] =~= Seq::<
        Input,
    >::empty().push(nothing).push(turn).push(failed).push(Input::Press { busy: true }).push(turn));
}

/// RP-6 by example: a refusal, a copy that turns up on the device, and a key.
pub proof fn lemma_rp6_by_example()
    ensures
        ({
            let turn = Input::Turn { busy: false };
            let press = Input::Press { busy: false };
            let nothing = Input::Device(None);
            let failed = Input::Answer(Answer::Failed);
            let refused = Input::Answer(Answer::Refused);
            // Refused: neither a press nor a return asks again.
            &&& ends_at(
                seq![nothing, turn, refused, press, Input::Online, turn],
                Stage::Refused,
                1,
            )
            // A copy on the device after a failure, a refusal or while the
            // request is out, whose own answer then changes nothing.
            &&& ends_at(
                seq![nothing, turn, failed, Input::Device(Some(Found::Undecryptable)), press],
                Stage::Undecryptable,
                1,
            )
            &&& ends_at(
                seq![nothing, turn, refused, Input::Device(Some(Found::Readable))],
                Stage::Readable,
                1,
            )
            &&& ends_at(
                seq![nothing, turn, Input::Device(Some(Found::Readable)), refused],
                Stage::Readable,
                1,
            )
            // A key, and a late answer from before it.
            &&& ends_at(
                seq![
                    nothing,
                    turn,
                    Input::Device(Some(Found::Undecryptable)),
                    Input::Key,
                    Input::Answer(Answer::Found(Found::Undecryptable)),
                ],
                Stage::Readable,
                1,
            )
            // A key that came before the message was found is not for it.
            &&& ends_at(
                seq![nothing, turn, Input::Key, Input::Answer(Answer::Found(Found::Undecryptable))],
                Stage::Undecryptable,
                1,
            )
        }),
{
    broadcast use lemma_one_more;

    let turn = Input::Turn { busy: false };
    let press = Input::Press { busy: false };
    let nothing = Input::Device(None);
    let failed = Input::Answer(Answer::Failed);
    let refused = Input::Answer(Answer::Refused);
    assert(seq![nothing, turn, refused, press, Input::Online, turn] =~= Seq::<Input>::empty().push(
        nothing,
    ).push(turn).push(refused).push(press).push(Input::Online).push(turn));
    assert(seq![nothing, turn, failed, Input::Device(Some(Found::Undecryptable)), press] =~= Seq::<
        Input,
    >::empty().push(nothing).push(turn).push(failed).push(
        Input::Device(Some(Found::Undecryptable)),
    ).push(press));
    assert(seq![nothing, turn, refused, Input::Device(Some(Found::Readable))] =~= Seq::<
        Input,
    >::empty().push(nothing).push(turn).push(refused).push(Input::Device(Some(Found::Readable))));
    assert(seq![nothing, turn, Input::Device(Some(Found::Readable)), refused] =~= Seq::<
        Input,
    >::empty().push(nothing).push(turn).push(Input::Device(Some(Found::Readable))).push(refused));
    assert(seq![
        nothing,
        turn,
        Input::Device(Some(Found::Undecryptable)),
        Input::Key,
        Input::Answer(Answer::Found(Found::Undecryptable)),
    ] =~= Seq::<Input>::empty().push(nothing).push(turn).push(
        Input::Device(Some(Found::Undecryptable)),
    ).push(Input::Key).push(Input::Answer(Answer::Found(Found::Undecryptable))));
    assert(seq![nothing, turn, Input::Key, Input::Answer(Answer::Found(Found::Undecryptable))]
        =~= Seq::<Input>::empty().push(nothing).push(turn).push(Input::Key).push(
        Input::Answer(Answer::Found(Found::Undecryptable)),
    ));
}

/// RP-7, RP-8 by example. Nine rows, of which places 2 to 6 are on screen.
/// Message 9 is answered above the screen alone and 2 below it alone; 4 above
/// it, on it and below it; 8 twice on it; and 6 on it, but it was asked for.
/// The row at place 3 is no reply.
pub proof fn lemma_rp7_rp8_by_example()
    ensures
        ({
            let to = |number: u64, stage: Stage| Some(Quoted { number, stage });
            let rows = seq![
                to(9, Stage::NotAsked),
                to(4, Stage::NotAsked),
                to(8, Stage::NotAsked),
                None,
                to(4, Stage::NotAsked),
                to(6, Stage::Asked { again: false }),
                to(8, Stage::NotAsked),
                to(2, Stage::NotAsked),
                to(4, Stage::NotAsked),
            ];
            let screen = Some(Screen { first: 2, end: 7 });
            let asked = |screen: Option<Screen>, waiting: Seq<u64>|
                spec_quotes_to_ask(rows, screen, waiting, rows.len());
            &&& asked(screen, seq![]) == seq![8u64, 4]
            &&& asked(screen, seq![8]) == seq![4u64]
            &&& asked(screen, seq![4, 8, 9]) == Seq::<
                u64,
            >::empty()
            // Past the last row, and nothing on screen.
            &&& asked(Some(Screen { first: 7, end: 40 }), seq![]) == seq![2u64, 4]
            &&& asked(Some(Screen { first: 5, end: 5 }), seq![]) == Seq::<u64>::empty()
            &&& asked(Some(Screen { first: 6, end: 2 }), seq![]) == Seq::<u64>::empty()
            &&& asked(None, seq![]) == Seq::<
                u64,
            >::empty()
            // Scrolled past, asked for, still there.
            &&& !spec_still_to_ask(rows, screen, 9)
            &&& !spec_still_to_ask(rows, screen, 2)
            &&& !spec_still_to_ask(rows, screen, 6)
            &&& spec_still_to_ask(rows, screen, 4)
        }),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    reveal_with_fuel(spec_quotes_to_ask, 10);
}

/// RP-9. With the key pool: the quote shows the pool's text exactly where a
/// timeline's row of the message would (KS-33), so for a message whose key
/// the account lacks and the pool shows. The account's own refusal of a
/// sender it does not trust hides it, as in a row.
pub proof fn lemma_rp9_the_pools_text_as_in_a_row(own: OwnDecryption, result: PoolResult)
    ensures
        ({
            let quote = spec_quote_shown(
                Stage::Undecryptable,
                false,
                spec_row_standing(own, result),
            );
            let lacks_key = own == OwnDecryption::Failed(UtdReason::MissingSession) || own
                == OwnDecryption::Failed(UtdReason::UnknownIndex);
            &&& quote is Pooled <==> spec_row_provenance(own, result) is Pooled
            &&& quote is Pooled <==> lacks_key && result is Shown
            &&& quote is Undecryptable <==> !(lacks_key && result is Shown)
        }),
{
    lemma_ks33_a_row_waits_exactly_while_nothing_shows_it(own, result, result, RowAction::Reply);
}

/// RP-10. *Try again* does something wherever it is offered: a press asks at
/// once, or, while another request of the account is out, brings the message
/// back to those that are asked for in turn.
pub proof fn lemma_rp10_try_again_does_something(stage: Stage, ignored: bool, standing: RowStanding)
    ensures
        spec_quote_shown(stage, ignored, standing) is Failed ==> {
            &&& spec_step(stage, Input::Press { busy: false }).1
            &&& spec_step(stage, Input::Press { busy: true }).0 is NotAsked
        },
        stage is Failed && !ignored ==> spec_quote_shown(stage, ignored, standing) is Failed,
{
}

/// RP-11. The draft, told by what came of the message and not by the quote. A
/// message that was deleted or whose sender is ignored is never answered, the
/// user's confirmation or not; one that is not found is never answered; one
/// whose text another account's keys gave asks exactly where a reply to its
/// row would (KS-24, KS-41); and one the account found is answered.
pub proof fn lemma_rp11_a_draft_by_what_came_of_the_message(
    stage: Stage,
    ignored: bool,
    standing: RowStanding,
    confirm: ConfirmRead,
    confirmed: bool,
)
    ensures
        ({
            let step = spec_draft_step(
                spec_quote_shown(stage, ignored, standing),
                confirm,
                confirmed,
            );
            let found = stage is Readable || stage is Undecryptable;
            let pooled = stage is Undecryptable && standing is Pooled;
            &&& step is Send || step is AskFirst <==> found && !ignored
            &&& step is AskFirst <==> !ignored && pooled && !confirmed && spec_asks_first(
                RowAction::Reply,
                Provenance::Pooled,
                confirm,
            )
            &&& stage is Deleted || ignored || stage is Refused || stage is Failed
                ==> step is Refuse
            &&& !ignored && (stage is Looking || stage is NotAsked || stage is Asked)
                ==> step is Wait
        }),
{
}

/// RP-14. Turning the bell, from either choice. Where a bell is shown, one is
/// shown after it too, and the reply mentions the person now exactly if it did
/// not before. Where none is shown, none comes, and nobody is mentioned before
/// or after.
pub proof fn lemma_rp14_turning_the_bell(own: Option<bool>, notify: bool)
    ensures
        ({
            let before = spec_reply_bell(own, notify);
            let after = spec_reply_bell(own, !notify);
            &&& !(before is Hidden) ==> !(after is Hidden) && (after is Notifies <==> !(
            before is Notifies))
            &&& before is Hidden ==> after is Hidden
        }),
{
}

} // verus!
