// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the members view (`members.rs`) with a fake account: the
//! panel follows its room's member list through the panel's account and
//! stops when closed; it lists one membership at a time in the core's
//! order (`member_order`, verification.md §38), filtered by the field's
//! text; the selection stays on its member while the list changes and is
//! dropped when the member is no longer listed; each member carries its
//! membership, power and role; and `members::OpenChat` opens the selected
//! member's direct room through the panel's account, or asks whether to
//! start one, which only `room::StartDm` does, for the member asked about.

use std::sync::{Arc, Mutex};

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::members::{
    ChatError, ChatOutcome, Member, MembersCommand, MembersError, MembersEvent, Membership, Power,
    Rest, Role,
};
use kyubi_matrix::account::rows::{RoomKey, UserKey};
use kyubi_matrix::storage::AcctId;

use super::super::identity::{self, Element};
use super::super::link_opener::LINK_WAITS;
use super::super::members::actions as members;
use super::super::{PanelKind, Workspace};
use super::identity::same;
use super::navigator::painted_over;
use super::workspace;
use crate::snapshot::{ChatAskSnap, MemberSnap, ModelSnap};

/// What the fake heard: each members command, written out.
type Heard = Arc<Mutex<Vec<String>>>;

/// An actor that records the members commands it is sent, and answers a
/// member's direct room: room 7 for member 42, none for any other; a
/// confirmed chat answers room 8.
struct Following {
    acct: AcctId,
    heard: Heard,
}

impl AccountHandle for Following {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::Members(command) = command {
            let said = match command {
                MembersCommand::Open { room } => format!("open {}", room.0),
                MembersCommand::Refresh { room } => format!("refresh {}", room.0),
                MembersCommand::Close { room } => format!("close {}", room.0),
                MembersCommand::OpenChat { member, done } => {
                    let answer = if member == UserKey(42) {
                        Ok(RoomKey(7))
                    } else {
                        Err(ChatError::NoChat(None))
                    };
                    let _answered = done.send(answer);
                    format!("chat {}", member.0)
                }
                MembersCommand::StartChat {
                    member,
                    own: None,
                    done,
                } => {
                    let _answered = done.send(Ok(RoomKey(8)));
                    format!("start {}", member.0)
                }
                MembersCommand::StartChat { .. } => "not asked".to_owned(),
                MembersCommand::Mentionable { room, .. } => format!("mentionable {}", room.0),
                MembersCommand::Everybody { room, .. } => format!("everybody {}", room.0),
            };
            if let Ok(mut heard) = self.heard.lock() {
                heard.push(said);
            }
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

pub(super) fn member(
    user: u64,
    name: Option<&str>,
    membership: Membership,
    power: Power,
    role: Role,
) -> Member {
    Member {
        user: UserKey(user),
        display_name: name.map(ToOwned::to_owned),
        user_id: format!("@user{user}:example.org"),
        own: false,
        membership,
        power,
        listed: power != Power::Level(0),
        role,
        reason: None,
        face: kyubi_matrix::account::avatars::Face::default(),
    }
}

/// A member's user ID and name are for drawing, and never in a log (D92).
#[test]
fn a_member_s_debug_output_names_nobody() {
    let logged = format!("{:?}", room_members());
    for said in ["example.org", "@", "Alice", "bob"] {
        assert!(!logged.contains(said), "{said} in {logged}");
    }
}

/// Room 1's members: four joined (a creator, an administrator, a moderator
/// without a name, and a user), one invited, one who left and one banned,
/// in an order the core does not keep.
fn room_members() -> Vec<Member> {
    use Membership::{Banned, Invited, Joined, Left};
    vec![
        member(1, Some("Alice"), Joined, Power::Level(0), Role::User),
        member(
            2,
            Some("bob"),
            Joined,
            Power::Level(100),
            Role::Administrator,
        ),
        member(3, Some("Zed"), Joined, Power::Creator, Role::Creator),
        member(4, None, Joined, Power::Level(50), Role::Moderator),
        member(5, Some("Erin"), Invited, Power::Level(0), Role::User),
        member(6, Some("Carol"), Left, Power::Level(0), Role::User),
        member(7, Some("Dave"), Banned, Power::Level(0), Role::User),
    ]
}

/// The focused members view's membership, filter, listed keys and
/// selection.
fn view(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Option<(&'static str, String, Vec<u64>, Option<u64>)> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Members {
                membership,
                filter,
                members,
                selected,
                ..
            }) => Some((
                membership,
                filter,
                members.iter().map(|m| m.user).collect(),
                selected,
            )),
            _ => None,
        }
    })
}

/// Opens room 1's members view from its timeline, and hands it `members`
/// as its actor would.
fn open_with(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, members_list: Vec<Member>) {
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    cx.dispatch_action(members::OpenMembers);
    cx.run_until_parked();
    deliver(workspace, cx, members_list);
}

/// Hands room 1's members view a list, as its actor would send one.
pub(super) fn deliver(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    members_list: Vec<Member>,
) {
    workspace.update(cx, |ws, cx| {
        ws.members_event(
            0,
            MembersEvent::List {
                room: RoomKey(1),
                outcome: Ok(members_list),
                rest: Rest::Nothing,
                rights: None,
            },
            cx,
        );
    });
    cx.run_until_parked();
}

/// While the homeserver is asked for the rest, the members the account knows
/// are listed and the view says that more are coming. They stay when the
/// rest does not come, which the view says too, and a list without some of
/// those who left says so where it shows who left.
#[gpui::test]
fn the_members_known_are_listed_while_the_rest_loads(cx: &mut TestAppContext) {
    let handle: Arc<dyn AccountHandle> = Arc::new(Following {
        acct: AcctId::new_random(),
        heard: Heard::default(),
    });
    let (workspace, cx) = workspace(cx, handle);
    let send = |cx: &mut VisualTestContext, outcome, rest| {
        workspace.update(cx, |ws, cx| {
            let event = MembersEvent::List {
                room: RoomKey(1),
                outcome,
                rest,
                rights: None,
            };
            ws.members_event(0, event, cx);
        });
        cx.run_until_parked();
    };
    let state = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            match ws.panel_model(ws.layout.focused_panel(), cx) {
                Some(ModelSnap::Members { state, members, .. }) => Some((state, members.len())),
                _ => None,
            }
        })
    };
    let says = |cx: &mut VisualTestContext, text: &str| {
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.update(|window, _| window.debug_a11y_tree_json())
            .is_some_and(|tree| tree.contains(text))
    };

    open_with(&workspace, cx, Vec::new());
    send(cx, Ok(Vec::new()), Rest::Coming);
    assert_eq!(state(cx), Some(("loading", 0)));
    assert!(says(cx, "Loading members"), "nobody is known yet");

    send(cx, Ok(room_members()), Rest::Coming);
    assert_eq!(state(cx), Some(("partly", 4)));
    assert!(says(cx, "Loading the rest"));
    assert!(says(cx, "joined members: 4 so far"));

    send(cx, Err(MembersError::UnknownRoom), Rest::Unread);
    assert_eq!(state(cx), Some(("failed", 4)), "who is known stays");
    assert!(says(cx, "The members could not all be read"));

    // Asked again, the list still says that it lacks some.
    cx.dispatch_action(members::Refresh);
    cx.run_until_parked();
    assert_eq!(state(cx), Some(("partly", 4)));
    assert!(says(cx, "Loading the rest"));

    send(cx, Ok(room_members()), Rest::SomeWhoLeft);
    assert_eq!(state(cx), Some(("shown_but_left", 4)));
    assert!(!says(cx, "Not everybody who left is known"));
    workspace.update(cx, |ws, cx| ws.show_membership(members::List::Left, cx));
    cx.run_until_parked();
    assert!(says(cx, "Not everybody who left is known"));
}

/// Types `text` into the focused members view's filter field.
fn type_filter(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, text: &str) {
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    workspace.update_in(cx, |ws, window, cx| {
        if let Some(input) = ws.member_filter(panel) {
            input.update(cx, |state, cx| state.replace(text.to_owned(), window, cx));
        }
    });
    cx.run_until_parked();
}

/// The list's fallback avatars obey the one switch of every avatar (D499):
/// in the member's colour with it on, a plain tile with it off.
#[gpui::test]
fn the_lists_avatars_obey_the_switch_of_all_avatars(cx: &mut TestAppContext) {
    let handle: Arc<dyn AccountHandle> = Arc::new(Following {
        acct: AcctId::new_random(),
        heard: Heard::default(),
    });
    let (workspace, cx) = workspace(cx, handle);
    let listed = room_members();
    let seed = listed.first().expect("a member").face.seed;
    open_with(&workspace, cx, listed);
    for on in [true, false] {
        let (panel, want) = workspace.update(cx, |ws, cx| {
            ws.identity_colours = identity::only(Element::Avatars, on);
            cx.notify();
            let t = &ws.tokens;
            let want = if on { t.hashed(seed) } else { t.surface_raised };
            (ws.layout.focused_panel().raw(), want)
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let selector: &'static str = format!("members-{panel}-1-avatar").leak();
        let got = painted_over(cx, selector);
        assert!(
            got.iter().any(|c| same(*c, want)),
            "the switch is {on}: {got:?}"
        );
    }
}

/// The members view follows its room through the panel's account, lists
/// the joined members first in the core's order (the creator, then by
/// power, a member without a name in its place by power), with their
/// membership, power and role; the filter keeps the members whose folded
/// name holds its folded text; the selection stays on its member through a
/// filter and a new list, and is dropped when its member is not listed;
/// `]` and `[` show the other memberships; closing the panel stops the
/// following.
#[gpui::test]
fn the_members_view_orders_filters_and_follows_its_list(cx: &mut TestAppContext) {
    let heard = Heard::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Following {
        acct: AcctId::new_random(),
        heard: Arc::clone(&heard),
    });
    let (workspace, cx) = workspace(cx, handle);
    open_with(&workspace, cx, room_members());
    let said = |heard: &Heard| heard.lock().map_or_else(|_| Vec::new(), |h| h.clone());
    assert_eq!(
        said(&heard),
        ["open 1"],
        "followed through the panel's account"
    );

    assert_eq!(
        view(&workspace, cx),
        Some(("joined", String::new(), vec![3, 2, 4, 1], None)),
        "the creator, then by power"
    );
    let listed = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Members { members, .. }) => members,
            _ => Vec::new(),
        }
    });
    assert_eq!(
        listed.first(),
        Some(&MemberSnap {
            user: 3,
            display_name: Some("Zed".to_owned()),
            own: false,
            membership: "joined",
            power: None,
            role: "creator",
            marked: false,
        }),
        "a creator has no number"
    );
    assert_eq!(
        listed
            .get(2)
            .map(|m| (m.display_name.clone(), m.power, m.role)),
        Some((None, Some(50), "moderator"))
    );

    // Select bob, the second listed.
    cx.dispatch_action(members::SelectNext);
    cx.dispatch_action(members::SelectNext);
    cx.run_until_parked();
    assert_eq!(view(&workspace, cx).and_then(|v| v.3), Some(2));

    type_filter(&workspace, cx, "B");
    assert_eq!(
        view(&workspace, cx),
        Some(("joined", "B".to_owned(), vec![2], Some(2))),
        "the filter keeps bob, folded, and the selection stays on him"
    );
    cx.dispatch_action(members::ClearFilter);
    cx.run_until_parked();
    type_filter(&workspace, cx, "li");
    assert_eq!(
        view(&workspace, cx),
        Some(("joined", "li".to_owned(), vec![1], None)),
        "bob is not listed, so nothing is selected"
    );
    cx.dispatch_action(members::ClearFilter);
    cx.run_until_parked();
    assert_eq!(
        view(&workspace, cx).map(|v| v.2),
        Some(vec![3, 2, 4, 1]),
        "cleared"
    );

    // A new list: Alice is banned, Grace joined with power 100. The
    // selection on bob stays on bob in his new place.
    cx.dispatch_action(members::SelectNext);
    cx.dispatch_action(members::SelectNext);
    cx.run_until_parked();
    let mut changed = room_members();
    if let Some(alice) = changed.first_mut() {
        alice.membership = Membership::Banned;
    }
    changed.push(member(
        8,
        Some("Grace"),
        Membership::Joined,
        Power::Level(100),
        Role::Administrator,
    ));
    deliver(&workspace, cx, changed);
    assert_eq!(
        view(&workspace, cx),
        Some(("joined", String::new(), vec![3, 2, 8, 4], Some(2))),
        "the list follows, and the selection stays on bob"
    );

    cx.dispatch_action(members::NextMembership);
    cx.run_until_parked();
    assert_eq!(
        view(&workspace, cx),
        Some(("invited", String::new(), vec![5], None)),
        "bob is not invited"
    );
    for _ in 0..3 {
        // Past who asks to join, which is nobody, and who left.
        cx.dispatch_action(members::NextMembership);
    }
    cx.run_until_parked();
    assert_eq!(
        view(&workspace, cx).map(|v| (v.0, v.2)),
        Some(("banned", vec![1, 7])),
        "by name"
    );
    cx.dispatch_action(members::NextMembership);
    cx.run_until_parked();
    assert_eq!(view(&workspace, cx).map(|v| v.0), Some("joined"), "wraps");
    cx.dispatch_action(members::PrevMembership);
    cx.run_until_parked();
    assert_eq!(view(&workspace, cx).map(|v| v.0), Some("banned"));

    cx.dispatch_action(members::Refresh);
    cx.run_until_parked();
    cx.dispatch_action(crate::actions::Close);
    cx.run_until_parked();
    assert_eq!(
        said(&heard),
        ["open 1", "refresh 1", "close 1"],
        "read again on refresh, and no longer followed once closed"
    );
}

/// The lists that have somebody stand on one line of the sidebar, with
/// hundreds of people in two of them.
#[gpui::test]
fn the_lists_tabs_fit_on_one_line_of_the_sidebar(cx: &mut TestAppContext) {
    use Membership::{Asking, Banned, Invited, Joined, Left};
    let handle = Arc::new(Following {
        acct: AcctId::new_random(),
        heard: Heard::default(),
    });
    let (workspace, cx) = workspace(cx, handle);
    let lists = [
        (Joined, 159),
        (Invited, 1),
        (Asking, 2),
        (Left, 310),
        (Banned, 4),
    ];
    let people = lists
        .into_iter()
        .flat_map(|(list, n)| (0..n).map(move |_| list));
    let people = (1..)
        .zip(people)
        .map(|(user, list)| member(user, None, list, Power::Level(0), Role::User))
        .collect();
    open_with(&workspace, cx, people);
    let tabs = [
        "members-show-joined",
        "members-show-invited",
        "members-show-asking",
        "members-show-left",
        "members-show-banned",
    ]
    .map(|tab| {
        cx.debug_bounds(tab)
            .unwrap_or_else(|| panic!("{tab} is drawn"))
    });
    let [first, .., last] = tabs;
    assert!(tabs.iter().all(|tab| tab.top() == first.top()), "{tabs:?}");
    let room = gpui::px(super::super::room_sidebar::MEMBERS - 16.);
    assert!(last.right() - first.left() <= room, "{tabs:?}");
}

/// `members::OpenChat` asks the panel's account for the selected member's
/// direct room and opens it as a timeline of that account; with none, the
/// status says so and nothing opens.
#[gpui::test]
fn opening_a_member_opens_their_direct_room_through_the_panels_account(cx: &mut TestAppContext) {
    let heard = Heard::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Following {
        acct: AcctId::new_random(),
        heard: Arc::clone(&heard),
    });
    let (workspace, cx) = workspace(cx, handle);
    open_with(
        &workspace,
        cx,
        vec![
            member(
                41,
                Some("Ann"),
                Membership::Joined,
                Power::Level(0),
                Role::User,
            ),
            member(
                42,
                Some("Ben"),
                Membership::Joined,
                Power::Level(0),
                Role::User,
            ),
        ],
    );

    cx.dispatch_action(members::SelectNext);
    cx.run_until_parked();
    cx.dispatch_action(members::OpenChat);
    cx.run_until_parked();
    let (focused, status) = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        (ws.panel_kind(ws.layout.focused_panel()), ws.status.clone())
    });
    assert_eq!(focused, PanelKind::Members(0, RoomKey(1)), "nothing opened");
    assert_eq!(status, None);
    assert_eq!(
        chat_asked(&workspace, cx),
        Some(41),
        "Ann shares no direct room with the account: the panel asks"
    );
    cx.dispatch_action(members::CancelStartDm);
    cx.run_until_parked();
    assert_eq!(chat_asked(&workspace, cx), None);

    cx.dispatch_action(members::SelectNext);
    cx.run_until_parked();
    cx.dispatch_action(members::OpenChat);
    cx.run_until_parked();
    let focused = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_kind(ws.layout.focused_panel())
    });
    assert_eq!(
        focused,
        PanelKind::Timeline(0, RoomKey(7)),
        "Ben's direct room, through the panel's account"
    );
    let heard = heard.lock().map_or_else(|_| Vec::new(), |h| h.clone());
    assert_eq!(heard, ["open 1", "chat 41", "chat 42"]);
}

/// The member the focused members view's question asks about, if one
/// waits; the snapshot names it by key and holds the question's text.
fn chat_asked(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<u64> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Members {
                chat: Some(ChatAskSnap { member, text }),
                ..
            }) => {
                assert!(text.starts_with("This account has no direct chat"));
                Some(member)
            }
            _ => None,
        }
    })
}

/// LA-9 in the members view: a member without a direct room is offered
/// one, and nothing is created until `room::StartDm`. While the question
/// waits another `members::OpenChat` is refused; `room::CancelStartDm`
/// drops it and sends nothing. `room::StartDm` starts the chat with the
/// member asked about, though the selection moved meanwhile, and the room
/// the account answers opens; with no question it is refused.
#[gpui::test]
fn a_member_without_a_direct_room_is_offered_one_and_it_starts_on_yes(cx: &mut TestAppContext) {
    let heard = Heard::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Following {
        acct: AcctId::new_random(),
        heard: Arc::clone(&heard),
    });
    let (workspace, cx) = workspace(cx, handle);
    open_with(
        &workspace,
        cx,
        vec![
            member(
                41,
                Some("Ann"),
                Membership::Joined,
                Power::Level(0),
                Role::User,
            ),
            member(
                42,
                Some("Ben"),
                Membership::Joined,
                Power::Level(0),
                Role::User,
            ),
        ],
    );
    let status = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).status.as_ref().map(ToString::to_string))
    };

    cx.dispatch_action(members::SelectNext);
    cx.run_until_parked();
    cx.dispatch_action(members::OpenChat);
    cx.run_until_parked();
    assert_eq!(chat_asked(&workspace, cx), Some(41));
    cx.dispatch_action(members::OpenChat);
    cx.run_until_parked();
    assert_eq!(
        status(cx).as_deref(),
        Some(LINK_WAITS),
        "one question a panel"
    );
    cx.dispatch_action(members::CancelStartDm);
    cx.run_until_parked();
    assert_eq!(chat_asked(&workspace, cx), None, "the question is dropped");

    cx.dispatch_action(members::OpenChat);
    cx.run_until_parked();
    assert_eq!(chat_asked(&workspace, cx), Some(41), "asked again");
    cx.dispatch_action(members::SelectNext);
    cx.run_until_parked();
    cx.dispatch_action(members::StartDm);
    cx.run_until_parked();
    let focused = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_kind(ws.layout.focused_panel())
    });
    assert_eq!(
        focused,
        PanelKind::Timeline(0, RoomKey(8)),
        "the started chat opens"
    );
    let heard_now = heard.lock().map_or_else(|_| Vec::new(), |h| h.clone());
    assert_eq!(
        heard_now,
        ["open 1", "chat 41", "chat 41", "start 41"],
        "the chat starts with the member asked about, not the one selected"
    );

    cx.dispatch_action(members::StartDm);
    cx.run_until_parked();
    assert!(
        status(cx).is_some_and(|s| s.starts_with("Refused")),
        "no question, nothing to start"
    );
}

/// A held answer to a confirmed chat.
type Answer = Box<dyn FnOnce(ChatOutcome) + Send>;

/// An actor with no direct room for any member that holds the answer to a
/// confirmed chat until the test gives it, counting the chats it was
/// asked to start.
struct Slow {
    acct: AcctId,
    held: Arc<Mutex<Option<Answer>>>,
    started: Arc<Mutex<usize>>,
}

impl AccountHandle for Slow {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        match command {
            Command::Members(MembersCommand::OpenChat { done, .. }) => {
                let _answered = done.send(Err(ChatError::NoChat(None)));
            }
            Command::Members(MembersCommand::StartChat { done, .. }) => {
                if let Ok(mut started) = self.started.lock() {
                    *started += 1;
                }
                if let Ok(mut held) = self.held.lock() {
                    *held = Some(Box::new(move |outcome| {
                        let _answered = done.send(outcome);
                    }));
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

/// While the account creates a direct chat the user agreed to, the panel
/// asks no new question and starts no second chat: one yes creates one
/// room. The room opens once the account answers.
#[gpui::test]
fn a_chat_being_started_blocks_a_second_one(cx: &mut TestAppContext) {
    let held = Arc::new(Mutex::new(None));
    let started = Arc::new(Mutex::new(0));
    let handle: Arc<dyn AccountHandle> = Arc::new(Slow {
        acct: AcctId::new_random(),
        held: Arc::clone(&held),
        started: Arc::clone(&started),
    });
    let (workspace, cx) = workspace(cx, handle);
    open_with(
        &workspace,
        cx,
        vec![member(
            41,
            Some("Ann"),
            Membership::Joined,
            Power::Level(0),
            Role::User,
        )],
    );
    cx.dispatch_action(members::SelectNext);
    cx.run_until_parked();
    cx.dispatch_action(members::OpenChat);
    cx.run_until_parked();
    cx.dispatch_action(members::StartDm);
    cx.run_until_parked();
    assert_eq!(*started.lock().unwrap(), 1);

    cx.dispatch_action(members::OpenChat);
    cx.run_until_parked();
    assert_eq!(chat_asked(&workspace, cx), None, "no second question");
    let status = cx.update(|_, cx| workspace.read(cx).status.as_ref().map(ToString::to_string));
    assert!(
        status.is_some_and(|s| s.starts_with("Refused: a direct chat is being started")),
        "the panel waits for the first chat"
    );
    cx.dispatch_action(members::StartDm);
    cx.run_until_parked();
    assert_eq!(*started.lock().unwrap(), 1, "one chat started");

    let answer = held.lock().unwrap().take().expect("the held answer");
    answer(Ok(RoomKey(9)));
    cx.run_until_parked();
    let focused = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_kind(ws.layout.focused_panel())
    });
    assert_eq!(focused, PanelKind::Timeline(0, RoomKey(9)));
}

/// A direct chat that is there only once the user went elsewhere takes no
/// focus (D11); the status line says that it was started.
#[gpui::test]
fn a_chat_that_comes_late_moves_no_focus(cx: &mut TestAppContext) {
    let held = Arc::new(Mutex::new(None));
    let handle: Arc<dyn AccountHandle> = Arc::new(Slow {
        acct: AcctId::new_random(),
        held: Arc::clone(&held),
        started: Arc::default(),
    });
    let (workspace, cx) = workspace(cx, handle);
    open_with(&workspace, cx, room_members());
    cx.dispatch_action(members::SelectNext);
    cx.dispatch_action(members::OpenChat);
    cx.run_until_parked();
    cx.dispatch_action(members::StartDm);
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(3), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let answer = held.lock().unwrap().take().expect("the held answer");
    answer(Ok(RoomKey(9)));
    cx.run_until_parked();
    let (focused, status) = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let status = ws.status.as_ref().map(ToString::to_string);
        (ws.panel_kind(ws.layout.focused_panel()), status)
    });
    assert_eq!(focused, PanelKind::Timeline(0, RoomKey(3)));
    assert_eq!(status.as_deref(), Some("The direct chat was started"));
}

/// `members::Select`, which a member's accessibility Click dispatches,
/// selects a member the view lists, by key; a member of another
/// membership, which the view does not list, is refused and the selection
/// stays.
#[gpui::test]
fn a_listed_member_is_selected_by_key(cx: &mut TestAppContext) {
    let handle: Arc<dyn AccountHandle> = Arc::new(Following {
        acct: AcctId::new_random(),
        heard: Heard::default(),
    });
    let (workspace, cx) = workspace(cx, handle);
    open_with(&workspace, cx, room_members());
    let refused = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            workspace
                .read(cx)
                .status
                .as_ref()
                .is_some_and(|s| s.starts_with("Refused"))
        })
    };

    cx.dispatch_action(members::Select { member: 4 });
    cx.run_until_parked();
    assert_eq!(view(&workspace, cx).and_then(|v| v.3), Some(4));
    assert!(!refused(cx));

    cx.dispatch_action(members::Select { member: 5 });
    cx.run_until_parked();
    assert_eq!(
        view(&workspace, cx).and_then(|v| v.3),
        Some(4),
        "Erin is invited, not listed among the joined"
    );
    assert!(refused(cx));
}

/// More members than the window's thread puts in order itself (B1030): the
/// list is loading until its order is there; a newer list replaces it with
/// its own order alone, so that no row names a member of another list; and a
/// membership shown meanwhile never draws the members of the one before.
#[gpui::test]
fn a_large_list_is_put_in_order_beside_the_window(cx: &mut TestAppContext) {
    let handle: Arc<dyn AccountHandle> = Arc::new(Following {
        acct: AcctId::new_random(),
        heard: Heard::default(),
    });
    let (workspace, cx) = workspace(cx, handle);
    let many = |from: u64| -> Vec<Member> {
        (from..from + 5_000)
            .rev()
            .map(|user| {
                let name = format!("{user:06}");
                let membership = if user % 1_000 == 0 {
                    Membership::Left
                } else {
                    Membership::Joined
                };
                member(user, Some(&name), membership, Power::Level(0), Role::User)
            })
            .collect()
    };
    let joined = |from: u64| -> Vec<u64> {
        (from..from + 5_000)
            .filter(|user| user % 1_000 != 0)
            .collect()
    };
    let send = |cx: &mut VisualTestContext, members: Vec<Member>| {
        workspace.update(cx, |ws, cx| {
            let event = MembersEvent::List {
                room: RoomKey(1),
                outcome: Ok(members),
                rest: Rest::Nothing,
                rights: None,
            };
            ws.members_event(0, event, cx);
        });
    };
    let keys = |cx: &mut VisualTestContext| view(&workspace, cx).map(|v| v.2);

    open_with(&workspace, cx, Vec::new());
    send(cx, many(1));
    assert_eq!(keys(cx), Some(Vec::new()), "not in order yet");
    cx.run_until_parked();
    assert_eq!(keys(cx), Some(joined(1)));

    // The next list is longer at the front: its places are others.
    send(cx, many(101));
    assert_eq!(
        keys(cx),
        Some(joined(1)),
        "as before until its order is there"
    );
    cx.run_until_parked();
    assert_eq!(keys(cx), Some(joined(101)));

    // Another membership shows nobody until its own order is there.
    let left = members::Show {
        list: members::List::Left,
    };
    workspace.update(cx, |ws, cx| ws.show_membership(left.list, cx));
    assert_eq!(keys(cx), Some(Vec::new()), "none of those who joined");
    cx.run_until_parked();
    assert_eq!(keys(cx), Some(vec![1_000, 2_000, 3_000, 4_000, 5_000]));
}
