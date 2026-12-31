// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of what goes along with an invitation to a space
//! (`share_ahead.rs`, D1104 to D1107): the question names the rooms and
//! asks about later messages, the invitation carries the answer, its run is
//! a background task, and a room says who lacks keys.

use gpui::{Modifiers, MouseButton, MouseUpEvent, PlatformInput, ScrollEvent, point, px};
use kyubi_core::account_state::AccountState;
use kyubi_core::history_ahead::AfterJoin;
use kyubi_core::history_share::{Mentions, SameName, ShareYes};
use kyubi_matrix::account::history_share::ahead::{AheadPlan, AheadRun, AheadStep, LackingKeys};
use kyubi_matrix::account::history_share::{ShareEnd, ShareOutcome};
use kyubi_matrix::account::rows::SpaceTab;
use kyubi_matrix::account::steer::stopper;
use kyubi_settings::groups::{Keymap, KeymapPreset};
use tokio::sync::mpsc;

use super::super::super::context_menu_tests::{click, drawn};
use super::super::super::reroute::{For, Next};
use super::*;
use crate::accounts::navigator;
use crate::workspace::{AheadSnap, LackingKeysSnap, invite_actions};

const CAROL: UserKey = UserKey(1);
const DAVE: UserKey = UserKey(2);
const TO_THE_SPACE: &str = "/invite @carol:example.org --in #space:example.org";

fn plan(rooms: &[RoomKey], people: &[(UserKey, Option<u64>)]) -> AheadPlan {
    AheadPlan {
        space: SPACE,
        rooms: rooms.to_vec(),
        left_out: 0,
        people: people.to_vec(),
    }
}

fn usual() -> Vec<AheadPlan> {
    vec![plan(&[GARDEN, SHED], &[(CAROL, Some(70))])]
}

fn lacks(user: UserKey, name: &str, last_ms: Option<u64>) -> LackingKeys {
    LackingKeys {
        user,
        name: Some(name.to_owned()),
        user_id: format!("@{}:example.org", name.to_lowercase()),
        space: SPACE,
        sessions: 3,
        last_ms,
    }
}

/// What an invitation takes along: its rooms and whether each is ticked,
/// what becomes of later messages, and for whom.
type Went = (Vec<(RoomKey, bool)>, AfterJoin, Vec<(UserKey, u64)>);

impl Window<'_> {
    /// Draws another frame.
    fn frame(&mut self) {
        self.workspace.update(self.cx, |_, cx| cx.notify());
        self.cx.run_until_parked();
    }

    /// Answers the only question about what invitations of `people` to the
    /// space can share.
    fn plans(&mut self, people: &[UserKey], plans: Vec<AheadPlan>) {
        let command = self.asked().history.pop().expect("it asks what can go");
        let HistoryCommand::AheadRooms {
            spaces,
            people: asked,
            done,
        } = command
        else {
            panic!("{command:?} asks for no plan");
        };
        assert_eq!(
            (spaces.as_slice(), asked.as_slice()),
            (&[SPACE][..], people)
        );
        assert_eq!(self.asked().acted.len(), 0, "nothing goes before that");
        done.send(plans).expect("it waits");
        self.cx.run_until_parked();
    }

    /// Opens the dialog for the space that the navigator shows.
    fn dialog_of_the_space(&mut self) {
        let tab = SpaceTab {
            space: SPACE,
            name: "space".to_owned(),
            face: Face::default(),
        };
        let values = [tab].into_iter().collect();
        self.tells(AccountEvent::Spaces(vec![VectorDiff::Reset { values }]));
        self.cx.dispatch_action(crate::actions::OpenNavigator);
        self.cx.run_until_parked();
        self.cx.dispatch_action(navigator::ShowTab {
            tab: SPACE.0.to_string(),
        });
        self.cx.dispatch_action(invite_actions::OpenSpace);
        self.cx.run_until_parked();
    }

    fn ahead(&mut self) -> AheadSnap {
        let acting = self.acting().expect("the question is open");
        acting.ahead.expect("something can go along")
    }

    /// The only batch that went out: the rooms of its choice, what becomes
    /// of later messages, and the people it was made for.
    fn went(&mut self) -> Went {
        let batch = self.asked().acted.pop().expect("the invitation went out");
        assert!(batch.act == Act::Invite && batch.pairs[0].room == SPACE);
        let [choice] = batch.ahead.as_slice() else {
            panic!("one choice for the space");
        };
        assert_eq!(choice.space, SPACE);
        (
            choice.rooms.clone(),
            choice.after_join,
            choice.people.clone(),
        )
    }

    fn tells(&mut self, event: AccountEvent) {
        self.workspace
            .update(self.cx, |ws, cx| ws.account_event(0, event, cx));
        self.cx.run_until_parked();
    }

    fn lacking(&mut self) -> Option<LackingKeysSnap> {
        let panel = self.focused();
        let workspace = &self.workspace;
        self.cx
            .update(|_, cx| match workspace.read(cx).panel_model(panel, cx) {
                Some(ModelSnap::Timeline { lacking_keys, .. }) => lacking_keys,
                _ => panic!("no timeline is focused"),
            })
    }

    /// Answers the next share that is asked for, of `user`.
    fn shares_with(&mut self, user: UserKey, asked: bool, outcome: ShareOutcome) {
        let command = self.asked().history.pop().expect("a share is asked for");
        let HistoryCommand::Share {
            room,
            user: with,
            yes,
            done,
        } = command
        else {
            panic!("{command:?} is no share");
        };
        assert_eq!((room, with), (HOME, user));
        assert_eq!(matches!(yes, ShareYes::Answered(_)), asked);
        done.send(outcome).expect("it waits");
        self.cx.run_until_parked();
    }

    fn drawn_text(&mut self) -> String {
        self.cx.update(|window, cx| window.draw(cx).clear(cx));
        self.cx
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("the tree is there")
    }
}

/// By keys alone: the question opens for one person too, with every room
/// ticked; the list, a room and the choice have keys, and `enter` alone
/// sends nothing.
#[gpui::test]
fn the_invitation_says_what_goes_along(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.run(TO_THE_SPACE);
    assert!(w.acting().is_none(), "one person is no question yet");
    w.plans(&[CAROL], usual());
    let ahead = w.ahead();
    assert_eq!(ahead.rooms, [(2, true), (3, true)]);
    assert_eq!((ahead.listed, ahead.after), (false, "ask"));
    let tree = w.drawn_text();
    for said in [
        "Also share the older messages of 2 rooms",
        "You can't take this back, even if they never join",
        "Ask me. The room shows you a notice then.",
        "Share it as soon as they join. That tells them that you are online.",
    ] {
        assert!(tree.contains(said), "{said}");
    }
    w.keys("j x");
    assert_eq!(w.ahead(), ahead, "the rooms are not listed");
    w.keys("o j x");
    let some = w.ahead();
    assert_eq!((some.listed, some.selected), (true, Some(1)));
    assert_eq!(some.rooms, [(2, true), (3, false)]);
    assert!(
        w.drawn_text()
            .contains("the older messages of 1 of 2 rooms")
    );
    w.keys("right");
    assert_eq!(w.ahead().after, "with-my-next-message");
    w.keys("enter");
    assert_eq!(w.asked().acted.len(), 0);
    w.keys("y");
    let (rooms, after, people) = w.went();
    assert_eq!(rooms, [(GARDEN, true), (SHED, false)]);
    assert_eq!(after, AfterJoin::WithMyNextMessage);
    assert_eq!(people, [(CAROL, 70)]);
    assert!(w.acting().is_none());
}

/// Rooms that are all left out go along as such: their notices ask later.
#[gpui::test]
fn all_rooms_can_be_left_out(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.run(TO_THE_SPACE);
    w.plans(&[CAROL], usual());
    w.keys("a");
    assert_eq!(w.ahead().rooms, [(2, false), (3, false)]);
    let tree = w.drawn_text();
    assert!(!tree.contains("You can't take this back"));
    assert!(!tree.contains("If more is written"));
    w.keys("a a y");
    assert_eq!(w.went().0, [(GARDEN, false), (SHED, false)]);
}

/// Where no room can go along, or to nobody, an invitation of one person
/// goes out without a question, as one to a room does. The status bar says
/// when it was for want of an identity.
#[gpui::test]
fn without_a_room_there_is_no_question(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let identity =
        ", without older messages: Kyubi found no encryption identity to share them with";
    for (plans, why) in [
        (vec![], ""),
        (vec![plan(&[], &[(CAROL, None)])], ""),
        (vec![plan(&[GARDEN], &[(CAROL, None)])], identity),
    ] {
        w.dialog_of_the_space();
        w.typed("@carol:example.org");
        w.keys("enter");
        w.plans(&[CAROL], plans);
        assert_eq!(w.acting(), None);
        let batch = w.asked().acted.pop().expect("it went out");
        assert!(batch.ahead.is_empty() && batch.pairs[0].room == SPACE);
        assert_eq!(w.said(), Some(format!("Invited 1 person{why}")));
    }
    w.run("/invite @carol:example.org --in #garden:example.org");
    assert!(w.asked().history.is_empty(), "a room is no space");
}

/// With `--yes` every room goes along, and later messages wait for the
/// room's notice; a dry run asks about none.
#[gpui::test]
fn yes_beforehand_shares_every_room(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.run(&format!("{TO_THE_SPACE} --yes"));
    w.plans(&[CAROL], usual());
    let (rooms, after, _) = w.went();
    assert_eq!(rooms, [(GARDEN, true), (SHED, true)]);
    assert_eq!(after, AfterJoin::Ask);
    w.run(&format!("{TO_THE_SPACE} --dry-run"));
    assert!(w.asked().history.is_empty());
    assert_eq!(w.acting().expect("a dry run is shown").ahead, None);
}

/// Several people are asked about at once, and the question says how many
/// of them get nothing and how many rooms can't go along.
#[gpui::test]
fn the_question_says_who_gets_nothing(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.run("/invite @carol:example.org @dave:example.org --in #space:example.org");
    assert_eq!(w.acting().expect("several are counted").stage, "checking");
    w.keys("y");
    assert!(w.said().unwrap_or_default().contains("not answered yet"));
    let mut plans = vec![plan(&[GARDEN], &[(CAROL, Some(70)), (DAVE, None)])];
    plans[0].left_out = 2;
    w.plans(&[CAROL, DAVE], plans);
    let tree = w.drawn_text();
    for said in [
        "1 person of these gets no older messages",
        "2 more rooms can't go along: one invitation shares 1 at most",
    ] {
        assert!(tree.contains(said), "{said}");
    }
    w.keys("y");
    assert_eq!(w.went().2, [(CAROL, 70)]);
}

/// By mouse alone, from the navigator: the dialog of the space it shows
/// leads to the same question, whose boxes and buttons do the rest.
#[gpui::test]
fn the_navigator_invites_to_its_space(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.dialog_of_the_space();
    let tree = w.drawn_text();
    assert!(
        tree.contains("Invite someone to space"),
        "{:?} {tree}",
        w.said()
    );
    w.typed("@carol:example.org");
    let send = drawn(w.cx, "kyubi.panel.navigator.", ".invite.send");
    click(w.cx, send);
    w.plans(&[CAROL], usual());
    for (part, what) in [
        (".acting.ahead.rooms", "the list opens"),
        (".acting.ahead.list.0", "a room is left out"),
        (".acting.ahead.after.never", "nothing is said later"),
        (".acting.confirm", "it goes"),
    ] {
        w.cx.update(|window, cx| window.draw(cx).clear(cx));
        let at = drawn(w.cx, "kyubi.panel.navigator.", part);
        click(w.cx, at);
        assert!(!w.said().unwrap_or_default().contains("Refused"), "{what}");
    }
    let (rooms, after, _) = w.went();
    assert_eq!(rooms, [(GARDEN, false), (SHED, true)]);
    assert_eq!(after, AfterJoin::Never);
}

/// The rooms of an invitation are a background task with a step each. What
/// did not go now is not offered again: the account tries by itself.
#[gpui::test]
fn the_sending_is_a_background_task(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let (stopper, _stop) = stopper();
    let (tell, steps) = mpsc::unbounded_channel();
    w.tells(AccountEvent::SharingAhead(AheadRun {
        space: SPACE,
        people: 1,
        rooms: vec![GARDEN, SHED],
        stopper,
        steps,
    }));
    let task = |w: &mut Window<'_>| {
        let tasks = w.workspace.read_with(w.cx, |ws, _| ws.tasks_snap().tasks);
        let [task] = tasks.as_slice() else {
            panic!("one task");
        };
        (task.state, task.offers.clone())
    };
    assert_eq!(task(&mut w).0, "running");
    let title = w.workspace.read_with(w.cx, |ws, _| {
        let id = ws.tasks_snap().tasks[0].id;
        ws.task_title(ws.tasks.task(id).expect("it is listed"))
    });
    assert_eq!(
        title,
        "Share the older messages of 2 rooms with 1 person invited to space"
    );
    tell.send((0, AheadStep::Shared(1))).expect("it listens");
    tell.send((1, AheadStep::Later)).expect("it listens");
    drop(tell);
    w.cx.run_until_parked();
    let (phase, offers) = task(&mut w);
    assert_eq!(phase, "missed");
    assert!(!offers.contains(&"try_again"));
}

/// A room says who lacks keys; sharing goes on by itself where nothing is
/// out of the ordinary, and asks where something is.
#[gpui::test]
fn a_room_says_who_lacks_keys(cx: &mut TestAppContext) {
    const PLAIN: Mentions = Mentions {
        room: HOME.0,
        person: CAROL.0,
        not_signed: 0,
        blocked: 0,
        same_name: SameName::Nobody,
        not_verified: true,
        replaced: false,
    };
    const SENT: ShareOutcome = Ok(ShareEnd::Sent {
        devices: 1,
        sessions: 3,
    });
    let mut w = Window::new(cx);
    let day = 1_782_000_000_000;
    w.tells(AccountEvent::LackingKeys {
        room: HOME,
        people: vec![lacks(CAROL, "Carol", Some(day))],
    });
    let tree = w.drawn_text();
    assert!(tree.contains("Carol, whom you invited to space, has no keys from you to messages"));
    assert!(tree.contains("since"));
    assert!(!tree.contains("@carol"), "an ID is drawn only");
    let share = drawn(w.cx, "kyubi.panel.timeline.", ".lacking_keys.share");
    click(w.cx, share);
    assert!(w.lacking().expect("it stands").sharing);
    w.shares_with(CAROL, false, Ok(ShareEnd::Ask(PLAIN)));
    w.shares_with(CAROL, true, SENT);
    assert_eq!(
        w.said().as_deref(),
        Some("Older messages shared with 1 person")
    );

    // By keys, for two of whom one is unusual: her question opens.
    let twin = Mentions {
        same_name: SameName::Somebody,
        ..PLAIN
    };
    w.tells(AccountEvent::LackingKeys {
        room: HOME,
        people: vec![lacks(CAROL, "Carol", None), lacks(DAVE, "Dave", Some(day))],
    });
    assert!(w.drawn_text().contains("2 people you invited to space"));
    w.vim();
    w.keys("space i k");
    w.shares_with(CAROL, false, Ok(ShareEnd::Ask(twin)));
    w.shares_with(DAVE, false, SENT);
    w.shares_with(CAROL, false, Ok(ShareEnd::Ask(twin)));
    let workspace = &w.workspace;
    let sharing = w.cx.update(|_, cx| workspace.read(cx).snapshot(cx).sharing);
    assert_eq!(sharing.expect("the question is open").same_name, "somebody");
}

/// "Not now" is told to the account for everybody named, and the account's
/// empty list takes the notice away.
#[gpui::test]
fn the_notice_can_be_put_off(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let both = || vec![lacks(CAROL, "Carol", None), lacks(DAVE, "Dave", None)];
    let named = |people| AccountEvent::LackingKeys { room: HOME, people };
    w.tells(named(both()));
    w.vim();
    w.keys("space i shift-k");
    let command = w.asked().history.pop();
    let Some(HistoryCommand::KeepMissing { room, people }) = command else {
        panic!("{command:?}");
    };
    assert_eq!((room, people.as_slice()), (HOME, &[CAROL, DAVE][..]));
    assert_eq!(w.lacking(), None);
    w.tells(named(both()));
    assert!(w.lacking().is_some());
    w.tells(named(Vec::new()));
    assert_eq!(w.lacking(), None);
    w.keys("space i k");
    assert!(w.said().unwrap_or_default().contains("nobody you invited"));
}

/// The account hears of a room once the user goes to it, and not of the one
/// that was on the screen before they did anything (D1107).
#[gpui::test]
fn the_account_hears_where_the_user_goes(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.cx.update(|window, _| window.activate_window());
    w.cx.run_until_parked();
    assert_eq!(w.asked().visits, []);
    w.keys("a");
    assert_eq!(w.asked().visits, [HOME]);
    w.keys("b");
    assert_eq!(w.asked().visits, [HOME], "they stay there");
    w.workspace.update_in(w.cx, |ws, window, cx| {
        ws.open_room(0, GARDEN, OpenKind::Target, window, cx);
    });
    w.cx.run_until_parked();
    assert_eq!(w.asked().visits, [HOME], "nobody pressed anything");
    w.write();
    w.keys("c");
    assert_eq!(w.asked().visits, [HOME, GARDEN]);
    assert_eq!(w.asked().gone_from, [HOME]);
}

/// A click opens a room as the button goes up. A frame that is drawn while it
/// is down belongs to the room they were in, and the new one counts all the
/// same (B1429).
#[gpui::test]
fn a_room_opened_by_a_click_counts(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.cx.update(|window, _| window.activate_window());
    w.frame();
    w.keys("a");
    assert_eq!(w.asked().visits, [HOME]);
    // Beside every panel, as the list of rooms is beside a room.
    let at = point(px(1.), px(1.));
    w.cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    w.frame();
    // The click opens it before another frame.
    let up = PlatformInput::MouseUp(MouseUpEvent {
        button: MouseButton::Left,
        position: at,
        ..MouseUpEvent::default()
    });
    let workspace = w.workspace.clone();
    w.cx.update(|window, cx| {
        let _up = window.dispatch_event(up, cx);
        workspace.update(cx, |ws, cx| {
            ws.open_room(0, GARDEN, OpenKind::Target, window, cx);
        });
    });
    w.cx.run_until_parked();
    assert_eq!(w.asked().visits, [HOME, GARDEN]);
    assert_eq!(w.asked().gone_from, [HOME]);
}

/// The wheel and a button count for the room they are used in, and not for one
/// that is there beside the list that they are used in: whoever sent keys for
/// it would learn that the user is online (D1107).
#[gpui::test]
fn the_mouse_counts_only_in_the_room(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.cx.update(|window, _| window.activate_window());
    w.frame();
    let beside = point(px(1.), px(1.));
    let inside = w.workspace.read_with(w.cx, |ws, _| {
        let focused = ws.layout.focused_panel();
        ws.hints
            .panel_bounds(focused)
            .expect("it is drawn")
            .center()
    });
    let wheel = |w: &mut Window<'_>, position| {
        w.cx.simulate_event(ScrollEvent {
            position,
            ..ScrollEvent::default()
        });
        w.frame();
    };
    wheel(&mut w, beside);
    w.cx.simulate_click(beside, Modifiers::default());
    w.frame();
    assert_eq!(w.asked().visits, []);
    wheel(&mut w, inside);
    assert_eq!(w.asked().visits, [HOME]);
}

/// The account hears that the user left as they go to another window or
/// another profile, whether or not a frame is drawn, and an account that got
/// another actor hears again where they are (B1428, B1429).
#[gpui::test]
fn the_account_hears_that_the_user_left(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.cx.update(|window, _| window.activate_window());
    w.frame();
    w.keys("a");
    w.cx.deactivate_window();
    assert_eq!(w.asked().gone_from, [HOME]);
    w.cx.update(|window, _| window.activate_window());
    w.frame();
    w.keys("b");
    assert_eq!(w.asked().visits, [HOME, HOME]);

    w.workspace.update(w.cx, |ws, cx| {
        let model = ws.accounts.first().expect("one account");
        let next = Next {
            why: For::Change,
            handle: Arc::clone(&model.handle),
            policy: model.policy,
            state: AccountState::Starting,
            enabled: true,
            held: false,
            unsaved: false,
        };
        ws.take_over(0, next, cx);
    });
    w.keys("c");
    assert_eq!(w.asked().visits, [HOME, HOME, HOME]);

    w.workspace.update_in(w.cx, Workspace::step_back);
    assert_eq!(w.asked().gone_from, [HOME, HOME]);
}

impl Window<'_> {
    /// Turns Vim's keys on, and gives the keys to the timeline instead of
    /// its composer.
    fn vim(&mut self) {
        self.cx.update(|_, cx| {
            cx.clear_key_bindings();
            crate::keymap::bind_preset(cx, Keymap::vim(KeymapPreset::Kyubi));
        });
        self.keys("escape k");
    }
}
