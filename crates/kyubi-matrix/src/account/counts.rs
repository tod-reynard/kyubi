// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the homeserver's counts of a room's unread messages hold, for the
//! look after a start (D434;
//! [verification.md §110](../../../docs/verification.md#110-the-inbox),
//! "What the shell supplies"). The homeserver counts by the account's push
//! rules, and what notifies here is decided by the room's level (D500), so
//! the core is told how the two differ. This reads that off the rules.

use kyubi_core::levels::{Matched, matched};
use kyubi_core::quiet::RoomMode;
use kyubi_core::thread_rules::ThreadNotify;
use matrix_sdk::ruma::RoomId;
use matrix_sdk::ruma::push::{
    Action, AnyPushRuleRef, PredefinedOverrideRuleId, PredefinedUnderrideRuleId, PushCondition,
    RuleKind, Ruleset,
};

use super::levels::{only_room, without_modes};
use super::quiet;

/// How the homeserver counts in one room, as `LookRoom` takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Counted {
    /// What its rules let through; `None` where its counts say too little.
    pub(super) homeserver: Option<RoomMode>,
    /// Whether something notifies at mentions and keywords that it counts
    /// without a highlight.
    pub(super) beyond_mentions: bool,
}

/// Where the rules cannot be read: nothing is known of the counts.
pub(super) const UNREADABLE: Counted = Counted {
    homeserver: None,
    beyond_mentions: true,
};

/// The account's push rules, read once for all its rooms.
pub(super) struct Rules {
    /// As the homeserver has them.
    theirs: Ruleset,
    /// As a level asks them.
    ours: Ruleset,
}

impl Rules {
    pub(super) fn new(theirs: Ruleset) -> Self {
        Self {
            ours: without_modes(theirs.clone()),
            theirs,
        }
    }

    /// How the homeserver counts in `room`, which has `joined` members.
    /// `threads` is `messages.threads.notify` there, `None` where no thread rules
    /// apply.
    pub(super) fn counted(
        &self,
        room: &RoomId,
        joined: u64,
        threads: Option<ThreadNotify>,
    ) -> Counted {
        let own = self.own_rule(room);
        // Asked after a rule of the room kind, so never where there is one.
        let after = self.asked_after(room);
        let mode = match own {
            Some((RuleKind::Override, true)) => None,
            Some((RuleKind::Override, false)) => Some(RoomMode::Nothing),
            Some((_, true)) => Some(RoomMode::Every),
            Some((_, false)) => (!after).then_some(RoomMode::Mentions),
            None => Some(self.default_mode(joined)),
        };
        let homeserver = mode.filter(|mode| {
            threads != Some(ThreadNotify::All)
                || *mode == RoomMode::Every && !self.has(&UNSUBSCRIBED, true)
        });
        let replies = match threads {
            Some(ThreadNotify::All) => true,
            Some(ThreadNotify::Subscribed) => {
                self.has(&UNSUBSCRIBED, false) && self.has(&SUBSCRIBED, false)
            }
            Some(ThreadNotify::Mentions) | None => false,
        };
        let after_a_room_rule = after && matches!(own, Some((RuleKind::Room, true)));
        Counted {
            homeserver,
            beyond_mentions: replies || after_a_room_rule || self.unmarked(room),
        }
    }

    /// The rule for `room` alone that the homeserver asks first, while it is
    /// on: its kind, and whether it notifies.
    fn own_rule(&self, room: &RoomId) -> Option<(RuleKind, bool)> {
        let notifies = |actions: &[Action]| actions.iter().any(Action::should_notify);
        let own = |conditions: &[PushCondition]| only_room(conditions).is_some_and(|id| id == room);
        let mut overrides = self.theirs.override_.iter();
        if let Some(rule) = overrides.find(|rule| rule.enabled && own(&rule.conditions)) {
            return Some((RuleKind::Override, notifies(&rule.actions)));
        }
        let mut rooms = self.theirs.room.iter();
        let rule = rooms.find(|rule| rule.enabled && rule.rule_id == room)?;
        Some((RuleKind::Room, notifies(&rule.actions)))
    }

    /// What the default rules for ordinary messages let through: the first
    /// that is on and matches says so.
    fn default_mode(&self, joined: u64) -> RoomMode {
        let pair = PredefinedUnderrideRuleId::RoomOneToOne;
        let any = PredefinedUnderrideRuleId::Message;
        let rules = [(joined == 2).then_some(pair), Some(any)];
        let first = rules
            .into_iter()
            .flatten()
            .filter_map(|id| self.theirs.get(RuleKind::Underride, id.as_str()))
            .find(|rule| rule.enabled());
        if first.is_some_and(AnyPushRuleRef::triggers_notification) {
            RoomMode::Every
        } else {
            RoomMode::Mentions
        }
    }

    /// Whether a rule of the user's own that notifies in `room` is asked
    /// after those of the room kind.
    fn asked_after(&self, room: &RoomId) -> bool {
        self.ours.iter().any(|rule| {
            matches!(
                rule,
                AnyPushRuleRef::Sender(_) | AnyPushRuleRef::Underride(_)
            ) && !rule.is_server_default()
                && rule.enabled()
                && rule.triggers_notification()
                && asked_in(rule, room)
        })
    }

    /// Whether a rule asked in `room` names a message without highlighting
    /// it, as many keywords' rules do.
    fn unmarked(&self, room: &RoomId) -> bool {
        self.ours.iter().any(|rule| {
            rule.enabled()
                && !rule.triggers_highlight()
                && rule.rule_id() != PredefinedOverrideRuleId::InviteForMe.as_str()
                && asked_in(rule, room)
                // One of a kind kyubi does not know may name anything.
                && quiet::rule_facts(rule, room).is_none_or(|facts| {
                    matched(Some(facts), rule.is_server_default()) == Matched::Loud
                })
        })
    }

    /// Whether the rules hold one of MSC4306's, and with `on` whether it is
    /// turned on.
    fn has(&self, id: &PredefinedUnderrideRuleId, on: bool) -> bool {
        let rule = self.theirs.get(RuleKind::PostContent, id.as_str());
        rule.is_some_and(|rule| !on || rule.enabled())
    }
}

/// MSC4306's rule, of the kind asked after `Content`, for a reply in a thread that is not subscribed to.
const UNSUBSCRIBED: PredefinedUnderrideRuleId = PredefinedUnderrideRuleId::UnsubscribedThread;
/// And its rule for one that is.
const SUBSCRIBED: PredefinedUnderrideRuleId = PredefinedUnderrideRuleId::SubscribedThread;

/// Whether a rule can match in `room`: not one that names another room.
fn asked_in(rule: AnyPushRuleRef<'_>, room: &RoomId) -> bool {
    let conditions = match rule {
        AnyPushRuleRef::Override(rule)
        | AnyPushRuleRef::PostContent(rule)
        | AnyPushRuleRef::Underride(rule) => &rule.conditions,
        _ => return true,
    };
    !conditions.iter().any(|condition| {
        matches!(
            condition,
            PushCondition::EventMatch(data)
                if data.key == "room_id"
                    && !data.pattern.contains(['*', '?'])
                    && data.pattern != room.as_str()
        )
    })
}

#[cfg(test)]
mod tests {
    use kyubi_core::quiet::RoomMode;
    use kyubi_core::thread_rules::ThreadNotify;
    use matrix_sdk::ruma::push::{RuleKind, Ruleset};
    use matrix_sdk::ruma::{RoomId, room_id, user_id};
    use serde_json::{Value, json};

    use super::{Counted, Rules, SUBSCRIBED, UNSUBSCRIBED};

    fn garden() -> &'static RoomId {
        room_id!("!garden:hs.test")
    }

    /// The default rules, with `more` in front of those of `kind`.
    fn with(kind: &str, more: &Value) -> Ruleset {
        let mut rules = serde_json::to_value(Ruleset::server_default(user_id!("@me:hs.test")))
            .expect("the rules");
        let held = rules[kind].as_array_mut();
        match held {
            Some(held) => held.insert(0, more.clone()),
            None => rules[kind] = json!([more]),
        }
        serde_json::from_value(rules).expect("rules")
    }

    fn rule(id: &str, actions: &Value) -> Value {
        json!({ "rule_id": id, "default": false, "enabled": true, "actions": actions })
    }

    /// An override or underride rule of the user's own.
    fn when(id: &str, key: &str, pattern: &str, actions: &Value) -> Value {
        let mut made = rule(id, actions);
        made["conditions"] = json!([{ "kind": "event_match", "key": key, "pattern": pattern }]);
        made
    }

    fn keyword(actions: &Value) -> Value {
        let mut made = rule("tulips", actions);
        made["pattern"] = json!("tulips");
        made
    }

    fn how(rules: Ruleset) -> Counted {
        Rules::new(rules).counted(garden(), 5, None)
    }

    const fn counted(homeserver: Option<RoomMode>, beyond_mentions: bool) -> Counted {
        Counted {
            homeserver,
            beyond_mentions,
        }
    }

    /// The default rules count every message, and highlight each mention.
    /// The first of the two for ordinary messages that is on decides, the
    /// one for a room of two only there.
    #[test]
    fn the_default_rules_say_what_is_counted() {
        let every = Some(RoomMode::Every);
        let mentions = Some(RoomMode::Mentions);
        let rules = || Ruleset::server_default(user_id!("@me:hs.test"));
        assert_eq!(how(rules()), counted(every, false));
        let kind = RuleKind::Underride;
        let mut pair_silent = rules();
        pair_silent
            .set_actions(kind.clone(), ".m.rule.room_one_to_one", vec![])
            .expect("the rule");
        let mut pair_off = pair_silent.clone();
        pair_off
            .set_enabled(kind.clone(), ".m.rule.room_one_to_one", false)
            .expect("the rule");
        let mut both_off = pair_off.clone();
        both_off
            .set_enabled(kind, ".m.rule.message", false)
            .expect("the rule");
        for (rules, two, more) in [
            (pair_silent, mentions, every),
            (pair_off, every, every),
            (both_off, mentions, mentions),
        ] {
            let rules = Rules::new(rules);
            for (joined, expected) in [(2, two), (3, more)] {
                let how = rules.counted(garden(), joined, None);
                assert_eq!(how, counted(expected, false), "{joined}");
            }
        }
    }

    /// The room's own rule comes before the default ones; an override that
    /// notifies hides which of the messages are mentions.
    #[test]
    fn a_rule_for_the_room_alone_says_what_is_counted_there() {
        let id = garden().as_str();
        let silent = || json!([]);
        let loud = || json!(["notify"]);
        for (rules, homeserver) in [
            (
                with("override", &when(id, "room_id", id, &silent())),
                Some(RoomMode::Nothing),
            ),
            (with("override", &when(id, "room_id", id, &loud())), None),
            (with("room", &rule(id, &silent())), Some(RoomMode::Mentions)),
            (with("room", &rule(id, &loud())), Some(RoomMode::Every)),
        ] {
            let rules = Rules::new(rules);
            let there = rules.counted(garden(), 5, None);
            assert_eq!(there, counted(homeserver, false));
            let elsewhere = rules.counted(room_id!("!kitchen:hs.test"), 5, None);
            assert_eq!(elsewhere, counted(Some(RoomMode::Every), false));
        }
    }

    /// A keyword whose rule does not highlight is counted and is no
    /// mention; one that highlights, one turned off and one of another room
    /// change nothing.
    #[test]
    fn a_rule_without_a_highlight_goes_beyond_mentions() {
        let every = Some(RoomMode::Every);
        let highlight = json!(["notify", { "set_tweak": "highlight" }]);
        let mut off = keyword(&json!(["notify"]));
        off["enabled"] = json!(false);
        let elsewhere = when("else", "room_id", "!kitchen:hs.test", &json!(["notify"]));
        let here = when("here", "content.body", "*tulips*", &json!(["notify"]));
        for (rules, beyond) in [
            (with("content", &keyword(&json!(["notify"]))), true),
            (with("content", &keyword(&highlight)), false),
            (with("content", &off), false),
            (with("underride", &elsewhere), false),
            (with("underride", &here), true),
            (
                with("sender", &rule("@ada:hs.test", &json!(["notify"]))),
                true,
            ),
        ] {
            assert_eq!(how(rules), counted(every, beyond));
        }
    }

    /// The homeserver asks a room's rule before one for a sender, which it
    /// then never comes to: not counted at all where the room's rule keeps
    /// quiet, and counted without a highlight where it does not.
    #[test]
    fn a_rule_after_the_room_s_is_never_reached() {
        let highlight = json!(["notify", { "set_tweak": "highlight" }]);
        for (actions, homeserver, beyond) in [
            (json!([]), None, false),
            (json!(["notify"]), Some(RoomMode::Every), true),
        ] {
            let mut rules = with("sender", &rule("@ada:hs.test", &highlight));
            let of_room =
                serde_json::from_value(rule(garden().as_str(), &actions)).expect("a rule");
            rules.room.insert(of_room);
            assert_eq!(how(rules), counted(homeserver, beyond));
        }
    }

    /// What `messages.threads.notify` lets through that is no mention, and what the
    /// homeserver counts of it.
    #[test]
    fn replies_in_threads_go_beyond_mentions() {
        let every = Some(RoomMode::Every);
        let (all, subscribed) = (ThreadNotify::All, ThreadNotify::Subscribed);
        let mut plain = Ruleset::server_default(user_id!("@me:hs.test"));
        plain.postcontent.clear();
        let mut both = plain.clone();
        for (id, actions) in [(UNSUBSCRIBED, json!([])), (SUBSCRIBED, json!(["notify"]))] {
            let made = when(id.as_str(), "content.none", "none", &actions);
            let made = serde_json::from_value(made).expect("a rule");
            both.postcontent.insert(made);
        }
        let quiet = with("room", &rule(garden().as_str(), &json!([])));
        for (rules, threads, expected) in [
            (&plain, all, counted(every, true)),
            (&plain, subscribed, counted(every, false)),
            (&plain, ThreadNotify::Mentions, counted(every, false)),
            (&both, all, counted(None, true)),
            (&both, subscribed, counted(every, true)),
            (&quiet, all, counted(None, true)),
        ] {
            let how = Rules::new(rules.clone()).counted(garden(), 5, Some(threads));
            assert_eq!(how, expected);
        }
    }
}
