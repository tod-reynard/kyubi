// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of what a room says of somebody's changed identity
//! (`identity_notice.rs`, D870, D871), with a fake account that records each
//! answer: by the keys and by the buttons, in the timeline and in a thread's
//! panel.

use std::sync::{Arc, Mutex};

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::identity_change::{Answer, Seen, Standing};
use kyubi_core::layout::{OpenKind, PanelId};
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command};
use kyubi_matrix::account::crypto::{CryptoError, FlowKey};
use kyubi_matrix::account::identities::{
    ChangedPerson, IdentityChange, IdentityCommand, IdentityNotice,
};
use kyubi_matrix::account::read_only::HeldBack;
use kyubi_matrix::account::rows::{RoomKey, UserKey};
use kyubi_matrix::account::threads::ThreadKey;
use kyubi_matrix::storage::AcctId;

use super::super::Workspace;
use super::super::context_menu_tests::{click, drawn};
use super::super::identity_notice::said;
use super::super::people::tests::person;
use super::composer::composer_focused;
use super::{workspace, workspace_of};
use crate::a11y::Pressables;
use crate::snapshot::{IdentitySnap, ModelSnap};

/// What the fake account was asked.
#[derive(Clone, Debug, PartialEq)]
enum Asked {
    Settle(Answer, Vec<(UserKey, Seen)>),
    Verify(UserKey, Option<Seen>),
    Block(Vec<(UserKey, Seen)>),
}

type Log = Arc<Mutex<Vec<Asked>>>;

struct Fake {
    acct: AcctId,
    log: Log,
    /// Whether what was shown is no longer so.
    moved: bool,
}

impl Fake {
    fn start(moved: bool) -> (Arc<dyn AccountHandle>, Log) {
        let log = Log::default();
        let fake = Self {
            acct: AcctId::new_random(),
            log: Arc::clone(&log),
            moved,
        };
        (Arc::new(fake), log)
    }
}

impl AccountHandle for Fake {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let asked = match command {
            Command::Identities(IdentityCommand::Settle {
                answer,
                people,
                done,
            }) => {
                let _answered = done.send(if self.moved {
                    Err(CryptoError::HeldBack(HeldBack::IdentityMoved))
                } else {
                    Ok(())
                });
                Asked::Settle(answer, people)
            }
            Command::Identities(IdentityCommand::Block { people, done }) => {
                let _answered = done.send(Ok(()));
                Asked::Block(people)
            }
            Command::RequestMemberVerification { user, shown, done } => {
                let _answered = done.send(Ok(FlowKey(9)));
                Asked::Verify(user, shown)
            }
            _ => return Ok(()),
        };
        if let Ok(mut log) = self.log.lock() {
            log.push(asked);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

fn seen(key: u64, standing: Standing) -> Seen {
    Seen { key, standing }
}

/// A notice about the people with `keys`.
fn notice(change: IdentityChange, keys: &[u64], holds: bool) -> IdentityNotice {
    let standing = match change {
        IdentityChange::Reset => Standing::Reset,
        IdentityChange::Broken => Standing::Broken,
        IdentityChange::Lapsed => Standing::Lapsed,
    };
    let people = keys.iter().map(|&key| ChangedPerson {
        person: person(key, Some(&format!("Person {key}")), "@some:example.org"),
        seen: seen(key * 10, standing),
    });
    IdentityNotice {
        change,
        people: people.collect(),
        holds,
    }
}

/// Room 1 says `notice`.
fn say(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, notice: Option<IdentityNotice>) {
    workspace.update(cx, |ws, cx| {
        let model = ws.accounts.get_mut(0).expect("the account");
        model.apply(AccountEvent::IdentityNotice {
            room: RoomKey(1),
            notice,
        });
        cx.notify();
    });
    cx.run_until_parked();
}

fn open(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> PanelId {
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    cx.update(|_, cx| workspace.read(cx).layout.focused_panel())
}

/// What `panel`'s snapshot has of it.
fn snap(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    panel: PanelId,
) -> Option<IdentitySnap> {
    cx.update(|_, cx| match workspace.read(cx).panel_model(panel, cx) {
        Some(ModelSnap::Timeline { identity, .. } | ModelSnap::Thread { identity, .. }) => identity,
        other => panic!("no room or thread: {other:?}"),
    })
}

fn status(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| {
        let status = workspace.read(cx).status.clone();
        status.as_deref().unwrap_or_default().to_owned()
    })
}

/// The parts of the bars that are drawn.
fn buttons(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, cx| {
        let all = Pressables::drawn(window, cx);
        let ids = all.iter().filter(|d| d.id.contains(".identity."));
        ids.map(|d| d.id.rsplit('.').next().unwrap_or_default().to_owned())
            .collect()
    })
}

fn log(log: &Log) -> Vec<Asked> {
    std::mem::take(&mut *log.lock().expect("no panic"))
}

/// Each button and each key gives the answer that fits what is said, with
/// the identity that was shown, and the bar stays until the account says
/// that it is settled.
#[gpui::test]
fn a_changed_identity_is_verified_or_taken_note_of(cx: &mut TestAppContext) {
    let (handle, asked) = Fake::start(false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open(&workspace, cx);
    assert_eq!(snap(&workspace, cx, panel), None);
    assert_eq!(buttons(cx), Vec::<String>::new());

    let cases = [
        (
            IdentityChange::Reset,
            false,
            Answer::Dismiss,
            Standing::Reset,
        ),
        (IdentityChange::Broken, true, Answer::GoOn, Standing::Broken),
        (IdentityChange::Lapsed, true, Answer::GoOn, Standing::Lapsed),
    ];
    for (change, holds, answer, standing) in cases {
        say(&workspace, cx, Some(notice(change, &[4], holds)));
        let told = IdentitySnap {
            change: change.name(),
            people: 1,
            holds,
            blockable: usize::from(change != IdentityChange::Lapsed),
            asks: None,
        };
        assert_eq!(snap(&workspace, cx, panel), Some(told.clone()));
        let settled = Asked::Settle(answer, vec![(UserKey(4), seen(40, standing))]);
        let at = drawn(cx, "kyubi.panel.timeline.", ".identity.accept");
        click(cx, at);
        assert_eq!(log(&asked), std::slice::from_ref(&settled));
        cx.simulate_keystrokes("g y");
        cx.run_until_parked();
        assert_eq!(log(&asked), [settled]);
        assert_eq!(snap(&workspace, cx, panel), Some(told));

        let at = drawn(cx, "kyubi.panel.timeline.", ".identity.verify");
        click(cx, at);
        let verified = Asked::Verify(UserKey(4), Some(seen(40, standing)));
        assert_eq!(log(&asked), [verified]);
        open(&workspace, cx);
    }
    cx.simulate_keystrokes("g shift-v");
    cx.run_until_parked();
    assert_eq!(log(&asked).len(), 1);
    open(&workspace, cx);

    say(&workspace, cx, None);
    assert_eq!(snap(&workspace, cx, panel), None);
    cx.simulate_keystrokes("g y");
    cx.simulate_keystrokes("g shift-v");
    cx.run_until_parked();
    assert_eq!(log(&asked), []);
}

/// Whoever answers the notice while they write goes on writing: a press on
/// its button leaves the message field the keys.
#[gpui::test]
fn taking_note_leaves_the_message_field_the_keys(cx: &mut TestAppContext) {
    let (handle, asked) = Fake::start(false);
    let (workspace, cx) = workspace(cx, handle);
    open(&workspace, cx);
    say(
        &workspace,
        cx,
        Some(notice(IdentityChange::Broken, &[4], true)),
    );
    cx.simulate_keystrokes("a");
    cx.run_until_parked();
    assert!(composer_focused(&workspace, cx));
    let at = drawn(cx, "kyubi.panel.timeline.", ".identity.accept");
    click(cx, at);
    assert_eq!(log(&asked).len(), 1);
    assert!(composer_focused(&workspace, cx));
}

/// Several people are settled at once and verified one by one, from their
/// profiles; three are named, and of more two and a count.
#[gpui::test]
fn several_changed_identities_are_said_together(cx: &mut TestAppContext) {
    let (handle, asked) = Fake::start(false);
    let (workspace, cx) = workspace(cx, handle);
    let _panel = open(&workspace, cx);
    say(
        &workspace,
        cx,
        Some(notice(IdentityChange::Reset, &[1, 2, 3], false)),
    );
    assert_eq!(buttons(cx), ["block", "accept"]);
    cx.simulate_keystrokes("g shift-v");
    cx.run_until_parked();
    assert_eq!(log(&asked), []);
    cx.simulate_keystrokes("g y");
    cx.run_until_parked();
    let people = [1, 2, 3].map(|key| (UserKey(key), seen(key * 10, Standing::Reset)));
    assert_eq!(
        log(&asked),
        [Asked::Settle(Answer::Dismiss, people.to_vec())]
    );
}

/// `g shift-b` asks whether to block them, and so does the button. While it
/// asks, the question alone has the keys, whoever was writing. `escape` does
/// nothing; `enter` blocks those whom the notice showed, and the one who
/// writes goes on.
#[gpui::test]
fn who_changed_an_identity_is_blocked_once_asked(cx: &mut TestAppContext) {
    let (handle, asked) = Fake::start(false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open(&workspace, cx);
    let asks = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext| {
        snap(workspace, cx, panel).and_then(|identity| identity.asks)
    };
    let two = notice(IdentityChange::Reset, &[1, 2], false);
    say(&workspace, cx, Some(two.clone()));
    cx.simulate_keystrokes("g shift-b");
    cx.run_until_parked();
    let text = asks(&workspace, cx).expect("a question");
    let start = "Block all devices of Person 1 and Person 2? From your next message on";
    assert!(text.starts_with(start), "{text}");
    assert_eq!(buttons(cx), ["confirm", "cancel"]);
    cx.simulate_keystrokes("g shift-v");
    cx.run_until_parked();
    assert_eq!(log(&asked), [], "the question has the keys");
    cx.simulate_keystrokes("g shift-b escape");
    cx.run_until_parked();
    assert_eq!(asks(&workspace, cx), None);
    assert_eq!(log(&asked), []);

    let at = drawn(cx, "kyubi.panel.timeline.", ".identity.block");
    cx.simulate_keystrokes("a");
    cx.run_until_parked();
    assert!(composer_focused(&workspace, cx));
    click(cx, at);
    assert!(!composer_focused(&workspace, cx));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let people = [1, 2].map(|key| (UserKey(key), seen(key * 10, Standing::Reset)));
    assert_eq!(log(&asked), [Asked::Block(people.to_vec())]);
    assert_eq!(status(&workspace, cx), "The block is set");
    assert!(composer_focused(&workspace, cx));

    // By the mouse alone.
    let at = drawn(cx, "kyubi.panel.timeline.", ".identity.block");
    click(cx, at);
    let at = drawn(cx, "kyubi.panel.timeline.", ".identity.ask.cancel");
    click(cx, at);
    assert_eq!(log(&asked), []);
    let at = drawn(cx, "kyubi.panel.timeline.", ".identity.block");
    click(cx, at);
    let at = drawn(cx, "kyubi.panel.timeline.", ".identity.ask.confirm");
    click(cx, at);
    assert_eq!(log(&asked), [Asked::Block(people.to_vec())]);
}

/// A question about an identity that has changed once more is gone, and so
/// is one whose notice is. Where nobody can be blocked there is no button.
#[gpui::test]
fn a_question_about_what_was_shown_before_is_none(cx: &mut TestAppContext) {
    let (handle, asked) = Fake::start(false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open(&workspace, cx);
    let first = notice(IdentityChange::Broken, &[4], true);
    let mut later = first.clone();
    later.people[0].seen.key += 1;
    for now in [Some(later), None] {
        say(&workspace, cx, Some(first.clone()));
        cx.simulate_keystrokes("g shift-b");
        cx.run_until_parked();
        assert!(snap(&workspace, cx, panel).is_some_and(|now| now.asks.is_some()));
        say(&workspace, cx, now);
        assert!(snap(&workspace, cx, panel).is_none_or(|now| now.asks.is_none()));
        say(&workspace, cx, Some(first.clone()));
        let back = snap(&workspace, cx, panel).expect("the notice");
        assert_eq!(back.asks, None, "it does not come back");
        workspace.update_in(cx, Workspace::block_identity);
        cx.run_until_parked();
        assert_eq!(log(&asked), []);
    }
    let lapsed = notice(IdentityChange::Lapsed, &[4], true);
    say(&workspace, cx, Some(lapsed));
    assert_eq!(buttons(cx), ["verify", "accept"]);
    cx.simulate_keystrokes("g shift-b");
    cx.run_until_parked();
    assert!(status(&workspace, cx).starts_with("Refused"));
}

/// A notice can be about another account of the profile, which is never
/// blocked: the question leaves it out, and where nobody else is left there is
/// no button. The block is the account's whose room it is.
#[gpui::test]
fn an_account_of_the_profile_is_left_out(cx: &mut TestAppContext) {
    let (first, other) = Fake::start(false);
    let (second, asked) = Fake::start(false);
    let (workspace, cx) = workspace_of(cx, vec![first, second]);
    workspace.update(cx, |ws, _| {
        ws.accounts[0].user_id = Some("@ada:example.org".to_owned());
        ws.accounts[1].user_id = Some("@eve:example.org".to_owned());
    });
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(1, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    let says = |cx: &mut VisualTestContext, notice| {
        workspace.update(cx, |ws, cx| {
            ws.accounts[1].apply(AccountEvent::IdentityNotice {
                room: RoomKey(1),
                notice: Some(notice),
            });
            cx.notify();
        });
        cx.run_until_parked();
        snap(&workspace, cx, panel).expect("a notice").blockable
    };
    let mut both = notice(IdentityChange::Reset, &[1, 2], false);
    both.people[0].person = person(1, Some("Ada"), "@ada:example.org");
    let mut alone = both.clone();
    alone.people.truncate(1);
    assert_eq!(says(cx, alone), 0);
    assert!(!buttons(cx).contains(&"block".to_owned()));
    assert_eq!(says(cx, both), 1);
    cx.simulate_keystrokes("g shift-b");
    cx.run_until_parked();
    let text = snap(&workspace, cx, panel).and_then(|now| now.asks);
    let text = text.expect("a question");
    let start = "Block all devices of Person 2 for account 2?";
    assert!(
        text.to_lowercase().starts_with(&start.to_lowercase()),
        "{text}"
    );
    cx.simulate_keystrokes("y");
    cx.run_until_parked();
    let stranger = (UserKey(2), seen(20, Standing::Reset));
    assert_eq!(log(&asked), [Asked::Block(vec![stranger])]);
    assert_eq!(log(&other), []);
}

/// A thread's panel says what its room does. An answer about an identity
/// that changed once more meanwhile is told to have done nothing.
#[gpui::test]
fn a_thread_says_it_and_a_late_answer_is_told(cx: &mut TestAppContext) {
    let (handle, asked) = Fake::start(true);
    let (workspace, cx) = workspace(cx, handle);
    let room = open(&workspace, cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_thread(room, 0, RoomKey(1), ThreadKey(7), window, cx);
    });
    cx.run_until_parked();
    say(
        &workspace,
        cx,
        Some(notice(IdentityChange::Broken, &[4], true)),
    );
    let thread = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    assert_eq!(snap(&workspace, cx, thread), snap(&workspace, cx, room));
    let at = drawn(cx, "kyubi.panel.thread.", ".identity.accept");
    click(cx, at);
    assert_eq!(log(&asked).len(), 1);
    let said = status(&workspace, cx);
    assert!(said.starts_with("Not done"), "{said}");
}

/// The bar's words say whom it is about without a user ID, what may have
/// happened, and that nothing goes out where that is so.
#[test]
fn the_words_say_who_and_whether_messages_are_held_back() {
    let one = said(&notice(IdentityChange::Reset, &[1], false));
    assert!(one.starts_with("Identity reset: Person 1."), "{one}");
    let three = said(&notice(IdentityChange::Reset, &[1, 2, 3], false));
    assert!(
        three.starts_with("Identities reset: Person 1, Person 2 and Person 3."),
        "{three}"
    );
    let five = said(&notice(IdentityChange::Reset, &[1, 2, 3, 4, 5], false));
    assert!(five.contains("Person 1, Person 2 and 3 others."), "{five}");
    for change in [IdentityChange::Broken, IdentityChange::Lapsed] {
        for people in [&[1][..], &[1, 2]] {
            for holds in [true, false] {
                let text = said(&notice(change, people, holds));
                assert_eq!(text.contains("Nothing encrypted is sent"), holds, "{text}");
                assert!(!text.contains("example.org"), "{text}");
            }
        }
    }
}
