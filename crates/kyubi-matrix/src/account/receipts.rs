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
//!   `privacy.activity.read_receipts` resolves for the room, and where that is
//!   `none` it is kept on this computer instead (`super::own_reads`, D522);
//! - a typing notice goes to the permit's room, through
//!   `Room::typing_notice`, only while `privacy.activity.typing_notices` resolves to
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
//!
//! No command of the account waits for the server's answer to one of these
//! (D1110, B1260): the actor runs what [`Receipts::command`] gives it on a
//! task of its own. The read receipts of one timeline still go out one after
//! another, and so do the typing notices of the account, in the order they
//! were asked for (`Lane`). One that something newer was asked for after,
//! before its turn came, is left out: a newer read receipt covers it, and a
//! typing notice says what is so now.

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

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
use tokio::sync::{OwnedMutexGuard, watch};

use super::own_reads::{self, KeptNews};
use super::read_only;
use super::room_settings::{self, LookupFor, RoomSettingsLookups};
use super::rows::RoomKey;
use super::threads::ThreadKey;
use super::unread::{SentReceipt, SentReceipts, would_send};
use crate::fault::{self, Cause};
use crate::log_events;
use crate::storage::AcctId;

/// The setting that allows typing notices.
const TYPING_SEND: &str = "privacy.activity.typing_notices";
/// How long a typing notice may take. The SDK repeats one for up to 15
/// minutes while a server fails, and one that comes that late is wrong.
const TYPING_WAITS: Duration = Duration::from_secs(10);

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
    /// The typing notice was not answered in time.
    #[error("the typing notice was not answered in time")]
    TypingLate,
}

impl ReceiptError {
    /// The reason as a written-out word, for the log outline.
    fn reason(&self) -> &'static str {
        match self {
            Self::NotOwnAccount => "not_own_account",
            Self::NotOpen => "not_open",
            Self::Receipt(_) => "receipt",
            Self::Typing(_) => "typing",
            Self::TypingLate => "typing_late",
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
    /// `privacy.activity.read_receipts` lets no read receipt go out, so how far the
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

/// The timeline a read receipt is for: a room's main one, or a thread's.
type ReadOf = (RoomKey, Option<ThreadKey>);

/// Requests that go out one after another, in the order they were asked for.
/// `T` is what they share.
struct Lane<T> {
    turn: Arc<tokio::sync::Mutex<T>>,
    asked: Arc<AtomicU64>,
}

impl<T> Clone for Lane<T> {
    fn clone(&self) -> Self {
        Self {
            turn: Arc::clone(&self.turn),
            asked: Arc::clone(&self.asked),
        }
    }
}

impl<T: Default> Default for Lane<T> {
    fn default() -> Self {
        Self {
            turn: Arc::default(),
            asked: Arc::default(),
        }
    }
}

impl<T: Send + 'static> Lane<T> {
    /// A place at the end of the lane.
    fn queue(&self) -> Place<T> {
        let number = self.asked.fetch_add(1, Ordering::SeqCst) + 1;
        // The mutex is fair, and a lock has its place from its first poll
        // on. That is here, not in the task, whose start has no order. The
        // task's own poll sets the waker.
        let mut lock: Lock<T> = Box::pin(tokio::task::unconstrained(
            Arc::clone(&self.turn).lock_owned(),
        ));
        let turn = match lock.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(turn) => Turn::Here(turn),
            Poll::Pending => Turn::Awaited(lock),
        };
        Place {
            lane: self.clone(),
            number,
            turn,
        }
    }
}

type Lock<T> = Pin<Box<dyn Future<Output = OwnedMutexGuard<T>> + Send>>;

enum Turn<T> {
    Here(OwnedMutexGuard<T>),
    Awaited(Lock<T>),
}

/// A place in a [`Lane`].
struct Place<T> {
    lane: Lane<T>,
    number: u64,
    turn: Turn<T>,
}

impl<T> Place<T> {
    /// Waits for the turn, and says whether this is still the newest.
    async fn come(self) -> (OwnedMutexGuard<T>, bool) {
        let turn = match self.turn {
            Turn::Here(turn) => turn,
            Turn::Awaited(lock) => lock.await,
        };
        let newest = self.lane.asked.load(Ordering::SeqCst) == self.number;
        (turn, newest)
    }
}

/// The account's automatic receipts: the route its settings are read
/// through, and the room whose typing notice it turned on. A clone is the
/// same receipts. Public so tests can drive it against a mock server
/// without a running actor.
#[derive(Clone)]
pub struct Receipts {
    /// The account's own `acct-id`, as the core takes it: what a permit is
    /// compared with, never what the permit says (SA-16).
    acct: CoreAcct,
    /// The account's `acct-id` and its room-scope settings route; `None`
    /// reads nothing, so both settings take their safe end.
    settings: Option<(String, RoomSettingsLookups)>,
    /// The commands about typing notices, and the room whose notice is on,
    /// with its key.
    typing: Lane<Option<(RoomKey, Room)>>,
    /// The number of the newest end of a typing notice among them, which
    /// ends the wait for one that is being turned on.
    ended: Arc<watch::Sender<u64>>,
    /// The read receipts of each timeline.
    reading: Arc<Mutex<HashMap<ReadOf, Lane<()>>>>,
    /// The receipt sent last for each room's main timeline, for where the
    /// account stopped reading (`super::unread`).
    sent: SentReceipts,
    /// Whether the client has threads apart from their rooms' timelines.
    threaded: bool,
    /// What a receipt that is kept here is told with.
    news: Option<KeptNews>,
    client: Client,
}

/// What a command came to, before anything is asked of the server.
enum Work {
    /// Nothing is sent.
    Refused(&'static str, ReceiptError),
    /// A read receipt on the timeline.
    Read(Box<Reading>),
    /// A typing notice.
    Type(OwnReceipt, Arc<Timeline>, Place<Option<(RoomKey, Room)>>),
    /// The end of one.
    StopTyping(TypingStop, Place<Option<(RoomKey, Room)>>),
}

/// A read receipt that waits for its turn.
struct Reading {
    permit: OwnReceipt,
    on: Receiving,
    /// The timeline's newest event when it was asked for: the user has seen
    /// nothing after it.
    event: Option<OwnedEventId>,
    /// What is noted for a room's main timeline while it is on its way.
    ahead: Option<SentReceipt>,
    place: Place<()>,
}

impl Receipts {
    /// The receipts of the account `acct`, whose client is `client`, with
    /// its room-scope settings route.
    #[must_use]
    pub fn new(client: Client, acct: AcctId, lookups: Option<RoomSettingsLookups>) -> Self {
        Self {
            acct: CoreAcct::new(acct.as_u128()),
            settings: lookups.map(|l| (acct.to_string(), l)),
            typing: Lane::default(),
            ended: Arc::new(watch::Sender::new(0)),
            reading: Arc::default(),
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

    /// Takes one command, and gives what carries it out. `main` gives a
    /// room's open live timeline and `thread` a thread's open timeline, each
    /// with what its receipts are for.
    /// Taking it asks the server nothing: a read receipt gets its event and
    /// is noted as on its way, and each command gets its place.
    ///
    /// # Errors
    ///
    /// The future it gives fails with [`ReceiptError::NotOwnAccount`] for a
    /// permit or an end that names another account, with
    /// [`ReceiptError::NotOpen`] for a permit whose timeline is not open, and
    /// with the request's error when one fails.
    pub async fn command(
        &self,
        command: ReceiptCommand,
        main: &(dyn Fn(RoomKey) -> Option<Receiving> + Sync),
        thread: &(dyn Fn(RoomKey, ThreadKey) -> Option<Receiving> + Sync),
    ) -> impl Future<Output = Result<Done, ReceiptError>> + Send + use<> {
        let work = self.work(command, main, thread).await;
        self.clone().carry_out(work)
    }

    /// What `command` comes to.
    async fn work(
        &self,
        command: ReceiptCommand,
        main: &(dyn Fn(RoomKey) -> Option<Receiving> + Sync),
        thread: &(dyn Fn(RoomKey, ThreadKey) -> Option<Receiving> + Sync),
    ) -> Work {
        let permit = match command {
            ReceiptCommand::StopTyping(stop) => {
                let place = self.typing.queue();
                self.ended.send_replace(place.number);
                return Work::StopTyping(stop, place);
            }
            ReceiptCommand::Permitted(permit) => permit,
        };
        // Asked before anything else is done with the permit: one that names
        // another account sends nothing (SA-16).
        let Some(own) = receipt_check(permit, self.acct) else {
            return Work::Refused("not_own", ReceiptError::NotOwnAccount);
        };
        match (own.kind(), named(&own, main, thread)) {
            (ReceiptKind::Read, None) => Work::Refused("read", ReceiptError::NotOpen),
            (ReceiptKind::Typing, None) => Work::Refused("typing", ReceiptError::NotOpen),
            (ReceiptKind::Read, Some(on)) => Work::Read(Box::new(self.reading(own, on).await)),
            (ReceiptKind::Typing, Some(on)) => Work::Type(own, on.timeline, self.typing.queue()),
        }
    }

    /// The read receipt `permit` allows on `timeline`, noted as on its way.
    async fn reading(&self, permit: OwnReceipt, on: Receiving) -> Reading {
        let room = RoomKey(permit.room());
        let thread = permit.thread().map(ThreadKey);
        let (event, ahead) = if thread.is_none() {
            let ahead = would_send(&on.timeline).await;
            self.sent.goes_out(room, ahead.clone());
            (ahead.as_ref().map(|ahead| ahead.event.clone()), ahead)
        } else {
            (on.timeline.latest_event_id().await, None)
        };
        let mut lanes = self.reading.lock().unwrap_or_else(PoisonError::into_inner);
        let place = lanes.entry((room, thread)).or_default().queue();
        Reading {
            permit,
            on,
            event,
            ahead,
            place,
        }
    }

    /// Carries `work` out, and logs what came of it.
    async fn carry_out(self, work: Work) -> Result<Done, ReceiptError> {
        let mut on_thread = false;
        let (kind, result) = match work {
            Work::Refused(kind, why) => (kind, Err(why)),
            Work::StopTyping(stop, place) => ("typing_stop", self.end_typing(stop, place).await),
            Work::Read(reading) => {
                on_thread = reading.permit.thread().is_some();
                ("read", self.read(*reading).await)
            }
            Work::Type(own, timeline, place) => {
                on_thread = own.thread().is_some();
                ("typing", self.type_in(own, &timeline, place).await)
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

    /// Sends a read receipt once its turn comes, unless a newer one for the
    /// same timeline was asked for. Its permit is spent here.
    async fn read(&self, reading: Reading) -> Result<Done, ReceiptError> {
        let Reading {
            permit,
            on,
            event,
            ahead,
            place,
        } = reading;
        let (_turn, newest) = place.come().await;
        // Where it goes is asked now: the setting may have changed.
        let target = LookupFor::of(permit.thread().as_ref());
        let settings = self.settings.as_ref();
        let goes = own_reads::goes(&self.client, settings, on.timeline.room(), target).await;
        let done = match own_reads::sent_as(goes) {
            None if newest => self.keep(&on, event).await,
            None => Ok(Done::Kept { news: false }),
            Some(receipt) => {
                let sent = match event {
                    _ if !newest => Ok(false),
                    // What came while it waited was not read.
                    Some(event) if on.timeline.latest_event_id().await.as_ref() != Some(&event) => {
                        on.timeline.send_single_receipt(receipt, event).await
                    }
                    _ => on.timeline.mark_as_read(receipt).await,
                };
                let public = goes == ReceiptGoes::Public;
                sent.map(|sent| Done::Read { sent, public })
            }
        };
        if let Some(ahead) = ahead {
            let taken = matches!(done, Ok(Done::Read { sent: true, .. }));
            self.sent.ended(RoomKey(permit.room()), ahead, taken);
        }
        done.map_err(|e| ReceiptError::Receipt(Box::new(e)))
    }

    /// Keeps on this computer that the account has read the timeline `on` up
    /// to `event`, which a receipt would name.
    async fn keep(
        &self,
        on: &Receiving,
        event: Option<OwnedEventId>,
    ) -> Result<Done, matrix_sdk::Error> {
        let Some(event) = event else {
            return Ok(Done::Kept { news: false });
        };
        let (room, told) = (on.timeline.room(), self.news.as_ref());
        let news = own_reads::keep(room, self.threaded, &on.thread, &event, told).await?;
        Ok(Done::Kept { news })
    }

    /// Turns on the typing notice `permit` allows in its room, ending one
    /// that is on in another room first, when `privacy.activity.typing_notices` is
    /// `true` there. Nothing where another command about typing notices came
    /// before the turn of this one, and an end that comes later stops it.
    async fn type_in(
        &self,
        permit: OwnReceipt,
        timeline: &Timeline,
        place: Place<Option<(RoomKey, Room)>>,
    ) -> Result<Done, ReceiptError> {
        let number = place.number;
        let (mut typing, newest) = place.come().await;
        if !newest {
            return Ok(Done::TypingOff { ended: false });
        }
        let room = timeline.room().clone();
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
        let on = typing.as_ref().map(|(key, _)| key.0);
        let step = typing_step(on, &permit, read);
        let ended = step.stop && stop_typing(&mut typing).await?;
        if !step.start {
            return Ok(Done::TypingOff { ended });
        }
        let mut ends = self.ended.subscribe();
        let started = tokio::select! {
            biased;
            // The sender lives as long as `self`. A request that was cut off
            // may have arrived, so the notice counts as on for the end.
            _ = ends.wait_for(|end| *end > number) => {
                *typing = Some((RoomKey(permit.room()), room));
                return Ok(Done::TypingOff { ended });
            }
            started = notice(&room, true) => started,
        };
        // One that was not answered may be on, and is ended like any other.
        if matches!(started, Ok(()) | Err(ReceiptError::TypingLate)) {
            *typing = Some((RoomKey(permit.room()), room));
        }
        started.map(|()| Done::Typing)
    }

    /// Ends the typing notice that is on when the core says so: `stop`
    /// names this account and one is on (SA-17).
    async fn end_typing(
        &self,
        stop: TypingStop,
        place: Place<Option<(RoomKey, Room)>>,
    ) -> Result<Done, ReceiptError> {
        let (mut typing, _) = place.come().await;
        let on = typing.as_ref().map(|(key, _)| key.0);
        match typing_end(on, stop, self.acct) {
            TypingEnd::End => {
                let ended = stop_typing(&mut typing).await?;
                Ok(Done::Stopped { ended })
            }
            TypingEnd::NoneOn => Ok(Done::Stopped { ended: false }),
            TypingEnd::NotOwnAccount => Err(ReceiptError::NotOwnAccount),
        }
    }

    /// What reading a boolean room-scope setting gave for `room`, or for a
    /// thread of it, where a `[thread]` block holds: `target` says which of
    /// them the permit names.
    async fn privacy(&self, target: LookupFor, room: &Room, key: &str) -> PrivacyRead {
        room_settings::privacy(&self.client, self.settings.as_ref(), room, target, key).await
    }
}

/// Ends the typing notice that is on, and says whether one was.
async fn stop_typing(typing: &mut Option<(RoomKey, Room)>) -> Result<bool, ReceiptError> {
    let Some((_, room)) = typing.take() else {
        return Ok(false);
    };
    notice(&room, false).await?;
    Ok(true)
}

/// Turns the typing notice of `room` on or off, within [`TYPING_WAITS`].
async fn notice(room: &Room, on: bool) -> Result<(), ReceiptError> {
    tokio::time::timeout(TYPING_WAITS, room.typing_notice(on))
        .await
        .map_err(|_elapsed| ReceiptError::TypingLate)?
        .map_err(|e| ReceiptError::Typing(Box::new(e)))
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
