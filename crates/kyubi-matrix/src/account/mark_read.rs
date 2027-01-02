// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Marking rooms read without opening them
//! ([D431](../../../../docs/architecture.md#decision-records)).
//!
//! The user asks for it, from the inbox. A room gets one receipt without a
//! thread. Where the client has threads apart, as most do, it names the
//! newest event outside threads: the SDK looks for it among those alone, and
//! one for a thread's reply would leave the room's count as it was
//! (matrix-sdk 0.20.1, `event_cache/caches/read_receipts.rs`,
//! `RoomReadReceiptEventFilter`). By the specification it covers the threads
//! up to there. So each thread with a later reply gets a receipt of its own,
//! and so does each one the UI names, since the SDK counts a thread as read
//! by its own receipts alone. All are public or private as
//! `privacy.activity.read_receipts` resolves for the room, and for its threads
//! where the receipt is a thread's (SA-9), and never public in a read-only
//! room (WA-2), as an automatic receipt is (`super::receipts`). Where the
//! setting is `none`, nothing is sent and each is kept on this computer
//! instead (`super::own_reads`, D522). Where the room and its threads do not
//! go the same way, the room's receipt is for what is outside threads alone.
//!
//! What each receipt names is chosen as soon as the command is heard, from
//! the account's own store, so that a message which arrives while the
//! account waits for its turn stays unread. The answer says how far each
//! room was read, and nothing newer counts as read.
//!
//! The rooms go one after another, each receipt in the account's turn among
//! its bulk work and held to the user's pause and cancel (`super::steer`,
//! D681). A room whose receipt the homeserver refuses does not keep the next
//! from its own. One that gets no answer ends the run, since each room after
//! it would wait as long. Which rooms are marked, and when each account's turn comes, is the
//! caller's (`kyubi_core::inbox::to_mark`, `kyubi_core::timing`).

use std::time::Duration;

use kyubi_core::notify::SharedEvent;
use kyubi_core::send::ReceiptGoes;
use matrix_sdk::deserialized_responses::TimelineEvent;
use matrix_sdk::ruma::OwnedEventId;
use matrix_sdk::ruma::api::client::receipt::create_receipt::{self, v3::ReceiptType};
use matrix_sdk::ruma::events::receipt::ReceiptThread;
use matrix_sdk::{Client, Room};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};

use super::moderation::{Failure, Sent, Tries, failure, once};
use super::notify::{ProfileIds, ReadPart, event_time, not_after_now};
use super::own_reads::{self, KeptNews};
use super::room_settings::{LookupFor, RoomSettingsLookups};
use super::rows::{Keys, RoomKey};
use super::steer::{Stop, Way, stopper};
use super::unread::{SentReceipts, will_send};
use crate::fault::{Cause, Fault};
use crate::log_events;

/// How long it may take to say that a room is not marked unread any more,
/// with the SDK's own tries again.
const FLAG_WAITS: Duration = Duration::from_secs(60);

/// A room to mark read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadRoom {
    /// The room.
    pub room: RoomKey,
    /// The roots of its threads that hold something unread, as far as the UI
    /// knows.
    pub threads: Vec<SharedEvent>,
}

/// Mark rooms read, in this order.
#[derive(Debug)]
pub struct MarkRead {
    /// The rooms.
    pub rooms: Vec<ReadRoom>,
    /// Told when the account's turn to send has come; `None` sends at once.
    /// A sender that is dropped untold calls the run off.
    pub turn: Option<oneshot::Receiver<()>>,
    /// Pauses or ends the run, whose steps the rooms are, and has it take
    /// turns with the account's other bulk work. `None` is for a room alone,
    /// which goes at once, as an automatic receipt does.
    pub stop: Option<Stop>,
    /// Whether the rooms are read for this account only, whatever
    /// `notifications.messages.read_together` says for the others (D1249).
    pub alone: bool,
    /// Told of each room, in order.
    pub done: mpsc::UnboundedSender<Marked>,
}

/// What became of one room of a [`MarkRead`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marked {
    /// The room.
    pub room: RoomKey,
    /// How far its receipts read it, each part up to a time, once all of
    /// them went out or were kept here. A thread the account holds no reply
    /// of has no receipt of its own.
    pub read: Result<Vec<(ReadPart, u64)>, NotRead>,
}

/// Why a room was not marked read, or not all of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotRead {
    /// The homeserver refused a receipt, or there is nothing to name.
    Failed,
    /// The homeserver gave no answer: it may have taken the receipt.
    NoAnswer,
    /// The homeserver gave no answer for a room before this one, so it was
    /// not asked.
    NotAsked,
    /// The run was cancelled or called off before all went out.
    Stopped,
}

impl NotRead {
    fn of(failure: Failure) -> Self {
        match failure {
            Failure::Unclear => Self::NoAnswer,
            Failure::Stopped => Self::Stopped,
            _ => Self::Failed,
        }
    }
}

/// One receipt to send.
struct Chosen {
    thread: ReceiptThread,
    /// Whether the event is known to stand outside threads, so that a receipt
    /// for the room without them may name it.
    outside: bool,
    /// `None` for a thread the profile's interner cannot name.
    part: Option<ReadPart>,
    event: OwnedEventId,
    /// The latest time of an event it covers.
    at: u64,
}

/// How a receipt goes out: for what, and publicly or privately. Without a
/// kind it is kept here.
struct Goes {
    thread: ReceiptThread,
    kind: Option<ReceiptType>,
}

/// What the receipts are sent with. Public so tests can drive it against a
/// mock server without a running actor.
#[derive(Clone)]
pub struct MarkReader {
    /// The account's client.
    pub client: Client,
    /// The account's interner.
    pub keys: Keys,
    /// The profile's interner, which names the threads' roots.
    pub ids: Option<ProfileIds>,
    /// The account's `acct-id` and its room-scope settings route; `None`
    /// sends no receipt (SA-9).
    pub settings: Option<(String, RoomSettingsLookups)>,
    /// Whether the client has threads apart from their rooms' timelines.
    pub threaded: bool,
    /// Where receipts that are kept here are told of.
    pub news: Option<KeptNews>,
    /// The account's receipts that are out, the automatic ones too.
    pub sent: SentReceipts,
}

impl MarkReader {
    /// Marks the rooms read, one after another, until the run is ended or
    /// the homeserver gives no answer.
    pub async fn run(&self, command: MarkRead) {
        // Nobody holds the controls of one without: it never pauses.
        let stop = command.stop.unwrap_or_else(|| stopper().1);
        let mut chosen = Vec::with_capacity(command.rooms.len());
        for read in command.rooms {
            let receipts = self.choose(&read).await;
            // Before the receipts, which say that the rooms are read.
            if let (true, Some((room, receipts)), Some(ids)) = (command.alone, &receipts, &self.ids)
            {
                for Chosen { thread, event, .. } in receipts {
                    ids.read_alone(room, thread, event);
                }
            }
            chosen.push((read.room, receipts));
        }
        let begins = match command.turn {
            Some(turn) => turn.await.is_ok(),
            None => true,
        };
        let mut ended = (!begins).then_some(NotRead::Stopped);
        for (at, (key, receipts)) in chosen.into_iter().enumerate() {
            let read = if let Some(why) = ended {
                Err(why)
            } else {
                let mut tries = Tries::new(&stop, vec![at]);
                self.send(key, receipts, &mut tries).await
            };
            ended = ended.or(match read {
                // A cancel waits no longer for an answer.
                Err(NotRead::NoAnswer) if stop.asked() => Some(NotRead::Stopped),
                Err(NotRead::NoAnswer) => Some(NotRead::NotAsked),
                Err(NotRead::Stopped) => Some(NotRead::Stopped),
                _ => None,
            });
            let _told = command.done.send(Marked { room: key, read });
        }
    }

    /// Sends one room's receipts, and says how far they read it, if all went
    /// out.
    async fn send(
        &self,
        key: RoomKey,
        chosen: Option<(Room, Vec<Chosen>)>,
        tries: &mut Tries,
    ) -> Result<Vec<(ReadPart, u64)>, NotRead> {
        let Some((room, receipts)) = chosen else {
            let Cause { why, status, code } = Cause::default();
            tracing::warn!(
                name: log_events::ACCOUNT_ROOM_MARK_FAILED,
                reason = "no_event",
                why,
                status,
                code
            );
            return Err(NotRead::Failed);
        };
        let mut public = false;
        let all = receipts.len();
        let mut read = Vec::with_capacity(all);
        for (nth, receipt) in (1..).zip(receipts) {
            loop {
                // What says where it goes is read in the turn it goes in: it
                // may have changed while others had theirs, or in a pause.
                let _kept = match tries.stop.keep().await {
                    Ok(kept) => kept,
                    Err(_stopped) => return Err(NotRead::Stopped),
                };
                let goes = self.goes_now(&room, &receipt).await;
                public |= goes.kind == Some(ReceiptType::Read);
                match Box::pin(self.send_one(key, &room, &receipt, goes, tries)).await {
                    Ok(Sent::Got(())) => break,
                    Ok(Sent::Paused) => {}
                    Err((failed, fault)) => {
                        if failed != Failure::Stopped {
                            let Fault { why, status, code } = fault;
                            tracing::warn!(
                                name: log_events::ACCOUNT_ROOM_MARK_FAILED,
                                reason = "request",
                                why,
                                status,
                                code
                            );
                        }
                        return Err(NotRead::of(failed));
                    }
                }
            }
            // Between two receipts nothing of the room is on its way.
            if nth < all {
                for place in &tries.places {
                    tries.stop.tell(*place, Way::PutOff);
                }
            }
            read.extend(receipt.part.map(|part| (part, receipt.at)));
        }
        tracing::debug!(name: log_events::ACCOUNT_ROOM_MARKED_READ, public);
        Ok(read)
    }

    /// Where one receipt goes, as the settings are now.
    async fn goes_now(&self, room: &Room, receipt: &Chosen) -> Goes {
        let whole = self.goes(room, LookupFor::Room).await;
        let in_threads = self.goes(room, LookupFor::Thread).await;
        let goes = match receipt.thread {
            ReceiptThread::Thread(_) => in_threads,
            _ => whole,
        };
        let mut thread = receipt.thread.clone();
        let mut kind = own_reads::sent_as(goes);
        // One receipt for the room and its threads tells of both, so it
        // goes out only where both go the same way (D522).
        let for_both = thread == ReceiptThread::Unthreaded && kind.is_some();
        if for_both && self.threaded && in_threads != whole {
            if receipt.outside {
                thread = ReceiptThread::Main;
            } else {
                kind = None;
            }
        }
        Goes { thread, kind }
    }

    /// Sends one receipt, or keeps it here.
    async fn send_one(
        &self,
        key: RoomKey,
        room: &Room,
        receipt: &Chosen,
        goes: Goes,
        tries: &mut Tries,
    ) -> Result<Sent<()>, (Failure, Fault)> {
        let event = &receipt.event;
        let Goes { thread, kind } = goes;
        let Some(kind) = kind else {
            return own_reads::keep(room, self.threaded, &thread, event, self.news.as_ref())
                .await
                .map(|_news| Sent::Got(()))
                .map_err(|error| (Failure::Refused, Fault::of(&error)));
        };
        let of_room = !matches!(thread, ReceiptThread::Thread(_));
        // Until the homeserver returns it, a room that is opened goes by it,
        // as by an automatic one.
        let last = self.sent.of(key);
        let ahead = if of_room {
            will_send(room, event, last.clone()).await
        } else {
            None
        };
        // The SDK's own call would send it again by itself, past the user's
        // pause and the homeserver's.
        let id = room.room_id().to_owned();
        let mut request = create_receipt::v3::Request::new(id, kind, event.clone());
        request.thread = thread;
        let request = self.client.send(request).with_request_config(once());
        // Where no answer comes there is no error to read it from.
        let mut fault = Fault::plain("timeout");
        let sent = tries
            .act(async {
                request.await.map(|_sent| ()).map_err(|error| {
                    let error = matrix_sdk::Error::from(error);
                    fault = Fault::of(&error);
                    error
                })
            })
            .await;
        let sent = sent.map_err(|failed| (failed, fault))?;
        if matches!(sent, Sent::Paused) {
            return Ok(Sent::Paused);
        }
        if let Some(ahead) = ahead {
            self.sent.went_out(key, ahead, last.as_ref());
        }
        // A receipt for the room takes back that it was marked unread, as the
        // SDK's call has it.
        if of_room && room.is_marked_unread() {
            let flag = tries.sdk(FLAG_WAITS, room.set_unread_flag(false)).await;
            let flag = flag.map_err(|failed| (failed, Fault::plain("timeout")))?;
            return match flag {
                Sent::Got(done) => done
                    .map(Sent::Got)
                    .map_err(|error| (failure(&error), Fault::of(&error))),
                Sent::Paused => Ok(Sent::Paused),
            };
        }
        Ok(Sent::Got(()))
    }

    /// Where a receipt for the room, or for a thread of it, goes (SA-9).
    async fn goes(&self, room: &Room, target: LookupFor) -> ReceiptGoes {
        own_reads::goes(&self.client, self.settings.as_ref(), room, target).await
    }

    /// The room's receipt and then its threads'. `None` where the account
    /// holds no event of the room to name.
    async fn choose(&self, read: &ReadRoom) -> Option<(Room, Vec<Chosen>)> {
        let room = self.client.get_room(&self.keys.room_id(read.room)?)?;
        let cache = self.client.event_cache()?;
        let (held, _keep) = cache.room(room.room_id()).await.ok()?;
        let held = held.events().await.ok()?;
        let root_of = |event: &TimelineEvent| self.threaded.then(|| thread_root(event)).flatten();
        let outside = |event: &TimelineEvent| root_of(event).is_none();
        // A cache that holds replies alone still has the newest of them.
        let newest_outside = newest(&held, outside);
        let is_outside = newest_outside.is_some();
        let (event, at) = newest_outside
            .or_else(|| newest(&held, |_| true))
            .or_else(|| {
                let latest = room.latest_event();
                let at = latest
                    .timestamp()
                    .map_or(0, |at| not_after_now(at.get().into()));
                Some((latest.event_id()?, at))
            })?;
        let later = held
            .iter()
            .rev()
            .take_while(|held| held.event_id() != Some(&event))
            .filter_map(root_of);
        let mut roots: Vec<OwnedEventId> = Vec::new();
        for root in read
            .threads
            .iter()
            .filter_map(|shared| self.root_in(&room, *shared))
            .chain(later)
        {
            if !roots.contains(&root) {
                roots.push(root);
            }
        }
        let mut receipts = vec![Chosen {
            thread: ReceiptThread::Unthreaded,
            outside: is_outside,
            part: Some(ReadPart::Whole),
            event,
            at,
        }];
        for root in roots {
            let Ok((thread, _keep)) = cache.thread(room.room_id(), &root).await else {
                continue;
            };
            let Some((event, at)) = thread
                .subscribe()
                .await
                .ok()
                .and_then(|(events, _)| newest(&events, |_| true))
            else {
                continue;
            };
            let ids = self.ids.as_ref();
            receipts.push(Chosen {
                part: ids.map(|ids| ReadPart::Thread(ids.event(room.room_id(), &root))),
                thread: ReceiptThread::Thread(root),
                outside: false,
                event,
                at,
            });
        }
        Some((room, receipts))
    }

    /// The root the UI names, if it is an event of `room`.
    fn root_in(&self, room: &Room, shared: SharedEvent) -> Option<OwnedEventId> {
        let (id, root) = self.ids.as_ref()?.event_id(shared)?;
        (id == room.room_id()).then_some(root)
    }
}

/// The root of the thread an event is a reply in, as the SDK reads it.
pub(super) fn thread_root(event: &TimelineEvent) -> Option<OwnedEventId> {
    let content = event.raw().get_field::<Value>("content").ok().flatten()?;
    let relates = content.get("m.relates_to")?;
    let threaded = relates.get("rel_type").and_then(Value::as_str) == Some("m.thread");
    let root = relates.get("event_id").and_then(Value::as_str)?;
    threaded.then(|| root.try_into().ok()).flatten()
}

/// The newest of a cache's events that is `wanted` and has an ID, with the
/// latest time of it and the wanted events before it: a receipt for it
/// covers them all, and their senders' clocks differ.
fn newest(
    events: &[TimelineEvent],
    wanted: impl Fn(&TimelineEvent) -> bool,
) -> Option<(OwnedEventId, u64)> {
    let mut wanted = events.iter().rev().filter(|event| wanted(event));
    let (id, at) = wanted.by_ref().find_map(|event| {
        let id = event.event_id()?.to_owned();
        Some((id, event_time(event.raw()).unwrap_or(0)))
    })?;
    let before = wanted.filter_map(|event| event_time(event.raw()));
    Some((id, before.fold(at, u64::max)))
}
