// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Automatic read receipts and typing notices, under the core's
//! `ReceiptPermit` ([D11, D61](../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Focus rules](../../../docs/ui-and-keyboard.md#focus-rules)).
//!
//! `kyubi-ui` asks `kyubi_core::send::receipt_permit` with the focused
//! panel's facts and sends the permit to the actor of the account the
//! permit names. The functions here take it by value and are the only
//! callers of the SDK's receipt and typing calls for automatic sending:
//!
//! - a read receipt goes to the timeline the permit names, the room's main
//!   timeline when `permit.thread()` is `None` and that thread's open
//!   timeline otherwise, through `Timeline::mark_as_read`, so the receipt's
//!   thread follows the timeline's focus (matrix-sdk-ui 0.20.0
//!   `TimelineFocusKind::receipt_thread`: `main` for a live timeline that
//!   hides thread replies, unthreaded for one that shows them, the thread's
//!   root for a thread timeline). It is public or private as
//!   `privacy.receipts.send` resolves for the room, and where that is
//!   `none` it is kept on this computer instead (`super::own_reads`, D522);
//! - a typing notice goes to the permit's room, through
//!   `Room::typing_notice`, only while `privacy.typing.send` resolves to
//!   `true` for it;
//! - [`ReceiptCommand::StopTyping`] carries no permit: it names no room and
//!   only ends the notice this account started under one.
//!
//! A permit whose room or thread has no open timeline in this account sends
//! nothing and answers [`ReceiptError::NotOpen`]. Both settings are read
//! through the room-scope lookups of D54, and what the read gave goes to the
//! core as it is: `kyubi_core::send::receipt_goes` says who learns of the
//! receipt (SA-9), and `typing_step` which typing notice is ended and
//! whether one is turned on (SA-10). A setting that cannot be read sends
//! neither. In a read-only room no receipt is public and there is no typing
//! notice, whatever the settings say (`super::read_only`, WA-2). This file
//! decides nothing (D15).

use std::sync::Arc;

use kyubi_core::key_pool::AcctId as CoreAcct;
use kyubi_core::send::{
    OwnReceipt, PrivacyRead, ReceiptGoes, ReceiptKind, ReceiptPermit, TypingEnd, TypingStop,
    receipt_check, typing_end, typing_step,
};
use kyubi_core::wrong_account::{Act, ActAnswer};
use matrix_sdk::ruma::OwnedEventId;
use matrix_sdk::ruma::events::receipt::ReceiptThread;
use matrix_sdk::{Client, Room};
use matrix_sdk_ui::timeline::Timeline;

use super::own_reads::{self, KeptNews};
use super::read_only;
use super::room_settings::{self, LookupFor, RoomSettingsLookups};
use super::rows::RoomKey;
use super::threads::ThreadKey;
use super::unread::{SentReceipts, would_send};
use crate::fault::{self, Cause};
use crate::log_events;
use crate::storage::AcctId;

/// The setting that allows typing notices.
const TYPING_SEND: &str = "privacy.typing.send";

/// An automatic receipt command from the UI.
#[derive(Debug)]
pub enum ReceiptCommand {
    /// Send the read receipt or typing notice the permit allows.
    Permitted(ReceiptPermit),
    /// End the typing notice the account it names started, if one is on.
    StopTyping(TypingStop),
}

/// Why an automatic receipt or notice was not sent.
#[derive(Debug, thiserror::Error)]
pub enum ReceiptError {
    /// The permit, or the end of a typing notice, names another account
    /// than this actor's own. Nothing was sent or ended.
    #[error("the receipt was meant for another account")]
    NotOwnAccount,
    /// The permit's room, or its thread, has no open timeline here.
    #[error("the permit's timeline is not open in this account")]
    NotOpen,
    /// The read receipt's request failed, or it could not be kept.
    #[error("the read receipt could not be sent")]
    Receipt(#[source] Box<matrix_sdk::Error>),
    /// The typing notice's request failed.
    #[error("the typing notice could not be sent")]
    Typing(#[source] Box<matrix_sdk::Error>),
}

impl ReceiptError {
    /// The reason as a written-out word, for the log outline.
    fn reason(&self) -> &'static str {
        match self {
            Self::NotOwnAccount => "not_own_account",
            Self::NotOpen => "not_open",
            Self::Receipt(_) => "receipt",
            Self::Typing(_) => "typing",
        }
    }
}

/// What a command did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done {
    /// A read receipt was asked of the timeline; `sent` says whether the
    /// SDK sent one (it sends none that would not move the receipt on).
    Read {
        /// Whether a request went out.
        sent: bool,
        /// Whether it was public.
        public: bool,
    },
    /// `privacy.receipts.send` lets no read receipt go out, so how far the
    /// account has read is kept on this computer (D522).
    Kept {
        /// Whether that was not known here yet.
        news: bool,
    },
    /// A typing notice was turned on.
    Typing,
    /// Typing notices are off for the room, so none was turned on.
    TypingOff {
        /// Whether a notice this account had on was ended, by a request.
        ended: bool,
    },
    /// No typing notice is on any more.
    Stopped {
        /// Whether one was on and was ended, by a request.
        ended: bool,
    },
}

impl Done {
    /// Whether a request went out. The log says "sent" of nothing else.
    #[must_use]
    pub const fn sent(self) -> bool {
        match self {
            Self::Read { sent, .. } => sent,
            Self::Typing => true,
            Self::Kept { .. } => false,
            Self::TypingOff { ended } | Self::Stopped { ended } => ended,
        }
    }
}

/// An open timeline, as a receipt is sent on it.
#[derive(Clone)]
pub struct Receiving {
    /// The timeline.
    pub timeline: Arc<Timeline>,
    /// What its receipts are for, as the SDK takes it from the timeline's
    /// focus.
    pub thread: ReceiptThread,
}

/// The receipts of the thread with root `root`.
pub(super) const fn of_thread(root: OwnedEventId) -> ReceiptThread {
    ReceiptThread::Thread(root)
}

/// The account's automatic receipts: the route its settings are read
/// through, and the room whose typing notice it turned on. Public so tests
/// can drive it against a mock server without a running actor.
pub struct Receipts {
    /// The account's own `acct-id`, as the core takes it: what a permit is
    /// compared with, never what the permit says (SA-16).
    acct: CoreAcct,
    /// The account's `acct-id` and its room-scope settings route; `None`
    /// reads nothing, so both settings take their safe end.
    settings: Option<(String, RoomSettingsLookups)>,
    /// The room whose typing notice is on, with its key.
    typing: Option<(RoomKey, Room)>,
    /// The receipt sent last for each room's main timeline, for where the
    /// account stopped reading (`super::unread`).
    sent: SentReceipts,
    /// Whether the client has threads apart from their rooms' timelines.
    threaded: bool,
    /// What a receipt that is kept here is told with.
    news: Option<KeptNews>,
    client: Client,
}

impl Receipts {
    /// The receipts of the account `acct`, whose client is `client`, with
    /// its room-scope settings route.
    #[must_use]
    pub fn new(client: Client, acct: AcctId, lookups: Option<RoomSettingsLookups>) -> Self {
        Self {
            acct: CoreAcct::new(acct.as_u128()),
            settings: lookups.map(|l| (acct.to_string(), l)),
            typing: None,
            sent: SentReceipts::default(),
            threaded: false,
            news: None,
            client,
        }
    }

    /// Tells `news` of what is read without a receipt. `threaded` is whether
    /// the client has threads apart from their rooms' timelines.
    #[must_use]
    pub fn with_kept(mut self, threaded: bool, news: Option<KeptNews>) -> Self {
        self.threaded = threaded;
        self.news = news;
        self
    }

    /// The receipts that are out, to share with what else sends some.
    #[must_use]
    pub fn sent(&self) -> SentReceipts {
        self.sent.clone()
    }

    /// Carries out one command. `main` gives a room's open live timeline
    /// and `thread` a thread's open timeline, each with what its receipts
    /// are for.
    ///
    /// # Errors
    ///
    /// [`ReceiptError::NotOwnAccount`] for a permit or an end that names
    /// another account, [`ReceiptError::NotOpen`] for a permit whose
    /// timeline is not open,
    /// and the request's error when one fails.
    pub async fn command(
        &mut self,
        command: ReceiptCommand,
        main: impl Fn(RoomKey) -> Option<Receiving> + Sync,
        thread: impl Fn(RoomKey, ThreadKey) -> Option<Receiving> + Sync,
    ) -> Result<Done, ReceiptError> {
        let mut on_thread = false;
        let (kind, result) = match command {
            ReceiptCommand::StopTyping(stop) => ("typing_stop", self.end_typing(stop).await),
            ReceiptCommand::Permitted(permit) => {
                // Asked before anything else is done with the permit: one
                // that names another account sends nothing (SA-16).
                match receipt_check(permit, self.acct) {
                    None => ("not_own", Err(ReceiptError::NotOwnAccount)),
                    Some(own) => {
                        on_thread = own.thread().is_some();
                        match own.kind() {
                            ReceiptKind::Read => ("read", self.read(own, &main, &thread).await),
                            ReceiptKind::Typing => {
                                ("typing", self.type_in(own, &main, &thread).await)
                            }
                        }
                    }
                }
            }
        };
        match &result {
            // `own_reads::keep` said so.
            Ok(Done::Kept { news: true }) => {}
            Ok(done) => {
                let (kind, thread, public) = match *done {
                    Done::Read { public, .. } => (kind, on_thread, public),
                    // The request ended a notice, whatever was asked.
                    Done::TypingOff { ended: true } => ("typing_stop", false, false),
                    _ => (kind, false, false),
                };
                if done.sent() {
                    tracing::debug!(name: log_events::ACCOUNT_RECEIPT_SENT, kind, thread, public);
                } else {
                    tracing::debug!(name: log_events::ACCOUNT_RECEIPT_NOT_NEEDED, kind, thread);
                }
            }
            Err(e) => {
                let Cause { why, status, code } = fault::cause(e);
                tracing::warn!(
                    name: log_events::ACCOUNT_RECEIPT_FAILED,
                    kind,
                    reason = e.reason(),
                    why,
                    status,
                    code
                );
            }
        }
        result
    }

    /// Sends the read receipt `permit` allows on the timeline it names.
    /// The permit is taken by value: it is spent here.
    async fn read(
        &mut self,
        permit: OwnReceipt,
        main: &(dyn Fn(RoomKey) -> Option<Receiving> + Sync),
        thread: &(dyn Fn(RoomKey, ThreadKey) -> Option<Receiving> + Sync),
    ) -> Result<Done, ReceiptError> {
        let on = named(&permit, main, thread).ok_or(ReceiptError::NotOpen)?;
        let timeline = on.timeline;
        let target = LookupFor::of(permit.thread().as_ref());
        let settings = self.settings.as_ref();
        let goes = own_reads::goes(&self.client, settings, timeline.room(), target).await;
        let Some(receipt) = own_reads::sent_as(goes) else {
            return self.keep(&timeline, &on.thread).await;
        };
        // Read before the request, which other events may arrive during.
        let ahead = match permit.thread() {
            None => would_send(&timeline).await,
            Some(_) => None,
        };
        let sent = timeline
            .mark_as_read(receipt)
            .await
            .map_err(|e| ReceiptError::Receipt(Box::new(e)))?;
        if sent && let Some(ahead) = ahead {
            self.sent.went_out(RoomKey(permit.room()), ahead);
        }
        let public = goes == ReceiptGoes::Public;
        Ok(Done::Read { sent, public })
    }

    /// Keeps on this computer that the account has read `timeline` up to its
    /// newest event, which a receipt would name.
    async fn keep(
        &self,
        timeline: &Timeline,
        thread: &ReceiptThread,
    ) -> Result<Done, ReceiptError> {
        let Some(event) = timeline.latest_event_id().await else {
            return Ok(Done::Kept { news: false });
        };
        let room = timeline.room();
        let news = own_reads::keep(room, self.threaded, thread, &event, self.news.as_ref())
            .await
            .map_err(|e| ReceiptError::Receipt(Box::new(e)))?;
        Ok(Done::Kept { news })
    }

    /// Turns on the typing notice `permit` allows in its room, ending one
    /// that is on in another room first, when `privacy.typing.send` is
    /// `true` there.
    async fn type_in(
        &mut self,
        permit: OwnReceipt,
        main: &(dyn Fn(RoomKey) -> Option<Receiving> + Sync),
        thread: &(dyn Fn(RoomKey, ThreadKey) -> Option<Receiving> + Sync),
    ) -> Result<Done, ReceiptError> {
        let on = named(&permit, main, thread).ok_or(ReceiptError::NotOpen)?;
        let room = on.timeline.room().clone();
        let target = LookupFor::of(permit.thread().as_ref());
        // A notice withheld in a read-only room (WA-2) is one its setting
        // turns off: one that is on is still ended.
        let settings = self.settings.as_ref();
        let answer = read_only::in_room(&self.client, settings, Act::Typing, &room, target).await;
        let read = match answer {
            ActAnswer::Allowed => self.privacy(target, &room, TYPING_SEND).await,
            _ => PrivacyRead::Value(false),
        };
        // Which notice is ended, and whether one is turned on, is the
        // core's (SA-10).
        let on = self.typing.as_ref().map(|(key, _)| key.0);
        let step = typing_step(on, &permit, read);
        let ended = step.stop && self.stop_typing().await?;
        if !step.start {
            return Ok(Done::TypingOff { ended });
        }
        room.typing_notice(true)
            .await
            .map_err(|e| ReceiptError::Typing(Box::new(e)))?;
        self.typing = Some((RoomKey(permit.room()), room));
        Ok(Done::Typing)
    }

    /// Ends the typing notice that is on when the core says so: `stop`
    /// names this account and one is on (SA-17).
    async fn end_typing(&mut self, stop: TypingStop) -> Result<Done, ReceiptError> {
        let on = self.typing.as_ref().map(|(key, _)| key.0);
        match typing_end(on, stop, self.acct) {
            TypingEnd::End => {
                let ended = self.stop_typing().await?;
                Ok(Done::Stopped { ended })
            }
            TypingEnd::NoneOn => Ok(Done::Stopped { ended: false }),
            TypingEnd::NotOwnAccount => Err(ReceiptError::NotOwnAccount),
        }
    }

    /// Ends the typing notice that is on, and says whether one was.
    async fn stop_typing(&mut self) -> Result<bool, ReceiptError> {
        let Some((_, room)) = self.typing.take() else {
            return Ok(false);
        };
        room.typing_notice(false)
            .await
            .map_err(|e| ReceiptError::Typing(Box::new(e)))?;
        Ok(true)
    }

    /// What reading a boolean room-scope setting gave for `room`, or for a
    /// thread of it, where a `[thread]` block holds: `target` says which of
    /// them the permit names.
    async fn privacy(&self, target: LookupFor, room: &Room, key: &str) -> PrivacyRead {
        room_settings::privacy(&self.client, self.settings.as_ref(), room, target, key).await
    }
}

/// The open timeline a permit names: the room's main timeline, or the
/// thread's.
fn named(
    permit: &OwnReceipt,
    main: &(dyn Fn(RoomKey) -> Option<Receiving> + Sync),
    thread: &(dyn Fn(RoomKey, ThreadKey) -> Option<Receiving> + Sync),
) -> Option<Receiving> {
    let room = RoomKey(permit.room());
    match permit.thread() {
        None => main(room),
        Some(t) => thread(room, ThreadKey(t)),
    }
}
