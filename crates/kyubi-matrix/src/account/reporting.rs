// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reports in the account actor: reporting a room (MSC4151, spec v1.13),
//! a user (MSC4260, v1.14) or an event (`/report/{eventId}`, every spec
//! version; MSC4277 aligned the three in v1.18)
//! ([features-and-mscs.md, Reporting](../../../docs/features-and-mscs.md#reporting)).
//!
//! The UI sends a [`ReportCommand`] inside `Command::Report`, naming the
//! room by its [`RoomKey`] and an event or its sender by the row's
//! [`RowKey`]; the room ID, the event ID and the sender's user ID never
//! leave the actor. Every report goes to the account's own homeserver,
//! through the account's own client, and nowhere else.
//!
//! The reason is text the user typed, which leaves the machine for the
//! homeserver's administrators: it is never logged, never put in an error,
//! and [`ReportCommand`]'s `Debug` leaves it out (D16; privacy-and-security.md,
//! the egress inventory).
//!
//! Which path a request takes is ruma's choice from the server's
//! advertised versions, which the SDK caches: the stable path where the
//! server advertises the version the endpoint is in, else the unstable
//! path MSC4151 and MSC4260 name, which no `unstable_features` flag
//! announces (their "Unstable prefix" sections). A server that has
//! neither answers `M_UNRECOGNIZED`, which comes back as
//! [`ReportError::NotSupported`].

use std::sync::Arc;

use kyubi_core::key_pool::{Provenance, RowAction, needs_confirmation};
use matrix_sdk::Client;
use matrix_sdk::ruma::api::client::reporting::report_user;
use matrix_sdk::ruma::api::error::ErrorKind;
use matrix_sdk_ui::timeline::Timeline;
use tokio::sync::oneshot;

use super::rows::{Keys, RoomKey, RowKey, UserKey};
use crate::fault::{self, Cause};
use crate::key_pool::Seat;
use crate::log_events;

/// What a report names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subject {
    /// The room (`POST /rooms/{roomId}/report`).
    Room,
    /// One event of it, by its row (`POST /rooms/{roomId}/report/{eventId}`).
    Event(RowKey),
    /// The sender of a row's event (`POST /users/{userId}/report`).
    Sender(RowKey),
    /// A member of the room, as the members view names them by the
    /// actor's interned key (`POST /users/{userId}/report`).
    Member(UserKey),
}

impl Subject {
    /// The written-out kind, for logs and snapshots.
    pub fn name(self) -> &'static str {
        match self {
            Self::Room => "room",
            Self::Event(_) => "event",
            Self::Sender(_) | Self::Member(_) => "user",
        }
    }
}

/// A report to send.
pub struct ReportCommand {
    /// The room it is about, or the room of the row it is about; for an
    /// event or a sender, the room's live timeline must be open.
    pub room: RoomKey,
    /// What it reports.
    pub subject: Subject,
    /// The reason the user typed; may be empty.
    pub reason: String,
    /// Whether the user confirmed reporting a row the key pool decrypted,
    /// or its sender by it (D56). A report that needs the confirmation is
    /// refused without it: the core's `needs_confirmation` (KS-24).
    pub confirmed: bool,
    /// Answered when the homeserver took the report, or refused it.
    pub done: oneshot::Sender<ReportOutcome>,
}

impl std::fmt::Debug for ReportCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReportCommand")
            .field("room", &self.room)
            .field("subject", &self.subject)
            .field("reason_chars", &self.reason.chars().count())
            .field("confirmed", &self.confirmed)
            .finish_non_exhaustive()
    }
}

/// Why a report was not taken. The messages name no identifier and hold
/// none of the reason.
#[derive(Debug, thiserror::Error)]
pub enum ReportError {
    /// The room is not known to the account, or its timeline is not open.
    #[error("the room's timeline is not open")]
    NotOpen,
    /// The row is not in the timeline, or is not an event.
    #[error("the row is not in the timeline")]
    NoSuchRow,
    /// The row is a local echo that has no event ID yet.
    #[error("the message is not sent yet")]
    NotSent,
    /// The row was decrypted with another account's keys (D46), and the
    /// user has not confirmed the report: reporting such a row asks first
    /// (D56; the core's `needs_confirmation`, KS-24).
    #[error("that row was decrypted with another account's keys; confirm first")]
    NeedsConfirmation,
    /// The homeserver does not take this kind of report: it answered
    /// `M_UNRECOGNIZED`.
    #[error("the homeserver does not take this kind of report")]
    NotSupported,
    /// The homeserver says the subject does not exist.
    #[error("the homeserver does not know what was reported")]
    NotFound,
    /// The member's key names no user the account's actor knows.
    #[error("the account knows no such member")]
    NoSuchMember,
    /// The homeserver refused, or the request failed.
    #[error("the report could not be sent")]
    Request(#[source] Box<matrix_sdk::Error>),
}

impl ReportError {
    /// The written-out reason, for logs and snapshots.
    pub fn name(&self) -> &'static str {
        match self {
            Self::NotOpen => "not_open",
            Self::NoSuchRow => "no_such_row",
            Self::NotSent => "not_sent",
            Self::NeedsConfirmation => "needs_confirmation",
            Self::NotSupported => "not_supported",
            Self::NotFound => "not_found",
            Self::NoSuchMember => "no_such_member",
            Self::Request(_) => "request",
        }
    }

    /// Converts a request's error: the server's error code, where it gave
    /// one that says the kind is unknown or the subject is.
    fn from_sdk(error: matrix_sdk::Error) -> Self {
        match error.client_api_error_kind() {
            Some(ErrorKind::Unrecognized) => Self::NotSupported,
            Some(ErrorKind::NotFound) => Self::NotFound,
            _ => Self::Request(Box::new(error)),
        }
    }
}

/// What a report answers.
pub type ReportOutcome = Result<(), ReportError>;

/// A channel for a report's answer.
pub fn report_reply() -> (
    oneshot::Sender<ReportOutcome>,
    oneshot::Receiver<ReportOutcome>,
) {
    oneshot::channel()
}

/// Sends a report through the account's client, for an account outside a
/// key pool, where every row is the account's own; as `send_in`
/// otherwise. Returns whether the server answered `M_UNRECOGNIZED`.
pub async fn send(
    client: &Client,
    keys: &Keys,
    command: ReportCommand,
    live: impl Fn(RoomKey) -> Option<(Arc<Timeline>, u64)>,
) -> bool {
    send_in(client, keys, command, live, None).await
}

/// Sends a report through the account's client. `live` gives a room's open
/// live timeline and the generation its row keys were made with; `seat` is
/// the account's seat in the key pool. Logs the outcome without what it
/// named, and answers it. Returns whether the server answered
/// `M_UNRECOGNIZED`.
pub(crate) async fn send_in(
    client: &Client,
    keys: &Keys,
    command: ReportCommand,
    live: impl Fn(RoomKey) -> Option<(Arc<Timeline>, u64)>,
    seat: Option<&Seat>,
) -> bool {
    let ReportCommand {
        room,
        subject,
        reason,
        confirmed,
        done,
    } = command;
    let what = Report {
        room,
        subject,
        reason,
        confirmed,
    };
    let result = report(client, keys, what, &live, seat).await;
    match &result {
        Ok(()) => tracing::info!(
            name: log_events::ACCOUNT_REPORT_SENT,
            subject = subject.name(),
        ),
        Err(e) => {
            let Cause { why, status, code } = fault::cause(e);
            tracing::warn!(
                name: log_events::ACCOUNT_REPORT_FAILED,
                subject = subject.name(),
                error = e.name(),
                why,
                status,
                code
            );
        }
    }
    let unsupported = matches!(result, Err(ReportError::NotSupported));
    let _answered = done.send(result);
    unsupported
}

/// What a report says, apart from where its answer goes.
struct Report {
    room: RoomKey,
    subject: Subject,
    reason: String,
    confirmed: bool,
}

async fn report(
    client: &Client,
    keys: &Keys,
    what: Report,
    live: &impl Fn(RoomKey) -> Option<(Arc<Timeline>, u64)>,
    seat: Option<&Seat>,
) -> ReportOutcome {
    let Report {
        room,
        subject,
        reason,
        confirmed,
    } = what;
    let sdk_room = keys
        .room_id(room)
        .and_then(|id| client.get_room(&id))
        .ok_or(ReportError::NotOpen)?;
    let row = match subject {
        Subject::Room => {
            return sdk_room
                .report_room(reason)
                .await
                .map(|_| ())
                .map_err(ReportError::from_sdk);
        }
        // A member: no row, so no key-pool question; the user ID comes
        // from the actor's interner and never left it.
        Subject::Member(user) => {
            let user_id = keys.user_id(user).ok_or(ReportError::NoSuchMember)?;
            let request = report_user::v3::Request::new(user_id, reason);
            return client
                .send(request)
                .await
                .map(|_| ())
                .map_err(|e| ReportError::from_sdk(e.into()));
        }
        Subject::Event(row) | Subject::Sender(row) => row,
    };

    let (timeline, generation) = live(room).ok_or(ReportError::NotOpen)?;
    let event = timeline
        .items()
        .await
        .iter()
        .find(|i| keys.row(room, generation, &i.unique_id().0) == row)
        .and_then(|i| i.as_event().cloned())
        .ok_or(ReportError::NoSuchRow)?;
    let event_id = event.event_id().ok_or(ReportError::NotSent)?.to_owned();
    // Whether a report by a row the key pool decrypted asks the user first
    // is the core's (KS-24, D56). Outside a key pool every row is the
    // account's own.
    let provenance = seat.map_or(Provenance::Own, |s| {
        s.provenance(&event_id, event.content().is_unable_to_decrypt())
    });
    if needs_confirmation(RowAction::Report, provenance) && !confirmed {
        return Err(ReportError::NeedsConfirmation);
    }
    if matches!(subject, Subject::Sender(_)) {
        let request = report_user::v3::Request::new(event.sender().to_owned(), reason);
        return client
            .send(request)
            .await
            .map(|_| ())
            .map_err(|e| ReportError::from_sdk(e.into()));
    }
    // An empty reason is sent as none: the field is optional here alone.
    let reason = (!reason.is_empty()).then_some(reason);
    sdk_room
        .report_content(event_id, reason)
        .await
        .map(|_| ())
        .map_err(ReportError::from_sdk)
}
