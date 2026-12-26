// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Deleting many messages: how far back `/delete` reads a room, which of the
//! events it reads are deleted, when it has read enough, and whether one
//! message is deleted, asked about first or left (D467, D468).
//!
//! Component 176 of [verification.md](../../../docs/verification.md),
//! properties DL-1 to DL-9. The shell
//!
//! - hands what was typed behind `--past`, `--last` and `--all` to [`range`],
//!   which reads a span of time as [`span_ms`] does;
//! - begins a [`Sweep`] with that [`Range`] for each room, reads the room from
//!   its newest event back, shows each event to [`Sweep::look`] as a [`Fact`],
//!   and stops when [`Sweep::over`] says so or nothing older is there;
//! - asks [`delete_step`] about each message on the list right before its
//!   request, and sends only what the [`DeletePermit`] names.
//!
//! Which events the people named sent is [`command`](crate::command)'s
//! (CL-17), and the list is the shell's: nothing here names a person, a room
//! or an event.
use vstd::prelude::*;
#[cfg(verus_only)]
use vstd::utf8::encode_utf8;

use crate::message_edit::Deletion;
#[cfg(verus_only)]
use crate::message_edit::{Standing, spec_deletion};

verus! {

/// DL-6. How many events in a row that are older than the span end a sweep.
pub const OLD_IN_A_ROW: u32 = 200;

/// Why what was typed says no [`Range`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RangeProblem {
    /// None of `--past`, `--last` and `--all` was given.
    Missing,
    /// `--all` was given with another of the three.
    Both,
    /// The value of `--past` is no span of time, or one of no length.
    BadPast,
    /// The value of `--last` is no number, or 0.
    BadLast,
}

/// How far back a sweep goes. Its fields are private: the only way to one is
/// [`range`], so that nothing stands for the whole history that was not asked
/// for as that.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Range {
    /// The first millisecond of the span, by the senders' clocks.
    since: Option<u64>,
    /// How many messages are taken at most.
    last: Option<u64>,
}

/// What a [`Range`] holds. With neither it is the whole history.
pub ghost struct RangeModel {
    /// [`Range::since`].
    pub since: Option<u64>,
    /// [`Range::last`].
    pub last: Option<u64>,
}

/// What an event is, as far as a sweep asks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    /// A message: one that stands in the timeline by itself, also where it could
    /// not be decrypted.
    Message,
    /// An edit of a message, which is an event of its own.
    Edit,
    /// Anything else, such as a reaction, a vote or a call.
    Other,
}

/// What the shell reads off one event of the room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Fact {
    /// Whether one of the people named sent it.
    pub named: bool,
    /// Whether it is a state event: a setting of the room.
    pub state: bool,
    /// Whether it is deleted already.
    pub deleted: bool,
    /// What it is.
    pub sort: Sort,
    /// `None` where the command names no types, else whether the event's type
    /// is among those named.
    pub typed: Option<bool>,
    /// When it was sent, by its own word (`origin_server_ts`).
    pub at_ms: u64,
}

/// What a sweep does with one event.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// It is deleted, and is one of those that `--last` counts.
    Take,
    /// An edit that is deleted whatever becomes of its message.
    Alone,
    /// An edit that is deleted if its message is taken, whichever of the two
    /// the sweep meets first, and else left.
    WithItsMessage,
    /// It is left as it is.
    Skip,
}

/// The reading of one room, from its newest event back. Its fields are
/// private, so that it only moves on by [`Sweep::look`].
pub struct Sweep {
    /// How far back it goes.
    range: Range,
    /// How many messages it may still take; `None` for any number.
    left: Option<u64>,
    /// How many events older than the span it met in a row.
    old: u32,
}

/// Why a message is not deleted.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeleteRefusal {
    /// It is deleted already, or is nothing that can be deleted.
    Gone,
    /// The room does not let the account delete it.
    NotAllowed,
}

/// The permission to delete the message at one place of the list. Its field is
/// private and it cannot be copied: the only way to one is [`delete_step`], and
/// the call that sends the request takes it by value.
pub struct DeletePermit {
    /// The message's place in the list.
    at: usize,
}

/// What the deletion of one message leads to. It is not `Copy` and not `Clone`,
/// since it may carry a permit.
pub enum DeleteStep {
    /// Nothing is sent, and this is why.
    Refuse(DeleteRefusal),
    /// Nothing is sent yet: the user has not agreed to the list.
    Ask,
    /// Send what the permit names.
    Do(DeletePermit),
}

impl Range {
    /// The first millisecond of the span, by the senders' clocks; `None` where
    /// it reaches back to the room's beginning.
    pub fn since(&self) -> (since: Option<u64>)
    {
        self.since
    }

    /// How many messages are taken at most; `None` for any number.
    pub fn last(&self) -> (last: Option<u64>)
    {
        self.last
    }
}

/// The milliseconds of a span of time such as `30s`, `5m`, `2h`, `1d`, `1w` or
/// `1d12h`; `None` where the text is none.
pub fn span_ms(text: &str) -> (span: Option<u64>)
{
    None
}

/// Reads how far back a sweep goes from the values of `--past` and `--last`,
/// whether `--all` was given, and the time now.
///
/// # Errors
///
/// DL-3: [`RangeProblem`] says which.
pub fn range(past: Option<&str>, last: Option<&str>, all: bool, now_ms: u64) -> (range: Result<
    Range,
    RangeProblem,
>)
{
    Err(RangeProblem::Missing)
}

impl Sweep {
    /// A sweep that has met no event yet.
    pub fn begin(range: Range) -> (sweep: Sweep)
    {
        Sweep { range, left: Some(0), old: 0 }
    }

    /// Says what becomes of the next event. The events come from the newest to
    /// the oldest, each once.
    pub fn look(&mut self, fact: Fact) -> (look: Look)
    {
        Look::Skip
    }

    /// Whether the sweep has read enough.
    pub fn over(&self) -> (over: bool)
    {
        false
    }
}

impl DeletePermit {
    /// The place in the list of the message to delete.
    pub fn at(&self) -> (at: usize)
    {
        self.at
    }
}

/// Decides whether the message at the place `at` of the list is deleted, right
/// before its request.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "each flag is one fact of the message, one right in the room or one answer"
)]
pub fn delete_step(
    at: usize,
    own: bool,
    deletable: bool,
    may_redact_own: bool,
    may_redact_others: bool,
    agreed: bool,
    yes: bool,
) -> (step: DeleteStep)
{
    DeleteStep::Refuse(DeleteRefusal::Gone)
}

} // verus!
