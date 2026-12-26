// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What push rules mean, over rule sets that ruma and matrix-sdk evaluate
//! themselves (QT-12, component 101): which rule matches a message is ruma's
//! answer, which mode a room has is matrix-sdk's, and `classify_rule` and
//! `classify_room` say what those come to. The meanings are written from
//! [D342](../../../docs/architecture.md#decision-records), the
//! documentation of `kyubi_core::quiet` and
//! [the specification's rules](https://spec.matrix.org/v1.19/client-server-api/#push-rules);
//! the specification functions of `kyubi_core::quiet` were not read.
//!
//! The rules are turned into the core's facts twice: here, for whole rule
//! sets, and by the shell's own conversion behind [`levels::matches`]. That
//! one leaves out the rules for one room alone and takes the default rules
//! for ordinary messages as on, since the room's level says what those would
//! (D500).

use std::iter::successors;

use kyubi_core::quiet::{
    KnownRule, PushRule, RoomMode, RoomPush, RuleFacts, RuleKind, classify_room, classify_rule,
};
use kyubi_matrix::account::levels;
use matrix_sdk::notification_settings::{IsEncrypted, IsOneToOne, RoomNotificationMode};
use matrix_sdk::ruma::events::{AnySyncStateEvent, AnySyncTimelineEvent};
use matrix_sdk::ruma::push::{
    Action, AnyPushRuleRef, NewConditionalPushRule, NewPatternedPushRule, NewPushRule,
    NewSimplePushRule, PredefinedOverrideRuleId, PredefinedUnderrideRuleId, PushCondition,
    PushConditionRoomCtx, RuleKind as SdkRuleKind, Ruleset,
};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{RoomId, UserId, room_id, uint, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::{Client, Room};
use matrix_sdk_test::JoinedRoomBuilder;
use serde_json::{Value, json};

/// The mock client's own user, `MockClientBuilder`'s default.
fn own() -> &'static UserId {
    user_id!("@example:localhost")
}

fn sender() -> &'static UserId {
    user_id!("@carol:hs.test")
}

fn room() -> &'static RoomId {
    room_id!("!reasons:hs.test")
}

fn other_room() -> &'static RoomId {
    room_id!("!elsewhere:hs.test")
}

/// The events every rule set is asked about, in the order of
/// [`Case::events`].
const EVENTS: [&str; 6] = [
    "a plain message",
    "a notice",
    "a mention",
    "an edit",
    "a reaction",
    "a change of membership",
];

fn event(kind: &str, from: &UserId, content: &Value) -> Raw<AnySyncTimelineEvent> {
    let mut event = json!({
        "type": kind,
        "event_id": "$asked:hs.test",
        "sender": from,
        "origin_server_ts": 1_000,
        "content": content,
    });
    if kind == "m.room.member" {
        event["state_key"] = json!(from);
    }
    serde_json::from_value(event).expect("a raw event")
}

/// The events of [`EVENTS`], all of them by [`sender`].
fn events() -> [Raw<AnySyncTimelineEvent>; 6] {
    let message = |content| event("m.room.message", sender(), &content);
    [
        message(json!({ "msgtype": "m.text", "body": "hello" })),
        message(json!({ "msgtype": "m.notice", "body": "beep" })),
        message(json!({
            "msgtype": "m.text",
            "body": "hello you",
            "m.mentions": { "user_ids": [own()] },
        })),
        message(json!({
            "msgtype": "m.text",
            "body": "* hello again",
            "m.new_content": { "msgtype": "m.text", "body": "hello again" },
            "m.relates_to": { "rel_type": "m.replace", "event_id": "$first:hs.test" },
        })),
        event(
            "m.reaction",
            sender(),
            &json!({
                "m.relates_to": {
                    "rel_type": "m.annotation",
                    "event_id": "$first:hs.test",
                    "key": "+",
                },
            }),
        ),
        event("m.room.member", sender(), &json!({ "membership": "join" })),
    ]
}

/// A rule set and what it means.
struct Case {
    name: &'static str,
    rules: Ruleset,
    /// What the rule that matches each of [`EVENTS`] means.
    events: [PushRule; 6],
    /// The same through the shell's conversion.
    in_the_shell: [PushRule; 6],
    /// What the rules let through of the room; `None` where matrix-sdk does
    /// not read its mode as ruma reads its rules.
    push: Option<RoomPush>,
}

/// The server's default rules, changed by `change`.
fn defaults(change: impl FnOnce(&mut Ruleset)) -> Ruleset {
    let mut rules = Ruleset::server_default(own());
    change(&mut rules);
    rules
}

/// The default rules with one more, put first of its kind (after the master
/// rule).
fn with(rule: NewPushRule) -> Ruleset {
    defaults(|rules| rules.insert(rule, None, None).expect("a valid rule"))
}

fn is(key: &str, pattern: &str) -> PushCondition {
    serde_json::from_value(json!({ "kind": "event_match", "key": key, "pattern": pattern }))
        .expect("a condition")
}

/// An override that says nothing, under these conditions.
fn silencing(id: &str, conditions: Vec<PushCondition>) -> NewPushRule {
    NewPushRule::Override(NewConditionalPushRule::new(
        id.to_owned(),
        conditions,
        Vec::new(),
    ))
}

/// matrix-sdk's own mute of a room: an override whose condition is the room.
fn mute_of(room: &RoomId) -> NewPushRule {
    silencing(room.as_str(), vec![is("room_id", room.as_str())])
}

/// A rule of the room's own kind.
fn rule_of_the_room(actions: Vec<Action>) -> NewPushRule {
    NewPushRule::Room(NewSimplePushRule::new(room().to_owned(), actions))
}

/// A rule for a word of a message.
fn keyword(actions: Vec<Action>) -> NewPushRule {
    NewPushRule::Content(NewPatternedPushRule::new(
        "greeting".to_owned(),
        "hello".to_owned(),
        actions,
    ))
}

/// The default rules for ordinary messages in rooms.
const ORDINARY: [PredefinedUnderrideRuleId; 2] = [
    PredefinedUnderrideRuleId::Message,
    PredefinedUnderrideRuleId::RoomOneToOne,
];

fn cases() -> Vec<Case> {
    use PushRule::{
        AllOff, Edit, Membership, NoRule, Notice, Notifies, Other, Reaction, RoomMentionsOnly,
        RoomMuted, SenderMuted,
    };
    // Plain messages and mentions notify, and four rules silence the rest.
    let usual = [Notifies, Notice, Notifies, Edit, Reaction, Membership];
    // As usual, but that a plain message has another meaning.
    let plain = |meaning| [meaning, Notice, Notifies, Edit, Reaction, Membership];
    let case = |name, rules, events, in_the_shell, push| Case {
        name,
        rules,
        events,
        in_the_shell,
        push: Some(push),
    };
    vec![
        case(
            "the server's defaults",
            defaults(|_| {}),
            usual,
            usual,
            RoomPush::Every,
        ),
        case(
            "the master rule on",
            defaults(|rules| {
                let master = PredefinedOverrideRuleId::Master;
                rules
                    .set_enabled(SdkRuleKind::Override, master, true)
                    .expect("a default rule");
            }),
            [AllOff; 6],
            [AllOff; 6],
            RoomPush::AllOff,
        ),
        case(
            "the master rule on, over a muted room",
            defaults(|rules| {
                rules.insert(mute_of(room()), None, None).expect("valid");
                let master = PredefinedOverrideRuleId::Master;
                rules
                    .set_enabled(SdkRuleKind::Override, master, true)
                    .expect("a default rule");
            }),
            [AllOff; 6],
            [AllOff; 6],
            RoomPush::AllOff,
        ),
        case(
            "a muted room",
            with(mute_of(room())),
            [RoomMuted; 6],
            usual,
            RoomPush::Nothing,
        ),
        case(
            "a muted room, by a rule with a second condition",
            with(silencing(
                "quiet",
                vec![is("sender", "@*"), is("room_id", room().as_str())],
            )),
            [RoomMuted; 6],
            [RoomMuted; 6],
            RoomPush::Nothing,
        ),
        case(
            "another room muted",
            with(mute_of(other_room())),
            usual,
            usual,
            RoomPush::Every,
        ),
        case(
            "mentions only",
            with(rule_of_the_room(Vec::new())),
            plain(RoomMentionsOnly),
            usual,
            RoomPush::Mentions,
        ),
        case(
            "every message of the room, where the default is none",
            defaults(|rules| {
                turn_off_ordinary(rules);
                let rule = rule_of_the_room(vec![Action::Notify]);
                rules.insert(rule, None, None).expect("a valid rule");
            }),
            usual,
            usual,
            RoomPush::Every,
        ),
        Case {
            name: "a rule of the room that is off",
            rules: defaults(|rules| {
                let rule = rule_of_the_room(Vec::new());
                rules.insert(rule, None, None).expect("a valid rule");
                rules
                    .set_enabled(SdkRuleKind::Room, room(), false)
                    .expect("the rule is there");
            }),
            events: usual,
            in_the_shell: usual,
            // `Rules::get_user_defined_room_notification_mode` of matrix-sdk
            // 0.20.1 takes it as on.
            push: None,
        },
        case(
            "mentions only by default, the rules off",
            defaults(turn_off_ordinary),
            plain(NoRule),
            usual,
            RoomPush::Mentions,
        ),
        case(
            "mentions only by default, the rules without actions",
            defaults(|rules| {
                for id in ORDINARY {
                    rules
                        .set_actions(SdkRuleKind::Underride, id, Vec::new())
                        .expect("a default rule");
                }
            }),
            plain(Other),
            usual,
            RoomPush::Mentions,
        ),
        case(
            "a muted sender",
            with(NewPushRule::Sender(NewSimplePushRule::new(
                sender().to_owned(),
                Vec::new(),
            ))),
            plain(SenderMuted),
            plain(SenderMuted),
            RoomPush::Every,
        ),
        case(
            "a keyword that says nothing",
            with(keyword(Vec::new())),
            plain(Other),
            plain(Other),
            RoomPush::Every,
        ),
        case(
            "a keyword, and mentions only",
            defaults(|rules| {
                let notifies = keyword(vec![Action::Notify]);
                for rule in [notifies, rule_of_the_room(Vec::new())] {
                    rules.insert(rule, None, None).expect("a valid rule");
                }
            }),
            usual,
            usual,
            RoomPush::Mentions,
        ),
    ]
}

/// Turns the default rules for ordinary messages off.
fn turn_off_ordinary(rules: &mut Ruleset) {
    for id in ORDINARY {
        rules
            .set_enabled(SdkRuleKind::Underride, id, false)
            .expect("a default rule");
    }
}

/// The predefined rule that a reason of the core's stands for. The `match`
/// has no wildcard, so that a new one has to be named here.
fn predefined(known: KnownRule) -> Option<PredefinedOverrideRuleId> {
    match known {
        KnownRule::Master => Some(PredefinedOverrideRuleId::Master),
        KnownRule::Notice => Some(PredefinedOverrideRuleId::SuppressNotices),
        KnownRule::Edit => Some(PredefinedOverrideRuleId::SuppressEdits),
        KnownRule::Reaction => Some(PredefinedOverrideRuleId::Reaction),
        KnownRule::Membership => Some(PredefinedOverrideRuleId::MemberEvent),
        KnownRule::Other => None,
    }
}

/// Every rule with a reason of its own, and any other last.
fn known_rules() -> impl Iterator<Item = KnownRule> {
    use KnownRule as K;
    successors(Some(K::Master), |known| match known {
        K::Master => Some(K::Notice),
        K::Notice => Some(K::Edit),
        K::Edit => Some(K::Reaction),
        K::Reaction => Some(K::Membership),
        K::Membership => Some(K::Other),
        K::Other => None,
    })
}

/// A rule as its JSON shows it, in the core's facts: a second conversion
/// beside the shell's.
fn facts(rule: AnyPushRuleRef<'_>) -> RuleFacts {
    let (kind, json) = match rule {
        AnyPushRuleRef::Override(rule) => (RuleKind::Override, json!(rule)),
        AnyPushRuleRef::Content(rule) => (RuleKind::Content, json!(rule)),
        AnyPushRuleRef::PostContent(rule) => (RuleKind::PostContent, json!(rule)),
        AnyPushRuleRef::Room(rule) => (RuleKind::Room, json!(rule)),
        AnyPushRuleRef::Sender(rule) => (RuleKind::Sender, json!(rule)),
        AnyPushRuleRef::Underride(rule) => (RuleKind::Underride, json!(rule)),
        other => unreachable!("a kind of ruma's that is new: {other:?}"),
    };
    let id = json["rule_id"].as_str().expect("a rule ID");
    let known = known_rules()
        .find(|known| predefined(*known).is_none_or(|rule| rule.as_str() == id))
        .expect("the last is any other");
    let about_the_room = json!({
        "kind": "event_match",
        "key": "room_id",
        "pattern": room(),
    });
    let conditions = json["conditions"].as_array();
    let actions = json["actions"].as_array().expect("actions");
    RuleFacts {
        kind,
        known,
        names_the_room: conditions.is_some_and(|all| all.contains(&about_the_room))
            || kind == RuleKind::Room && id == room().as_str(),
        notifies: actions.contains(&json!("notify")),
    }
}

/// Which rule matches is asked of ruma alone, and the core says what it
/// means. An event of the account's own matches none.
#[tokio::test]
async fn the_rule_that_ruma_matches_means_what_the_case_says() {
    let context = PushConditionRoomCtx::new(
        room().to_owned(),
        uint!(3),
        own().to_owned(),
        "example".to_owned(),
    );
    for case in cases() {
        for ((event, wanted), of) in events().iter().zip(case.events).zip(EVENTS) {
            let rule = case.rules.get_match(event, &context).await.map(facts);
            assert_eq!(
                classify_rule(rule),
                wanted,
                "{}: {of}, by {rule:?}",
                case.name
            );
        }
        let text = json!({ "msgtype": "m.text", "body": "hello" });
        let mine = event("m.room.message", own(), &text);
        let rule = case.rules.get_match(&mine, &context).await.map(facts);
        assert_eq!(classify_rule(rule), PushRule::NoRule, "{}", case.name);
    }
}

fn member(user: &UserId) -> Raw<AnySyncStateEvent> {
    serde_json::from_value(json!({
        "type": "m.room.member",
        "state_key": user,
        "event_id": format!("$member-{}:hs.test", user.localpart()),
        "sender": user,
        "origin_server_ts": 0,
        "content": { "membership": "join" },
    }))
    .expect("a raw state event")
}

/// A client whose account has `rules`, in the room with two others.
async fn account(server: &MatrixMockServer, rules: &Ruleset) -> (Client, Room) {
    let client = server.client_builder().build().await;
    let rules = json!({ "type": "m.push_rules", "content": { "global": rules } });
    server
        .mock_sync()
        .ok_and_run(&client, |builder| {
            builder.add_custom_global_account_data(rules);
        })
        .await;
    let joined = [own(), sender(), user_id!("@dave:hs.test")]
        .into_iter()
        .fold(JoinedRoomBuilder::new(room()), |joined, user| {
            joined.add_state_event(member(user))
        });
    let room = server.sync_room(&client, joined).await;
    (client, room)
}

fn mode(mode: RoomNotificationMode) -> RoomMode {
    match mode {
        RoomNotificationMode::AllMessages => RoomMode::Every,
        RoomNotificationMode::MentionsAndKeywordsOnly => RoomMode::Mentions,
        RoomNotificationMode::Mute => RoomMode::Nothing,
    }
}

/// Holds an account with a case's rules to it: the shell's conversion of the
/// rule that matches, and matrix-sdk's reading of the room's mode.
async fn hold_to(case: Case) {
    use PushRule::{AllOff, NoRule, Notifies, RoomMentionsOnly, RoomMuted};
    let name = case.name;
    let server = MatrixMockServer::new().await;
    let (client, joined) = account(&server, &case.rules).await;
    for ((event, wanted), of) in events().iter().zip(case.in_the_shell).zip(EVENTS) {
        let matches = levels::matches(&joined, event)
            .await
            .expect("the rules are read");
        let rule = matches.rule;
        assert_eq!(classify_rule(rule), wanted, "{name}: {of}, by {rule:?}");
    }

    let Some(wanted) = case.push else {
        return;
    };
    let settings = client.notification_settings().await;
    let all_off = settings
        .is_push_rule_enabled(SdkRuleKind::Override, PredefinedOverrideRuleId::Master)
        .await
        .expect("the master rule is there");
    let of_the_room = settings
        .get_user_defined_room_notification_mode(room())
        .await;
    let default = settings
        .get_default_room_notification_mode(IsEncrypted::No, IsOneToOne::No)
        .await;
    let push = classify_room(Some(all_off), of_the_room.map(mode), Some(mode(default)));
    assert_eq!(push, wanted, "{name}");

    let [plain, _, mention, ..] = case.events;
    let agrees = match push {
        // A rule about the sender or the text may silence it still.
        RoomPush::Every => ![AllOff, NoRule, RoomMentionsOnly, RoomMuted].contains(&plain),
        RoomPush::Mentions => mention == Notifies,
        RoomPush::Nothing => plain == RoomMuted && mention == plain,
        RoomPush::AllOff => plain == AllOff && mention == plain,
        RoomPush::Unknown => false,
    };
    assert!(agrees, "{name}: {push:?} beside {plain:?} and {mention:?}");
}

/// The same rule sets on an account. "The answer for a room agrees with the
/// decision for a message in it" (D342), so what is let through of the room
/// is held to what a plain message and a mention come to.
#[tokio::test(flavor = "multi_thread")]
async fn an_accounts_rules_mean_the_same_through_the_shell_and_the_sdk() {
    for case in cases() {
        // wiremock blocks on a tokio lock where a mock is dropped. Once the
        // task has used up its cooperative budget that lock is never ready,
        // and the test spins for ever; without a budget it cannot.
        tokio::task::unconstrained(hold_to(case)).await;
    }
}
