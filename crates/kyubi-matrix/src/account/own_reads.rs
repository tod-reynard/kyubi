// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where the account's read receipts go, and what is kept here of those
//! that go nowhere ([D522](../../../../docs/architecture.md#decision-records)).
//!
//! Every read receipt of an account passes `goes`: the ones that follow
//! what is on screen (`super::receipts`), a thread's (`super::threads`) and
//! those of "mark read" (`super::mark_read`). It reads
//! `privacy.activity.read_receipts` and asks the read-only gate, and the core says
//! from both whether the receipt is public, private or not sent
//! (`kyubi_core::send::receipt_goes`, SA-9). `sent_as` has no type for a
//! receipt that is not sent, so none can reach the SDK's receipt calls,
//! which take back the `m.marked_unread` flag too.
//!
//! Such a receipt is `keep`t instead: as a receipt of the account in the
//! SDK's own encrypted store, under a type no homeserver sends. What asks
//! how far the account has read takes it into account beside the public and
//! the private one (`kinds`). A room's unread counts are kept by the SDK
//! in the room's own record, from the latest receipt it knows (matrix-sdk
//! 0.20.1, `event_cache/caches/read_receipts.rs`), so `keep` makes the
//! event it kept that latest one. A thread's record cannot be written from
//! outside the SDK, so `thread_counts` counts what follows the event kept.
//! Which of two reads is the later one, and what is unread after it, is the
//! core's (`kyubi_core::kept_read`).

use std::collections::BTreeMap;
use std::sync::Arc;

use kyubi_core::kept_read::{HeldEvent, KeptRead, UnreadAfter, kept_read};
use kyubi_core::send::{ReceiptGoes, ReceiptRead, ReceiptSetting, receipt_goes};
use kyubi_core::thread_rules::UnreadCounts;
use kyubi_core::wrong_account::Act;
use matrix_sdk::deserialized_responses::TimelineEvent;
use matrix_sdk::ruma::api::client::receipt::create_receipt::v3::ReceiptType as SentType;
use matrix_sdk::ruma::events::receipt::{Receipt, ReceiptEventContent, ReceiptThread, ReceiptType};
use matrix_sdk::ruma::push::Action;
use matrix_sdk::ruma::{EventId, MilliSecondsSinceUnixEpoch, OwnedEventId, UserId};
use matrix_sdk::{Client, Room, StateChanges};
use matrix_sdk_base::RoomInfoNotableUpdateReasons;
use matrix_sdk_base::read_receipts::{LatestReadReceipt, ReadReceipts};
use serde_json::Value;
use tokio::sync::{Mutex, mpsc};

use super::encrypted_state;
use super::mark_read::thread_root;
use super::read_only;
use super::room_settings::{self, LookupFor, RoomSettingsLookups};
use crate::log_events;

/// The setting that says who learns of what the account read.
const RECEIPTS_SEND: &str = "privacy.activity.read_receipts";

/// The type of a receipt that is kept on this computer.
const KEPT: &str = "local.read";

/// How often [`keep`] writes a room's counts anew where a sync that ran
/// meanwhile wrote them over.
const SETTLES: usize = 8;

/// Where a read receipt the account would send in `room`, or for a thread
/// of it, goes, as `privacy.activity.read_receipts` resolves there now (SA-9) and the
/// read-only gate lets it (WA-2).
pub(super) async fn goes(
    client: &Client,
    settings: Option<&(String, RoomSettingsLookups)>,
    room: &Room,
    target: LookupFor,
) -> ReceiptGoes {
    let act = read_only::in_room(client, settings, Act::ReadReceipt, room, target).await;
    let read = room_settings::value(client, settings, room, target, RECEIPTS_SEND).await;
    let read = match read {
        None => ReceiptRead::Absent,
        Some(value) => match value.as_ref().and_then(Value::as_str) {
            Some("none") => ReceiptRead::Value(ReceiptSetting::None),
            Some("private") => ReceiptRead::Value(ReceiptSetting::Private),
            Some("public") => ReceiptRead::Value(ReceiptSetting::Public),
            _ => ReceiptRead::Failed,
        },
    };
    receipt_goes(read, act)
}

/// The type a receipt is sent as; `None` for one that is not sent.
pub(super) const fn sent_as(goes: ReceiptGoes) -> Option<SentType> {
    match goes {
        ReceiptGoes::Nowhere => None,
        ReceiptGoes::Private => Some(SentType::ReadPrivate),
        ReceiptGoes::Public => Some(SentType::Read),
    }
}

/// The types of the account's own receipts in the SDK's store: those from
/// its homeserver, and the one kept here.
pub(super) fn kinds() -> [ReceiptType; 3] {
    [
        ReceiptType::Read,
        ReceiptType::ReadPrivate,
        ReceiptType::from(KEPT),
    ]
}

/// A receipt that was kept: its room, the event it names and what it is for.
pub type KeptReceipt = (Room, OwnedEventId, ReceiptThread);

/// Where a receipt that is kept is told of, since no homeserver returns it:
/// the task that hears of those it does (`super::notify`). An account has
/// one.
#[derive(Clone, Debug)]
pub struct KeptNews {
    tell: mpsc::UnboundedSender<KeptReceipt>,
    /// Held from the look at what was kept before until the new one is
    /// stored: a panel and "mark read" keep receipts at the same time.
    one: Arc<Mutex<()>>,
}

impl KeptNews {
    /// A way to tell, and where it is heard.
    #[must_use]
    pub fn new() -> (Self, mpsc::UnboundedReceiver<KeptReceipt>) {
        let (tell, heard) = mpsc::unbounded_channel();
        let one = Arc::default();
        (Self { tell, one }, heard)
    }
}

/// Keeps on this computer that the account has read `thread` of `room` up
/// to `event`, and says whether that is news: it is none where the event
/// kept before is this one or a later one. `threaded` is whether the client
/// has threads apart from their rooms' timelines. News is told to `told`.
/// Nothing is sent. Fails where it cannot be read what was kept before.
pub(super) async fn keep(
    room: &Room,
    threaded: bool,
    thread: &ReceiptThread,
    event: &EventId,
    told: Option<&KeptNews>,
) -> Result<bool, matrix_sdk::Error> {
    let own = room.own_user_id();
    let in_thread = matches!(thread, ReceiptThread::Thread(_));
    let alone = match told {
        Some(told) => Some(told.one.lock().await),
        None => None,
    };
    let before = kept(room, thread).await?;
    let news = match &before {
        None => true,
        Some(before) if before == event => false,
        Some(before) => {
            // What cannot be read does not replace what is known.
            let events = held(room, thread).await.ok_or_else(|| {
                matrix_sdk::Error::UnknownError("the event cache cannot be read".into())
            })?;
            let seen = events
                .iter()
                .map(|held| seen(held, Some(event), Some(before), None));
            !matches!(kept_read(&seen.collect::<Vec<_>>()), KeptRead::Passed)
        }
    };
    if news {
        let mut receipt = Receipt::new(MilliSecondsSinceUnixEpoch::now());
        receipt.thread = thread.clone();
        let users = BTreeMap::from([(own.to_owned(), receipt)]);
        let types = BTreeMap::from([(ReceiptType::from(KEPT), users)]);
        let mut changes = StateChanges::default();
        changes.add_receipts(
            room.room_id(),
            ReceiptEventContent(BTreeMap::from([(event.to_owned(), types)])),
        );
        room.client().state_store().save_changes(&changes).await?;
        tracing::debug!(name: log_events::ACCOUNT_RECEIPT_KEPT, thread = in_thread);
        if let Some(told) = told {
            let _sent = told
                .tell
                .send((room.clone(), event.to_owned(), thread.clone()));
        }
    }
    drop(alone);
    if !in_thread {
        count_from(room, threaded, event).await?;
    } else if news {
        // Whoever watches the room reads its threads' counts again.
        room.update_and_save_room_info(|info| (info, RoomInfoNotableUpdateReasons::READ_RECEIPT))
            .await?;
    }
    Ok(news)
}

/// The event kept as read in `thread` of `room`.
async fn kept(
    room: &Room,
    thread: &ReceiptThread,
) -> Result<Option<OwnedEventId>, matrix_sdk::Error> {
    let kept = room
        .load_user_receipt(ReceiptType::from(KEPT), thread, room.own_user_id())
        .await?;
    Ok(kept.map(|(event, _)| event))
}

/// Makes `event` the latest one the room's own record knows the account to
/// have read, and counts what follows it, unless the record knows of a later
/// one. An event that is not loaded waits there, as a receipt from the
/// homeserver does.
///
/// A sync that is being taken in writes the counts it began with. It holds
/// the cache until then, so once the cache answers again what stands in the
/// record is final, and is written anew where that sync wrote it over. What
/// is written was counted from events and a record of the same moment: a
/// receipt of another client that came meanwhile stays.
async fn count_from(room: &Room, threaded: bool, event: &EventId) -> Result<(), matrix_sdk::Error> {
    for _ in 0..SETTLES {
        let before = room.read_receipts();
        let Some(events) = held(room, &ReceiptThread::Unthreaded).await else {
            break;
        };
        let now = room.read_receipts();
        if now != before {
            continue;
        }
        let next = counted(&events, threaded, room.own_user_id(), event, now.clone());
        if next == now {
            break;
        }
        room.update_and_save_room_info(|mut info| {
            // The store is locked here, so the record stands still.
            if room.read_receipts() == now {
                info.set_read_receipts(next);
            }
            (info, RoomInfoNotableUpdateReasons::READ_RECEIPT)
        })
        .await?;
    }
    Ok(())
}

/// The record `now` of a room that holds `events`, once `event` is read.
fn counted(
    events: &[TimelineEvent],
    threaded: bool,
    own: &UserId,
    event: &EventId,
    mut now: ReadReceipts,
) -> ReadReceipts {
    // The record names an event outside threads alone: a reply stands for
    // the last such event before it.
    let apart = |held: &TimelineEvent| threaded && thread_root(held).is_some();
    let at = events
        .iter()
        .rposition(|held| held.event_id() == Some(event));
    let latest = match at.and_then(|at| events.get(..=at)) {
        None => event,
        Some(read) => {
            let outside = read.iter().rfind(|held| !apart(held));
            match outside.and_then(|held| held.event_id()) {
                Some(latest) => latest,
                // Nothing outside threads is loaded that this reads.
                None => return now,
            }
        }
    };
    let known = now.latest_active.as_ref().map(|known| &*known.event_id);
    let seen: Vec<_> = events
        .iter()
        .filter(|held| !apart(held))
        .map(|held| seen(held, Some(latest), known, Some(own)))
        .collect();
    let after = match kept_read(&seen) {
        KeptRead::Latest(after) => {
            now.latest_active = Some(LatestReadReceipt {
                event_id: latest.to_owned(),
            });
            after
        }
        KeptRead::Passed => return now,
        // As the SDK counts at the next sync.
        KeptRead::NotHeld(after) => {
            if !now.pending.iter().any(|waits| waits == latest) {
                now.pending.push(latest.to_owned());
            }
            after
        }
    };
    now.num_unread = after.messages;
    now.num_notifications = after.notifications;
    now.num_mentions = after.mentions;
    now
}

/// The SDK's record `read` of the thread `root` of `room`, once the event
/// kept as read there is read ([`thread_counts`]).
pub(super) async fn thread_record(
    room: &Room,
    root: &EventId,
    mut read: ReadReceipts,
) -> ReadReceipts {
    let known = read.latest_active.as_ref().map(|known| &*known.event_id);
    let Some(after) = thread_counts(room, root, known).await else {
        return read;
    };
    let thread = ReceiptThread::Thread(root.to_owned());
    if let Ok(Some(event_id)) = kept(room, &thread).await {
        read.latest_active = Some(LatestReadReceipt { event_id });
    }
    read.num_unread = after.messages;
    read.num_notifications = after.notifications;
    read.num_mentions = after.mentions;
    read
}

/// What is unread in the thread `root` of `room` after the event kept as
/// read there, among the events the cache holds, also where the kept one is
/// not among them any more; `None` where the SDK's own counts hold, since
/// none was kept or the account is known to have read further.
pub(super) async fn thread_counts(
    room: &Room,
    root: &EventId,
    known: Option<&EventId>,
) -> Option<UnreadCounts> {
    let thread = ReceiptThread::Thread(root.to_owned());
    let kept = kept(room, &thread).await.ok()??;
    let events = held(room, &thread).await?;
    let own = room.own_user_id();
    let seen = events
        .iter()
        .map(|held| seen(held, Some(&kept), known, Some(own)));
    match kept_read(&seen.collect::<Vec<_>>()) {
        KeptRead::Latest(UnreadAfter {
            messages,
            notifications,
            mentions,
        })
        | KeptRead::NotHeld(UnreadAfter {
            messages,
            notifications,
            mentions,
        }) => Some(UnreadCounts {
            messages,
            notifications,
            mentions,
        }),
        KeptRead::Passed => None,
    }
}

/// A room's unread counts, as matrix-sdk has them.
pub(super) fn sdk_counts(room: &Room) -> UnreadCounts {
    UnreadCounts {
        messages: room.num_unread_messages(),
        notifications: room.num_unread_notifications(),
        mentions: room.num_unread_mentions(),
    }
}

/// A room's unread counts, as matrix-sdk has them but for encrypted state
/// (D1096): it takes a new room name that came encrypted for a message.
pub(super) async fn room_counts(room: &Room) -> UnreadCounts {
    let all = sdk_counts(room);
    let nothing = all.messages == 0 && all.notifications == 0 && all.mentions == 0;
    if nothing || !room.encryption_state().is_state_encrypted() {
        return all;
    }
    let Some(events) = held(room, &ReceiptThread::Unthreaded).await else {
        return all;
    };
    let read = room.read_receipts().latest_active;
    let own = room.own_user_id();
    let states = events.iter().map(|event| {
        let seen = seen(event, read.as_ref().map(|read| &*read.event_id), None, None);
        // matrix-sdk may leave out what names a thread, so that is not taken
        // out a second time: it would hide a message.
        let state =
            encrypted_state::is_encrypted_state(event.raw()) && thread_root(event).is_none();
        let theirs = event.sender().is_none_or(|sender| sender != own);
        HeldEvent {
            message: state && theirs && seen.message,
            notifies: state && seen.notifies,
            mentions: state && seen.mentions,
            ..seen
        }
    });
    match kept_read(&states.collect::<Vec<_>>()) {
        KeptRead::Latest(states) | KeptRead::NotHeld(states) => UnreadCounts {
            messages: all.messages.saturating_sub(states.messages),
            notifications: all.notifications.saturating_sub(states.notifications),
            mentions: all.mentions.saturating_sub(states.mentions),
        },
        KeptRead::Passed => all,
    }
}

/// The events the cache holds of `thread`, oldest first: of the whole room,
/// its threads included, where it is no single one. `None` where the cache
/// cannot be read.
pub(super) async fn held(room: &Room, thread: &ReceiptThread) -> Option<Vec<TimelineEvent>> {
    let client = room.client();
    let caches = client.event_cache()?;
    if let ReceiptThread::Thread(root) = thread {
        let (cache, _keep) = caches.thread(room.room_id(), root).await.ok()?;
        return cache.subscribe().await.ok().map(|(events, _)| events);
    }
    let (cache, _keep) = caches.room(room.room_id()).await.ok()?;
    cache.events().await.ok()
}

/// Whether matrix-sdk counts an event as an unread message of a room whose
/// account is `own`.
pub(super) fn counts_as_message(event: &TimelineEvent, own: &UserId) -> bool {
    let seen = seen(event, None, None, Some(own));
    seen.message && !seen.own
}

/// Whether the user would miss an event that is passed as read: matrix-sdk
/// counts it, or it notifies, as a call does, or an edit that mentions them.
pub(super) fn would_be_missed(event: &TimelineEvent, own: &UserId) -> bool {
    let seen = seen(event, None, None, Some(own));
    (seen.message || seen.notifies) && !seen.own
}

/// An event as the core counts it: `kept` and `known` are the events the
/// account read up to, and `own` the account where its own messages count as
/// read. What counts as a message is what matrix-sdk 0.20.1 counts
/// (`marks_as_unread` and `process_event` of its read receipts).
fn seen(
    event: &TimelineEvent,
    kept: Option<&EventId>,
    known: Option<&EventId>,
    own: Option<&UserId>,
) -> HeldEvent {
    let id = event.event_id();
    let raw = event.raw();
    let text = |field: &str| raw.get_field::<String>(field).ok().flatten();
    let deleted = raw
        .get_field::<Value>("unsigned")
        .ok()
        .flatten()
        .is_some_and(|unsigned| {
            unsigned
                .get("redacted_because")
                .is_some_and(Value::is_object)
        });
    let edit = raw
        .get_field::<Value>("content")
        .ok()
        .flatten()
        .is_some_and(|content| {
            content
                .pointer("/m.relates_to/rel_type")
                .and_then(Value::as_str)
                == Some("m.replace")
        });
    let message = matches!(
        text("type").as_deref(),
        Some(
            "m.room.message"
                | "m.room.encrypted"
                | "m.sticker"
                | "m.message"
                | "m.poll.start"
                | "org.matrix.msc3381.poll.start"
                | "m.poll.end"
                | "org.matrix.msc3381.poll.end"
        )
    );
    let actions = event.push_actions().unwrap_or_default();
    HeldEvent {
        kept: kept.is_some() && id == kept,
        known: known.is_some() && id == known,
        own: own.is_some_and(|own| text("sender").as_deref() == Some(own.as_str())),
        message: message && !edit && !deleted,
        notifies: !deleted && actions.iter().any(Action::should_notify),
        mentions: !deleted && actions.iter().any(Action::is_highlight),
    }
}

#[cfg(test)]
#[path = "own_reads_tests.rs"]
mod tests;
