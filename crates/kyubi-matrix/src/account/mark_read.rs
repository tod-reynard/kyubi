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
//! `privacy.receipts.send` resolves for the room, and for its threads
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
//! The requests go one after another, and the first that fails ends the
//! run: the rooms after it are answered as failed and nothing is sent for
//! them. Which rooms are marked, and when each account's turn comes, is the
//! caller's (`kyubi_core::inbox::to_mark`, `kyubi_core::timing`).

use kyubi_core::notify::SharedEvent;
use kyubi_core::send::ReceiptGoes;
use matrix_sdk::deserialized_responses::TimelineEvent;
use matrix_sdk::ruma::OwnedEventId;
use matrix_sdk::ruma::api::client::receipt::create_receipt::v3::ReceiptType;
use matrix_sdk::ruma::events::receipt::ReceiptThread;
use matrix_sdk::{Client, Room};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};

use super::notify::{ProfileIds, ReadPart, event_time, not_after_now};
use super::own_reads::{self, KeptNews};
use super::room_settings::{LookupFor, RoomSettingsLookups};
use super::rows::{Keys, RoomKey};
use super::unread::{SentReceipts, will_send};
use crate::fault::{Cause, Fault};
use crate::log_events;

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
    /// Told of each room, in order.
    pub done: mpsc::UnboundedSender<Marked>,
}

/// What became of one room of a [`MarkRead`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marked {
    /// The room.
    pub room: RoomKey,
    /// How far its receipts read it, each part up to a time, once all of
    /// them went out or were kept here; `None` where one did not. A thread
    /// the account holds no reply of has no receipt of its own.
    pub read: Option<Vec<(ReadPart, u64)>>,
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
    /// Marks the rooms read, one after another, until one fails.
    pub async fn run(&self, command: MarkRead) {
        let mut chosen = Vec::with_capacity(command.rooms.len());
        for read in command.rooms {
            let receipts = self.choose(&read).await;
            chosen.push((read.room, receipts));
        }
        let mut going = match command.turn {
            Some(turn) => turn.await.is_ok(),
            None => true,
        };
        for (key, receipts) in chosen {
            let read = if going {
                self.send(key, receipts).await
            } else {
                None
            };
            going = read.is_some();
            let _told = command.done.send(Marked { room: key, read });
        }
    }

    /// Sends one room's receipts, and says how far they read it, if all went
    /// out.
    async fn send(
        &self,
        key: RoomKey,
        chosen: Option<(Room, Vec<Chosen>)>,
    ) -> Option<Vec<(ReadPart, u64)>> {
        let Some((room, receipts)) = chosen else {
            let Cause { why, status, code } = Cause::default();
            tracing::warn!(
                name: log_events::ACCOUNT_ROOM_MARK_FAILED,
                reason = "no_event",
                why,
                status,
                code
            );
            return None;
        };
        let whole = self.goes(&room, LookupFor::Room).await;
        let public = whole == ReceiptGoes::Public;
        let in_threads = self.goes(&room, LookupFor::Thread).await;
        let mut read = Vec::with_capacity(receipts.len());
        for receipt in receipts {
            let goes = match receipt.thread {
                ReceiptThread::Thread(_) => in_threads,
                _ => whole,
            };
            let (mut thread, event) = (receipt.thread, receipt.event);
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
            let done = if let Some(kind) = kind {
                // Until the homeserver returns it, a room that is opened
                // goes by it, as by an automatic one.
                let last = self.sent.of(key);
                let ahead = match thread {
                    ReceiptThread::Thread(_) => None,
                    _ => will_send(&room, &event, last.clone()).await,
                };
                let done = send(&room, kind, thread, event).await;
                if let (Ok(()), Some(ahead)) = (&done, ahead) {
                    self.sent.went_out(key, ahead, last.as_ref());
                }
                done
            } else {
                own_reads::keep(&room, self.threaded, &thread, &event, self.news.as_ref())
                    .await
                    .map(|_news| ())
            };
            if let Err(error) = done {
                let Fault { why, status, code } = Fault::of(&error);
                tracing::warn!(
                    name: log_events::ACCOUNT_ROOM_MARK_FAILED,
                    reason = "request",
                    why,
                    status,
                    code
                );
                return None;
            }
            read.extend(receipt.part.map(|part| (part, receipt.at)));
        }
        tracing::debug!(name: log_events::ACCOUNT_ROOM_MARKED_READ, public);
        Some(read)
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

/// Sends a receipt. One for a room without its threads takes back that the
/// room was marked unread, as the SDK does for one that covers both.
async fn send(
    room: &Room,
    kind: ReceiptType,
    thread: ReceiptThread,
    event: OwnedEventId,
) -> Result<(), matrix_sdk::Error> {
    let alone = thread == ReceiptThread::Main;
    room.send_single_receipt(kind, thread, event).await?;
    if alone {
        room.set_unread_flag(false).await?;
    }
    Ok(())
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
