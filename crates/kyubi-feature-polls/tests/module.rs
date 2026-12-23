// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The polls module's declaration (features-and-mscs.md, Adding a module,
//! step 13): its gate through `kyubi-core`'s `resolve` across server
//! facts, flag values and network policies; the names it sends at each
//! resolution; its registration, claims and flag; its egress declaration;
//! and what its actions and its account hook send to the actor.

use std::sync::Mutex;

use kyubi_core::egress::{NetworkPolicy, Transport};
use kyubi_core::gate::{GateReason, Resolution, ServerTier};
use kyubi_feature_api::FeatureModule as _;
use kyubi_feature_api::events::{EventKind, EventRole};
use kyubi_feature_api::gate::{DestinationClass, TransportNeeds};
use kyubi_feature_api::registry::{CoreDefaults, ModuleEntry, Modules};
use kyubi_feature_polls::{
    Create, End, ID, POLLS_FLAG, Polls, Vote, create_command, end_command, names, vote_command,
};
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::facts::ServerFactsData;
use kyubi_matrix::account::poll_start::AnswerRef;
use kyubi_matrix::account::polls::{NewPollKind, PollCommand, PollNames};
use kyubi_matrix::account::rows::{RoomKey, RowKey};
use kyubi_matrix::account::send_as::{SendAs, Target};
use kyubi_matrix::storage::AcctId;

const POLICIES: [NetworkPolicy; 4] = [
    NetworkPolicy::Tor,
    NetworkPolicy::TorExternal,
    NetworkPolicy::Proxy,
    NetworkPolicy::Direct,
];

/// Advertised versions and flags.
type Server = (&'static [(u64, u64)], &'static [&'static str]);

fn facts(versions: &[(u64, u64)], flags: &[&str], policy: NetworkPolicy) -> ServerFactsData {
    ServerFactsData {
        versions: versions.to_vec(),
        flags: flags.iter().map(|f| ((*f).to_owned(), true)).collect(),
        capabilities: Vec::new(),
        policy,
    }
}

fn modules() -> Modules {
    Modules::freeze([&Polls as &'static dyn kyubi_feature_api::FeatureModule])
}

/// Client-only with no stable spec version: whatever the server advertises
/// and whatever the network policy, the module is active exactly when its
/// flag is on, at tier `Unstable`, and sends the unstable names.
#[test]
fn the_gate_resolves_across_servers_flags_and_policies() {
    let modules = modules();
    let servers: [Server; 4] = [
        (&[], &[]),
        (&[(1, 1)], &[]),
        (&[(1, 18)], &["org.matrix.msc3381"]),
        (&[(2, 0)], &["org.matrix.msc3381.stable"]),
    ];
    for (versions, flags) in servers {
        for policy in POLICIES {
            for flag in [false, true] {
                let answers = modules.resolve(
                    &mut |_m: &ModuleEntry| flag,
                    &facts(versions, flags, policy),
                    None,
                );
                let (id, r) = answers.first().expect("one module");
                assert_eq!(*id, ID);
                assert_eq!(r.active, flag, "{versions:?} {flags:?}");
                assert_eq!(r.tier, ServerTier::Unstable);
                let want = if flag {
                    GateReason::Active(ServerTier::Unstable)
                } else {
                    GateReason::Flag
                };
                assert_eq!(r.reason, want);
                assert_eq!(
                    names(*r),
                    flag.then_some(PollNames::Unstable),
                    "sends unstable while active, nothing while not"
                );
            }
        }
    }
}

#[test]
fn the_module_is_registered() {
    let modules = Modules::collect();
    let found: Vec<_> = modules.modules().iter().filter(|m| m.id == ID).collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].flag_key.as_deref(), Some("features.polls"));
    assert_eq!(Polls.info().mscs, &[3381]);
}

/// Its claims: the start under both names as an item with two renderers;
/// responses and ends under both names as aggregations; three actions in
/// its namespace; no command; the vote and end bindings on the selected
/// row of a timeline or thread panel.
#[test]
fn the_module_claims_the_start_and_aggregates_the_rest() {
    let modules = modules();
    let claims = modules.claims();
    assert_eq!(claims.ids, ["polls"]);
    let mut items: Vec<_> = claims.item_types.iter().map(|(_, n)| *n).collect();
    items.sort_unstable();
    assert_eq!(items, ["m.poll.start", "org.matrix.msc3381.poll.start"]);
    let mut aggregations: Vec<_> = claims.aggregation_types.iter().map(|(_, n)| *n).collect();
    aggregations.sort_unstable();
    assert_eq!(
        aggregations,
        [
            "m.poll.end",
            "m.poll.response",
            "org.matrix.msc3381.poll.end",
            "org.matrix.msc3381.poll.response",
        ]
    );
    assert_eq!(claims.renderer_keys.len(), 2);
    let mut actions: Vec<_> = claims.actions.iter().map(|(_, n)| *n).collect();
    actions.sort_unstable();
    assert_eq!(actions, ["polls::Create", "polls::End", "polls::Vote"]);
    let commands: Vec<_> = claims.commands.iter().map(|(_, n)| *n).collect();
    assert_eq!(commands, ["poll"], "the module registers /poll");
    let bindings: Vec<_> = claims.bindings.iter().map(|(_, (_, keys))| *keys).collect();
    assert_eq!(
        bindings,
        [
            "space v 1",
            "space v 2",
            "space v 3",
            "space v 4",
            "space v 5",
            "space v 6",
            "space v 7",
            "space v 8",
            "space v 9",
            "space v e",
        ]
    );
    for spec in Polls.keybindings() {
        assert_eq!(spec.context, "(Timeline || ThreadPanel) && !Input");
    }
    for t in Polls.event_types() {
        assert_eq!(t.kind, EventKind::MessageLike);
        assert_eq!(t.unstable.len(), 1);
        assert!(t.unstable[0].starts_with("org.matrix.msc3381.poll."));
        let want = if t.stable == "m.poll.start" {
            EventRole::Item
        } else {
            EventRole::Aggregation
        };
        assert_eq!(t.role, want, "{}", t.stable);
    }
    assert!(
        modules.check(&CoreDefaults::default(), true).is_ok(),
        "no clash with itself"
    );
}

/// The flag: `features.polls`, on by default (D49).
#[test]
fn the_flag_is_on_by_default() {
    let meta = POLLS_FLAG.metas.first().expect("one setting");
    assert_eq!(meta.key, "features.polls");
    assert_eq!(
        (meta.default_value)().expect("default"),
        serde_json::Value::Bool(true)
    );
    assert_eq!(POLLS_FLAG.feature, Some("polls"));
}

/// Egress: the account's homeserver over TCP, no switch, HTTP only.
#[test]
fn the_module_reaches_only_the_homeserver() {
    let gate = Polls.gate();
    assert_eq!(gate.transport, TransportNeeds::HttpOnly);
    assert!(gate.capability.is_none());
    assert!(gate.room.is_none(), "reading a poll needs no power");
    assert_eq!(gate.egress.len(), 1);
    assert_eq!(gate.egress[0].destination, DestinationClass::Homeserver);
    assert!(matches!(gate.egress[0].transport, Transport::Tcp));
    assert!(gate.egress[0].switch.is_none());
}

fn active() -> Resolution {
    let modules = modules();
    let answers = modules.resolve(
        &mut |_m: &ModuleEntry| true,
        &facts(&[], &[], NetworkPolicy::Direct),
        None,
    );
    answers.first().expect("one").1
}

fn inactive() -> Resolution {
    let modules = modules();
    let answers = modules.resolve(
        &mut |_m: &ModuleEntry| false,
        &facts(&[], &[], NetworkPolicy::Direct),
        None,
    );
    answers.first().expect("one").1
}

/// Each action becomes its command in the panel's room with the core's
/// names, and becomes nothing without a room or where nothing is sent.
#[test]
fn actions_become_commands() {
    let room = Some(RoomKey(5));
    let acct = AcctId::new_random();
    let vote = Vote {
        row: Some(7),
        answer: Some("a".to_owned()),
        number: None,
    };
    match vote_command(&vote, acct, room, active()) {
        Some(PollCommand::Respond {
            send_as,
            target,
            room,
            thread,
            row,
            names,
            answer,
            ..
        }) => {
            assert_eq!(
                (room, row, names),
                (RoomKey(5), RowKey(7), PollNames::Unstable)
            );
            // Sent as the panel's account, the row selected in its panel.
            assert_eq!(send_as, SendAs::new(acct));
            assert_eq!(target, Target { acct, room });
            assert_eq!(thread, None);
            assert_eq!(answer, AnswerRef::Id("a".to_owned()));
        }
        other => panic!("not a response: {other:?}"),
    }
    // A key binding names the answer by its number.
    let by_number = Vote {
        number: Some(2),
        answer: None,
        ..vote.clone()
    };
    assert!(matches!(
        vote_command(&by_number, acct, room, active()),
        Some(PollCommand::Respond {
            answer: AnswerRef::Number(2),
            ..
        })
    ));
    // Without a row, and with no panel to give its selection, or without
    // an answer, nothing is sent.
    let no_row = Vote {
        row: None,
        ..vote.clone()
    };
    assert!(vote_command(&no_row, acct, room, active()).is_none());
    assert!(vote_command(&Vote::default(), acct, room, active()).is_none());
    assert!(vote_command(&vote, acct, None, active()).is_none());
    assert!(vote_command(&vote, acct, room, inactive()).is_none());
    assert!(end_command(&End::default(), acct, room, active()).is_none());
    assert!(matches!(
        end_command(&End { row: Some(7) }, acct, room, active()),
        Some(PollCommand::End {
            row: RowKey(7),
            names: PollNames::Unstable,
            ..
        })
    ));
    let create: Create = serde_json::from_value(serde_json::json!({
        "question": "Tea?", "answers": ["Yes", "No"], "undisclosed": true,
    }))
    .expect("arguments");
    match create_command(&create, acct, room, active()) {
        Some(PollCommand::Create {
            question,
            answers,
            kind,
            max_selections,
            ..
        }) => {
            assert_eq!(question, "Tea?");
            assert_eq!(answers, ["Yes", "No"]);
            assert_eq!(kind, NewPollKind::Undisclosed);
            assert_eq!(max_selections, 1, "one answer by default");
        }
        other => panic!("not a create: {other:?}"),
    }
}

/// A fake account that keeps the commands it was sent.
#[derive(Default)]
struct Fake(Mutex<Vec<Command>>);

impl AccountHandle for Fake {
    fn acct(&self) -> AcctId {
        AcctId::new_random()
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(command);
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// The hook carries a room's resolution to the actor, and ignores the
/// account-level one: relations are kept per room.
#[gpui::test]
fn the_hook_tells_the_actor_per_room(cx: &mut gpui::TestAppContext) {
    let fake = Fake::default();
    let hooks = Polls.account_hooks().expect("hooks");
    cx.update(|app| {
        hooks.on_gate_changed(&fake, None, active(), app);
        hooks.on_gate_changed(&fake, Some(RoomKey(3)), active(), app);
        hooks.on_gate_changed(&fake, Some(RoomKey(4)), inactive(), app);
    });
    let sent = fake.0.lock().expect("lock");
    assert_eq!(sent.len(), 2);
    assert!(matches!(
        sent[0],
        Command::Polls(PollCommand::Room {
            room: RoomKey(3),
            active: true
        })
    ));
    assert!(matches!(
        sent[1],
        Command::Polls(PollCommand::Room {
            room: RoomKey(4),
            active: false
        })
    ));
}

/// `/poll`: the text after the name, split at each `|` and trimmed, is the
/// question and then the answers of a poll of one selection with its
/// results shown; with nothing after the name it is `polls::Create` with no
/// question, which opens the dialog. A draft the core's `check_poll_draft`
/// refuses is refused here with the actor's sentence, so the composer
/// keeps it.
#[test]
fn the_poll_command_makes_a_create_the_core_allows() {
    use kyubi_feature_api::command_line;
    use kyubi_feature_api::composer::ArgError;

    let commands = Polls.composer_commands();
    assert_eq!(
        commands.iter().map(|c| c.spec.name).collect::<Vec<_>>(),
        ["poll"]
    );
    let command = commands.first().expect("the command");
    // As the composer reads a draft whose name ends behind `/poll`.
    let parse = |rest: &str| {
        let given = command_line::read(&command.spec, &rest.into(), 0).expect("no mistake");
        (command.parse)(&given)
    };
    let create = |question: &str, answers: &[&str]| Create {
        question: question.to_owned(),
        answers: answers.iter().map(|a| (*a).to_owned()).collect(),
        undisclosed: false,
        max_selections: 1,
    };
    let made =
        |rest: &str, expected: &Create| parse(rest).is_ok_and(|action| action.partial_eq(expected));
    assert!(made(
        " Lunch? | Pizza |Soup ",
        &create("Lunch?", &["Pizza", "Soup"])
    ));
    assert!(made("Tea?|Yes", &create("Tea?", &["Yes"])));
    assert!(made("", &create("", &[])), "no text: the dialog");
    assert!(made("   ", &create("", &[])), "only spaces: the dialog");
    let refused = |rest: &str| parse(rest).err();
    assert_eq!(
        refused("Lunch?"),
        Some(ArgError("a poll needs 1 to 20 answers"))
    );
    assert_eq!(
        refused("| Pizza | Soup"),
        Some(ArgError("a poll needs a question"))
    );
    assert_eq!(
        refused("Lunch? | Pizza | "),
        Some(ArgError("a poll's answers must not be blank"))
    );
    let many = format!("Pick? {}", "| a ".repeat(21));
    assert_eq!(
        refused(&many),
        Some(ArgError("a poll needs 1 to 20 answers"))
    );
    // The flags stand before the question, and a letter does for each.
    let both = Create {
        undisclosed: true,
        max_selections: 2,
        ..create("Tea?", &["Yes", "No"])
    };
    assert!(made("--undisclosed --select 2 Tea? | Yes | No", &both));
    assert!(made("-us2 Tea? | Yes | No", &both));
    assert_eq!(
        refused("-s two Tea? | Yes"),
        Some(ArgError("--select needs a whole number"))
    );
}
