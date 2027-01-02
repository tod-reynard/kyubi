// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Timed mutes, quiet hours and the facts behind "Does this notify?" in the
//! account actor (D340 to D342;
//! [accounts-and-crypto.md, Timed mutes, quiet hours and reasons](../../../docs/accounts-and-crypto.md#timed-mutes-quiet-hours-and-reasons);
//! [verification.md §101](../../../docs/verification.md#101-quiet-and-its-reasons)).
//!
//! **Mutes.** The account's mute and its rooms' are one sealed custom value
//! in the account's own SDK state store ([`Purpose::Mutes`]), as the thread
//! memory is: the SDK keeps custom values as given. The actor reads it
//! before the account reports an event, tells the UI with
//! [`AccountEvent::Mutes`], and writes it when the UI sets or takes off a
//! mute. A value that cannot be opened counts as none. Whether a mute holds,
//! and until when a new one does, is `kyubi_core::quiet`'s.
//!
//! **Quiet hours** are settings, read with the others of an event's
//! (account, room) (`super::notify`); `hours` converts their values.
//!
//! **"Does this notify?"** The actor converts the push rule that matches a
//! message into the core's plain facts, and the core's `why_rule` and
//! `room_push` say what that rule and the room's level mean
//! (`super::levels`, NL-7). All of it
//! is read from what the account has stored. No request is made, so an
//! answer costs the homeserver nothing and tells it nothing.
//!
//! Room IDs, event IDs and rule IDs never leave this file, and none is
//! logged.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use kyubi_core::levels::everyone::RoomMentions;
use kyubi_core::levels::{Level, LevelFacts, RoomLevel, room_push, why_rule};
use kyubi_core::notify::{NotifySettings, SharedEvent, thread_rules_apply};
use kyubi_core::quiet::{
    KnownRule, Mute, PushRule, QuietHours, RoomPush, RuleFacts, RuleKind, mute_holds,
};
use matrix_sdk::ruma::UInt;
use matrix_sdk::ruma::events::AnySyncTimelineEvent;
use matrix_sdk::ruma::push::{
    AnyPushRuleRef, PredefinedOverrideRuleId, PushCondition, PushConditionRoomCtx,
    RuleKind as SdkRuleKind,
};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedRoomId, RoomId};
use matrix_sdk::{Client, Room};
use matrix_sdk_ui::timeline::Timeline;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::{Mutex, mpsc, oneshot};

use super::actor::AccountEvent;
use super::levels::{self, Levels};
use super::notify::{self, ProfileIds, ThreadsActive};
use super::room_settings::RoomSettingsLookups;
use super::rows::{Keys, RoomKey, RowKey};
use super::threads::ThreadKey;
use crate::log_events;
use crate::storage::sealed::{Purpose, open, seal};
use crate::storage::{AcctId, StoreKey};

/// A command about mutes and about what notifies.
#[derive(Debug)]
pub enum QuietCommand {
    /// Mute a room, or the account where there is none, or take its mute
    /// off. The UI is told the mutes again with [`AccountEvent::Mutes`].
    Mute {
        /// The room; `None` for the account.
        room: Option<RoomKey>,
        /// The mute, or `None` for none.
        mute: Option<Mute>,
        /// Answered with whether it was kept. A mute that could not be
        /// kept is not set.
        done: oneshot::Sender<bool>,
    },
    /// What notifies about a message in an open timeline.
    Message {
        /// The room.
        room: RoomKey,
        /// The room's timeline that shows it.
        shown: Shown,
        /// The message's row.
        row: RowKey,
        /// Answered with the facts, or `None` where the timeline is not
        /// open or the row is no message the homeserver holds.
        done: oneshot::Sender<Option<MessageNotifies>>,
    },
    /// What notifies in a room now.
    Room {
        /// The room.
        room: RoomKey,
        /// Answered with the facts, or `None` where the account does not
        /// know the room.
        done: oneshot::Sender<Option<RoomNotifies>>,
    },
    /// What decides how much a room notifies, for its menu (D1444).
    Level {
        /// The room.
        room: RoomKey,
        /// Answered with the facts, or `None` where the account does not
        /// know the room or could not read them.
        done: oneshot::Sender<Option<LevelFacts>>,
    },
}

/// Which of a room's open timelines shows a row: each numbers its rows by
/// itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// The room's live timeline.
    Room,
    /// A thread's.
    Thread(ThreadKey),
    /// The one focused on an event, by its number.
    Event(u64),
}

/// What the actor knows of a message for "Does this notify?".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MessageNotifies {
    /// The profile's name for the event, as [`notify::NotifyFacts`] names
    /// it; `None` where the account reports no notifications.
    pub event: Option<SharedEvent>,
    /// Whether the account sent it.
    pub own: bool,
    /// What the push rule that matches it now means, with its room's level
    /// (NL-7).
    pub rule: PushRule,
    /// The room's level; `None` where it could not be read, and `rule` is
    /// [`PushRule::Unknown`] then.
    pub level: Option<RoomLevel>,
    /// For a message to everyone in the room alone (NL-10), what such a one
    /// counts as there (D506).
    pub everyone: Option<RoomMentions>,
}

/// What the actor knows of a room for "Does this notify?".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoomNotifies {
    /// What the room's level and the account's rules let through there.
    pub push: RoomPush,
    /// The room's level; `None` where it could not be read, and `push` is
    /// [`RoomPush::Unknown`] then.
    pub level: Option<RoomLevel>,
    /// The settings and the quiet hours there; `None` where one could not
    /// be read.
    pub settings: Option<(NotifySettings, QuietHours)>,
}

/// The account's mutes, as the UI is told them. A mute that has ended may
/// still be among them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mutes {
    /// The account's own.
    pub account: Option<Mute>,
    /// Its rooms'.
    pub rooms: Vec<(RoomKey, Mute)>,
}

/// The state store's key of the sealed mutes. It names no identifier, and not
/// the client.
const MUTES_KEY: &[u8] = b"notifications.mutes.v1";

/// A mute, as the sealed value holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StoredMute {
    /// Until a time, in milliseconds since the Unix epoch.
    Until(u64),
    /// Until it is taken off.
    Always,
}

impl From<Mute> for StoredMute {
    fn from(mute: Mute) -> Self {
        match mute {
            Mute::Until(end) => Self::Until(end),
            Mute::Always => Self::Always,
        }
    }
}

impl From<StoredMute> for Mute {
    fn from(mute: StoredMute) -> Self {
        match mute {
            StoredMute::Until(end) => Self::Until(end),
            StoredMute::Always => Self::Always,
        }
    }
}

/// The sealed value.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Stored {
    /// The account's mute.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    account: Option<StoredMute>,
    /// Its rooms' mutes, by room ID.
    #[serde(default)]
    rooms: BTreeMap<OwnedRoomId, StoredMute>,
}

impl Stored {
    /// Sets or takes off one mute, and drops the mutes that have ended.
    fn set(&mut self, room: Option<OwnedRoomId>, mute: Option<Mute>, now: u64) {
        let mute = mute.map(StoredMute::from);
        match (room, mute) {
            (None, mute) => self.account = mute,
            (Some(room), Some(mute)) => {
                self.rooms.insert(room, mute);
            }
            (Some(room), None) => {
                self.rooms.remove(&room);
            }
        }
        let holds = |mute: &StoredMute| mute_holds(Some((*mute).into()), now);
        self.account = self.account.filter(holds);
        self.rooms.retain(|_, mute| holds(mute));
    }
}

/// Now, in milliseconds since the Unix epoch by this machine's wall clock,
/// as `kyubi_core::quiet` takes it; 0 for a clock set before it.
#[must_use]
pub fn wall_clock() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|passed| u64::try_from(passed.as_millis()).ok())
        .unwrap_or(0)
}

/// The account's mutes, and what "Does this notify?" is answered from.
#[derive(Clone)]
pub struct Quiet {
    client: Client,
    acct: AcctId,
    keys: Keys,
    ids: Option<ProfileIds>,
    lookups: Option<RoomSettingsLookups>,
    levels: Levels,
    threads: ThreadsActive,
    events: mpsc::UnboundedSender<AccountEvent>,
    /// The account's store key, which seals the mutes.
    key: Arc<StoreKey>,
    stored: Arc<Mutex<Stored>>,
}

/// What a [`Quiet`] is made with.
pub struct Parts {
    /// The account's client.
    pub client: Client,
    /// The account.
    pub acct: AcctId,
    /// The account's interner.
    pub keys: Keys,
    /// The profile's interner of events and users.
    pub ids: Option<ProfileIds>,
    /// Where settings lookups go.
    pub lookups: Option<RoomSettingsLookups>,
    /// The levels of the account's rooms.
    pub levels: Levels,
    /// Whether the threads module is active.
    pub threads: ThreadsActive,
    /// Where events for the UI go.
    pub events: mpsc::UnboundedSender<AccountEvent>,
    /// The account's store key.
    pub key: Arc<StoreKey>,
}

impl Quiet {
    /// Opens the account's mutes and tells the UI of them, if there are
    /// any. The actor calls it before the account syncs, so no event is
    /// reported before its room's mute is known.
    pub async fn start(parts: Parts) -> Self {
        let Parts {
            client,
            acct,
            keys,
            ids,
            lookups,
            levels,
            threads,
            events,
            key,
        } = parts;
        let bytes = client.state_store().get_custom_value(MUTES_KEY).await;
        let stored = match bytes {
            Ok(None) => Stored::default(),
            Ok(Some(bytes)) => {
                let read = open(key.as_bytes(), Purpose::Mutes, &bytes)
                    .ok()
                    .and_then(|json| serde_json::from_slice::<Stored>(&json).ok());
                read.unwrap_or_else(|| unreadable("not_opened"))
            }
            Err(_) => unreadable("not_read"),
        };
        let quiet = Self {
            client,
            acct,
            keys,
            ids,
            lookups,
            levels,
            threads,
            events,
            key,
            stored: Arc::new(Mutex::new(Stored::default())),
        };
        if stored != Stored::default() {
            quiet.tell(&stored);
            *quiet.stored.lock().await = stored;
        }
        quiet
    }

    /// Tells the UI the mutes.
    fn tell(&self, stored: &Stored) {
        let mutes = Mutes {
            account: stored.account.map(Mute::from),
            rooms: stored
                .rooms
                .iter()
                .map(|(room, mute)| (self.keys.room(room), Mute::from(*mute)))
                .collect(),
        };
        let _sent = self.events.send(AccountEvent::Mutes(mutes));
    }

    /// Whether a mute of the account or of `room` holds now.
    pub(super) async fn holds(&self, room: &RoomId) -> bool {
        let stored = self.stored.lock().await;
        let mutes = [stored.account, stored.rooms.get(room).copied()];
        let now = wall_clock();
        mutes
            .into_iter()
            .any(|mute| mute_holds(mute.map(Mute::from), now))
    }

    /// Sets or takes off a mute: writes it, then keeps it and tells the UI.
    /// Returns whether it was kept; where not, nothing changed.
    pub async fn mute(&self, room: Option<RoomKey>, mute: Option<Mute>) -> bool {
        let room = match room {
            None => None,
            Some(key) => match self.keys.room_id(key) {
                None => return false,
                known => known,
            },
        };
        // Held over the write, so that two commands write in turn.
        let mut stored = self.stored.lock().await;
        let mut next = stored.clone();
        next.set(room, mute, wall_clock());
        let sealed = serde_json::to_vec(&next)
            .ok()
            .and_then(|json| seal(self.key.as_bytes(), Purpose::Mutes, &json).ok());
        let written = match sealed {
            Some(bytes) => self
                .client
                .state_store()
                .set_custom_value(MUTES_KEY, bytes)
                .await
                .is_ok(),
            None => false,
        };
        log_events::ended!(
            written, info | warn,
            name: log_events::ACCOUNT_MUTES_KEPT,
            written
        );
        if written {
            self.tell(&next);
            *stored = next;
        }
        written
    }

    /// What notifies about the message at `row` of an open timeline whose
    /// rows were made with `generation`.
    pub async fn message(
        &self,
        room: RoomKey,
        row: RowKey,
        timeline: &Timeline,
        generation: u64,
    ) -> Option<MessageNotifies> {
        let items = timeline.items().await;
        let item = items
            .iter()
            .find(|item| self.keys.row(room, generation, item) == row)?
            .as_event()?;
        let event = item.event_id()?;
        let own = item.is_own();
        // The rules are asked about the message in clear. One that is not
        // decrypted would only match the rule for encrypted events, which
        // says nothing about the message.
        let encrypted = item.content().is_unable_to_decrypt();
        let level = self.levels.of(timeline.room()).await;
        let mentions = self.levels.mentions(timeline.room()).await;
        let (rule, everyone) = match (item.original_json(), level) {
            (Some(json), Some(level)) if !encrypted => {
                let room = timeline.room();
                self.rule(room, level.level, mentions, json).await
            }
            _ => (PushRule::Unknown, false),
        };
        Some(MessageNotifies {
            event: self
                .ids
                .as_ref()
                .map(|ids| ids.event(timeline.room().room_id(), event)),
            own,
            rule,
            level,
            everyone: everyone.then_some(mentions),
        })
    }

    /// What the push rule that matches `event` means in a room of this level
    /// where `@room` counts as `mentions`, from the rules and the room as the
    /// account has them stored; and whether the message is to everyone in the
    /// room alone (NL-10).
    async fn rule(
        &self,
        room: &Room,
        level: Level,
        mentions: RoomMentions,
        event: &Raw<AnySyncTimelineEvent>,
    ) -> (PushRule, bool) {
        let Some(matches) = levels::matches(room, event).await else {
            return (PushRule::Unknown, false);
        };
        let (counts, everyone) = matches.weighed(mentions);
        let in_thread = thread_rules_apply(
            notify::thread_root(event).is_some(),
            self.threads.room(self.keys.room(room.room_id())),
            self.threads.get(),
        );
        let rule = why_rule(level, counts.rule, counts.predefined, in_thread);
        (rule, everyone)
    }

    /// What notifies in a room now.
    pub async fn room(&self, room: RoomKey) -> Option<RoomNotifies> {
        let room = self.client.get_room(&self.keys.room_id(room)?)?;
        let settings = notify::settings_of(&self.client, self.acct, self.lookups.as_ref(), &room)
            .await
            .ok()
            .map(|read| (read.as_read.settings, read.hours));
        let level = self.levels.of(&room).await;
        let push = match level {
            Some(level) => room_push(level.level, self.all_off().await),
            None => RoomPush::Unknown,
        };
        Some(RoomNotifies {
            push,
            level,
            settings,
        })
    }

    /// What decides the level of a room now.
    pub async fn level(&self, room: RoomKey) -> Option<LevelFacts> {
        let room = self.client.get_room(&self.keys.room_id(room)?)?;
        self.levels.facts(&room).await
    }

    /// Whether the account's master rule turns every notification off;
    /// `None` where the rules cannot be read.
    async fn all_off(&self) -> Option<bool> {
        let rules = self.client.account().push_rules().await.ok()?;
        let master = PredefinedOverrideRuleId::Master;
        rules
            .get(SdkRuleKind::Override, master.as_str())
            .map(|rule| rule.enabled() && !rule.triggers_notification())
    }
}

/// The mutes where the sealed value could not be read or opened: none
/// (D340). Said in the log, since a mute is lost with it.
fn unreadable(reason: &'static str) -> Stored {
    tracing::warn!(name: log_events::ACCOUNT_MUTES_UNREADABLE, reason);
    Stored::default()
}

/// The context push rules are asked in, from local state alone:
/// `Room::push_context` asks the homeserver for its features first, and can
/// ask it for a thread's subscription. `None` where the room does not hold
/// the account's own member, as the SDK has it.
pub(super) async fn push_context(room: &Room) -> Option<PushConditionRoomCtx> {
    let own = room.own_user_id();
    let name = room
        .get_member_no_sync(own)
        .await
        .ok()
        .flatten()?
        .name()
        .to_owned();
    let mut context = PushConditionRoomCtx::new(
        room.room_id().to_owned(),
        UInt::new(room.active_members_count()).unwrap_or(UInt::MAX),
        own.to_owned(),
        name,
    );
    context.power_levels = room.power_levels().await.ok().map(Into::into);
    Some(context)
}

/// A push rule in the core's plain facts; `None` for one of a kind that
/// kyubi does not know.
pub(super) fn rule_facts(rule: AnyPushRuleRef<'_>, room: &RoomId) -> Option<RuleFacts> {
    let kind = match rule {
        AnyPushRuleRef::Override(_) => RuleKind::Override,
        AnyPushRuleRef::Content(_) => RuleKind::Content,
        AnyPushRuleRef::PostContent(_) => RuleKind::PostContent,
        AnyPushRuleRef::Room(_) => RuleKind::Room,
        AnyPushRuleRef::Sender(_) => RuleKind::Sender,
        AnyPushRuleRef::Underride(_) => RuleKind::Underride,
        _ => return None,
    };
    let known = match PredefinedOverrideRuleId::from(rule.rule_id()) {
        PredefinedOverrideRuleId::Master => KnownRule::Master,
        PredefinedOverrideRuleId::SuppressNotices => KnownRule::Notice,
        PredefinedOverrideRuleId::SuppressEdits => KnownRule::Edit,
        PredefinedOverrideRuleId::Reaction => KnownRule::Reaction,
        PredefinedOverrideRuleId::MemberEvent => KnownRule::Membership,
        _ => KnownRule::Other,
    };
    let names_the_room = match rule {
        AnyPushRuleRef::Override(rule)
        | AnyPushRuleRef::PostContent(rule)
        | AnyPushRuleRef::Underride(rule) => rule.conditions.iter().any(|condition| {
            matches!(
                condition,
                PushCondition::EventMatch(data)
                    if data.key == "room_id" && data.pattern == room.as_str()
            )
        }),
        AnyPushRuleRef::Room(rule) => rule.rule_id == room,
        _ => false,
    };
    Some(RuleFacts {
        kind,
        known,
        names_the_room,
        notifies: rule.triggers_notification(),
    })
}

/// The quiet hours' settings, in the order [`hours`] takes their values.
pub(super) const KEYS: [&str; 5] = [
    "notifications.quiet.hours",
    "notifications.quiet.from",
    "notifications.quiet.to",
    "notifications.quiet.days",
    "notifications.quiet.whole_days",
];

/// The quiet hours of an account without a settings route: none.
pub(super) const OFF: QuietHours = QuietHours {
    on: false,
    from: 0,
    to: 0,
    days: [false; 7],
    whole_days: [false; 7],
};

/// The quiet hours from the values of [`KEYS`], in their order; `None`
/// where one is missing or is no value the setting has.
pub(super) fn hours(values: &[Option<Value>]) -> Option<QuietHours> {
    let value = |at: usize| values.get(at).and_then(Option::as_ref);
    Some(QuietHours {
        on: value(0)?.as_bool()?,
        from: minute_of_day(value(1)?.as_str()?)?,
        to: minute_of_day(value(2)?.as_str()?)?,
        days: weekdays(value(3)?)?,
        whole_days: weekdays(value(4)?)?,
    })
}

/// The minute of the day a time such as `22:00` names, 0 to 1,439.
#[must_use]
pub fn minute_of_day(text: &str) -> Option<u16> {
    let digit = |byte: u8| byte.is_ascii_digit().then(|| u16::from(byte - b'0'));
    let &[h, hh, b':', m, mm] = text.as_bytes() else {
        return None;
    };
    let hour = digit(h)? * 10 + digit(hh)?;
    let minute = digit(m)? * 10 + digit(mm)?;
    (hour < 24 && minute < 60).then_some(hour * 60 + minute)
}

/// A set of weekdays as the core takes it, Monday first.
fn weekdays(value: &Value) -> Option<[bool; 7]> {
    let mut days = [false; 7];
    for day in value.as_array()? {
        let at = match day.as_str()? {
            "monday" => 0,
            "tuesday" => 1,
            "wednesday" => 2,
            "thursday" => 3,
            "friday" => 4,
            "saturday" => 5,
            "sunday" => 6,
            _ => return None,
        };
        *days.get_mut(at)? = true;
    }
    Some(days)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{KEYS, MUTES_KEY, hours, minute_of_day};

    /// Every time of day reads as its minute, and nothing else reads as a
    /// time: what the settings' schema lets through and more.
    #[test]
    fn a_time_of_day_is_its_minute() {
        for hour in 0..24_u16 {
            for minute in 0..60_u16 {
                assert_eq!(
                    minute_of_day(&format!("{hour:02}:{minute:02}")),
                    Some(hour * 60 + minute)
                );
            }
        }
        for wrong in [
            "",
            "8:00",
            "08:0",
            "24:00",
            "08:60",
            "08-00",
            "08:00 ",
            "ab:cd",
            "0é:00",
            "٠٨:٠٠",
        ] {
            assert_eq!(minute_of_day(wrong), None, "{wrong}");
        }
    }

    /// The five values convert in the order they are asked for, days with
    /// Monday first; one that is missing or wrong gives none at all (D341).
    #[test]
    fn quiet_hours_are_read_whole_or_not_at_all() {
        let good = [
            json!(true),
            json!("22:00"),
            json!("08:15"),
            json!(["sunday", "monday"]),
            json!(["saturday"]),
        ];
        assert_eq!(KEYS.len(), good.len());
        let values: Vec<Option<Value>> = good.iter().cloned().map(Some).collect();
        let read = hours(&values).expect("they read");
        assert!(read.on);
        assert_eq!((read.from, read.to), (1_320, 495));
        assert_eq!(read.days, [true, false, false, false, false, false, true]);
        assert_eq!(
            read.whole_days,
            [false, false, false, false, false, true, false]
        );
        for at in 0..values.len() {
            for wrong in [
                None,
                Some(json!(7)),
                Some(json!("Monday")),
                Some(json!([7])),
            ] {
                let mut values = values.clone();
                values[at] = wrong;
                assert_eq!(hours(&values), None, "value {at}");
            }
            assert_eq!(hours(&values[..at]), None);
        }
    }

    /// The store's key names no identifier and not the client (D23).
    #[test]
    fn the_mutes_key_names_nothing() {
        let key = std::str::from_utf8(MUTES_KEY).expect("ASCII");
        assert!(!key.contains(['!', '$', '@']) && !key.contains("kyubi"));
    }
}
