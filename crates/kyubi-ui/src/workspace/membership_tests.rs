// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of accepting and declining an invitation and of leaving a
//! room (`membership.rs`, D280), with fake accounts that keep what they are
//! asked: an invited room's panel shows the invitation and asks for no
//! timeline until the account has joined, the menus and the keys offer what
//! the core offers, `enter` alone never joins or leaves, leaving asks
//! first, and a room that was left has no panel any more.

use std::sync::{Arc, Mutex};

use eyeball_im::VectorDiff;
use gpui::{Entity, Focusable as _, TestAppContext, VisualTestContext};
use kyubi_core::account_state::AccountState;
use kyubi_core::membership::{JoinRule, LeaveNotice, Return};
use kyubi_core::person::Cause;
use kyubi_core::room_sidebar::SidebarList;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command, Tab};
use kyubi_matrix::account::avatars::{AvatarKey, Face};
use kyubi_matrix::account::members::{MembersEvent, Rest};
use kyubi_matrix::account::membership::{
    ChangeMembership, InCommon, Invitation, MembershipAsk, MembershipChange, MembershipError,
};
use kyubi_matrix::account::person::{
    Asked as Request, CutText, PersonCommand, PersonDetails, PersonEvent, PersonIn, PersonRef,
    Seen, SeenRoom, Verified,
};
use kyubi_matrix::account::rows::{Membership, Person, RoomEntry, RoomKey, SpaceTab, UserKey};
use kyubi_matrix::reason::Reason;
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::{Keymap, KeymapPreset};
use tokio::sync::oneshot;

use super::context_menu_tests::{bounds, click};
use super::membership::actions as room;
use super::open_by_mouse_tests::{BACK, side_button};
use super::view_tests::person::{details, seen};
use super::view_tests::workspace_in;
use super::{
    CommonSnap, InvitationSnap, LeavingSnap, PanelKind, Workspace, context_menu, reroute,
    sender_facts,
};
use crate::a11y::Pressables;
use crate::accounts::navigator;
use crate::notify::actions::{SetTab, TabArg};
use crate::snapshot::ModelSnap;

/// What a fake account was asked that these tests are about.
enum Asked {
    Change(ChangeMembership),
    Read(RoomKey, oneshot::Sender<Option<Invitation>>),
    Timeline(RoomKey),
    Person(PersonCommand),
    /// Anything else, as `Command` prints it.
    Other(String),
}

type Inbox = Arc<Mutex<Vec<Asked>>>;

struct Keeping {
    acct: AcctId,
    inbox: Inbox,
}

impl AccountHandle for Keeping {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let asked = match command {
            Command::ChangeMembership(change) => Asked::Change(change),
            Command::ReadInvitation { room, done } => Asked::Read(room, done),
            Command::OpenTimeline { room, .. } => Asked::Timeline(room),
            Command::Person(command) => Asked::Person(command),
            other => Asked::Other(format!("{other:?}")),
        };
        if let Ok(mut inbox) = self.inbox.lock() {
            inbox.push(asked);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// The rooms of the first account: one it is in, one it is invited to, one
/// it asked to join, and a second one it is in.
const HOME: RoomKey = RoomKey(1);
const INVITED: RoomKey = RoomKey(2);
const KNOCKED: RoomKey = RoomKey(3);
const OTHER: RoomKey = RoomKey(4);

fn entry(room: RoomKey, membership: Membership) -> RoomEntry {
    RoomEntry {
        messages: 0,
        notifications: 0,
        room,
        name: format!("room {}", room.0),
        direct: false,
        highlights: 0,
        everyone: 0,
        silent: 0,
        membership,
        space: false,
        encrypted: membership == Membership::Joined,
        topic: None,
        face: Face::default(),
        address: "#room:example.org".to_owned(),
        direct_with: Vec::new(),
        latest: None,
    }
}

/// Replaces the account's list of rooms, as its actor does.
fn list(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, rooms: Vec<RoomEntry>) {
    let values: eyeball_im::Vector<_> = rooms.into_iter().collect();
    workspace.update(cx, |ws, cx| {
        for event in [
            AccountEvent::Rooms(vec![VectorDiff::Reset {
                values: values.clone(),
            }]),
            AccountEvent::TabRooms {
                tab: Tab::Outside,
                diffs: vec![VectorDiff::Reset { values }],
            },
        ] {
            ws.account_event(0, event, cx);
        }
    });
    cx.run_until_parked();
}

/// A window with two accounts, the rooms above in the first, and the
/// navigator focused.
fn window(
    cx: &mut TestAppContext,
    preset: impl Into<Keymap>,
) -> (Entity<Workspace>, Inbox, Inbox, &mut VisualTestContext) {
    let inboxes = [Inbox::default(), Inbox::default()];
    let handles = inboxes
        .iter()
        .map(|inbox| {
            Arc::new(Keeping {
                acct: AcctId::new_random(),
                inbox: Arc::clone(inbox),
            }) as Arc<dyn AccountHandle>
        })
        .collect();
    let (workspace, cx) = workspace_in(cx, handles, preset);
    list(
        &workspace,
        cx,
        vec![
            entry(HOME, Membership::Joined),
            entry(INVITED, Membership::Invited),
            entry(KNOCKED, Membership::Knocked),
            entry(OTHER, Membership::Joined),
        ],
    );
    cx.dispatch_action(crate::actions::OpenNavigator);
    cx.run_until_parked();
    let [own, other] = inboxes;
    (workspace, own, other, cx)
}

/// Takes everything the account was asked since the last call.
fn take_all(inbox: &Inbox) -> Vec<Asked> {
    inbox
        .lock()
        .map_or_else(|_| Vec::new(), |mut all| std::mem::take(&mut *all))
}

/// Takes what the account was asked since the last call that these tests are
/// about.
fn take(inbox: &Inbox) -> Vec<Asked> {
    let mut asked = take_all(inbox);
    asked.retain(|asked| !matches!(asked, Asked::Other(_) | Asked::Person(_)));
    asked
}

/// Takes what the account was asked about people since the last call.
fn of_people(inbox: &Inbox) -> Vec<PersonCommand> {
    let asked = take_all(inbox).into_iter();
    asked
        .filter_map(|asked| match asked {
            Asked::Person(command) => Some(command),
            _ => None,
        })
        .collect()
}

/// Takes the one read of the invitation asked for since the last call.
fn read_out(inbox: &Inbox) -> Option<oneshot::Sender<Option<Invitation>>> {
    let mut reads: Vec<_> = take(inbox)
        .into_iter()
        .filter_map(|asked| match asked {
            Asked::Read(INVITED, done) => Some(done),
            _ => None,
        })
        .collect();
    assert!(reads.len() <= 1, "one read at a time");
    reads.pop()
}

/// The one change of membership asked for since the last call.
fn change(inbox: &Inbox) -> ChangeMembership {
    let mut changes: Vec<_> = take(inbox)
        .into_iter()
        .filter_map(|asked| match asked {
            Asked::Change(change) => Some(change),
            _ => None,
        })
        .collect();
    assert_eq!(changes.len(), 1, "one change");
    changes.pop().expect("one change")
}

/// Whether no change of membership was asked for since the last call.
fn unchanged(inbox: &Inbox) -> bool {
    !take(inbox)
        .iter()
        .any(|asked| matches!(asked, Asked::Change(_)))
}

/// Selects `room` in the navigator.
fn select(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, room: RoomKey) {
    cx.dispatch_action(crate::actions::OpenNavigator);
    workspace.update(cx, |ws, cx| {
        let key = ws.timeline_context(0, room).raw();
        ws.select_entry(key, None, cx);
    });
    cx.run_until_parked();
}

/// Opens `room` from the navigator, which focuses it.
fn open(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, room: RoomKey) {
    select(workspace, cx, room);
    cx.dispatch_action(navigator::OpenTab);
    cx.run_until_parked();
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

/// The panels that show a timeline, by their room.
fn timelines(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<RoomKey> {
    workspace.update(cx, |ws, _| {
        ws.layout
            .panels()
            .into_iter()
            .filter_map(|panel| match ws.panel_kind(panel) {
                PanelKind::Timeline(_, room) => Some(room),
                _ => None,
            })
            .collect()
    })
}

/// The invitation and the leave question of the focused panel.
fn focused(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (Option<InvitationSnap>, Option<LeavingSnap>) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Timeline {
                invitation,
                leaving,
                ..
            }) => (invitation.map(|i| *i), leaving.map(|l| *l)),
            Some(ModelSnap::Navigator { leaving, .. }) => (None, leaving),
            _ => (None, None),
        }
    })
}

fn status(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    workspace.update(cx, |ws, _| ws.status.as_ref().map(ToString::to_string))
}

/// The IDs of the entries of `room`'s menu that depend on its membership.
fn offered(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    room: RoomKey,
) -> Vec<&'static str> {
    let ids = workspace.update_in(cx, |ws, window, cx| {
        let entry = ws.timeline_context(0, room).raw();
        let subject = context_menu::actions::Subject::Room { entry, under: None };
        ws.menu_entries(&subject, window, cx)
    });
    ids.into_iter()
        .filter(|id| {
            [
                "levels", "mute", "settings", "accept", "decline", "withdraw", "leave",
            ]
            .contains(id)
        })
        .collect()
}

fn invitation(reason: &str) -> Invitation {
    Invitation {
        inviter: Person {
            user: UserKey(9),
            name: "Ada".to_owned(),
            id: Some("@ada:example.org".to_owned()),
            face: Face::default(),
        },
        verified: Verified::No,
        reason: Some(cut(reason)),
        listed_reason: Some(cut(reason)),
        space: false,
        direct: false,
        encrypted: false,
        state_encrypted: false,
        members: Some(3),
        rooms: InCommon::default(),
        spaces: InCommon::default(),
    }
}

fn cut(text: &str) -> CutText {
    CutText {
        text: text.to_owned(),
        cut: false,
    }
}

/// Ada, who sent the invitation, in the first account's eyes.
const ADA: PersonIn = PersonIn {
    room: INVITED,
    user: UserKey(9),
};

fn ada() -> PersonRef {
    PersonRef::of("@ada:example.org").expect("a user ID")
}

/// Room `!<name>:example.org`, which Ada is in too and anybody can join where
/// it is `public`.
fn met(name: &str, room: u64, public: bool) -> SeenRoom {
    SeenRoom {
        rule: if public {
            JoinRule::Public
        } else {
            JoinRule::Invite
        },
        ..seen(name, room, name)
    }
}

/// The first account says that it shares `rooms` with Ada; its server was
/// asked for others or not.
fn knows(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    rooms: Vec<SeenRoom>,
    mutual_asked: Request,
) {
    let read = PersonEvent::Read {
        person: ADA,
        details: Some(Box::new(PersonDetails {
            who: ada(),
            user_id: "@ada:example.org".to_owned(),
            profile: None,
            profile_asked: mutual_asked,
            rooms: Arc::new(rooms),
            mutual_asked,
            ..details()
        })),
    };
    workspace.update(cx, |ws, cx| {
        ws.account_event(0, AccountEvent::Person(read), cx);
    });
    cx.run_until_parked();
}

/// The second account says that it is in `rooms`.
fn looks(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, rooms: Vec<SeenRoom>) {
    let looked = PersonEvent::Looked {
        who: ada(),
        seen: Box::new(Seen {
            own: false,
            rooms: Arc::new(rooms),
            rooms_asked: Request::No,
            follows: false,
            names: Arc::default(),
            names_asked: Request::No,
        }),
    };
    workspace.update(cx, |ws, cx| {
        ws.account_event(1, AccountEvent::Person(looked), cx);
    });
    cx.run_until_parked();
}

/// Opens the page of the invited room and answers its read with `read`.
fn page_of(
    workspace: &Entity<Workspace>,
    inbox: &Inbox,
    cx: &mut VisualTestContext,
    read: Invitation,
) {
    open(workspace, cx, INVITED);
    let Some(Asked::Read(INVITED, done)) = take(inbox).pop() else {
        panic!("the invitation is read");
    };
    done.send(Some(read)).expect("it waits");
    cx.run_until_parked();
}

/// The facts the page states of `read`, by name.
fn said(read: &Invitation) -> Vec<(&'static str, String)> {
    let facts = sender_facts::facts(read, None).into_iter();
    facts.map(|fact| (fact.name, fact.words)).collect()
}

/// What the page says of how much is known of the rooms in common.
fn note(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    workspace.update(cx, |ws, _| {
        let common = ws.common_with_sender((0, INVITED))?;
        common.note
    })
}

/// Whether the page draws `part` of the shared room `room`.
fn draws(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, part: &str, room: u64) -> bool {
    let panel = workspace.update(cx, |ws, _| ws.layout.focused_panel().raw());
    let name = format!("invitation-{panel}-{part}-{room}");
    // `debug_bounds` takes a `&'static str`; a test leaks a few bytes.
    cx.debug_bounds(Box::leak(name.into_boxed_str())).is_some()
}

/// The panel of an invited room shows who invited the account and why, and
/// no timeline is asked for. The bare key accepts through the room's own
/// account, once, and the timeline is asked for when the account has
/// joined.
#[gpui::test]
fn an_invited_room_shows_its_invitation_until_it_is_joined(cx: &mut TestAppContext) {
    let (workspace, inbox, other, cx) = window(cx, KeymapPreset::Vim);
    open(&workspace, cx, INVITED);
    let mut asked = take(&inbox);
    assert_eq!(asked.len(), 1, "the invitation is read and nothing else");
    let Some(Asked::Read(INVITED, done)) = asked.pop() else {
        panic!("the invitation is read");
    };
    let (page, _) = focused(&workspace, cx);
    let page = page.expect("the page");
    assert_eq!((page.kind, page.inviter), ("invited", false));
    done.send(Some(invitation("Join us"))).expect("it waits");
    cx.run_until_parked();
    let page = focused(&workspace, cx).0.expect("the page");
    assert_eq!((page.inviter, page.reason_chars), (true, 7));

    // `enter` alone does not join, and there is no composer to write in.
    press(cx, "enter");
    cx.dispatch_action(crate::accounts::FocusComposer);
    cx.run_until_parked();
    let writes = workspace.update_in(cx, |ws, window, cx| {
        let panel = ws.layout.focused_panel().raw();
        ws.composers
            .get(&panel)
            .is_some_and(|c| c.read(cx).focus_handle(cx).is_focused(window))
    });
    assert!(!writes, "the composer of an invitation takes no keys");
    assert!(unchanged(&inbox));

    press(cx, "a");
    let ask = change(&inbox);
    assert_eq!((ask.room, ask.ask), (INVITED, MembershipAsk::Accept));
    let page = focused(&workspace, cx).0.expect("the page");
    assert_eq!(page.sending, Some("accept"));
    // While that is out, neither key sends anything.
    press(cx, "a");
    press(cx, "d");
    assert!(unchanged(&inbox));

    ask.done
        .send(Ok(MembershipChange::Joined { space: false }))
        .expect("it waits");
    list(
        &workspace,
        cx,
        vec![
            entry(HOME, Membership::Joined),
            entry(INVITED, Membership::Joined),
        ],
    );
    assert!(
        matches!(take(&inbox).as_slice(), [Asked::Timeline(INVITED)]),
        "the timeline is asked for once"
    );
    assert!(focused(&workspace, cx).0.is_none());
    assert_eq!(timelines(&workspace, cx), [INVITED]);
    assert!(take(&other).is_empty(), "no other account is asked");
}

/// The page says what the device knows of the sender: a verification, the
/// rooms and spaces shared with them, and the encryption the invitation
/// names. Where it knows nothing it says that, and not that there is nothing.
#[gpui::test]
fn an_invitation_shows_what_the_device_knows_of_its_sender(cx: &mut TestAppContext) {
    let (workspace, inbox, _, cx) = window(cx, KeymapPreset::Vim);
    page_of(&workspace, &inbox, cx, invitation("Join us"));
    let page = focused(&workspace, cx).0.expect("the page");
    assert_eq!((page.verified, page.encrypted), (Some("no"), false));
    assert_eq!((page.rooms.all, page.spaces.all), (0, 0));
    assert_eq!(note(&workspace, cx), None, "nothing is said before");
    knows(&workspace, cx, Vec::new(), Request::No);
    let known = note(&workspace, cx).expect("it says how much is known");
    assert!(!known.starts_with("This device knows"), "{known}");
}

/// What the page says takes in every account of the profile: the rooms and
/// spaces any of them shares with the sender, each once and with the accounts
/// in it. Where they know of nothing it says that. No account asks its server
/// for any of it, and none follows the sender once the page is closed.
#[gpui::test]
fn an_invitation_shows_what_every_account_shares_with_its_sender(cx: &mut TestAppContext) {
    let (workspace, inbox, other, cx) = window(cx, KeymapPreset::Standard);
    open(&workspace, cx, INVITED);
    let done = read_out(&inbox).expect("the invitation is read");
    let known = Invitation {
        verified: Verified::Yes,
        encrypted: true,
        ..invitation("Join us")
    };
    done.send(Some(known)).expect("it waits");
    cx.run_until_parked();
    let follow = PersonCommand::Open {
        person: ADA,
        cause: Cause::Restored,
    };
    assert_eq!(of_people(&inbox), [follow], "the store is read");
    let page = focused(&workspace, cx).0.expect("the page");
    assert_eq!((page.verified, page.encrypted), (Some("yes"), true));
    assert_eq!(note(&workspace, cx), None, "nothing is said before");

    knows(&workspace, cx, Vec::new(), Request::No);
    assert_eq!(of_people(&other), [PersonCommand::Look { who: ada() }]);
    let page = focused(&workspace, cx).0.expect("the page");
    assert_eq!((page.rooms.all, page.spaces.all), (0, 0));
    assert_eq!(
        note(&workspace, cx).as_deref(),
        Some(
            "No room or space you share with them is known so far. One of your accounts has not \
             been read, so there may be more"
        )
    );
    looks(&workspace, cx, Vec::new());
    assert_eq!(
        note(&workspace, cx).as_deref(),
        Some(
            "This device knows of no room or space you share with them. Opening their profile \
             asks your servers"
        )
    );

    let first = vec![
        met("Atlas", 11, true),
        met("Beacon", 12, false),
        SeenRoom {
            space: true,
            ..met("Club", 13, false)
        },
    ];
    knows(&workspace, cx, first, Request::No);
    // The second account knows of one more, and is in the first's as well,
    // without knowing that Ada is.
    let unmet = SeenRoom {
        person: false,
        ..met("Beacon", 22, false)
    };
    looks(&workspace, cx, vec![unmet, met("Delta", 21, false)]);
    let page = focused(&workspace, cx).0.expect("the page");
    let listed = |common: &CommonSnap| -> Vec<Vec<usize>> {
        let listed = common.listed.iter();
        listed.map(|(_, accounts)| accounts.clone()).collect()
    };
    assert_eq!(page.rooms.all, 3);
    // Beacon and Delta take only people somebody let in, so they come before
    // Atlas.
    assert_eq!(listed(&page.rooms), [vec![1, 2], vec![2], vec![1]]);
    assert_eq!((page.spaces.all, listed(&page.spaces)), (1, vec![vec![1]]));
    for (room, _) in page.rooms.listed.iter().chain(&page.spaces.listed) {
        assert!(draws(&workspace, cx, "common", *room), "{room}");
        assert!(draws(&workspace, cx, "accounts", *room), "{room}");
    }
    assert_eq!(
        note(&workspace, cx).as_deref(),
        Some("Those this device has read; there may be more")
    );
    let more = (of_people(&inbox), of_people(&other));
    assert!(more.0.is_empty() && more.1.is_empty(), "{more:?}");

    cx.dispatch_action(crate::actions::Close);
    cx.run_until_parked();
    assert_eq!(of_people(&inbox), [PersonCommand::Close { person: ADA }]);
    assert_eq!(of_people(&other), [PersonCommand::EndLook { who: ada() }]);
}

/// Another account's actor that was replaced, as after a pause or a change of
/// its connection, reads its store for the sender again, and what the old one
/// said stays until then (B228).
#[gpui::test]
fn an_account_with_a_new_actor_is_read_again(cx: &mut TestAppContext) {
    let (workspace, inbox, other, cx) = window(cx, KeymapPreset::Standard);
    page_of(&workspace, &inbox, cx, invitation("Join us"));
    knows(&workspace, cx, Vec::new(), Request::No);
    looks(&workspace, cx, vec![met("Delta", 21, false)]);
    take_all(&other);
    let next = Inbox::default();
    workspace.update(cx, |ws, cx| {
        let handle = Arc::new(Keeping {
            acct: ws.accounts[1].acct,
            inbox: Arc::clone(&next),
        });
        let next = reroute::Next {
            why: reroute::For::Change,
            handle,
            policy: ws.accounts[1].policy,
            state: AccountState::Starting,
            enabled: true,
            held: false,
            unsaved: false,
        };
        ws.take_over(1, next, cx);
    });
    cx.run_until_parked();
    assert_eq!(of_people(&next), [PersonCommand::Look { who: ada() }]);
    let rooms = |cx: &mut VisualTestContext| focused(&workspace, cx).0.expect("the page").rooms;
    assert_eq!(rooms(cx).all, 1, "what was known stays");
    looks(
        &workspace,
        cx,
        vec![met("Delta", 21, false), met("Echo", 23, false)],
    );
    assert_eq!(rooms(cx).all, 2);
}

/// Opening the sender's profile asks the servers, also a second time while
/// the page stays open, and closing it leaves the page with what they said.
#[gpui::test]
fn a_profile_opened_over_the_page_asks_each_time(cx: &mut TestAppContext) {
    let (workspace, inbox, _, cx) = window(cx, KeymapPreset::Standard);
    page_of(&workspace, &inbox, cx, invitation("Join us"));
    take_all(&inbox);
    let asks = |inbox: &Inbox| {
        let ask = PersonCommand::Ask {
            person: ADA,
            cause: Cause::Opened,
        };
        of_people(inbox)
            .into_iter()
            .filter(|told| *told == ask)
            .count()
    };
    let profile = |cx: &mut VisualTestContext| {
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_person((None, None), false, window, cx);
        });
        cx.run_until_parked();
    };
    // The account has not even answered what its store has.
    profile(cx);
    assert_eq!(asks(&inbox), 1, "it was only to read its store");
    let found = vec![met("Atlas", 11, true)];
    knows(&workspace, cx, found.clone(), Request::Answered);
    for _ in 0..2 {
        cx.dispatch_action(crate::actions::Close);
        cx.run_until_parked();
        assert!(of_people(&inbox).is_empty(), "the page still shows them");
        let page = focused(&workspace, cx).0.expect("the page");
        assert_eq!(page.rooms.all, 1);
        profile(cx);
        assert_eq!(asks(&inbox), 1);
    }
}

/// An invitation that somebody else sent meanwhile has the page follow them,
/// and nobody the first one any more.
#[gpui::test]
fn another_sender_is_followed_in_place_of_the_first(cx: &mut TestAppContext) {
    let (workspace, inbox, other, cx) = window(cx, KeymapPreset::Standard);
    page_of(&workspace, &inbox, cx, invitation("Join us"));
    knows(&workspace, cx, vec![met("Atlas", 11, true)], Request::No);
    let _before = (take_all(&inbox), take_all(&other));
    list(
        &workspace,
        cx,
        vec![
            entry(HOME, Membership::Joined),
            RoomEntry {
                name: "renamed".to_owned(),
                ..entry(INVITED, Membership::Invited)
            },
        ],
    );
    let mut asked = take_all(&inbox);
    let read = asked
        .iter()
        .position(|asked| matches!(asked, Asked::Read(..)));
    let Asked::Read(INVITED, done) = asked.remove(read.expect("it is read again")) else {
        unreachable!("the position of a read");
    };
    let mut from_bo = invitation("Join us");
    from_bo.inviter.user = UserKey(10);
    from_bo.inviter.id = Some("@bo:example.org".to_owned());
    done.send(Some(from_bo)).expect("it waits");
    cx.run_until_parked();
    let bo = PersonIn {
        room: INVITED,
        user: UserKey(10),
    };
    let told = of_people(&inbox);
    assert!(
        told.contains(&PersonCommand::Close { person: ADA }),
        "{told:?}"
    );
    let open = PersonCommand::Open {
        person: bo,
        cause: Cause::Restored,
    };
    assert!(told.contains(&open), "{told:?}");
    assert_eq!(of_people(&other), [PersonCommand::EndLook { who: ada() }]);
    assert_eq!(note(&workspace, cx), None, "nothing of the first is shown");
}

/// A shared room looks and is described as the account it opens as has it: a
/// picture only another account knows stays undrawn unless it is held, and
/// asks nobody (D442). An account that leaves takes its rooms along.
#[gpui::test]
fn a_room_of_another_account_asks_for_no_picture(cx: &mut TestAppContext) {
    let (workspace, inbox, other, cx) = window(cx, KeymapPreset::Standard);
    page_of(&workspace, &inbox, cx, invitation("Join us"));
    knows(&workspace, cx, vec![met("Atlas", 11, true)], Request::No);
    take_all(&other);
    let pictured = SeenRoom {
        face: Face {
            avatar: Some(AvatarKey(17)),
            ..Face::default()
        },
        ..met("Delta", 21, false)
    };
    let theirs = SeenRoom {
        person: false,
        ..met("Atlas", 22, false)
    };
    looks(&workspace, cx, vec![pictured, theirs]);
    assert!(
        !take_all(&other)
            .iter()
            .any(|asked| matches!(asked, Asked::Other(asked) if asked.contains("Avatars"))),
        "the second account is asked for no picture"
    );
    // The first account opens Atlas, and says that anybody can join it.
    let public = workspace.update(cx, |ws, _| {
        let with = ws.shared_with((0, ADA)).expect("they are listed");
        let rules = with.rooms.iter().map(sender_facts::rule_of);
        rules.filter(|rule| *rule == JoinRule::Public).count()
    });
    assert_eq!(public, 1);

    workspace.update(cx, |ws, cx| ws.account_removed(1, cx));
    cx.run_until_parked();
    let page = focused(&workspace, cx).0.expect("the page");
    assert_eq!(page.rooms.all, 1);
}

/// Of many shared rooms the page lists five and says how many there are.
#[gpui::test]
fn a_page_lists_five_shared_rooms_and_counts_the_rest(cx: &mut TestAppContext) {
    let (workspace, inbox, _, cx) = window(cx, KeymapPreset::Standard);
    page_of(&workspace, &inbox, cx, invitation("Join us"));
    let rooms = (1..=7).map(|n| met(&format!("r{n}"), 10 + n, n < 4));
    knows(&workspace, cx, rooms.collect(), Request::No);
    let rooms = focused(&workspace, cx).0.expect("the page").rooms;
    assert_eq!((rooms.all, rooms.listed.len()), (7, 5));
}

/// What is known of a sender in words: a verification that was lost is said
/// so, and a space is not said to be encrypted or not.
#[test]
fn a_senders_verification_and_a_space_are_put_in_words() {
    let read = |verified, space| Invitation {
        verified,
        space,
        encrypted: true,
        ..invitation("Join us")
    };
    let encrypted = "The invitation says that this room is encrypted";
    assert_eq!(
        said(&read(Verified::Yes, false)),
        [
            ("verified", "This account has verified Ada".to_owned()),
            ("encryption", encrypted.to_owned()),
        ]
    );
    let changed = "This account had verified Ada, whose identity has changed since";
    assert_eq!(
        said(&read(Verified::Changed, true)),
        [("verified", changed.to_owned())]
    );
    assert_eq!(said(&read(Verified::Unknown, true)), []);
    let sealed = Invitation {
        state_encrypted: true,
        ..read(Verified::No, true)
    };
    let [(name, words)] = &said(&sealed)[..] else {
        panic!("one line on the name")
    };
    assert_eq!(*name, "encrypted_name");
    assert!(words.starts_with("This space's name and topic are encrypted"));
}

/// An invitation longer than its panel is read to its end by key, and back.
#[gpui::test]
fn a_long_invitation_scrolls_by_key(cx: &mut TestAppContext) {
    let (workspace, inbox, _, cx) = window(cx, KeymapPreset::Kyubi);
    page_of(&workspace, &inbox, cx, invitation(&"line\n".repeat(60)));
    let rooms = (10..15).map(|key| met(&format!("r{key}"), key, false));
    knows(&workspace, cx, rooms.collect(), Request::No);
    let at = |cx: &mut VisualTestContext| {
        workspace.update(cx, |ws, _| {
            let panel = ws.layout.focused_panel().raw();
            let handle = ws.membership.scroll_of(panel, (0, INVITED));
            let handle = handle.expect("the page scrolls");
            (handle.offset().y, -handle.max_offset().y)
        })
    };
    let (top, end) = at(cx);
    assert!(end < top, "it is longer than its panel");
    press(cx, "down");
    let (down, _) = at(cx);
    assert!(down < top && end < down);
    press(cx, "end");
    assert_eq!(at(cx).0, end);
    press(cx, "home");
    assert_eq!(at(cx).0, top);

    // The question before a decline comes into view.
    cx.dispatch_action(room::DeclineWithReason);
    cx.run_until_parked();
    let (offset, end) = at(cx);
    let left = f32::from(offset - end);
    assert!(end < top && left < 2., "{left} px are left below it");
}

/// While an invitation is being read, any number of changes ask for one more
/// read after the answer, which is shown meanwhile. A change of somebody's
/// identity is one of them.
#[gpui::test]
fn changes_during_a_read_are_read_once_after_it(cx: &mut TestAppContext) {
    let (workspace, inbox, _, cx) = window(cx, KeymapPreset::Vim);
    open(&workspace, cx, INVITED);
    let first = read_out(&inbox).expect("the invitation is read");
    let rooms = vec![
        entry(HOME, Membership::Joined),
        entry(INVITED, Membership::Invited),
    ];
    for _ in 0..3 {
        list(&workspace, cx, rooms.clone());
    }
    assert!(read_out(&inbox).is_none(), "one read is out");
    first.send(Some(invitation("one"))).expect("it waits");
    cx.run_until_parked();
    let page = focused(&workspace, cx).0.expect("the page");
    assert_eq!(page.reason_chars, 3, "an answer is never thrown away");
    let next = read_out(&inbox).expect("the changes are read");
    next.send(Some(invitation("another"))).expect("it waits");
    cx.run_until_parked();
    let page = focused(&workspace, cx).0.expect("the page");
    assert_eq!(page.reason_chars, 7);
    assert!(read_out(&inbox).is_none(), "and nothing more");

    workspace.update(cx, |ws, cx| {
        ws.account_event(0, AccountEvent::Identities, cx);
    });
    cx.run_until_parked();
    let changed = Invitation {
        verified: Verified::Changed,
        ..invitation("another")
    };
    let read = read_out(&inbox).expect("a changed identity is read");
    read.send(Some(changed)).expect("it waits");
    cx.run_until_parked();
    let page = focused(&workspace, cx).0.expect("the page");
    assert_eq!(page.verified, Some("changed"));
}

/// The inbox's list of invitations reads each once, one after another, from
/// its own account, and reads a row again when somebody's identity changed.
/// A row says in short what the page does.
#[gpui::test]
fn a_list_of_invitations_reads_one_after_another(cx: &mut TestAppContext) {
    const SECOND: RoomKey = RoomKey(7);
    let (workspace, inbox, other, cx) = window(cx, KeymapPreset::Vim);
    let rooms = vec![
        entry(HOME, Membership::Joined),
        entry(INVITED, Membership::Invited),
        entry(KNOCKED, Membership::Knocked),
        entry(SECOND, Membership::Invited),
    ];
    list(&workspace, cx, rooms.clone());
    let reads = |inbox: &Inbox| -> Vec<_> {
        let asked = take(inbox).into_iter();
        asked
            .filter_map(|asked| match asked {
                Asked::Read(room, done) => Some((room, done)),
                _ => None,
            })
            .collect()
    };
    assert!(reads(&inbox).is_empty(), "nothing is read for no list");
    let known = Invitation {
        verified: Verified::Yes,
        encrypted: true,
        rooms: InCommon {
            listed: Vec::new(),
            all: 3,
        },
        spaces: InCommon {
            listed: Vec::new(),
            all: 1,
        },
        ..invitation("Join us")
    };
    let tab = TabArg::Invites;
    cx.dispatch_action(SetTab { tab });
    cx.run_until_parked();
    for room in [INVITED, SECOND] {
        let (asked, done) = reads(&inbox).pop().expect("one read");
        assert_eq!(asked, room);
        list(&workspace, cx, rooms.clone());
        assert!(reads(&inbox).is_empty(), "one at a time");
        done.send(Some(known.clone())).expect("it waits");
        cx.run_until_parked();
    }
    list(&workspace, cx, rooms);
    assert!(reads(&inbox).is_empty(), "each is read once");
    let words = |cx: &mut VisualTestContext| {
        workspace.update(cx, |ws, _| {
            let words = ws.invitation_words(0, SECOND).expect("it was read");
            (words.sender, words.known, words.reason)
        })
    };
    let known_words = "Verified · 3 rooms in common · 1 space in common · Encrypted";
    assert_eq!(
        words(cx),
        (
            "Ada".to_owned(),
            known_words.to_owned(),
            Some("Join us".to_owned())
        )
    );

    workspace.update(cx, |ws, cx| {
        ws.account_event(0, AccountEvent::Identities, cx);
    });
    for _ in 0..2 {
        let (_, done) = reads(&inbox).pop().expect("read again");
        let changed = Invitation {
            verified: Verified::Changed,
            ..invitation("Join us")
        };
        done.send(Some(changed)).expect("it waits");
        cx.run_until_parked();
    }
    assert_eq!(
        words(cx).1,
        "Verified before, and their identity changed · This account knows of no room in common"
    );

    let tab = TabArg::Notifications;
    cx.dispatch_action(SetTab { tab });
    cx.run_until_parked();
    workspace.update(cx, |ws, _| {
        assert!(ws.invitation_words(0, SECOND).is_none(), "nothing is kept");
    });
    assert!(take(&other).is_empty(), "no other account is asked");
}

/// The list may name an invitation before the account's store has it. One
/// of which nothing was found is read again at the next change of the list,
/// whether that comes during the read or after it.
#[gpui::test]
fn a_listed_invitation_not_stored_yet_is_read_again(cx: &mut TestAppContext) {
    let (workspace, inbox, _, cx) = window(cx, KeymapPreset::Vim);
    let rooms = vec![entry(INVITED, Membership::Invited)];
    let tab = TabArg::Invites;
    cx.dispatch_action(SetTab { tab });
    list(&workspace, cx, rooms.clone());
    let first = read_out(&inbox).expect("it is read");
    list(&workspace, cx, rooms.clone());
    first.send(None).expect("it waits");
    cx.run_until_parked();
    let second = read_out(&inbox).expect("the list changed during the read");
    second.send(None).expect("it waits");
    cx.run_until_parked();
    assert!(read_out(&inbox).is_none(), "nothing changed since");
    list(&workspace, cx, rooms.clone());
    let third = read_out(&inbox).expect("the list changed after the read");
    third.send(Some(invitation("Join us"))).expect("it waits");
    cx.run_until_parked();
    let known = workspace.update(cx, |ws, _| ws.invitation_words(0, INVITED));
    assert_eq!(known.expect("it was read").sender, "Ada");
    list(&workspace, cx, rooms);
    assert!(read_out(&inbox).is_none(), "each is read once");
}

/// A member list opened beside an invitation knows only whom the invitation
/// names, so it is read whole once the account has joined.
#[gpui::test]
fn the_members_are_read_whole_after_joining(cx: &mut TestAppContext) {
    let (workspace, inbox, _, cx) = window(cx, KeymapPreset::Vim);
    open(&workspace, cx, INVITED);
    let event = AccountEvent::Members(MembersEvent::List {
        room: INVITED,
        outcome: Ok(Vec::new()),
        rest: Rest::Nothing,
        rights: None,
    });
    workspace.update(cx, |ws, cx| {
        let panel = ws.layout.focused_panel().raw();
        ws.show_sidebar(panel, SidebarList::Members, 0, INVITED, cx);
        ws.account_event(0, event, cx);
    });
    cx.run_until_parked();
    let refreshes = |inbox: &Inbox| {
        let asked = take_all(inbox).into_iter();
        asked
            .filter(|asked| matches!(asked, Asked::Other(c) if c.contains("Refresh")))
            .count()
    };
    assert_eq!(refreshes(&inbox), 0);
    let joined = vec![
        entry(HOME, Membership::Joined),
        entry(INVITED, Membership::Joined),
    ];
    list(&workspace, cx, joined);
    assert_eq!(refreshes(&inbox), 1);
}

/// The answer to a page that was closed is not taken for the answer to the
/// page opened since.
#[gpui::test]
fn an_answer_to_a_closed_page_is_dropped(cx: &mut TestAppContext) {
    let (workspace, inbox, _, cx) = window(cx, KeymapPreset::Vim);
    open(&workspace, cx, INVITED);
    let older = read_out(&inbox).expect("the invitation is read");
    cx.dispatch_action(crate::actions::Close);
    cx.run_until_parked();
    assert_eq!(timelines(&workspace, cx), []);
    open(&workspace, cx, INVITED);
    let newer = read_out(&inbox).expect("it is read for the new page");
    older.send(Some(invitation("Older"))).expect("it waits");
    cx.run_until_parked();
    let page = focused(&workspace, cx).0.expect("the page");
    assert_eq!(page.reason_chars, 0, "nothing was read for this page yet");
    newer
        .send(Some(invitation("Newer reason")))
        .expect("it waits");
    cx.run_until_parked();
    let page = focused(&workspace, cx).0.expect("the page");
    assert_eq!(page.reason_chars, "Newer reason".len());
}

/// `u` and the button open the sender's profile, and only that asks about
/// them: showing the invitation asked its own account's store alone.
#[gpui::test]
fn the_profile_of_who_invited_is_one_press_away(cx: &mut TestAppContext) {
    for by_key in [true, false] {
        let (workspace, inbox, other, cx) = window(cx, KeymapPreset::Vim);
        open(&workspace, cx, INVITED);
        // Nobody is named before the invitation was read.
        press(cx, "u");
        assert_eq!(
            status(&workspace, cx).as_deref(),
            Some("Refused: the panel names nobody")
        );
        let Some(Asked::Read(INVITED, done)) = take(&inbox).pop() else {
            panic!("the invitation is read and nobody is asked for");
        };
        done.send(Some(invitation("Join us"))).expect("it waits");
        cx.run_until_parked();
        // The first account reads its store for the page, and nothing else.
        let more = take_all(&inbox);
        let [Asked::Person(command)] = more.as_slice() else {
            panic!("the page asks for more");
        };
        let cause = Cause::Restored;
        assert_eq!(*command, PersonCommand::Open { person: ADA, cause });
        if by_key {
            press(cx, "u");
        } else {
            let panel = workspace.update(cx, |ws, _| ws.layout.focused_panel().raw());
            let at = bounds(cx, &format!("invitation-{panel}-inviter")).center();
            click(cx, at);
        }
        let shown = workspace.update(cx, |ws, _| ws.panel_kind(ws.layout.focused_panel()));
        let PanelKind::Person(0, person) = shown else {
            panic!("the sender's profile");
        };
        assert_eq!((person.room, person.user), (INVITED, UserKey(9)));
        let cause = Cause::Opened;
        assert_eq!(
            of_people(&inbox),
            [PersonCommand::Ask { person: ADA, cause }]
        );
        assert!(of_people(&other).is_empty(), "no other account is asked");
    }
}

/// Declining asks nothing first. The panel of the declined room closes, and
/// one that was refused stays and says so.
#[gpui::test]
fn a_declined_invitation_closes_its_panel(cx: &mut TestAppContext) {
    let (workspace, inbox, _, cx) = window(cx, KeymapPreset::Kyubi);
    open(&workspace, cx, INVITED);
    drop(take(&inbox));
    press(cx, "secondary-backspace");
    let ask = change(&inbox);
    assert_eq!(ask.ask, MembershipAsk::Decline);
    ask.done
        .send(Err(MembershipError::Refused))
        .expect("it waits");
    cx.run_until_parked();
    assert!(
        status(&workspace, cx).is_some_and(|s| s.starts_with("The invitation was not declined"))
    );
    assert_eq!(timelines(&workspace, cx), [INVITED]);

    press(cx, "secondary-backspace");
    change(&inbox)
        .done
        .send(Ok(MembershipChange::Left))
        .expect("it waits");
    cx.run_until_parked();
    assert_eq!(timelines(&workspace, cx), Vec::new());
    assert_eq!(status(&workspace, cx), None);
}

/// Each room's menu offers what the core offers for it, and the actions
/// answer the selected room.
#[gpui::test]
fn the_navigator_offers_what_the_core_does(cx: &mut TestAppContext) {
    let (workspace, inbox, _, cx) = window(cx, KeymapPreset::Vim);
    assert_eq!(
        offered(&workspace, cx, HOME),
        ["levels", "mute", "settings", "leave"]
    );
    assert_eq!(offered(&workspace, cx, INVITED), ["accept", "decline"]);
    assert_eq!(offered(&workspace, cx, KNOCKED), ["withdraw"]);

    select(&workspace, cx, KNOCKED);
    press(cx, "space i c");
    let ask = change(&inbox);
    assert_eq!((ask.room, ask.ask), (KNOCKED, MembershipAsk::Withdraw));
    select(&workspace, cx, INVITED);
    press(cx, "space i d");
    let ask = change(&inbox);
    assert_eq!((ask.room, ask.ask), (INVITED, MembershipAsk::Decline));
    // Its rows say which they are, and the invitation stands out.
    let entries = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Navigator { entries, .. }) => entries
                .into_iter()
                .map(|e| (e.room, e.membership))
                .collect::<Vec<_>>(),
            _ => Vec::new(),
        }
    });
    assert!(entries.contains(&(INVITED.0, "invited")));
    assert!(entries.contains(&(KNOCKED.0, "asked")));
    let mark = workspace.update(cx, |ws, _| {
        let marked = ws.marked_rooms(0);
        ws.pinned_mark(0, &marked, Tab::Outside)
    });
    assert!(mark.unread && mark.count == 0);
}

/// Leaving asks first, in the panel it came from. `enter` does not answer
/// the question, `escape` drops it, and the room's panels close once it is
/// left.
#[gpui::test]
fn leaving_a_room_asks_first(cx: &mut TestAppContext) {
    let (workspace, inbox, _, cx) = window(cx, KeymapPreset::Vim);
    open(&workspace, cx, OTHER);
    open(&workspace, cx, HOME);
    drop(take(&inbox));
    let notice = LeaveNotice {
        again: Return::ByInvitation,
        empties: false,
        last_manager: true,
    };
    let asks = || {
        Ok(MembershipChange::Asks {
            notice,
            members_known: true,
        })
    };
    press(cx, "space i l");
    let ask = change(&inbox);
    assert_eq!(
        (ask.room, ask.ask, ask.confirmed),
        (HOME, MembershipAsk::Leave, false)
    );
    let question = focused(&workspace, cx).1.expect("the question");
    assert_eq!(question.state, "reading");
    // Nothing to agree to yet.
    press(cx, "y");
    assert!(unchanged(&inbox));
    ask.done.send(asks()).expect("it waits");
    cx.run_until_parked();
    let question = focused(&workspace, cx).1.expect("the question");
    assert_eq!(question.state, "asked");
    assert_eq!(question.warnings, ["last_manager", "by_invitation"]);
    press(cx, "enter");
    assert!(unchanged(&inbox), "enter alone does not leave");
    press(cx, "escape");
    assert!(focused(&workspace, cx).1.is_none());
    assert_eq!(timelines(&workspace, cx).len(), 2);

    press(cx, "space i l");
    change(&inbox).done.send(asks()).expect("it waits");
    cx.run_until_parked();
    press(cx, "y");
    let ask = change(&inbox);
    assert_eq!((ask.room, ask.confirmed), (HOME, true));
    assert_eq!(focused(&workspace, cx).1.map(|q| q.state), Some("leaving"));
    ask.done.send(Ok(MembershipChange::Left)).expect("it waits");
    cx.run_until_parked();
    assert_eq!(timelines(&workspace, cx), [OTHER]);
}

/// A room left from the navigator closes its panel and leaves the keys in
/// the navigator; a question about a room is dropped with its panel.
#[gpui::test]
fn a_room_left_from_the_navigator_keeps_the_keys_there(cx: &mut TestAppContext) {
    let (workspace, inbox, _, cx) = window(cx, KeymapPreset::Kyubi);
    open(&workspace, cx, HOME);
    drop(take(&inbox));
    select(&workspace, cx, HOME);
    cx.dispatch_action(room::Leave);
    cx.run_until_parked();
    change(&inbox)
        .done
        .send(Ok(MembershipChange::Asks {
            notice: LeaveNotice {
                again: Return::Freely,
                empties: false,
                last_manager: false,
            },
            members_known: false,
        }))
        .expect("it waits");
    cx.run_until_parked();
    let question = focused(&workspace, cx).1.expect("the question");
    assert_eq!(question.warnings, ["members_unknown", "freely"]);
    press(cx, "secondary-enter");
    change(&inbox)
        .done
        .send(Ok(MembershipChange::Left))
        .expect("it waits");
    cx.run_until_parked();
    assert_eq!(timelines(&workspace, cx), Vec::new());
    let in_navigator = workspace.update_in(cx, |ws, window, _| {
        let panel = ws.layout.focused_panel();
        ws.panel_kind(panel) == PanelKind::View(crate::views::ViewKind::Navigator)
            && ws.read_list_keys(window) == Some(panel.raw())
    });
    assert!(in_navigator, "the navigator keeps the keys");
}

/// An accepted invitation to a space has no timeline: its panel closes, and
/// the navigator browses the space once the account lists it.
#[gpui::test]
fn an_accepted_space_is_browsed(cx: &mut TestAppContext) {
    let (workspace, inbox, _, cx) = window(cx, KeymapPreset::Vim);
    open(&workspace, cx, INVITED);
    drop(take(&inbox));
    press(cx, "a");
    change(&inbox)
        .done
        .send(Ok(MembershipChange::Joined { space: true }))
        .expect("it waits");
    cx.run_until_parked();
    assert_eq!(timelines(&workspace, cx), Vec::new());
    let joined = RoomEntry {
        space: true,
        ..entry(INVITED, Membership::Joined)
    };
    list(
        &workspace,
        cx,
        vec![entry(HOME, Membership::Joined), joined],
    );
    workspace.update(cx, |ws, cx| {
        let tab = SpaceTab {
            space: INVITED,
            name: "space".to_owned(),
            face: Face::default(),
        };
        let event = AccountEvent::Spaces(vec![VectorDiff::PushBack { value: tab }]);
        ws.account_event(0, event, cx);
        assert_eq!(ws.nav.tab, Tab::Space(INVITED));
    });
}

/// The invitation a panel shows is read again when the account's rooms
/// change, since another member may have sent a newer one. One that is taken
/// back leaves a page that says so, and never a composer.
#[gpui::test]
fn an_invitation_that_changes_is_followed(cx: &mut TestAppContext) {
    let (workspace, inbox, _, cx) = window(cx, KeymapPreset::Vim);
    open(&workspace, cx, INVITED);
    let answer = |inbox: &Inbox, reason: &str| {
        for asked in take(inbox) {
            if let Asked::Read(INVITED, done) = asked {
                let _told = done.send(Some(invitation(reason)));
            }
        }
    };
    answer(&inbox, "one");
    cx.run_until_parked();
    list(
        &workspace,
        cx,
        vec![
            entry(HOME, Membership::Joined),
            entry(INVITED, Membership::Invited),
        ],
    );
    let page = focused(&workspace, cx).0.expect("the page");
    assert_eq!(page.reason_chars, 3, "the first one stands until the next");
    answer(&inbox, "another");
    cx.run_until_parked();
    let page = focused(&workspace, cx).0.expect("the page");
    assert_eq!(page.reason_chars, 7);

    list(&workspace, cx, vec![entry(HOME, Membership::Joined)]);
    let page = focused(&workspace, cx).0.expect("the page stays");
    assert_eq!(page.kind, "gone");
    cx.dispatch_action(crate::accounts::FocusComposer);
    cx.run_until_parked();
    assert!(
        !take(&inbox)
            .iter()
            .any(|asked| matches!(asked, Asked::Timeline(_))),
        "no timeline is asked for"
    );

    // Invited once more, the same panel shows it.
    list(
        &workspace,
        cx,
        vec![
            entry(HOME, Membership::Joined),
            entry(INVITED, Membership::Invited),
        ],
    );
    assert_eq!(focused(&workspace, cx).0.expect("the page").kind, "invited");
}

/// An answer to an invitation goes to the one the user selected: when
/// another takes its place in the list, the answer is refused once and
/// says why. A list that starts again with the same rooms refuses nothing.
#[gpui::test]
fn an_answer_never_goes_to_an_invitation_that_moved_in(cx: &mut TestAppContext) {
    const NEW: RoomKey = RoomKey(9);
    let (workspace, inbox, _, cx) = window(cx, KeymapPreset::Vim);
    let before = vec![
        entry(HOME, Membership::Joined),
        entry(INVITED, Membership::Invited),
    ];
    list(&workspace, cx, before.clone());
    select(&workspace, cx, INVITED);
    drop(take(&inbox));
    list(&workspace, cx, Vec::new());
    list(&workspace, cx, before);
    press(cx, "space i a");
    let ask = change(&inbox);
    assert_eq!(ask.room, INVITED, "the same list again changes nothing");
    ask.done
        .send(Err(MembershipError::Refused))
        .expect("it waits");
    cx.run_until_parked();

    for keys in ["space i a", "space i d"] {
        list(
            &workspace,
            cx,
            vec![
                entry(HOME, Membership::Joined),
                entry(INVITED, Membership::Invited),
            ],
        );
        select(&workspace, cx, INVITED);
        list(
            &workspace,
            cx,
            vec![
                entry(HOME, Membership::Joined),
                entry(NEW, Membership::Invited),
                entry(INVITED, Membership::Invited),
            ],
        );
        // The selection stays on the invitation chosen (D824).
        press(cx, keys);
        let ask = change(&inbox);
        assert_eq!(ask.room, INVITED, "{keys} is about the one chosen");
        ask.done
            .send(Err(MembershipError::Refused))
            .expect("it waits");
        cx.run_until_parked();
        // Withdrawn by its sender, it leaves its place to another.
        list(
            &workspace,
            cx,
            vec![
                entry(HOME, Membership::Joined),
                entry(NEW, Membership::Invited),
            ],
        );
        press(cx, keys);
        assert!(unchanged(&inbox), "{keys} answers no other invitation");
        assert!(status(&workspace, cx).is_some_and(|s| s.contains("has left the list")));
    }
    // Asked again, it is about the room the user now sees selected.
    press(cx, "space i d");
    assert_eq!(change(&inbox).room, NEW);
}

/// A removed account's leave question goes with it.
#[gpui::test]
fn a_question_goes_with_its_account(cx: &mut TestAppContext) {
    let (workspace, _, _, cx) = window(cx, KeymapPreset::Vim);
    select(&workspace, cx, HOME);
    press(cx, "space i l");
    assert!(focused(&workspace, cx).1.is_some(), "the question is asked");
    workspace.update(cx, |ws, cx| ws.account_removed(0, cx));
    cx.run_until_parked();
    assert!(focused(&workspace, cx).1.is_none());
}

/// Clicks `room` in the navigator.
fn click_on(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, room: RoomKey) {
    let key = workspace.update(cx, |ws, _| ws.timeline_context(0, room).raw());
    let end = format!(".entry.{key}");
    let at = cx.update(|window, cx| {
        let drawn = Pressables::drawn(window, cx);
        let row = drawn.iter().find(|d| d.id.ends_with(&end));
        row.expect("the row is drawn").bounds.center()
    });
    click(cx, at);
}

/// A click on an invited room gives the keys to its page, where a click on
/// a room gives them to the composer (D205): what is typed next answers the
/// invitation or does nothing, and is no draft in any room.
#[gpui::test]
fn a_click_on_an_invitation_goes_to_its_page(cx: &mut TestAppContext) {
    let (workspace, inbox, _, cx) = window(cx, KeymapPreset::Vim);
    click_on(&workspace, cx, HOME);
    cx.simulate_input("x");
    click_on(&workspace, cx, INVITED);
    assert_eq!(timelines(&workspace, cx), [HOME, INVITED]);
    let page = focused(&workspace, cx).0.expect("the invitation");
    assert_eq!(page.kind, "invited");
    let has_the_keys = workspace.update_in(cx, |ws, window, _| {
        let panel = ws.layout.focused_panel().raw();
        ws.focus_handles[&panel].is_focused(window)
    });
    assert!(has_the_keys, "the page, not the navigator");
    drop(take(&inbox));
    press(cx, "a");
    let ask = change(&inbox);
    assert_eq!((ask.room, ask.ask), (INVITED, MembershipAsk::Accept));
    let drafts = workspace.update(cx, |ws, cx| {
        let texts = ws
            .composers
            .values()
            .map(|c| c.read(cx).value().to_string());
        texts.filter(|text| !text.is_empty()).collect::<Vec<_>>()
    });
    assert_eq!(drafts, ["x"], "nothing typed on the page is a draft");
}

/// The question before a leave has a field for a reason. `r` puts the keys
/// there, where a letter is text; the reason goes with the leave alone, and
/// not with the look at the room before it.
#[gpui::test]
fn a_leave_takes_a_reason(cx: &mut TestAppContext) {
    let (workspace, inbox, _, cx) = window(cx, KeymapPreset::Vim);
    open(&workspace, cx, HOME);
    drop(take(&inbox));
    cx.dispatch_action(room::Leave);
    cx.run_until_parked();
    let ask = change(&inbox);
    assert!(!ask.confirmed && ask.reason.is_none());
    let notice = LeaveNotice {
        again: Return::Freely,
        empties: false,
        last_manager: false,
    };
    let asks = MembershipChange::Asks {
        notice,
        members_known: true,
    };
    ask.done.send(Ok(asks)).expect("it waits");
    cx.run_until_parked();
    press(cx, "r");
    cx.simulate_input("yes, too loud");
    press(cx, "enter");
    let asked = focused(&workspace, cx).1.expect("the question");
    assert_eq!((asked.ask, asked.state), ("leave", "asked"));
    assert_eq!(asked.reason_chars, 13);
    assert!(unchanged(&inbox));
    press(cx, "y");
    let ask = change(&inbox);
    assert_eq!((ask.room, ask.ask), (HOME, MembershipAsk::Leave));
    assert!(ask.confirmed);
    let why = ask.reason.as_ref().map(Reason::text);
    assert_eq!(why, Some("yes, too loud"));
}

/// The question closes when the room cannot be asked about, also while its
/// field has the keys, which go back to the panel.
#[gpui::test]
fn a_question_that_closes_gives_the_keys_back(cx: &mut TestAppContext) {
    let (workspace, inbox, _, cx) = window(cx, KeymapPreset::Vim);
    open(&workspace, cx, HOME);
    drop(take(&inbox));
    cx.dispatch_action(room::Leave);
    cx.run_until_parked();
    let ask = change(&inbox);
    press(cx, "r");
    cx.simulate_input("too");
    ask.done
        .send(Err(MembershipError::NotJoined))
        .expect("it waits");
    cx.run_until_parked();
    assert!(focused(&workspace, cx).1.is_none());
    let has_the_keys = workspace.update_in(cx, |ws, window, _| {
        let panel = ws.layout.focused_panel().raw();
        ws.focus_handles[&panel].is_focused(window)
    });
    assert!(has_the_keys, "the panel");
}

/// `d` declines at once and says nothing; `shift-d` asks first, with the keys
/// in the field for a reason, and `escape` leaves that and then keeps the
/// invitation.
#[gpui::test]
fn an_invitation_is_declined_with_a_reason(cx: &mut TestAppContext) {
    let (workspace, inbox, _, cx) = window(cx, KeymapPreset::Vim);
    open(&workspace, cx, INVITED);
    drop(take(&inbox));
    press(cx, "shift-d");
    let asked = focused(&workspace, cx).1.expect("the question");
    assert_eq!((asked.ask, asked.state), ("decline", "asked"));
    assert_eq!(asked.warnings, [] as [&str; 0]);
    press(cx, "escape");
    assert!(focused(&workspace, cx).1.is_some());
    press(cx, "escape");
    assert!(focused(&workspace, cx).1.is_none());
    assert!(unchanged(&inbox));

    press(cx, "shift-d");
    cx.simulate_input("not now");
    press(cx, "secondary-enter");
    let ask = change(&inbox);
    assert_eq!((ask.room, ask.ask), (INVITED, MembershipAsk::Decline));
    assert_eq!(ask.reason.as_ref().map(Reason::text), Some("not now"));
    ask.done.send(Ok(MembershipChange::Left)).expect("it waits");
    cx.run_until_parked();
    assert!(focused(&workspace, cx).1.is_none());
}

/// Leaving the reason's field takes the keys from nothing else: not from a
/// new tab's filter, and not from the question itself (B481).
#[gpui::test]
fn leaving_no_reason_field_moves_no_focus(cx: &mut TestAppContext) {
    let (workspace, _inbox, _, cx) = window(cx, KeymapPreset::Kyubi);
    open(&workspace, cx, HOME);
    cx.dispatch_action(super::actions::NewTab);
    cx.run_until_parked();
    let filter = cx.update(|window, cx| window.focused(cx));
    assert!(filter.is_some());
    cx.dispatch_action(super::reason_actions::Leave);
    cx.run_until_parked();
    assert_eq!(cx.update(|window, cx| window.focused(cx)), filter);

    open(&workspace, cx, OTHER);
    cx.dispatch_action(room::Leave);
    cx.run_until_parked();
    let question = cx.update(|window, cx| window.focused(cx));
    cx.dispatch_action(super::reason_actions::Leave);
    cx.run_until_parked();
    assert_eq!(cx.update(|window, cx| window.focused(cx)), question);
    cx.dispatch_action(super::reason_actions::Focus);
    cx.run_until_parked();
    assert_ne!(cx.update(|window, cx| window.focused(cx)), question);
    cx.dispatch_action(super::reason_actions::Leave);
    cx.run_until_parked();
    assert_eq!(cx.update(|window, cx| window.focused(cx)), question);
}

/// The mouse's back button moves nowhere under the question before a leave,
/// which has the keys (D205).
#[gpui::test]
fn a_jump_by_mouse_waits_for_the_leave_question(cx: &mut TestAppContext) {
    let (workspace, inbox, _, cx) = window(cx, KeymapPreset::Kyubi);
    open(&workspace, cx, OTHER);
    open(&workspace, cx, HOME);
    drop(take(&inbox));
    cx.dispatch_action(room::Leave);
    cx.run_until_parked();
    let there = workspace.update(cx, |ws, _| ws.layout.focused_panel());
    assert!(focused(&workspace, cx).1.is_some(), "the question");
    side_button(cx, BACK);
    let now = workspace.update(cx, |ws, _| ws.layout.focused_panel());
    assert_eq!(now, there);
    press(cx, "escape");
    side_button(cx, BACK);
    let now = workspace.update(cx, |ws, _| ws.layout.focused_panel());
    assert_ne!(now, there, "and jumps once it is gone");
}
