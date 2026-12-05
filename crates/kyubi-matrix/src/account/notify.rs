// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The facts of an event the account's push rules flag, for the desktop
//! notification ([D62](../../../docs/architecture.md#decision-records);
//! [accounts-and-crypto.md, Notifications and unread counts](../../../docs/accounts-and-crypto.md#notifications-and-unread-counts);
//! [verification.md §10](../../../docs/verification.md#10-notification-decision)).
//!
//! matrix-sdk runs the account's push rules over each sync response, on
//! the sliding-sync path too (`call_sync_response_handlers` in 0.20.0), and
//! hands every event they flag to the client's notification handlers with
//! the rule's actions. The actor registers one ([`watch`]). For each event
//! it reports plain facts in [`AccountEvent::Notification`]: the room's
//! key, whether the room is encrypted, whether the actions notify and
//! highlight, the sender's name and the message text, the event and the
//! sender as identities interned for the whole profile ([`ProfileIds`]),
//! the users of the profile's local accounts, and the settings resolved for
//! the event's (account, room) through the room-scope lookups (D54). For a
//! reply in a thread, where the threads module is active, it adds the
//! room's `threads.notify` and the thread's subscription from the local
//! store. Nothing here decides whether a notification is shown or what it
//! says: the UI's notifier asks `kyubi_core::notify::decide_notification`.
//!
//! An event that no sync of the account delivered is not reported, and
//! nothing is requested: every fact is read from local state. A setting
//! that cannot be read reports nothing for the event, so no notification
//! can show more than the settings allow.
//!
//! Event IDs, user IDs, names and message text never leave this file
//! except inside [`NotifyFacts`], whose `Debug` prints none of them, and
//! none is logged.

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use kyubi_core::notify::{ContentLevel, NotifySettings, ThreadReply};
use kyubi_core::thread_rules::ThreadNotify;
use matrix_sdk::deserialized_responses::RawAnySyncOrStrippedTimelineEvent;
use matrix_sdk::ruma::events::room::message::Relation;
use matrix_sdk::ruma::events::{
    AnySyncMessageLikeEvent, AnySyncTimelineEvent, SyncMessageLikeEvent,
};
use matrix_sdk::ruma::push::Action;
use matrix_sdk::ruma::{EventId, OwnedEventId, OwnedUserId, UserId};
use matrix_sdk::sync::Notification;
use matrix_sdk::{Client, Room};
use serde_json::Value;
use tokio::sync::mpsc;

use super::actor::AccountEvent;
use super::room_settings::{self, RoomSettingsLookups};
use super::rows::{Keys, RoomKey};
use super::threads;
use crate::log_events;
use crate::storage::AcctId;

/// The settings a notification's facts carry, in the order they are asked.
const KEYS: [&str; 6] = [
    "notifications.enabled",
    "notifications.content",
    "notifications.images",
    "notifications.show_account",
    "notifications.from_own_accounts",
    "threads.notify",
];

/// One number for each event and each user, the same for every local
/// account of one profile and never shared across profiles, as NT-3 and
/// NT-4 compare them across accounts. It also holds the users of the
/// profile's local accounts. Its contents are never logged: `Debug` prints
/// only how many it holds.
#[derive(Clone, Default)]
pub struct ProfileIds(Arc<Mutex<IdsInner>>);

#[derive(Default)]
struct IdsInner {
    events: HashMap<OwnedEventId, u64>,
    users: HashMap<OwnedUserId, u64>,
    own: BTreeSet<u64>,
    next: u64,
}

impl IdsInner {
    fn fresh(&mut self) -> u64 {
        self.next += 1;
        self.next
    }
}

impl std::fmt::Debug for ProfileIds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let inner = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        f.debug_struct("ProfileIds")
            .field("events", &inner.events.len())
            .field("users", &inner.users.len())
            .finish_non_exhaustive()
    }
}

impl ProfileIds {
    fn inner(&self) -> std::sync::MutexGuard<'_, IdsInner> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The profile's number for an event.
    #[must_use]
    pub fn event(&self, event: &EventId) -> u64 {
        let mut inner = self.inner();
        if let Some(id) = inner.events.get(event) {
            return *id;
        }
        let id = inner.fresh();
        inner.events.insert(event.to_owned(), id);
        id
    }

    /// The profile's number for a user.
    #[must_use]
    pub fn user(&self, user: &UserId) -> u64 {
        let mut inner = self.inner();
        if let Some(id) = inner.users.get(user) {
            return *id;
        }
        let id = inner.fresh();
        inner.users.insert(user.to_owned(), id);
        id
    }

    /// Notes that `user` is a local account's user.
    pub fn add_own(&self, user: &UserId) {
        let id = self.user(user);
        self.inner().own.insert(id);
    }

    /// The users of the profile's local accounts.
    #[must_use]
    pub fn own(&self) -> Vec<u64> {
        self.inner().own.iter().copied().collect()
    }
}

/// The [`ProfileIds`] of each profile, which the account manager hands to
/// the actors it starts.
#[derive(Clone, Debug, Default)]
pub struct ProfileInterners(Arc<Mutex<HashMap<String, ProfileIds>>>);

impl ProfileInterners {
    /// The interner of the profile `name`.
    #[must_use]
    pub fn profile(&self, name: &str) -> ProfileIds {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(name.to_owned())
            .or_default()
            .clone()
    }
}

/// The facts of one event the account's push rules flagged, as
/// `kyubi_core::notify::EventFacts` and the settings read them. `Debug`
/// prints no name or text.
#[derive(Clone, PartialEq, Eq)]
pub struct NotifyFacts {
    /// The event's room, in the account's interner.
    pub room: RoomKey,
    /// The event, in the profile's interner.
    pub event: u64,
    /// The sender, in the profile's interner.
    pub sender: u64,
    /// Whether the room is encrypted; a room whose state is not known
    /// counts as encrypted.
    pub encrypted: bool,
    /// Whether the push rules' actions notify.
    pub push_notify: bool,
    /// Whether they highlight the event.
    pub push_highlight: bool,
    /// For a reply in a thread, where the threads module is active, what
    /// the thread rules read.
    pub thread: Option<ThreadReply>,
    /// The sender's display name, or the user ID where there is none.
    pub sender_name: String,
    /// The message text; empty for an event that carries none.
    pub body: String,
    /// The settings resolved for the event's (account, room). The account's
    /// mute and do-not-disturb have no state yet and are `false`.
    pub settings: NotifySettings,
    /// The users of the profile's local accounts.
    pub own: Vec<u64>,
}

impl std::fmt::Debug for NotifyFacts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotifyFacts")
            .field("room", &self.room)
            .field("event", &self.event)
            .field("encrypted", &self.encrypted)
            .field("push_notify", &self.push_notify)
            .field("push_highlight", &self.push_highlight)
            .finish_non_exhaustive()
    }
}

/// Whether the threads module is active for the account, which the threads
/// path sets from the module's account-level resolution
/// (`ThreadCommand::HideThreaded`).
#[derive(Clone, Debug, Default)]
pub struct ThreadsActive(Arc<AtomicBool>);

impl ThreadsActive {
    /// Sets it.
    pub fn set(&self, active: bool) {
        self.0.store(active, Ordering::Relaxed);
    }

    /// Reads it.
    #[must_use]
    pub fn get(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// What the notification task needs.
pub struct Watch {
    /// The account.
    pub acct: AcctId,
    /// The account's client.
    pub client: Client,
    /// The account's interner.
    pub keys: Keys,
    /// The profile's interner.
    pub ids: ProfileIds,
    /// The room-scope settings route; `None` reads the registered defaults.
    pub lookups: Option<RoomSettingsLookups>,
    /// Whether the threads module is active for the account.
    pub threads: ThreadsActive,
    /// Where the facts go.
    pub events: mpsc::UnboundedSender<AccountEvent>,
}

/// Registers the account's notification handler and returns the task that
/// turns what it hands over into [`AccountEvent::Notification`]s. The
/// handler only passes each notification on: the reading happens in the
/// task, outside the sync loop.
pub async fn watch(watch: Watch) -> impl Future<Output = ()> + Send + 'static {
    let (tx, mut rx) = mpsc::unbounded_channel::<(Notification, Room)>();
    if let Some(own) = watch.client.user_id() {
        watch.ids.add_own(own);
    }
    watch
        .client
        .register_notification_handler(move |notification, room, _client| {
            let _passed = tx.send((notification, room));
            std::future::ready(())
        })
        .await;
    async move {
        while let Some((notification, room)) = rx.recv().await {
            let Some(facts) = facts(&watch, &notification, &room).await else {
                continue;
            };
            if watch
                .events
                .send(AccountEvent::Notification(Box::new(facts)))
                .is_err()
            {
                break;
            }
        }
    }
}

/// The event's own facts, read from the event alone.
struct Read {
    event: OwnedEventId,
    sender: OwnedUserId,
    body: String,
    thread_root: Option<OwnedEventId>,
}

/// Reads an event as the push rules received it. An invite's stripped
/// state has no event ID and is not reported.
fn read(event: &RawAnySyncOrStrippedTimelineEvent) -> Option<Read> {
    let RawAnySyncOrStrippedTimelineEvent::Sync(raw) = event else {
        return None;
    };
    let event = raw.deserialize().ok()?;
    let (body, thread_root) = match &event {
        AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomMessage(
            SyncMessageLikeEvent::Original(message),
        )) => (
            message.content.body().to_owned(),
            match &message.content.relates_to {
                Some(Relation::Thread(thread)) => Some(thread.event_id.clone()),
                _ => None,
            },
        ),
        _ => (String::new(), None),
    };
    Some(Read {
        event: event.event_id().to_owned(),
        sender: event.sender().to_owned(),
        body,
        thread_root,
    })
}

/// The settings a lookup answered, in [`KEYS`]' order, or the registered
/// defaults without a route; `None` when one cannot be read.
fn settings(values: Option<&[Option<Value>]>) -> Option<(NotifySettings, ThreadNotify)> {
    let Some(values) = values else {
        return Some((
            NotifySettings {
                enabled: true,
                content: ContentLevel::Generic,
                images: false,
                show_account: true,
                from_own_accounts: false,
                muted: false,
                do_not_disturb: false,
            },
            ThreadNotify::Subscribed,
        ));
    };
    let value = |at: usize| values.get(at).and_then(Option::as_ref);
    let flag = |at: usize| value(at).and_then(Value::as_bool);
    let content = match value(1).and_then(Value::as_str)? {
        "generic" => ContentLevel::Generic,
        "sender" => ContentLevel::Sender,
        "full" => ContentLevel::Full,
        _ => return None,
    };
    // `threads.notify` is registered by the threads module; without it, no
    // reply is read as a thread reply, and its default stands in.
    let thread = match value(5).and_then(Value::as_str) {
        Some("subscribed") | None => ThreadNotify::Subscribed,
        Some("all") => ThreadNotify::All,
        Some("mentions") => ThreadNotify::Mentions,
        Some(_) => return None,
    };
    Some((
        NotifySettings {
            enabled: flag(0)?,
            content,
            images: flag(2)?,
            show_account: flag(3)?,
            from_own_accounts: flag(4)?,
            muted: false,
            do_not_disturb: false,
        },
        thread,
    ))
}

/// The facts of one notification, or `None` when it is not reported: an
/// invite, an event that does not parse, or a setting that cannot be read.
async fn facts(watch: &Watch, notification: &Notification, room: &Room) -> Option<NotifyFacts> {
    let read = read(&notification.event)?;
    let state = room.encryption_state();
    let encrypted = state.is_encrypted() || state.is_unknown();
    let inputs = room_settings::read_inputs(&watch.client, room).await;
    let parsed = match &watch.lookups {
        Some(lookups) => {
            let keys: Vec<String> = KEYS.iter().map(|k| (*k).to_owned()).collect();
            let Some(values) = lookups.ask(&watch.acct.to_string(), &inputs, &keys).await else {
                tracing::warn!(
                    name: log_events::ACCOUNT_NOTIFICATION_SKIPPED,
                    reason = "settings_gone"
                );
                return None;
            };
            settings(Some(&values))
        }
        None => settings(None),
    };
    let Some((settings, mode)) = parsed else {
        tracing::warn!(
            name: log_events::ACCOUNT_NOTIFICATION_SKIPPED,
            reason = "setting_unread"
        );
        return None;
    };
    let thread = match &read.thread_root {
        Some(root) if watch.threads.get() => Some(ThreadReply {
            mode,
            subscription: threads::subscription_of(&watch.client, room.room_id(), root).await,
        }),
        _ => None,
    };
    let sender_name = match room.get_member_no_sync(&read.sender).await {
        Ok(Some(member)) => member.name().to_owned(),
        _ => read.sender.to_string(),
    };
    Some(NotifyFacts {
        room: watch.keys.room(room.room_id()),
        event: watch.ids.event(&read.event),
        sender: watch.ids.user(&read.sender),
        encrypted,
        push_notify: notification.actions.iter().any(Action::should_notify),
        push_highlight: notification.actions.iter().any(Action::is_highlight),
        thread,
        sender_name,
        body: read.body,
        settings,
        own: watch.ids.own(),
    })
}
