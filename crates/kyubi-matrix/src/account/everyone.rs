// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the account's push rules make of a message: messages to everyone in
//! a room (`@room`), told apart from those that mention the user (D506), and
//! replies, whose quoted lines are no part of what they say (D509;
//! [accounts-and-crypto.md, Notifications and unread counts](../../../docs/accounts-and-crypto.md#notifications-and-unread-counts)).
//!
//! What such a message counts as is the core's
//! (`kyubi_core::levels::everyone`). This file asks the account's push rules
//! about it twice, with their rules for `@room` and without, and counts how
//! many of a room's or a thread's unread mentions matrix-sdk counted for
//! `@room` alone: it goes over the events of the event cache from the newest
//! back to the one the SDK's count rests on, as the SDK does (matrix-sdk
//! 0.20.1, `event_cache/caches/read_receipts.rs`).
//!
//! Where the text of a reply begins is the core's too
//! (`kyubi_core::levels::quoted`). The rules are asked about a copy of the
//! event with that text, and those the SDK counted for the quote are counted
//! apart. Whose message is answered is read from the event cache and its
//! store. No request is made, and nothing is logged.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use kyubi_core::levels::everyone::{RoomMentions, Verdict, weigh};
use kyubi_core::levels::quoted::{Counted, Reply, asked_from, counted_as};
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

use super::encrypted_state;
use super::levels::without_modes;
use super::mark_read::thread_root;
use super::own_reads;
use super::quiet;
use super::rows::TimelineRow;

/// The setting of what `@room` counts as (D506).
pub const ROOM_MENTIONS: &str = "notifications.messages.room_mentions";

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
    /// The rule that matches it when all of them are asked.
    pub rule: Option<RuleFacts>,
    /// What all of them make of it.
    all: Match,
    /// Whether the rule that matches it is one for `@room`.
    to_everyone: bool,
    /// What they make of it without those; as `all` where none of those
    /// matches it.
    without: Match,
    /// Whether lines that a reply quotes were left out of the text the rules
    /// were asked about (NL-13).
    cut: bool,
    /// Whether the rules highlight it with its whole text, which is what a
    /// homeserver asks about.
    whole: bool,
}

impl Matches {
    /// What no rule matches.
    const NONE: Self = Self {
        rule: None,
        all: Match::NONE,
        to_everyone: false,
        without: Match::NONE,
        cut: false,
        whole: false,
    };

    /// What counts of the message, where `@room` counts as `setting`, and
    /// whether it is to everyone in the room alone (NL-10).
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

    /// What the message is in a count of mentions, which holds it if
    /// `counted` (NL-14).
    fn counted(self, counted: bool) -> Counted {
        counted_as(
            counted,
            self.cut,
            self.all.verdict(),
            self.to_everyone,
            self.without.verdict(),
        )
    }

    /// What the message is in the count of a homeserver that counts by the
    /// same rules.
    #[must_use]
    pub fn counted_by_the_server(self) -> Counted {
        self.counted(self.whole)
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
    /// event's type in part, and that is left of it. Nor does encrypted state (D1096):
    /// the default rule for `m.room.encrypted` is meant for messages. Of a
    /// reply they are asked about its own text (NL-13).
    pub(super) async fn about(&self, event: &Raw<AnySyncTimelineEvent>) -> Option<Matches> {
        let unsigned = event.get_field::<Value>("unsigned").ok().flatten();
        if unsigned.is_some_and(|unsigned| unsigned.get("redacted_because").is_some()) {
            return Some(Matches::NONE);
        }
        if encrypted_state::is_encrypted_state(event) {
            return Some(Matches::NONE);
        }
        let own_text = self.own_text(event).await;
        let cut = own_text.is_some();
        let highlights = |rule: AnyPushRuleRef<'_>| rule.triggers_highlight();
        let whole = match &own_text {
            Some(_) => {
                let rule = self.rules.get_match(event, &self.context).await;
                Some(rule.is_some_and(highlights))
            }
            None => None,
        };
        let event = own_text.as_ref().unwrap_or(event);
        let Some(rule) = self.rules.get_match(event, &self.context).await else {
            return Some(Matches {
                cut,
                whole: whole.unwrap_or(false),
                ..Matches::NONE
            });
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
            rule: all.rule,
            all,
            to_everyone,
            without,
            cut,
            whole: whole.unwrap_or(all.highlight),
        })
    }

    /// `event` with the reply's own text alone, where its client put the
    /// answered message before it and the push rules are not to be asked
    /// about that (NL-13). `None` where they are asked about `event` as it is.
    async fn own_text(
        &self,
        event: &Raw<AnySyncTimelineEvent>,
    ) -> Option<Raw<AnySyncTimelineEvent>> {
        let mut event = event.deserialize_as_unchecked::<Value>().ok()?;
        let content = event.get("content")?;
        let body: Vec<char> = content.get("body")?.as_str()?.chars().collect();
        let named = content.get("m.mentions").is_some();
        let own: Vec<char> = self.room.own_user_id().as_str().chars().collect();
        // Most messages have no such lines, and then nothing is looked up.
        let to_own = Some(false);
        if asked_from(&body, Some(Reply { named, to_own }), &own) == 0 {
            return None;
        }
        let to_own = self.answers_own(content).await?;
        let from = asked_from(&body, Some(Reply { named, to_own }), &own);
        if from == 0 {
            return None;
        }
        let text: String = body.get(from..)?.iter().collect();
        *event.pointer_mut("/content/body")? = text.into();
        Raw::from_json_string(event.to_string()).ok()
    }

    /// Whether the message with `content` answers the account itself, or
    /// `Some(None)` where the answered message is not in the event cache or
    /// its store. `None` where it answers none. An edit answers what the
    /// message it changes does.
    async fn answers_own(&self, content: &Value) -> Option<Option<bool>> {
        let relation = content.get("m.relates_to")?;
        let edited;
        let relation = if relation["rel_type"] == "m.replace" {
            let Some(event) = self.held(&relation["event_id"]).await else {
                return Some(None);
            };
            edited = event.raw().deserialize_as_unchecked::<Value>().ok()?;
            edited.get("content")?.get("m.relates_to")?
        } else {
            relation
        };
        let answered = &relation.get("m.in_reply_to")?["event_id"];
        let sender = self.held(answered).await.and_then(|event| event.sender());
        Some(sender.map(|sender| sender == self.room.own_user_id()))
    }

    /// The event of this ID, where the event cache or its store has it.
    async fn held(&self, id: &Value) -> Option<TimelineEvent> {
        let id = EventId::parse(id.as_str()?).ok()?;
        let client = self.room.client();
        let (cache, _keep) = client.event_cache()?.room(self.room.room_id()).await.ok()?;
        cache.find_event(&id).await.ok().flatten()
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

/// How many of the unread mentions that matrix-sdk counts are not the user's
/// own, and how many of its unread messages notify nowhere.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct NotOwn {
    /// Those that are there for `@room` alone (NL-11).
    pub(super) everyone: u64,
    /// Those that are there for what they quote alone (NL-14).
    pub(super) quoted: u64,
    /// The unread messages that the push rules leave out at every level
    /// (NL-2): notices, and those of somebody whom a rule mutes.
    pub(super) silent: u64,
}

/// How many of the unread mentions that `receipts` counts in a part of
/// `room` are there for `@room` or for a quote alone, and how many of the
/// unread messages notify at no level. None where the rules or
/// the event cache cannot be read: then each counts as a mention of the user,
/// which is what matrix-sdk makes of it, and each message as one that may
/// notify. So does a message that the cache has not loaded.
pub(super) async fn count(room: &Room, part: Part<'_>, receipts: &ReadReceipts) -> NotOwn {
    let mut found = NotOwn::default();
    // What the SDK counts as notifying passes the rules that it asked. Only
    // where it counts messages beside that may some of them be silent.
    let may_be_silent = receipts.num_unread > receipts.num_notifications;
    if receipts.num_mentions == 0 && !may_be_silent {
        return found;
    }
    let Some(events) = loaded(room, part).await else {
        return found;
    };
    let last = receipts.latest_active.as_ref().map(|last| &last.event_id);
    let own = room.own_user_id();
    let asked: Vec<(&TimelineEvent, bool)> = unread(&events, last)
        .iter()
        .filter_map(|event| {
            let actions = event.push_actions().unwrap_or_default();
            if actions.iter().any(Action::is_highlight) {
                return Some((event, true));
            }
            let asks = may_be_silent
                && !actions.iter().any(Action::should_notify)
                && own_reads::counts_as_message(event, own);
            asks.then_some((event, false))
        })
        .collect();
    if asked.is_empty() {
        return found;
    }
    let Some(asking) = Asking::read(room).await else {
        return found;
    };
    for (event, highlighted) in asked {
        let Some(asked) = asking.about(event.raw()).await else {
            continue;
        };
        if !highlighted {
            found.silent += u64::from(asked.left_out());
            continue;
        }
        match asked.counted(true) {
            Counted::Everyone => found.everyone += 1,
            Counted::Quote => found.quoted += 1,
            Counted::Own | Counted::Not => {}
        }
    }
    found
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

/// Those of `events` that matrix-sdk went over for its counts: after `last`, or
/// all where that one is not among them.
fn unread<'a>(events: &'a [TimelineEvent], last: Option<&OwnedEventId>) -> &'a [TimelineEvent] {
    let after = last.and_then(|last| {
        events
            .iter()
            .rposition(|event| event.event_id() == Some(last))
    });
    events
        .get(after.map_or(0, |at| at + 1)..)
        .unwrap_or_default()
}

/// What is known of a message that matrix-sdk highlights.
#[derive(Clone, Copy)]
struct Highlighted {
    /// Whether it is to everyone in the room alone.
    everyone: bool,
    /// Whether it is highlighted for what it quotes alone.
    quoted: bool,
}

/// What the highlighted messages of an open timeline are highlighted for, by
/// their event. Clones share it.
#[derive(Clone, Default)]
pub(super) struct MentionMarks(Arc<Mutex<HashMap<OwnedEventId, Highlighted>>>);

impl MentionMarks {
    fn known(&self) -> MutexGuard<'_, HashMap<OwnedEventId, Highlighted>> {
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
                let highlighted = Highlighted {
                    everyone: matches.weighed(RoomMentions::Mention).1,
                    quoted: matches.counted(true) == Counted::Quote,
                };
                self.known().insert(id, highlighted);
            }
        }
    }

    /// Puts what is known of the message of `item` on its `row`: one that is
    /// highlighted for its quote alone is no mention.
    pub(super) fn attach(&self, item: &TimelineItem, row: &mut TimelineRow) {
        let event = item.as_event().and_then(|event| event.event_id());
        let known = event.and_then(|id| self.known().get(id).copied());
        if let Some(known) = known {
            row.everyone = known.everyone;
            row.mention &= !known.quoted;
        }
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

    use eyeball_im::VectorDiff;
    use matrix_sdk_ui::room_list_service::RoomListItem;
    use matrix_sdk_ui::timeline::RoomExt;

    use super::super::rows::{self, Keys};
    use super::*;

    /// The mock client's own user, `MockClientBuilder`'s default.
    const OWN: &str = "@example:localhost";
    const CAROL: &str = "@carol:hs.test";

    fn room() -> &'static RoomId {
        room_id!("!everyone:hs.test")
    }

    /// Message `name`: to everyone where its name has `all`, to the user
    /// where it has `me`, a reply in the thread of `$root:hs.test` where it
    /// has `thread`, and a notice where it has `notice`.
    fn said(name: &str) -> Raw<AnySyncTimelineEvent> {
        let mut mentions = json!({});
        if name.contains("all") {
            mentions["room"] = json!(true);
        }
        if name.contains("me") {
            mentions["user_ids"] = json!([OWN]);
        }
        let mut content = json!({ "msgtype": "m.text", "body": name, "m.mentions": mentions });
        if name.contains("notice") {
            content["msgtype"] = json!("m.notice");
        }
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

    /// NL-11 over matrix-sdk's own count: of the mentions it counts, those to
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
            assert_eq!(found.everyone, everyone, "{threaded} {read:?}");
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
                    counted = count(&room, part, &info.read_receipts).await.everyone;
                }
                if counted > 0 {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            assert_eq!(counted, 1, "the thread");
        }
    }

    /// HN-2 over matrix-sdk's own count: it counts a notice as an unread
    /// message, and no level lets one notify. Those after the receipt are
    /// found, and nothing else is taken for one.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_notice_is_found_among_the_unread_messages() {
        let said = ["plain-1", "notice-1", "me-1", "notice-2", "plain-2"];
        for (read, unread, mentions, silent) in [
            (None, 5, 1, 2),
            (Some("notice-1"), 3, 1, 1),
            (Some("notice-2"), 1, 0, 0),
        ] {
            let server = MatrixMockServer::new().await;
            let (_client, room) = client(&server, ThreadingSupport::Disabled, &said, read).await;
            let mut receipts = room.read_receipts();
            for _ in 0..100 {
                if (receipts.num_unread, receipts.num_mentions) == (unread, mentions) {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                receipts = room.read_receipts();
            }
            assert_eq!(receipts.num_unread, unread, "{read:?}");
            let found = count(&room, Part::Room { threaded: false }, &receipts).await;
            let expected = NotOwn {
                silent,
                ..NotOwn::default()
            };
            assert_eq!(found, expected, "{read:?}");
        }
    }

    /// What is read in a thread without a receipt (D522) takes the mentions of
    /// everyone up to there off, as a receipt would.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_thread_read_without_a_receipt_leaves_the_later_ones() {
        let server = MatrixMockServer::new().await;
        let on = ThreadingSupport::Enabled {
            with_subscriptions: false,
        };
        let said = ["all-thread-1", "all-thread-2", "me-thread"];
        let (client, room) = client(&server, on, &said, None).await;
        let root = event_id!("$root:hs.test");
        let caches = client.event_cache().expect("a cache");
        let mut read = ReadReceipts::default();
        for _ in 0..100 {
            let info = caches.thread_info(room.room_id(), root).await;
            let info = info.expect("the store answers");
            read = info.map_or_else(ReadReceipts::default, |info| info.read_receipts);
            if read.num_mentions == 3 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert_eq!(read.num_mentions, 3);
        let part = Part::Thread(root);
        let before = own_reads::thread_record(&room, root, read.clone()).await;
        assert_eq!(before, read, "nothing was read");
        assert_eq!(count(&room, part, &before).await.everyone, 2);
        let thread = ReceiptThread::Thread(root.to_owned());
        let first = event_id!("$all-thread-1:hs.test");
        own_reads::keep(&room, true, &thread, first, None)
            .await
            .expect("it is kept");
        let after = own_reads::thread_record(&room, root, read).await;
        assert_eq!(after.num_mentions, 2);
        assert_eq!(count(&room, part, &after).await.everyone, 1);
    }

    /// NL-10 over the push rules: which messages are to everyone alone, and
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

    /// Somebody with the account's name on another homeserver.
    const TWIN: &str = "@example:other.test";

    /// A message with `content` from `sender`.
    fn message(sender: &str, name: &str, content: &Value) -> Raw<AnySyncTimelineEvent> {
        Raw::from_json_string(
            json!({
                "type": "m.room.message", "event_id": format!("${name}:hs.test"),
                "sender": sender, "origin_server_ts": 1_000, "content": content,
            })
            .to_string(),
        )
        .expect("a raw event")
    }

    /// The account's rules, with those for names in the text that homeservers
    /// have for older clients, and a keyword.
    fn rules_for_names() -> Value {
        let highlight = json!(["notify", { "set_tweak": "highlight" }]);
        let own = user_id!("@example:localhost");
        let mut rules = serde_json::to_value(Ruleset::server_default(own)).expect("the defaults");
        rules["content"] = json!([
            { "rule_id": ".m.rule.contains_user_name", "default": true, "enabled": true,
              "pattern": "example", "actions": highlight },
            { "rule_id": "tulips", "default": false, "enabled": true,
              "pattern": "tulips", "actions": highlight },
        ]);
        let shown = json!({
            "rule_id": ".m.rule.contains_display_name", "default": true, "enabled": true,
            "conditions": [{ "kind": "contains_display_name" }], "actions": highlight,
        });
        // Before the rule that leaves out edits, as the specification has it.
        let first = rules["override"].as_array_mut().expect("a list");
        first.insert(0, shown);
        json!({ "type": "m.push_rules", "content": { "global": rules } })
    }

    /// NL-13 and NL-14 over matrix-sdk's own count (B505): a reply to somebody
    /// whose user ID holds the account's name is counted by the SDK, and is
    /// no mention in the count, on its row or for a notification. An answer
    /// to the account stays one, and so does a name in the reply's own text.
    #[tokio::test(flavor = "multi_thread")]
    async fn what_a_reply_quotes_is_no_mention() {
        let reply = |to: &str, body: &str| {
            json!({
                "msgtype": "m.text", "body": body,
                "m.relates_to": { "m.in_reply_to": { "event_id": format!("${to}:hs.test") } },
            })
        };
        let naming = |mut content: Value, user: &str| {
            content["m.mentions"] = json!({ "user_ids": [user] });
            content
        };
        let edit = |of: &str| {
            json!({
                "msgtype": "m.text", "body": format!("> <{TWIN}> Exa, hi\n\n * found"),
                "m.new_content": { "msgtype": "m.text", "body": "found" },
                "m.relates_to": { "rel_type": "m.replace", "event_id": format!("${of}:hs.test") },
            })
        };
        let to_twin = format!("> <{TWIN}> how is it\n\nfound it");
        let to_own = format!("> <{OWN}> how is it\n\nfound it");
        let mut in_thread = reply("theirs", &to_twin);
        in_thread["m.relates_to"]["rel_type"] = json!("m.thread");
        in_thread["m.relates_to"]["event_id"] = json!("$root:hs.test");
        let (quote, own) = (Some(true), Some(false));
        // What each says, and whether it is counted for its quote alone;
        // `None` where the SDK counts no mention.
        let cases = [
            ("other", reply("theirs", &to_twin), quote),
            ("unknown", reply("gone", &to_twin), quote),
            ("thread", in_thread, quote),
            ("edited", edit("other"), quote),
            ("edited-unknown", edit("gone"), quote),
            (
                "keyword",
                naming(reply("theirs", &format!("> <{TWIN}> tulips\n\nyes")), TWIN),
                quote,
            ),
            ("named-other", naming(reply("theirs", &to_twin), TWIN), None),
            ("answer", reply("mine", &to_own), own),
            ("answer-unknown", reply("gone", &to_own), own),
            // Who wrote the answered message counts, not what the quote says.
            ("answer-claimed", reply("theirs", &to_own), quote),
            ("named-own", naming(reply("mine", &to_own), OWN), own),
            (
                "in-text",
                reply("theirs", &format!("{to_twin}, example")),
                own,
            ),
            (
                "by-hand",
                reply("theirs", &format!("{to_twin}\n> example said")),
                own,
            ),
            (
                "no-reply",
                json!({ "msgtype": "m.text", "body": to_twin }),
                own,
            ),
            ("edit-of-none", edit("plain"), own),
        ];
        let server = MatrixMockServer::new().await;
        let (client, room) = client(&server, ThreadingSupport::Disabled, &[], None).await;
        server
            .mock_sync()
            .ok_and_run(&client, |builder| {
                builder.add_custom_global_account_data(rules_for_names());
            })
            .await;
        let text = |body: &str| json!({ "msgtype": "m.text", "body": body });
        let mut joined = JoinedRoomBuilder::new(room.room_id())
            .add_state_event(state(
                "m.room.member",
                OWN,
                &json!({ "membership": "join", "displayname": "Exa" }),
            ))
            .add_timeline_event(message(OWN, "mine", &text("how is it")))
            .add_timeline_event(message(TWIN, "theirs", &text("how is it")))
            .add_timeline_event(message(CAROL, "plain", &text("hi")));
        for (name, content, _) in &cases {
            joined = joined.add_timeline_event(message(CAROL, name, content));
        }
        server.sync_room(&client, joined).await;

        let wanted = |of: Option<bool>| cases.iter().filter(|case| case.2 == of).count() as u64;
        let mentions = wanted(quote) + wanted(own);
        let receipts = counted_by_the_sdk(&room, mentions).await;
        let found = count(&room, Part::Room { threaded: false }, &receipts).await;
        assert_eq!((found.everyone, found.quoted), (0, wanted(quote)));
        // The room list says the number without them.
        let keys = Keys::default();
        let item = VectorDiff::PushBack {
            value: RoomListItem::from(room.clone()),
        };
        let listed = rows::entries(&keys, false, vec![item]).await;
        let [VectorDiff::PushBack { value: entry }] = listed.as_slice() else {
            panic!("one room");
        };
        assert_eq!(entry.highlights, wanted(own));

        let asking = Asking::read(&room).await.expect("the rules");
        for (name, content, of) in &cases {
            let matches = asking.about(&message(CAROL, name, content)).await;
            let matches = matches.expect("known rules");
            let (counts, _) = matches.weighed(RoomMentions::Mention);
            assert_eq!(counts.matched() == Matched::Loud, *of == own, "{name}");
            let there = match of {
                None => Counted::Not,
                Some(true) => Counted::Quote,
                Some(false) => Counted::Own,
            };
            assert_eq!(matches.counted_by_the_server(), there, "{name}");
        }

        // And the rows of the open room.
        let timeline = room.timeline().await.expect("a timeline");
        let items = timeline.items().await;
        let marks = MentionMarks::default();
        marks.learn(&room, items.iter()).await;
        let mut seen = 0;
        for item in &items {
            let id = item.as_event().and_then(|event| event.event_id());
            let case = id.and_then(|id| {
                let is = |name: &str| id.as_str() == format!("${name}:hs.test");
                cases.iter().find(|case| is(case.0))
            });
            let Some((name, _, of)) = case else {
                continue;
            };
            let mut row = rows::row(&keys, keys.room(room.room_id()), 1, item, None);
            assert_eq!(row.mention, of.is_some(), "{name}, by the SDK");
            marks.attach(item, &mut row);
            assert_eq!(row.mention, *of == own, "{name}");
            seen += 1;
        }
        // All but the edits, which have no row.
        assert_eq!(seen, cases.len() - 3);
    }
}
