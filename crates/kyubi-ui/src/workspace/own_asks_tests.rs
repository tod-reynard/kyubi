// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the question before one of the user's accounts invites
//! another (`own_asks.rs`, D821), with a fake actor that holds back every
//! such command until it comes with what the user agreed to. The person view
//! and the details of a file have theirs beside their other tests.

use std::sync::{Arc, Mutex};

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::layout::OpenKind;
use kyubi_core::moderation::Act;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::crypto::CryptoError;
use kyubi_matrix::account::links::{LinkCommand, LinkTarget};
use kyubi_matrix::account::members::{
    ChatError, Member, MembersCommand, MembersEvent, Membership, Power, Rest, Role,
};
use kyubi_matrix::account::moderation::{Answer, Batch, ModerationCommand};
use kyubi_matrix::account::reach::{OwnAsked, ReachStep};
use kyubi_matrix::account::rows::{RoomKey, UserKey};
use kyubi_matrix::storage::AcctId;

use super::acting::{Target, Wanted};
use super::create_join::actions as create;
use super::invites::actions as invite;
use super::link_opener::{Agreed, actions as link};
use super::members::actions as members;
use super::view_tests::workspace;
use super::{PanelKind, Workspace};
use crate::snapshot::ModelSnap;

/// The user's other account, synthetic.
const OTHER: &str = "@other:example.org";
const OTHER_KEY: UserKey = UserKey(41);
const LINK: &str = "https://matrix.to/#/@other:example.org";

/// What went out, and what was only asked for.
#[derive(Default)]
struct Heard {
    went: Vec<&'static str>,
    held_back: Vec<&'static str>,
}

/// An account of a user who has [`OTHER`] too.
struct Owning {
    acct: AcctId,
    heard: Arc<Mutex<Heard>>,
}

impl Owning {
    /// The question of a command that came with `own`, unless that is what
    /// agrees to it.
    fn asks(&self, what: &'static str, step: ReachStep, own: Option<OwnAsked>) -> Option<OwnAsked> {
        let question = OwnAsked::new(self.acct, OTHER_KEY, step, false);
        let mut heard = self.heard.lock().expect("lock");
        if own == Some(question) {
            heard.went.push(what);
            None
        } else {
            heard.held_back.push(what);
            Some(question)
        }
    }

    fn batch(&self, batch: &Batch, dry: bool) -> Vec<Answer> {
        let pairs = batch.pairs.iter();
        pairs
            .map(|pair| {
                if pair.user != OTHER_KEY {
                    return if dry { Answer::Ready } else { Answer::Done };
                }
                match self.asks("batch", ReachStep::Invite, pair.own) {
                    Some(asked) => Answer::AsksOwn(asked),
                    None if dry => Answer::Ready,
                    None => Answer::Done,
                }
            })
            .collect()
    }
}

impl AccountHandle for Owning {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        match command {
            Command::Invite { own, done, .. } => {
                let asked = self.asks("invite", ReachStep::Invite, own);
                let _told = done.send(asked.map_or(Ok(()), |a| Err(CryptoError::AsksOwn(a))));
            }
            Command::Links(LinkCommand::Open {
                own,
                confirmed,
                done,
                ..
            }) => {
                assert!(confirmed || own.is_none(), "no answer before the question");
                let answer = match self.asks("link", ReachStep::DirectChat, own) {
                    own @ Some(_) => LinkTarget::AskChat { own },
                    None => LinkTarget::Room {
                        room: RoomKey(8),
                        event: None,
                    },
                };
                let _told = done.send(Ok(answer));
            }
            Command::Members(MembersCommand::OpenChat { done, .. }) => {
                let own = self.asks("chat", ReachStep::DirectChat, None);
                let _told = done.send(Err(ChatError::NoChat(own)));
            }
            Command::Members(MembersCommand::StartChat { own, done, .. }) => {
                let own = self.asks("chat", ReachStep::DirectChat, own);
                let _told = done.send(match own {
                    Some(_) => Err(ChatError::NoChat(own)),
                    None => Ok(RoomKey(8)),
                });
            }
            Command::Moderation(
                command @ (ModerationCommand::Plan { .. } | ModerationCommand::Act { .. }),
            ) => {
                let dry = matches!(command, ModerationCommand::Plan { .. });
                if let ModerationCommand::Plan { batch, answers, .. }
                | ModerationCommand::Act { batch, answers, .. } = command
                {
                    for (at, answer) in self.batch(&batch, dry).into_iter().enumerate() {
                        let _told = answers.send((at, answer));
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A window on room 1, whose account's user ID is known.
fn room(cx: &mut TestAppContext) -> (Entity<Workspace>, Arc<Mutex<Heard>>, &mut VisualTestContext) {
    let heard = Arc::<Mutex<Heard>>::default();
    let handle = Arc::new(Owning {
        acct: AcctId::new_random(),
        heard: Arc::clone(&heard),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.accounts[0].user_id = Some("@acting:example.org".to_owned());
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    (workspace, heard, cx)
}

/// How often `what` was held back, and how often it went.
fn counts(heard: &Mutex<Heard>, what: &str) -> (usize, usize) {
    let heard = heard.lock().expect("lock");
    let of = |all: &[&str]| all.iter().filter(|w| **w == what).count();
    (of(&heard.held_back), of(&heard.went))
}

fn focused(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> PanelKind {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_kind(ws.layout.focused_panel())
    })
}

/// The drawn text names both accounts, and the text for the accessibility
/// tree and the snapshot neither by its user ID.
#[gpui::test]
fn both_accounts_are_named_where_they_are_drawn(cx: &mut TestAppContext) {
    let (workspace, _, cx) = room(cx);
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        for unread in [false, true] {
            let asked = OwnAsked::new(ws.accounts[0].acct, OTHER_KEY, ReachStep::Invite, unread);
            let text = ws.own_text(0, asked, Some(OTHER));
            assert!(text.drawn.contains(OTHER), "{}", text.drawn);
            assert!(text.drawn.contains("@acting:example.org"), "{}", text.drawn);
            assert!(!text.label.contains('@'), "{}", text.label);
            assert!(text.label.contains(&ws.accounts[0].label));
        }
    });
}

/// The invite dialog stays open and says what the invitation shows. Sending
/// the same user ID again agrees to that; another one is asked about anew,
/// and closing the dialog sends nothing.
#[gpui::test]
fn the_invite_dialog_asks_before_it_sends(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = room(cx);
    let write = |cx: &mut VisualTestContext, text: &str| {
        workspace.update_in(cx, |ws, window, cx| {
            let panel = ws.layout.focused_panel().raw();
            let input = ws.invite_input(panel).expect("the dialog is open");
            input.update(cx, |state, cx| state.set_value(text, window, cx));
        });
        cx.run_until_parked();
    };
    let asks = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let panel = ws.layout.focused_panel().raw();
            ws.invite_snap(panel, cx).map(|snap| snap.asks_own)
        })
    };
    cx.dispatch_action(invite::Open);
    cx.run_until_parked();
    write(cx, OTHER);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(asks(cx), Some(true));
    assert_eq!(counts(&heard, "invite"), (1, 0));

    // The question is about the one it named.
    write(cx, "@third:example.org");
    assert_eq!(asks(cx), Some(false));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(counts(&heard, "invite"), (2, 0));

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(asks(cx), None);
    assert_eq!(counts(&heard, "invite"), (2, 0), "closing it sends nothing");

    cx.dispatch_action(invite::Open);
    cx.run_until_parked();
    write(cx, OTHER);
    for _ in 0..2 {
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    }
    assert_eq!(counts(&heard, "invite"), (3, 1));
    assert_eq!(asks(cx), None, "sent, so the dialog closes");
}

/// A link in a message: the question before a new chat says it too.
#[gpui::test]
fn a_links_question_names_an_own_account(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = room(cx);
    let follow = |cx: &mut VisualTestContext| {
        workspace.update_in(cx, |ws, window, cx| {
            let panel = ws.layout.focused_panel().raw();
            ws.send_link(panel, 0, LINK.to_owned(), Agreed::No, window, cx);
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            ws.link_snap(ws.layout.focused_panel().raw())
        })
        .expect("it asks")
    };
    let asked = follow(cx);
    assert_eq!(asked.ask, "chat");
    assert!(asked.text.contains("is another of your accounts"));
    assert!(!asked.text.contains('@'), "{}", asked.text);
    cx.dispatch_action(link::Cancel);
    cx.run_until_parked();
    assert_eq!(counts(&heard, "link"), (1, 0));

    follow(cx);
    cx.dispatch_action(link::Confirm);
    cx.run_until_parked();
    assert_eq!(counts(&heard, "link"), (2, 1));
    assert_eq!(focused(&workspace, cx), PanelKind::Timeline(0, RoomKey(8)));
}

/// So does the question about a link in a topic, which the room info draws
/// too.
#[gpui::test]
fn a_topics_link_names_an_own_account(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = room(cx);
    cx.dispatch_action(super::room_info_actions::Open);
    cx.run_until_parked();
    assert_eq!(focused(&workspace, cx), PanelKind::RoomInfo(0, RoomKey(1)));
    workspace.update_in(cx, |ws, window, cx| {
        let panel = ws.layout.focused_panel().raw();
        ws.send_link(panel, 0, LINK.to_owned(), Agreed::No, window, cx);
    });
    cx.run_until_parked();
    let asked = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.link_snap(ws.layout.focused_panel().raw())
    });
    let asked = asked.expect("it asks");
    assert!(asked.text.contains("is another of your accounts"));
    assert!(!asked.text.contains('@'), "{}", asked.text);
    cx.dispatch_action(link::Confirm);
    cx.run_until_parked();
    assert_eq!(counts(&heard, "link"), (1, 1));
}

/// The dialog for a new room takes an address with one press of its button,
/// and asks after that press where the address is an own account's.
#[gpui::test]
fn the_address_dialog_asks_before_it_starts_a_chat(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = room(cx);
    let write = |cx: &mut VisualTestContext, text: &str| {
        workspace.update_in(cx, |ws, window, cx| {
            let field = ws.create_field().expect("the dialog is open");
            field.update(cx, |state, cx| state.set_value(text, window, cx));
        });
        cx.run_until_parked();
    };
    let problem = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).create_snap(cx).map(|snap| snap.problem))
    };
    cx.dispatch_action(create::OpenCreateJoin);
    cx.run_until_parked();
    cx.simulate_keystrokes("tab tab");
    cx.run_until_parked();
    write(cx, OTHER);
    let release = |cx: &mut VisualTestContext| {
        let keystroke = gpui::Keystroke::parse("enter").expect("a key");
        cx.simulate_event(gpui::KeyUpEvent { keystroke });
    };
    // Held down, the key asks once and does not answer.
    release(cx);
    for _ in 0..3 {
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    }
    assert_eq!(problem(cx), Some(Some("own_account")));
    assert_eq!(counts(&heard, "link"), (1, 0));
    let button = cx.update(|_, cx| workspace.read(cx).create_snap(cx).map(|snap| snap.submit));
    assert_eq!(button, Some("Chat with my account"));
    release(cx);
    write(cx, "@third:example.org");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(counts(&heard, "link"), (2, 0), "a yes is for one address");
    release(cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(counts(&heard, "link"), (2, 1));
    assert_eq!(problem(cx), None, "done, so the dialog closes");
}

/// The members view's question before a new chat says it too.
#[gpui::test]
fn the_members_view_asks_about_an_own_account(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = room(cx);
    cx.dispatch_action(members::OpenMembers);
    cx.run_until_parked();
    workspace.update(cx, |ws, cx| {
        let member = Member {
            user: OTHER_KEY,
            display_name: Some("Other".to_owned()),
            user_id: OTHER.to_owned(),
            own: false,
            membership: Membership::Joined,
            power: Power::Level(0),
            listed: false,
            role: Role::User,
            reason: None,
            face: kyubi_matrix::account::avatars::Face::default(),
        };
        let list = MembersEvent::List {
            room: RoomKey(1),
            outcome: Ok(vec![member]),
            rest: Rest::Nothing,
            rights: None,
        };
        ws.members_event(0, list, cx);
    });
    cx.dispatch_action(members::SelectNext);
    cx.dispatch_action(members::OpenChat);
    cx.run_until_parked();
    let text = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Members { chat, .. }) => chat.map(|chat| chat.text),
            _ => None,
        }
    });
    let text = text.expect("it asks");
    assert!(text.contains("is another of your accounts"), "{text}");
    assert!(!text.contains('@'), "{text}");
    assert_eq!(counts(&heard, "chat"), (1, 0));
    cx.dispatch_action(members::StartDm);
    cx.run_until_parked();
    assert_eq!(counts(&heard, "chat"), (1, 1));
    assert_eq!(focused(&workspace, cx), PanelKind::Timeline(0, RoomKey(8)));
}

/// Asks to invite the people `users` to room 1, as `/invite` does.
fn invite_all(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    users: &[u64],
    dry: bool,
) -> Option<(&'static str, usize)> {
    let target = |user: &u64| Target {
        room: RoomKey(1),
        user: UserKey(*user),
        name: None,
        id: None,
    };
    let wanted = Wanted {
        account: 0,
        act: Act::Invite,
        targets: users.iter().map(target).collect(),
        reason: String::new(),
        pattern: false,
        yes: true,
        choose: false,
        dry,
        delete: None,
        joined: None,
        typed: None,
        answers: false,
    };
    workspace.update_in(cx, |ws, window, cx| ws.act_on_people(wanted, window, cx));
    cx.run_until_parked();
    question(workspace, cx)
}

/// The open question's stage, and how many going on would invite.
fn question(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Option<(&'static str, usize)> {
    let snap = cx.update(|_, cx| workspace.read(cx).snapshot(cx).acting)?;
    Some((snap.stage, snap.going))
}

/// `/invite` asks about an own account even with `--yes`, after the others
/// went; closing the question sends nothing, going on invites that one, and
/// a dry run leaves nothing agreed to.
#[gpui::test]
fn a_command_that_invites_asks_despite_yes(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = room(cx);
    assert_eq!(
        invite_all(&workspace, cx, &[41, 7], false),
        Some(("asked", 1))
    );
    assert_eq!(counts(&heard, "batch"), (1, 0));
    cx.simulate_keystrokes("n");
    cx.run_until_parked();
    assert_eq!(question(&workspace, cx), None);
    assert_eq!(counts(&heard, "batch"), (1, 0));

    assert_eq!(invite_all(&workspace, cx, &[41], true), Some(("asked", 1)));
    cx.simulate_keystrokes("y");
    cx.run_until_parked();
    assert_eq!(counts(&heard, "batch"), (2, 0), "a dry run invites nobody");

    invite_all(&workspace, cx, &[41], false);
    cx.simulate_keystrokes("y");
    cx.run_until_parked();
    assert_eq!(counts(&heard, "batch"), (3, 1));
    assert_eq!(question(&workspace, cx), None, "all is done");
}

/// Several own accounts are named to the eye, the first three at least, and
/// counted in the label.
#[gpui::test]
fn a_question_about_several_own_accounts_names_them(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = room(cx);
    let text = |cx: &mut VisualTestContext, count: usize, ids: &[&str]| {
        cx.update(|_, cx| workspace.read(cx).own_text_of_several(0, count, ids))
    };
    let two = text(cx, 2, &["@a:one.test", "@b:two.test"]);
    assert!(
        two.drawn
            .starts_with("2 of them are other accounts of yours (@a:one.test, @b:two.test)."),
        "{}",
        two.drawn
    );
    assert!(!two.label.contains('@'), "{}", two.label);
    let five = text(cx, 5, &["@a:t", "@b:t", "@c:t", "@d:t"]);
    assert!(
        five.drawn.contains("(@a:t, @b:t, @c:t and 2 more)"),
        "{}",
        five.drawn
    );
    let unknown = text(cx, 2, &[]);
    assert_eq!(unknown.drawn.matches('(').count(), 0);
}
