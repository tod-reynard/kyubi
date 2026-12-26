// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Messages to everyone in a room (`@room`), told apart from those that
//! mention the user (D506;
//! [accounts-and-crypto.md, Notifications and unread counts](../../../docs/accounts-and-crypto.md#notifications-and-unread-counts)).
//!
//! What such a message counts as is the core's
//! (`kyubi_core::levels::everyone`). This file asks the account's push rules
//! about it twice, with their rules for `@room` and without, and counts how
//! many of a room's or a thread's unread mentions matrix-sdk counted for
//! `@room` alone: it goes over the events of the event cache from the newest
//! back to the one the SDK's count rests on, as the SDK does (matrix-sdk
//! 0.20.1, `event_cache/caches/read_receipts.rs`). No request is made, and
//! nothing is logged.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use kyubi_core::levels::everyone::{RoomMentions, Verdict, counted_for_everyone, weigh};
use kyubi_core::levels::{Matched, matched};
use kyubi_core::quiet::RuleFacts;
use matrix_sdk::Room;
use matrix_sdk::deserialized_responses::TimelineEvent;
use matrix_sdk::ruma::events::AnySyncTimelineEvent;
use matrix_sdk::ruma::push::{
    Action, AnyPushRuleRef, PredefinedOverrideRuleId, PushConditionRoomCtx, Ruleset,
};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{EventId, OwnedEventId};
use matrix_sdk_base::read_receipts::ReadReceipts;
use matrix_sdk_ui::timeline::TimelineItem;
use serde_json::Value;

use super::levels::without_modes;
use super::mark_read::thread_root;
use super::quiet;

/// The setting of what `@room` counts as (D506).
pub const ROOM_MENTIONS: &str = "notifications.room_mentions";

/// The rules for a message to everyone in the room: the one of `m.mentions`,
/// and the one of the text that it took the place of (Matrix 1.7).
#[expect(
    deprecated,
    reason = "homeservers and older clients still have the rule for the text"
)]
const FOR_EVERYONE: [PredefinedOverrideRuleId; 2] = [
    PredefinedOverrideRuleId::IsRoomMention,
    PredefinedOverrideRuleId::RoomNotif,
];

/// What `@room` counts as, by the name [`ROOM_MENTIONS`] gives it.
#[must_use]
pub fn room_mentions_named(name: &str) -> Option<RoomMentions> {
    match name {
        "mention" => Some(RoomMentions::Mention),
        "message" => Some(RoomMentions::Ordinary),
        _ => None,
    }
}

/// What the account's push rules make of a message, apart from its room's
/// level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Match {
    /// The rule that matches it, if one does.
    pub rule: Option<RuleFacts>,
    /// Whether that is one of the specification's default rules.
    pub predefined: bool,
    /// Whether it highlights the message.
    pub highlight: bool,
}

impl Match {
    /// No rule matches.
    const NONE: Self = Self {
        rule: None,
        predefined: false,
        highlight: false,
    };

    /// What the message is by that rule (NL-2).
    #[must_use]
    pub fn matched(self) -> Matched {
        matched(self.rule, self.predefined)
    }

    /// The same in the core's terms.
    fn verdict(self) -> Verdict {
        Verdict {
            matched: self.matched(),
            highlight: self.highlight,
        }
    }
}

/// What the account's push rules make of a message, asked with their rules
/// for `@room` and without.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Matches {
    /// What all of them make of it.
    all: Match,
    /// Whether the rule that matches it is one for `@room`.
    to_everyone: bool,
    /// What they make of it without those; as `all` where none of those
    /// matches it.
    without: Match,
}

impl Matches {
    /// What no rule matches.
    const NONE: Self = Self {
        all: Match::NONE,
        to_everyone: false,
        without: Match::NONE,
    };

    /// What counts of the message, where `@room` counts as `setting`, and
    /// whether it is to everyone in the room alone (NL-8).
    #[must_use]
    pub fn weighed(self, setting: RoomMentions) -> (Match, bool) {
        let weight = weigh(
            setting,
            self.to_everyone,
            self.all.verdict(),
            self.without.verdict(),
        );
        let counts = if weight.without {
            self.without
        } else {
            self.all
        };
        (counts, weight.everyone)
    }

    /// Whether the rules leave the message out whatever `@room` counts as.
    #[must_use]
    pub fn left_out(self) -> bool {
        self.all.matched() == Matched::Nothing && self.without.matched() == Matched::Nothing
    }

    /// Whether the message, which a count of mentions holds, is in it for
    /// `@room` alone (NL-9).
    fn counted_for_everyone(self) -> bool {
        counted_for_everyone(true, self.to_everyone, self.without.verdict())
    }

    /// Whether a homeserver that counts by the same rules counts the message
    /// as a mention for `@room` alone.
    #[must_use]
    pub fn highlighted_for_everyone(self) -> bool {
        counted_for_everyone(self.all.highlight, self.to_everyone, self.without.verdict())
    }
}

/// The account's push rules as a level asks them, and what they are asked
/// with in one room.
pub(super) struct Asking {
    room: Room,
    rules: Ruleset,
    context: PushConditionRoomCtx,
    /// The rules without those for `@room`.
    without: Ruleset,
}

impl Asking {
    /// Reads them. `None` where the rules or the account's own member of the
    /// room cannot be read.
    pub(super) async fn read(room: &Room) -> Option<Self> {
        let context = quiet::push_context(room).await?;
        let rules = without_modes(room.client().account().push_rules().await.ok()?);
        let mut without = rules.clone();
        without
            .override_
            .retain(|rule| !FOR_EVERYONE.contains(&rule.rule_id.as_str().into()));
        Some(Self {
            room: room.clone(),
            rules,
            context,
            without,
        })
    }

    /// Asks about `event`, in clear. `None` for a rule of a kind that kyubi
    /// does not know. A deleted message matches none: the rules look at an
    /// event's type in part, and that is left of it.
    pub(super) async fn about(&self, event: &Raw<AnySyncTimelineEvent>) -> Option<Matches> {
        let unsigned = event.get_field::<Value>("unsigned").ok().flatten();
        if unsigned.is_some_and(|unsigned| unsigned.get("redacted_because").is_some()) {
            return Some(Matches::NONE);
        }
        let Some(rule) = self.rules.get_match(event, &self.context).await else {
            return Some(Matches::NONE);
        };
        let all = self.answer(rule)?;
        let to_everyone = matches!(rule, AnyPushRuleRef::Override(_))
            && FOR_EVERYONE.contains(&rule.rule_id().into());
        let without = if to_everyone {
            match self.without.get_match(event, &self.context).await {
                Some(rule) => self.answer(rule)?,
                None => Match::NONE,
            }
        } else {
            all
        };
        Some(Matches {
            all,
            to_everyone,
            without,
        })
    }

    fn answer(&self, rule: AnyPushRuleRef<'_>) -> Option<Match> {
        Some(Match {
            predefined: rule.is_server_default(),
            highlight: rule.triggers_highlight(),
            rule: Some(quiet::rule_facts(rule, self.room.room_id())?),
        })
    }
}

/// Which part of a room a count is of.
#[derive(Clone, Copy)]
pub(super) enum Part<'a> {
    /// The room, and whether the client counts its threads apart.
    Room {
        /// Whether it does.
        threaded: bool,
    },
    /// The thread of this root.
    Thread(&'a EventId),
}

/// How many of the unread mentions that `receipts` counts in a part of
/// `room` are there for `@room` alone. 0 where the rules or the event cache
/// cannot be read: then each counts as a mention of the user, which is what
/// matrix-sdk makes of it.
pub(super) async fn count(room: &Room, part: Part<'_>, receipts: &ReadReceipts) -> u64 {
    if receipts.num_mentions == 0 {
        return 0;
    }
    let Some(events) = loaded(room, part).await else {
        return 0;
    };
    let last = receipts.latest_active.as_ref().map(|last| &last.event_id);
    let counted = counted(&events, last);
    let Some(asking) = Asking::read(room).await else {
        return 0;
    };
    let mut everyone = 0;
    for event in counted {
        let matches = asking.about(event.raw()).await;
        everyone += u64::from(matches.is_some_and(Matches::counted_for_everyone));
    }
    everyone
}

/// The events of a part of `room` that the event cache has loaded, the
/// oldest first.
async fn loaded(room: &Room, part: Part<'_>) -> Option<Vec<TimelineEvent>> {
    let client = room.client();
    let caches = client.event_cache()?;
    match part {
        Part::Room { threaded } => {
            let (cache, _keep) = caches.room(room.room_id()).await.ok()?;
            let mut events = cache.events().await.ok()?;
            if threaded {
                events.retain(|event| thread_root(event).is_none());
            }
            Some(events)
        }
        Part::Thread(root) => {
            let (cache, _keep) = caches.thread(room.room_id(), root).await.ok()?;
            let (events, _) = cache.subscribe().await.ok()?;
            Some(events)
        }
    }
}

/// Those of `events` that matrix-sdk counted as mentions: after `last`, or
/// all where that one is not among them, and highlighted by the push actions
/// the SDK stored with each.
fn counted<'a>(events: &'a [TimelineEvent], last: Option<&OwnedEventId>) -> Vec<&'a TimelineEvent> {
    let after = last.and_then(|last| {
        events
            .iter()
            .rposition(|event| event.event_id() == Some(last))
    });
    let events = events.get(after.map_or(0, |at| at + 1)..);
    events
        .unwrap_or_default()
        .iter()
        .filter(|event| {
            let actions = event.push_actions().unwrap_or_default();
            actions.iter().any(Action::is_highlight)
        })
        .collect()
}

/// Which highlighted messages of an open timeline are to everyone alone, by
/// their event. Clones share it.
#[derive(Clone, Default)]
pub(super) struct ToEveryone(Arc<Mutex<HashMap<OwnedEventId, bool>>>);

impl ToEveryone {
    fn known(&self) -> MutexGuard<'_, HashMap<OwnedEventId, bool>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Asks about the highlighted messages among `items` that nothing is
    /// known of yet.
    pub(super) async fn learn(&self, room: &Room, items: impl Iterator<Item = &Arc<TimelineItem>>) {
        let new: Vec<_> = {
            let known = self.known();
            items
                .filter_map(|item| {
                    let event = item.as_event().filter(|event| event.is_highlighted())?;
                    let id = event.event_id()?;
                    (!known.contains_key(id))
                        .then(|| Some((id.to_owned(), event.original_json()?.clone())))?
                })
                .collect()
        };
        if new.is_empty() {
            return;
        }
        let Some(asking) = Asking::read(room).await else {
            return;
        };
        for (id, event) in new {
            if let Some(matches) = asking.about(&event).await {
                self.known()
                    .insert(id, matches.weighed(RoomMentions::Mention).1);
            }
        }
    }

    /// Whether the message of `item` is known to be one.
    pub(super) fn holds(&self, item: &TimelineItem) -> bool {
        let event = item.as_event().and_then(|event| event.event_id());
        event.is_some_and(|id| self.known().get(id).copied().unwrap_or(false))
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::events::AnySyncStateEvent;
    use matrix_sdk::ruma::events::receipt::{ReceiptThread, ReceiptType};
    use matrix_sdk::ruma::{RoomId, event_id, room_id, user_id};
    use matrix_sdk::test_utils::mocks::MatrixMockServer;
    use matrix_sdk::{Client, ThreadingSupport};
    use matrix_sdk_test::JoinedRoomBuilder;
    use matrix_sdk_test::event_factory::EventFactory;
    use serde_json::json;

    use super::*;

    /// The mock client's own user, `MockClientBuilder`'s default.
    const OWN: &str = "@example:localhost";
    const CAROL: &str = "@carol:hs.test";

    fn room() -> &'static RoomId {
        room_id!("!everyone:hs.test")
    }

    /// Message `name`: to everyone where its name has `all`, to the user
    /// where it has `me`, and a reply in the thread of `$root:hs.test` where it
    /// has `thread`.
    fn said(name: &str) -> Raw<AnySyncTimelineEvent> {
        let mut mentions = json!({});
        if name.contains("all") {
            mentions["room"] = json!(true);
        }
        if name.contains("me") {
            mentions["user_ids"] = json!([OWN]);
        }
        let mut content = json!({ "msgtype": "m.text", "body": name, "m.mentions": mentions });
        if name.contains("thread") {
            content["m.relates_to"] =
                json!({ "rel_type": "m.thread", "event_id": "$root:hs.test" });
        }
        Raw::from_json_string(
            json!({
                "type": "m.room.message", "event_id": format!("${name}:hs.test"), "sender": CAROL,
                "origin_server_ts": 1_000, "content": content,
            })
            .to_string(),
        )
        .expect("a raw event")
    }

    fn state(kind: &str, key: &str, content: &Value) -> Raw<AnySyncStateEvent> {
        Raw::from_json_string(
            json!({
                "type": kind, "state_key": key, "event_id": format!("${kind}{key}"),
                "sender": CAROL, "origin_server_ts": 0, "content": content,
            })
            .to_string(),
        )
        .expect("a raw state event")
    }

    /// A client with its event cache on, which has the room with `names`
    /// said in it by somebody who may mention everyone, and where `read`
    /// names one the account's receipt at it.
    async fn client(
        server: &MatrixMockServer,
        support: ThreadingSupport,
        names: &[&str],
        read: Option<&str>,
    ) -> (Client, Room) {
        let client = server
            .client_builder()
            .on_builder(|builder| builder.with_threading_support(support))
            .build()
            .await;
        let own = user_id!("@example:localhost");
        let mut joined = JoinedRoomBuilder::new(room())
            .add_state_event(state(
                "m.room.member",
                OWN,
                &json!({ "membership": "join" }),
            ))
            // Without it the SDK takes nobody to have the power to do so.
            .add_state_event(state(
                "m.room.create",
                "",
                &json!({ "creator": CAROL, "room_version": "10" }),
            ))
            .add_state_event(state(
                "m.room.power_levels",
                "",
                &json!({ "users": { CAROL: 100 } }),
            ));
        for name in names {
            joined = joined.add_timeline_event(said(name));
        }
        if let Some(read) = read {
            let id: OwnedEventId = format!("${read}:hs.test").try_into().expect("an event ID");
            let factory = EventFactory::new();
            let receipts = factory.read_receipts();
            let thread = ReceiptThread::Unthreaded;
            joined = joined.add_receipt(
                receipts
                    .add(&id, own, ReceiptType::ReadPrivate, thread)
                    .into_event(),
            );
        }
        let room = server.sync_room(&client, joined).await;
        (client, room)
    }

    /// The counts of the SDK, once it has counted `mentions` ones.
    async fn counted_by_the_sdk(room: &Room, mentions: u64) -> ReadReceipts {
        for _ in 0..100 {
            let receipts = room.read_receipts();
            if receipts.num_mentions == mentions {
                return receipts;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("the SDK counts {:?}", room.read_receipts());
    }

    /// NL-9 over matrix-sdk's own count: of the mentions it counts, those to
    /// everyone alone are found, after the account's receipt and outside of
    /// threads where the client counts these apart. One that names the user
    /// too is not among them.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_mentions_of_everyone_are_found_among_the_counted_ones() {
        let said = [
            "all 1",
            "me 1",
            "plain",
            "all 2",
            "all me",
            "all thread",
            "me 2",
        ];
        let said = said.map(|name| name.replace(' ', "-"));
        let said: Vec<&str> = said.iter().map(String::as_str).collect();
        let off = ThreadingSupport::Disabled;
        let on = ThreadingSupport::Enabled {
            with_subscriptions: false,
        };
        for (support, threaded, read, mentions, everyone) in [
            (off, false, None, 6, 3),
            (off, false, Some("me-1"), 4, 2),
            (off, false, Some("all-me"), 2, 1),
            (off, false, Some("me-2"), 0, 0),
            (on, true, None, 5, 2),
            (on, true, Some("plain"), 3, 1),
        ] {
            let server = MatrixMockServer::new().await;
            let (client, room) = client(&server, support, &said, read).await;
            let receipts = counted_by_the_sdk(&room, mentions).await;
            let found = count(&room, Part::Room { threaded }, &receipts).await;
            assert_eq!(found, everyone, "{threaded} {read:?}");
            if !threaded || read.is_some() {
                continue;
            }
            // The one in the thread counts there.
            let root = event_id!("$root:hs.test");
            let caches = client.event_cache().expect("a cache");
            let mut counted = 0;
            for _ in 0..100 {
                let info = caches.thread_info(room.room_id(), root).await;
                if let Some(info) = info.expect("the store answers") {
                    let part = Part::Thread(root);
                    counted = count(&room, part, &info.read_receipts).await;
                }
                if counted > 0 {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            assert_eq!(counted, 1, "the thread");
        }
    }

    /// NL-8 over the push rules: which messages are to everyone alone, and
    /// what they come to under each setting. A keyword beside `@room` makes
    /// one stand out by itself, in the text of an old client too.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_message_to_everyone_is_asked_about_without_it() {
        let server = MatrixMockServer::new().await;
        let (client, room) = client(&server, ThreadingSupport::Disabled, &["plain"], None).await;
        let own = user_id!("@example:localhost");
        let mut rules = serde_json::to_value(Ruleset::server_default(own)).expect("the defaults");
        let keyword = json!({
            "rule_id": "tulips", "default": false, "enabled": true, "pattern": "tulips",
            "actions": ["notify", { "set_tweak": "highlight" }],
        });
        rules["content"] = json!([keyword]);
        let text = json!({
            "rule_id": ".m.rule.roomnotif", "default": true, "enabled": true,
            "conditions": [
                { "kind": "event_match", "key": "content.body", "pattern": "@room" },
                { "kind": "sender_notification_permission", "key": "room" },
            ],
            "actions": ["notify", { "set_tweak": "highlight" }],
        });
        rules["override"].as_array_mut().expect("a list").push(text);
        let rules = json!({ "type": "m.push_rules", "content": { "global": rules } });
        server
            .mock_sync()
            .ok_and_run(&client, |builder| {
                builder.add_custom_global_account_data(rules);
            })
            .await;
        let asking = Asking::read(&room).await.expect("the rules");
        let (loud, plain) = (Matched::Loud, Matched::Ordinary);
        for (name, mention, ordinary, everyone) in [
            ("plain", plain, plain, false),
            ("me", loud, loud, false),
            ("all", loud, plain, true),
            ("all-me", loud, loud, false),
            ("all-tulips", loud, loud, false),
        ] {
            let matches = asking.about(&said(name)).await.expect("known rules");
            for (setting, wanted) in [
                (RoomMentions::Mention, mention),
                (RoomMentions::Ordinary, ordinary),
            ] {
                let (counts, alone) = matches.weighed(setting);
                assert_eq!(counts.matched(), wanted, "{name} {setting:?}");
                assert_eq!(alone, everyone, "{name}");
            }
        }
        // The rule that a client from before `m.mentions` matches by its text.
        let old = Raw::from_json_string(
            json!({
                "type": "m.room.message", "event_id": "$old:hs.test", "sender": CAROL,
                "origin_server_ts": 1_000, "content": { "msgtype": "m.text", "body": "@room hi" },
            })
            .to_string(),
        );
        let old = asking.about(&old.expect("a raw event")).await;
        let (counts, alone) = old.expect("known rules").weighed(RoomMentions::Ordinary);
        assert_eq!((counts.matched(), alone), (plain, true));
    }
}
