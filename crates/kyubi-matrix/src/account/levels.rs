// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The notification levels in the account actor (D500 to D502;
//! [accounts-and-crypto.md, Notifications and unread counts](../../../docs/accounts-and-crypto.md#notifications-and-unread-counts);
//! [verification.md §117](../../../docs/verification.md#117-notification-levels)).
//!
//! Which level a room has, and what it lets through, are the core's
//! (`kyubi_core::levels`). This file reads what the core is asked with: what
//! `notifications.messages.level` is in each room and whether the room sets it itself
//! (the settings store, over the route of D54), whether the room is direct,
//! and the account's push rules as the client has them stored. [`matches()`]
//! asks those rules about one message, without the rules that another client
//! made for its room alone and with the default rules for ordinary messages
//! turned on, since the level says what those would.
//!
//! `LevelWatch` keeps the level of every joined room up to date, and in
//! which of them a message to everyone is an ordinary one (D506,
//! [`super::everyone`]), and tells the UI with [`AccountEvent::Levels`] and
//! [`AccountEvent::RoomMentions`]. Everything is read from local
//! state: no request is made, and nothing is written to the homeserver.
//!
//! Room IDs and rule IDs never leave this file, and none is logged.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use kyubi_core::gate::SettingsMemo;
use kyubi_core::levels::everyone::RoomMentions;
use kyubi_core::levels::{Level, LevelFacts, RoomLevel, room_level};
use kyubi_core::quiet::RoomMode;
use matrix_sdk::ruma::events::AnySyncTimelineEvent;
use matrix_sdk::ruma::events::direct::DirectEvent;
use matrix_sdk::ruma::events::push_rules::PushRulesEvent;
use matrix_sdk::ruma::push::{
    Action, PredefinedUnderrideRuleId, PushCondition, RuleKind as SdkRuleKind, Ruleset,
};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedRoomId, RoomId};
use matrix_sdk::sync::RoomUpdates;
use matrix_sdk::{Client, Room};
use serde_json::Value;
use tokio::sync::{Mutex as AsyncMutex, broadcast, mpsc, watch};
use tokio::task::JoinHandle;
use tracing::Instrument as _;

use super::actor::AccountEvent;
use super::everyone::{Asking, Matches, ROOM_MENTIONS, room_mentions_named};
use super::room_settings::{ManyInputs, RoomSettingsLookups, RoomsOwn, read_inputs};
use super::rows::{Keys, RoomKey};
use crate::log_events;
use crate::storage::AcctId;

/// The setting of a room's level (D500).
pub const LEVEL: &str = "notifications.messages.level";
/// The one of direct rooms' (D500).
pub const DIRECT_LEVEL: &str = "notifications.messages.direct_level";

/// Whether a room follows the level that another client set for it (D1444).
pub const FOLLOW: &str = "notifications.messages.follow_other_apps";

/// A level by the name `notifications.messages.level` gives it.
#[must_use]
pub fn level_named(name: &str) -> Option<Level> {
    match name {
        "all" => Some(Level::All),
        "mentions" => Some(Level::Mentions),
        "quiet" => Some(Level::Quiet),
        "mute" => Some(Level::Mute),
        _ => None,
    }
}

/// What `notifications.messages.direct_level` says: a level, or none where direct
/// rooms have none of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DirectLevel(Option<Level>);

/// Reads `notifications.messages.direct_level`; `None` for no value it has.
fn direct_level(value: Option<&Value>) -> Option<DirectLevel> {
    match value?.as_str()? {
        "same" => Some(DirectLevel(None)),
        name => level_named(name).map(|level| DirectLevel(Some(level))),
    }
}

/// What the settings say for some rooms.
struct Answer {
    /// `notifications.messages.level` in each room, and whether the room sets it.
    rooms: Vec<Option<RoomsOwn>>,
    /// What `@room` counts as in each room.
    mentions: Vec<RoomMentions>,
    /// Whether each room follows what another client set for it.
    follows: Vec<bool>,
    /// `notifications.messages.direct_level`.
    direct: Option<Level>,
    /// Whether `notifications.messages.level` is `mute` in the account as a whole.
    muted: bool,
}

/// What the core is asked with for the room at place `at` of the answer.
fn facts_of(
    answer: &Answer,
    at: usize,
    rule: Option<RoomMode>,
    direct: bool,
) -> Option<LevelFacts> {
    let own = answer.rooms.get(at)?.as_ref()?;
    let level = level_named(own.value.as_str()?)?;
    Some(LevelFacts {
        own: own.own.then_some(level),
        rule,
        follows: *answer.follows.get(at)?,
        direct,
        direct_level: answer.direct,
        outer: level,
        account_muted: answer.muted,
        pinned: own.locked,
    })
}

/// Whether a room follows other clients, by the store's answer for it: it
/// does where that could not be read, as it does by default.
fn follows_of(own: Option<&RoomsOwn>) -> bool {
    own.and_then(|own| own.value.as_bool()).unwrap_or(true)
}

/// What `@room` counts as by the store's answer for a room: a mention where
/// it could not be read.
fn mentions_of(own: Option<&RoomsOwn>) -> RoomMentions {
    own.and_then(|own| room_mentions_named(own.value.as_str()?))
        .unwrap_or(RoomMentions::Mention)
}

/// What is known of a room.
#[derive(Clone, Copy)]
struct Known {
    level: RoomLevel,
    mentions: RoomMentions,
}

/// The levels of an account's rooms. Clones share what the watch reported.
#[derive(Clone)]
pub struct Levels {
    client: Client,
    acct: AcctId,
    lookups: Option<RoomSettingsLookups>,
    /// Each joined room's level and what `@room` counts as there, as the
    /// watch reported them last.
    known: Arc<Mutex<HashMap<OwnedRoomId, Known>>>,
}

impl Levels {
    /// The levels of the account's rooms, none known yet. Without a settings
    /// route both settings have their registered defaults.
    #[must_use]
    pub fn new(client: Client, acct: AcctId, lookups: Option<RoomSettingsLookups>) -> Self {
        Self {
            client,
            acct,
            lookups,
            known: Arc::default(),
        }
    }

    fn all_known(&self) -> MutexGuard<'_, HashMap<OwnedRoomId, Known>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The level last reported for `room`.
    #[must_use]
    pub fn known(&self, room: &RoomId) -> Option<RoomLevel> {
        self.all_known().get(room).map(|known| known.level)
    }

    /// The level of `room`: the one last reported, or for a room that was in
    /// no report yet what the settings say now. `None` where they could not
    /// be read.
    pub async fn of(&self, room: &Room) -> Option<RoomLevel> {
        Some(self.read(room).await?.level)
    }

    /// What `@room` counts as in `room`, read as [`Self::of`] is: a mention
    /// where the settings could not be read.
    pub async fn mentions(&self, room: &Room) -> RoomMentions {
        let read = self.read(room).await;
        read.map_or(RoomMentions::Mention, |known| known.mentions)
    }

    async fn read(&self, room: &Room) -> Option<Known> {
        let known = self.all_known().get(room.room_id()).copied();
        if known.is_some() {
            return known;
        }
        let (facts, mentions) = self.read_facts(room).await?;
        Some(Known {
            level: room_level(facts),
            mentions,
        })
    }

    /// What decides the level of `room` now, for its menu. Where the room
    /// sets a level itself, `outer` is that one: the settings' own report has
    /// what is under it. `None` where something could not be read.
    pub async fn facts(&self, room: &Room) -> Option<LevelFacts> {
        Some(self.read_facts(room).await?.0)
    }

    async fn read_facts(&self, room: &Room) -> Option<(LevelFacts, RoomMentions)> {
        let inputs = ManyInputs::from(read_inputs(&self.client, room).await);
        let answer = self.ask(&inputs).await?;
        let rules = self.client.account().push_rules().await.ok()?;
        let rule = room_modes(&rules).get(room.room_id()).copied();
        let direct = room.is_direct().await.unwrap_or(false);
        Some((
            facts_of(&answer, 0, rule, direct)?,
            *answer.mentions.first()?,
        ))
    }

    /// What the settings say for the rooms of `inputs`; `None` where nothing
    /// answers, or `notifications.messages.direct_level` or the account's own level
    /// could not be read.
    async fn ask(&self, inputs: &ManyInputs) -> Option<Answer> {
        let Some(lookups) = &self.lookups else {
            let default = RoomsOwn {
                value: Value::from("mentions"),
                own: false,
                locked: false,
                certain: true,
            };
            return Some(Answer {
                rooms: vec![Some(default); inputs.len()],
                mentions: vec![RoomMentions::Mention; inputs.len()],
                follows: vec![true; inputs.len()],
                direct: Some(Level::All),
                muted: false,
            });
        };
        let account = self.acct.to_string();
        let rooms = lookups.ask_rooms(&account, inputs, LEVEL).await?;
        let mentions = lookups.ask_rooms(&account, inputs, ROOM_MENTIONS).await?;
        let follows = lookups.ask_rooms(&account, inputs, FOLLOW).await?;
        let whole = lookups
            .ask_account(&account, &[DIRECT_LEVEL.to_owned(), LEVEL.to_owned()])
            .await?;
        let level = level_named(whole.get(1)?.as_ref()?.as_str()?)?;
        Some(Answer {
            rooms,
            mentions: mentions
                .iter()
                .map(|own| mentions_of(own.as_ref()))
                .collect(),
            follows: follows.iter().map(|own| follows_of(own.as_ref())).collect(),
            direct: direct_level(whole.first()?.as_ref())?.0,
            muted: level == Level::Mute,
        })
    }
}

/// The room a condition is about, if it is `room_id` alone.
pub(super) fn only_room(conditions: &[PushCondition]) -> Option<OwnedRoomId> {
    match conditions {
        [PushCondition::EventMatch(data)] if data.key == "room_id" => {
            OwnedRoomId::try_from(data.pattern.as_str()).ok()
        }
        _ => None,
    }
}

/// What the account's push rules set for single rooms, as another client
/// writes it: an override whose only condition is the room, and before that
/// a rule of the room kind, each while it is on.
fn room_modes(rules: &Ruleset) -> HashMap<OwnedRoomId, RoomMode> {
    let notifies = |actions: &[Action]| actions.iter().any(Action::should_notify);
    let mut modes = HashMap::new();
    for rule in rules.room.iter().filter(|rule| rule.enabled) {
        let mode = if notifies(&rule.actions) {
            RoomMode::Every
        } else {
            RoomMode::Mentions
        };
        modes.insert(rule.rule_id.clone(), mode);
    }
    // The first override that matches counts, so the last is put in first.
    for rule in rules.override_.iter().filter(|rule| rule.enabled).rev() {
        if let Some(room) = only_room(&rule.conditions) {
            let mode = if notifies(&rule.actions) {
                RoomMode::Every
            } else {
                RoomMode::Nothing
            };
            modes.insert(room, mode);
        }
    }
    modes
}

/// The account's rules as a level asks them: without those for one room
/// alone, and with the default rules for ordinary messages on and notifying,
/// whatever another client made of them.
pub(super) fn without_modes(mut rules: Ruleset) -> Ruleset {
    rules.room.clear();
    rules
        .override_
        .retain(|rule| only_room(&rule.conditions).is_none());
    for id in [
        PredefinedUnderrideRuleId::RoomOneToOne,
        PredefinedUnderrideRuleId::EncryptedRoomOneToOne,
        PredefinedUnderrideRuleId::Message,
        PredefinedUnderrideRuleId::Encrypted,
        PredefinedUnderrideRuleId::PollStart,
        PredefinedUnderrideRuleId::PollStartOneToOne,
    ] {
        let kind = SdkRuleKind::Underride;
        // One the homeserver does not have stays away.
        let _missing = rules.set_enabled(kind.clone(), &id, true);
        let _missing = rules.set_actions(kind, &id, vec![Action::Notify]);
    }
    rules
}

/// Asks the account's push rules about `event`, in clear, with their rules
/// for `@room` and without. `None` where the rules or the account's own
/// member of the room cannot be read, and for a rule of a kind that kyubi
/// does not know.
pub async fn matches(room: &Room, event: &Raw<AnySyncTimelineEvent>) -> Option<Matches> {
    Asking::read(room).await?.about(event).await
}

/// The watch of every joined room's level, and the task that keeps it up to
/// date.
pub(super) struct LevelWatch {
    reporter: Arc<Reporter>,
    task: JoinHandle<()>,
}

/// What a report takes.
struct Reporter {
    levels: Levels,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    /// The settings generation, bumped when the settings changed.
    refresh: watch::Receiver<u64>,
    /// Held while a report is made, so that reports are sent in the order
    /// the store answered them.
    state: AsyncMutex<State>,
}

/// What the reports are made of.
struct State {
    /// The rooms and what decides their settings, as last read.
    inputs: ManyInputs,
    /// The rooms' modes on the homeserver, as last read.
    modes: HashMap<OwnedRoomId, RoomMode>,
    /// The store's last answer, in the order of `asked`.
    answer: Option<Answer>,
    /// The inputs it was given for.
    asked: Option<ManyInputs>,
    /// The generation it was given at, as the core keeps it (GT-10).
    memo: SettingsMemo,
    /// What was told last; `None` before the first report.
    told: Option<BTreeMap<OwnedRoomId, RoomLevel>>,
    /// The rooms told last as those where `@room` is an ordinary message;
    /// `None` before the first report.
    told_ordinary: Option<BTreeSet<OwnedRoomId>>,
    /// What was told last of whether the account's own level mutes it;
    /// `None` before the first report, since the UI may still know the last
    /// session's.
    told_muted: Option<bool>,
}

/// What may have changed since the last report.
enum Changed {
    /// The settings.
    Settings,
    /// These rooms, by a sync.
    Rooms(Vec<OwnedRoomId>),
    /// The push rules, or which rooms are direct, or anything.
    Everything,
}

impl Reporter {
    /// Reads what changed, and tells the UI every room's level where one
    /// did. Whether anyone still hears it.
    async fn report(&self, changed: Changed) -> bool {
        let client = &self.levels.client;
        let mut state = self.state.lock().await;
        let state = &mut *state;
        match changed {
            Changed::Settings => {}
            Changed::Rooms(rooms) => state.inputs.update(client, &rooms).await,
            Changed::Everything => {
                state.inputs = ManyInputs::read(client).await;
                if let Ok(rules) = client.account().push_rules().await {
                    state.modes = room_modes(&rules);
                }
            }
        }
        let generation = *self.refresh.borrow();
        let same_inputs = state.asked.as_ref() == Some(&state.inputs);
        if state.memo.lookup_due(same_inputs, generation) {
            let answer = self.levels.ask(&state.inputs).await;
            state.memo.after_lookup(answer.is_some(), generation);
            if answer.is_some() {
                state.answer = answer;
                state.asked = Some(state.inputs.clone());
            }
        }
        let (Some(answer), Some(asked)) = (&state.answer, &state.asked) else {
            return !self.events.is_closed();
        };
        if state.told_muted != Some(answer.muted) {
            state.told_muted = Some(answer.muted);
            let muted = AccountEvent::AccountMuted(answer.muted);
            if self.events.send(muted).is_err() {
                return false;
            }
        }
        let ordinary: BTreeSet<OwnedRoomId> = asked
            .rooms()
            .zip(&answer.mentions)
            .filter(|(_, mentions)| **mentions == RoomMentions::Ordinary)
            .map(|((room, _), _)| room.to_owned())
            .collect();
        let levels: BTreeMap<OwnedRoomId, RoomLevel> = asked
            .rooms()
            .enumerate()
            .filter_map(|(at, (room, direct))| {
                let rule = state.modes.get(room).copied();
                let facts = facts_of(answer, at, rule, direct)?;
                Some((room.to_owned(), room_level(facts)))
            })
            .collect();
        *self.levels.all_known() = levels
            .iter()
            .map(|(room, level)| {
                let mentions = if ordinary.contains(room) {
                    RoomMentions::Ordinary
                } else {
                    RoomMentions::Mention
                };
                let level = *level;
                (room.clone(), Known { level, mentions })
            })
            .collect();
        if state.told_ordinary.as_ref() != Some(&ordinary) {
            let rooms = ordinary.iter().map(|room| self.keys.room(room)).collect();
            state.told_ordinary = Some(ordinary);
            if self.events.send(AccountEvent::RoomMentions(rooms)).is_err() {
                return false;
            }
        }
        if state.told.as_ref() == Some(&levels) {
            return !self.events.is_closed();
        }
        let told: Vec<(RoomKey, RoomLevel)> = levels
            .iter()
            .map(|(room, level)| (self.keys.room(room), *level))
            .collect();
        state.told = Some(levels);
        tracing::debug!(name: log_events::ACCOUNT_LEVELS_REPORTED, rooms = told.len());
        self.events.send(AccountEvent::Levels(told)).is_ok()
    }
}

/// The rooms a sync's changes are about.
pub(super) fn touched(updates: &RoomUpdates) -> Vec<OwnedRoomId> {
    let joined = updates.joined.keys();
    joined.chain(updates.left.keys()).cloned().collect()
}

impl LevelWatch {
    /// Reports the levels now, when `refresh` says that the settings
    /// changed, and when a sync changes what decides them.
    pub(super) fn start(
        levels: Levels,
        keys: Keys,
        events: mpsc::UnboundedSender<AccountEvent>,
        mut refresh: watch::Receiver<u64>,
    ) -> Self {
        let client = levels.client.clone();
        let mut updates = client.subscribe_to_all_room_updates();
        let (tell, mut account_data) = watch::channel(());
        let tell = Arc::new(tell);
        let rules = Arc::clone(&tell);
        let handlers = [
            client.add_event_handler(move |_: PushRulesEvent| {
                rules.send_replace(());
                std::future::ready(())
            }),
            client.add_event_handler(move |_: DirectEvent| {
                tell.send_replace(());
                std::future::ready(())
            }),
        ]
        .map(|handler| client.event_handler_drop_guard(handler));
        let reporter = Arc::new(Reporter {
            levels,
            keys,
            events,
            refresh: refresh.clone(),
            state: AsyncMutex::new(State {
                inputs: ManyInputs::default(),
                modes: HashMap::new(),
                answer: None,
                asked: None,
                memo: SettingsMemo::unasked(),
                told: None,
                told_ordinary: None,
                told_muted: None,
            }),
        });
        let watching = Arc::clone(&reporter);
        let task = tokio::spawn(
            async move {
                let _heard_until_the_end = handlers;
                refresh.mark_unchanged();
                let mut heard = watching.report(Changed::Everything).await;
                while heard {
                    heard = tokio::select! {
                        changed = refresh.changed() => {
                            changed.is_ok() && watching.report(Changed::Settings).await
                        }
                        changed = account_data.changed() => {
                            changed.is_ok() && watching.report(Changed::Everything).await
                        }
                        update = updates.recv() => match update {
                            Ok(update) => {
                                watching.report(Changed::Rooms(touched(&update))).await
                            }
                            Err(broadcast::error::RecvError::Lagged(_)) => {
                                watching.report(Changed::Everything).await
                            }
                            Err(broadcast::error::RecvError::Closed) => false,
                        },
                    };
                }
            }
            .in_current_span(),
        );
        Self { reporter, task }
    }

    /// Reports now, unless the task has since the last change of the
    /// settings: the interface has the report of a change before the change
    /// is answered.
    pub(super) async fn report(&self) {
        let _heard = self.reporter.report(Changed::Settings).await;
    }

    /// Ends the watch and waits until its task has let go of the client.
    pub(super) async fn stop(mut self) {
        self.task.abort();
        let _aborted = (&mut self.task).await;
    }
}

impl Drop for LevelWatch {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use kyubi_core::levels::{LevelFrom, unset};
    use matrix_sdk::ruma::events::AnySyncStateEvent;
    use matrix_sdk::ruma::{RoomVersionId, room_id, user_id};
    use matrix_sdk::test_utils::mocks::MatrixMockServer;
    use matrix_sdk_test::JoinedRoomBuilder;
    use matrix_sdk_test::event_factory::EventFactory;
    use serde_json::json;

    use super::*;
    use crate::account::room_settings::RoomRequest;

    /// The server's default rules with `extra` ones by kind.
    fn rules(extra: &Value) -> Ruleset {
        let mut rules = serde_json::to_value(Ruleset::server_default(user_id!("@me:hs.test")))
            .expect("the defaults");
        for (kind, more) in extra.as_object().expect("kinds") {
            let list = rules[kind].as_array().cloned().unwrap_or_default();
            let more = more.as_array().cloned().expect("a list");
            rules[kind] = more.into_iter().chain(list).collect();
        }
        serde_json::from_value(rules).expect("a rule set")
    }

    /// What another client sets for a room is read from the two forms that
    /// clients write, while the rule is on. A rule with more conditions than
    /// the room is not one of the room's.
    #[test]
    fn a_room_s_mode_is_read_from_the_rules_for_it_alone() {
        let room = |id: &str, enabled: bool, actions: Value| json!({ "rule_id": id, "default": false, "enabled": enabled, "actions": actions });
        let over = |id: &str, enabled: bool, more: Option<Value>| {
            let mut conditions =
                vec![json!({ "kind": "event_match", "key": "room_id", "pattern": id })];
            conditions.extend(more);
            json!({ "rule_id": format!("rule {id}"), "default": false, "enabled": enabled,
                "conditions": conditions, "actions": [] })
        };
        let from_someone =
            json!({ "kind": "event_match", "key": "sender", "pattern": "@x:hs.test" });
        let rules = rules(&json!({
            "room": [
                room("!every:hs.test", true, json!(["notify"])),
                room("!mentions:hs.test", true, json!([])),
                room("!off:hs.test", false, json!([])),
                room("!muted:hs.test", true, json!(["notify"])),
            ],
            "override": [
                over("!muted:hs.test", true, None),
                over("!unmuted:hs.test", false, None),
                over("!partly:hs.test", true, Some(from_someone)),
            ],
        }));
        let modes = room_modes(&rules);
        let expected = HashMap::from([
            (room_id!("!every:hs.test").to_owned(), RoomMode::Every),
            (room_id!("!mentions:hs.test").to_owned(), RoomMode::Mentions),
            (room_id!("!muted:hs.test").to_owned(), RoomMode::Nothing),
        ]);
        assert_eq!(modes, expected);
        let left = without_modes(rules);
        assert!(room_modes(&left).is_empty() && left.room.is_empty());
        assert!(
            left.get(SdkRuleKind::Override, "rule !partly:hs.test")
                .is_some()
        );
    }

    /// The default rules for ordinary messages are asked as if they were on,
    /// and the others are left as they are.
    #[test]
    fn the_rules_for_ordinary_messages_are_turned_on() {
        let mut rules = rules(&json!({}));
        let message = PredefinedUnderrideRuleId::Message;
        let call = PredefinedUnderrideRuleId::Call;
        let kind = SdkRuleKind::Underride;
        let poll = PredefinedUnderrideRuleId::PollStart;
        for id in [&message, &poll, &call] {
            rules
                .set_enabled(kind.clone(), id, false)
                .expect("a default rule");
            rules
                .set_actions(kind.clone(), id, Vec::new())
                .expect("a default rule");
        }
        let rules = without_modes(rules);
        let on = |id: &PredefinedUnderrideRuleId| {
            let rule = rules.get(kind.clone(), id).expect("a default rule");
            rule.enabled() && rule.triggers_notification()
        };
        assert!(on(&message) && on(&poll));
        assert!(!on(&call));
    }

    /// The levels the watch reported, told by room; `None` after a quiet
    /// while.
    async fn told(
        rx: &mut mpsc::UnboundedReceiver<AccountEvent>,
        keys: &Keys,
    ) -> Option<Vec<(OwnedRoomId, RoomLevel)>> {
        let event = tokio::time::timeout(Duration::from_secs(2), rx.recv()).await;
        let Ok(Some(AccountEvent::Levels(levels))) = event else {
            return None;
        };
        let rooms = levels.into_iter();
        Some(
            rooms
                .filter_map(|(key, level)| Some((keys.room_id(key)?, level)))
                .collect(),
        )
    }

    /// What the watch says next of whether the account itself is muted;
    /// `None` if that is something else or nothing.
    async fn account_muted(rx: &mut mpsc::UnboundedReceiver<AccountEvent>) -> Option<bool> {
        match tokio::time::timeout(Duration::from_secs(2), rx.recv()).await {
            Ok(Some(AccountEvent::AccountMuted(muted))) => Some(muted),
            _ => None,
        }
    }

    /// The rooms where `@room` is an ordinary message, as the watch says next;
    /// `None` if that is something else or nothing.
    async fn ordinary(
        rx: &mut mpsc::UnboundedReceiver<AccountEvent>,
        keys: &Keys,
    ) -> Option<Vec<OwnedRoomId>> {
        match tokio::time::timeout(Duration::from_secs(2), rx.recv()).await {
            Ok(Some(AccountEvent::RoomMentions(rooms))) => {
                rooms.into_iter().map(|room| keys.room_id(room)).collect()
            }
            _ => None,
        }
    }

    /// The watch of a client's levels reports them when it starts, after a
    /// change of the settings and before that is answered, and when a sync
    /// brings a room, a rule for one, a direct room or a space above one. It
    /// says nothing where no level changed, and whether the account itself is
    /// muted only when that changes. The store here gives a room the
    /// level of `outer`, and "Mute" to one with a parent that counts. It says
    /// where `@room` is an ordinary message likewise, only when that changes.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_watch_reports_the_levels_as_they_change() {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        let own = client.user_id().expect("logged in").to_owned();
        let (one, two) = (room_id!("!one:hs.test"), room_id!("!two:hs.test"));
        let space = room_id!("!space:hs.test");
        let factory = EventFactory::new().sender(&own);
        server.sync_room(&client, JoinedRoomBuilder::new(one)).await;

        let outer = Arc::new(Mutex::new("mentions"));
        let now = Arc::clone(&outer);
        let everyone = Arc::new(Mutex::new("mention"));
        let counts = Arc::clone(&everyone);
        let following = Arc::new(Mutex::new(true));
        let follow = Arc::clone(&following);
        let (route, mut asked) = RoomSettingsLookups::channel();
        tokio::spawn(async move {
            while let Some(request) = asked.recv().await {
                match request {
                    RoomRequest::Rooms(lookup) if lookup.key == ROOM_MENTIONS => {
                        let answer = lookup.rooms.iter().map(|(id, _)| {
                            let value = if id == room_id!("!one:hs.test") {
                                *counts.lock().unwrap()
                            } else {
                                "mention"
                            };
                            Some(RoomsOwn {
                                value: Value::from(value),
                                own: false,
                                locked: false,
                                certain: true,
                            })
                        });
                        let _gone = lookup.reply.send(answer.collect());
                    }
                    RoomRequest::Rooms(lookup) if lookup.key == FOLLOW => {
                        let answer = lookup.rooms.iter().map(|_| {
                            Some(RoomsOwn {
                                value: Value::from(*follow.lock().unwrap()),
                                own: false,
                                locked: false,
                                certain: true,
                            })
                        });
                        let _gone = lookup.reply.send(answer.collect());
                    }
                    RoomRequest::Rooms(lookup) => {
                        assert_eq!(lookup.key, LEVEL);
                        let above = |id: &RoomId| {
                            let mut rooms = lookup.graph.rooms.iter();
                            rooms.any(|facts| {
                                facts.id == id.as_bytes()
                                    && facts.parents.iter().any(|p| p.sender_level >= 50)
                            })
                        };
                        let levels = lookup.rooms.iter().map(|(id, _)| {
                            let muted = above(id);
                            let level = if muted { "mute" } else { *now.lock().unwrap() };
                            Some(RoomsOwn {
                                value: Value::from(level),
                                own: false,
                                locked: false,
                                certain: true,
                            })
                        });
                        let _gone = lookup.reply.send(levels.collect());
                    }
                    RoomRequest::Lookup(lookup) => {
                        assert_eq!(lookup.keys, [DIRECT_LEVEL, LEVEL]);
                        let whole = *now.lock().unwrap();
                        let _gone = lookup
                            .reply
                            .send(vec![Some(json!("all")), Some(json!(whole))]);
                    }
                    _ => {}
                }
            }
        });
        let keys = Keys::default();
        let (events, mut rx) = mpsc::unbounded_channel();
        let (generation, refresh) = watch::channel(0_u64);
        let levels = Levels::new(client.clone(), AcctId::new_random(), Some(route));
        let watch = LevelWatch::start(levels.clone(), keys.clone(), events, refresh);
        let at = |level, from| RoomLevel { level, from };
        let mentions = at(Level::Mentions, LevelFrom::Outer);
        let all = at(Level::All, LevelFrom::Outer);
        // The UI may still know what a session before this one said.
        assert_eq!(account_muted(&mut rx).await, Some(false));
        assert_eq!(ordinary(&mut rx, &keys).await, Some(vec![]));
        assert_eq!(
            told(&mut rx, &keys).await,
            Some(vec![(one.to_owned(), mentions)])
        );

        // A change of the settings is told by the time `report` returns.
        *outer.lock().unwrap() = "all";
        generation.send_modify(|at| *at += 1);
        watch.report().await;
        assert!(matches!(rx.try_recv(), Ok(AccountEvent::Levels(_))));
        assert_eq!(levels.known(one), Some(all));
        assert_eq!(told(&mut rx, &keys).await, None, "once");

        // What `@room` counts as changes alone, and by itself.
        for (counts, rooms) in [("message", vec![one.to_owned()]), ("mention", vec![])] {
            *everyone.lock().unwrap() = counts;
            generation.send_modify(|at| *at += 1);
            assert_eq!(ordinary(&mut rx, &keys).await, Some(rooms));
            let room = client.get_room(one).expect("the room");
            assert_eq!(
                Some(levels.mentions(&room).await),
                room_mentions_named(counts)
            );
        }
        assert_eq!(told(&mut rx, &keys).await, None, "the levels stay");

        // A room joined, one that says it is in a space the account is not in.
        let parent = Raw::<AnySyncStateEvent>::from_json_string(
            json!({
                "type": "m.space.parent", "state_key": space, "event_id": "$parent:hs.test",
                "sender": own, "origin_server_ts": 1_000, "content": { "via": ["hs.test"] },
            })
            .to_string(),
        );
        let joined = JoinedRoomBuilder::new(two).add_state_event(parent.expect("a state event"));
        server.sync_room(&client, joined).await;
        let both = vec![(one.to_owned(), all), (two.to_owned(), all)];
        assert_eq!(told(&mut rx, &keys).await, Some(both));

        // The space joined: now what the room says of it holds.
        let joined = JoinedRoomBuilder::new(space)
            .add_state_event(factory.create(&*own, RoomVersionId::V12).with_space_type());
        server.sync_room(&client, joined).await;
        let muted = at(Level::Mute, LevelFrom::Outer);
        let below = vec![(one.to_owned(), all), (two.to_owned(), muted)];
        assert_eq!(told(&mut rx, &keys).await, Some(below));

        // A rule another client makes for a room, and a room made direct.
        let rules = rules(&json!({ "room": [{ "rule_id": two, "default": false,
            "enabled": true, "actions": [] }] }));
        let rules = json!({ "type": "m.push_rules", "content": { "global": rules } });
        let run = |data: Value| {
            server.mock_sync().ok_and_run(&client, move |builder| {
                builder.add_custom_global_account_data(data);
            })
        };
        run(rules).await;
        let ruled = at(Level::Mentions, LevelFrom::Homeserver);
        let after = vec![(one.to_owned(), all), (two.to_owned(), ruled)];
        assert_eq!(told(&mut rx, &keys).await, Some(after));
        run(json!({ "type": "m.direct", "content": { "@x:hs.test": [one] } })).await;
        let direct = at(Level::All, LevelFrom::Direct);
        let after = vec![(one.to_owned(), direct), (two.to_owned(), ruled)];
        assert_eq!(told(&mut rx, &keys).await, Some(after));

        // What the other client set is left behind (D1444), and counts again.
        let room = client.get_room(two).expect("the room");
        for (on, level) in [(false, muted), (true, ruled)] {
            *following.lock().unwrap() = on;
            generation.send_modify(|at| *at += 1);
            let after = vec![(one.to_owned(), direct), (two.to_owned(), level)];
            assert_eq!(told(&mut rx, &keys).await, Some(after));
            let facts = levels.facts(&room).await.expect("they can be read");
            assert_eq!((facts.rule, facts.follows), (Some(RoomMode::Mentions), on));
            let unset = unset(facts);
            assert_eq!((unset.default, unset.other), (muted, Some(Level::Mentions)));
        }

        // The account muted: neither the direct room nor the one that has a
        // rule on the homeserver is spared (D504).
        *outer.lock().unwrap() = "mute";
        generation.send_modify(|at| *at += 1);
        assert_eq!(account_muted(&mut rx).await, Some(true));
        let silent = vec![(one.to_owned(), muted), (two.to_owned(), muted)];
        assert_eq!(told(&mut rx, &keys).await, Some(silent));
        watch.stop().await;
    }

    #[test]
    fn a_level_is_read_by_its_name() {
        assert!(level_named("quiet") == Some(Level::Quiet) && level_named("loud").is_none());
        let muted = DirectLevel(Some(Level::Mute));
        assert_eq!(direct_level(Some(&json!("same"))), Some(DirectLevel(None)));
        assert_eq!(direct_level(Some(&json!("mute"))), Some(muted));
        assert!(direct_level(Some(&json!(1))).is_none() && direct_level(None).is_none());
    }
}
