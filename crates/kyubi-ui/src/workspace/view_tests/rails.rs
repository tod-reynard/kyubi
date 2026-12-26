// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of arranging the account rail and the space rail (D940,
//! D941), each by the mouse, the keys and the menus: what the rail shows at
//! once, what the account is asked for, and what stands once it answered.
//! Where a drop lands is the core's, proved there (RA-7 to RA-9).

use std::sync::{Arc, Mutex};

use eyeball_im::VectorDiff;
use gpui::{
    Bounds, Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext,
};
use kyubi_core::room_tree::SpaceChildren;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command, Tab};
use kyubi_matrix::account::room_settings::RoomSettingsError;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::AcctId;
use tokio::sync::oneshot;

use super::super::Workspace;
use super::super::context_menu::actions::{Open, Subject};
use super::super::context_menu_tests::{entries, pick};
use super::navigator::{entry, settings, tree};
use super::{space_tab, workspace_of};
use crate::accounts::navigator as nav;
use crate::actions;
use crate::settings::SettingsGlobal;
use crate::snapshot::ModelSnap;

type Answer = oneshot::Sender<Result<(), RoomSettingsError>>;

/// What an account was asked for, with where the answer goes.
enum Asked {
    Arrange(u64, usize, Answer),
    Pin(u64, bool, Answer),
}

impl Asked {
    /// The request without its answer: the space, and its place or whether
    /// it is pinned.
    fn what(&self) -> (u64, Result<usize, bool>) {
        match self {
            Self::Arrange(space, to, _) => (*space, Ok(*to)),
            Self::Pin(space, pinned, _) => (*space, Err(*pinned)),
        }
    }

    fn done(self) {
        let (Self::Arrange(.., done) | Self::Pin(.., done)) = self;
        done.send(Ok(())).expect("the window waits");
    }
}

#[derive(Clone)]
struct Account {
    acct: AcctId,
    asked: Arc<Mutex<Vec<Asked>>>,
}

impl Account {
    fn new() -> Self {
        Self {
            acct: AcctId::new_random(),
            asked: Arc::default(),
        }
    }

    /// The oldest request not taken yet.
    fn next(&self) -> Asked {
        self.asked.lock().expect("not poisoned").remove(0)
    }

    fn note(&self, asked: Asked) {
        self.asked.lock().expect("not poisoned").push(asked);
    }

    fn quiet(&self) -> bool {
        self.asked.lock().expect("not poisoned").is_empty()
    }
}

impl AccountHandle for Account {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let asked = match command {
            Command::ArrangeSpace { space, to, done } => Asked::Arrange(space.0, to, done),
            Command::PinSpace {
                space,
                pinned,
                done,
            } => Asked::Pin(space.0, pinned, done),
            _ => return Ok(()),
        };
        self.note(asked);
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// The spaces of the tests, by key.
const SPACES: [(u64, &str); 3] = [(10, "Ash"), (20, "Elm"), (30, "Oak")];

fn event(ws: &Entity<Workspace>, cx: &mut VisualTestContext, event: AccountEvent) {
    ws.update(cx, |ws, cx| ws.account_event(0, event, cx));
    cx.run_until_parked();
}

/// Reports the rail as account 1's actor does.
fn report(ws: &Entity<Workspace>, cx: &mut VisualTestContext, spaces: &[u64]) {
    let on = |key: &u64| SPACES.iter().find(|(space, _)| space == key);
    let values = spaces
        .iter()
        .filter_map(on)
        .map(|(key, name)| space_tab(*key, name))
        .collect();
    let off = SPACES.iter().map(|(key, _)| *key);
    let off = off.filter(|key| !spaces.contains(key)).map(RoomKey);
    event(ws, cx, AccountEvent::OutsideSpaces(off.collect()));
    let rail = AccountEvent::Spaces(vec![VectorDiff::Reset { values }]);
    event(ws, cx, rail);
}

/// A window with `count` accounts, the first in the three spaces, whose
/// navigator has focus.
fn window(
    cx: &mut TestAppContext,
    count: usize,
) -> (Entity<Workspace>, Account, &mut VisualTestContext) {
    let accounts: Vec<Account> = (0..count).map(|_| Account::new()).collect();
    let first = accounts[0].clone();
    let handles = accounts
        .into_iter()
        .map(|account| Arc::new(account) as Arc<dyn AccountHandle>);
    let (ws, cx) = workspace_of(cx, handles.collect());
    cx.dispatch_action(actions::OpenNavigator);
    report(&ws, cx, &[10, 20, 30]);
    (ws, first, cx)
}

/// The rail's spaces as the snapshot has them.
fn spaces(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    let tabs = snap(ws, cx).0;
    tabs.into_iter().skip(2).collect()
}

/// The names of the navigator's tabs, and the numbers of the accounts on the
/// rail.
fn snap(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (Vec<String>, Vec<usize>) {
    cx.run_until_parked();
    cx.update(|_, cx| {
        let ws = ws.read(cx);
        let mut panels = ws.layout.panels().into_iter();
        panels
            .find_map(|p| match ws.panel_model(p, cx) {
                Some(ModelSnap::Navigator { tabs, rail, .. }) => Some((
                    tabs.into_iter().map(|t| t.name).collect(),
                    rail.into_iter().map(|a| a.account).collect(),
                )),
                _ => None,
            })
            .expect("a navigator")
    })
}

fn status(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    cx.run_until_parked();
    cx.update(|_, cx| {
        let said = ws.read(cx).status.as_ref().map(|s| s.text().to_string());
        said.unwrap_or_default()
    })
}

/// The part of the navigator the tests know as `name`, `{p}` in it being the
/// navigator's panel.
fn part(ws: &Entity<Workspace>, cx: &mut VisualTestContext, name: &str) -> Bounds<Pixels> {
    let panel = cx.update(|_, cx| ws.read(cx).layout.focused_panel().raw());
    let name: &'static str = Box::leak(name.replace("{p}", &panel.to_string()).into_boxed_str());
    cx.debug_bounds(name).unwrap_or_else(|| panic!("{name}"))
}

/// Drags from one point to another, and says whether a line marks where the
/// drop lands before it is let go.
fn drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) -> bool {
    let none = Modifiers::default();
    cx.simulate_mouse_move(from, None, none);
    cx.simulate_mouse_down(from, MouseButton::Left, none);
    cx.simulate_mouse_move(from + (to - from) * 0.5, MouseButton::Left, none);
    cx.simulate_mouse_move(to, MouseButton::Left, none);
    cx.run_until_parked();
    // The frame that has the drag's rail comes before the one with the line.
    cx.simulate_mouse_move(to, MouseButton::Left, none);
    cx.run_until_parked();
    let marked = cx.debug_bounds("rail-drop").is_some();
    cx.simulate_mouse_up(to, MouseButton::Left, none);
    cx.run_until_parked();
    marked
}

/// A point over the tile of space `key`, `down` of its height from its top.
fn on_space(
    ws: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    key: u64,
    down: f32,
) -> Point<Pixels> {
    let tile = part(ws, cx, &format!("navtab-{{p}}-{key}-tile"));
    gpui::point(tile.center().x, tile.top() + tile.size.height * down)
}

/// A space dropped on another's lower half stands after it at once, and the
/// account is asked to keep that. What the account still reports from before
/// does not take it back, and its last report stands.
#[gpui::test]
fn a_space_is_dragged_along_the_rail(cx: &mut TestAppContext) {
    let (ws, account, cx) = window(cx, 1);
    let (from, to) = (on_space(&ws, cx, 10, 0.5), on_space(&ws, cx, 20, 0.8));
    assert!(drag(cx, from, to), "a line marks the place");
    assert_eq!(spaces(&ws, cx), ["Elm", "Ash", "Oak"]);
    let first = account.next();
    assert_eq!(first.what(), (10, Ok(1)));
    assert_eq!(cx.debug_bounds("rail-drop"), None);

    let (from, to) = (on_space(&ws, cx, 30, 0.5), on_space(&ws, cx, 20, 0.2));
    assert!(drag(cx, from, to));
    let second = account.next();
    assert_eq!(second.what(), (30, Ok(0)));
    report(&ws, cx, &[20, 10, 30]);
    first.done();
    assert_eq!(spaces(&ws, cx), ["Oak", "Elm", "Ash"]);
    report(&ws, cx, &[30, 20, 10]);
    second.done();
    assert_eq!(spaces(&ws, cx), ["Oak", "Elm", "Ash"]);
    assert_eq!(status(&ws, cx), "");
}

/// A drop that would change nothing has no line and asks for nothing, like
/// one outside the rail; and one that failed goes back and says why.
#[gpui::test]
fn a_drop_that_goes_nowhere_changes_nothing(cx: &mut TestAppContext) {
    let (ws, account, cx) = window(cx, 1);
    let from = on_space(&ws, cx, 10, 0.5);
    let to = on_space(&ws, cx, 20, 0.2);
    assert!(!drag(cx, from, to), "it stands there already");
    let away = to + gpui::point(gpui::px(300.), gpui::px(0.));
    assert!(!drag(cx, from, away));
    let account_chip = part(&ws, cx, "rail-{p}-1-avatar").center();
    assert!(!drag(cx, from, account_chip), "no space among the accounts");
    assert!(account.quiet());
    assert_eq!(spaces(&ws, cx), ["Ash", "Elm", "Oak"]);

    let to = on_space(&ws, cx, 30, 0.8);
    assert!(drag(cx, from, to));
    assert_eq!(spaces(&ws, cx), ["Elm", "Oak", "Ash"]);
    drop(account.next());
    assert_eq!(spaces(&ws, cx), ["Ash", "Elm", "Oak"]);
    assert!(status(&ws, cx).contains("not saved"), "{}", status(&ws, cx));
}

/// A space's key names another space in another account: a drag that began
/// before the account was changed lands nowhere, and the menu of a space of
/// an account that is not browsed moves nothing.
#[gpui::test]
fn a_space_is_not_moved_in_another_account(cx: &mut TestAppContext) {
    let (ws, account, cx) = window(cx, 2);
    let tabs = |spaces: &[(u64, &str)]| {
        let values = spaces.iter().map(|(key, name)| space_tab(*key, name));
        AccountEvent::Spaces(vec![VectorDiff::Reset {
            values: values.collect(),
        }])
    };
    let other = tabs(&[(10, "Fir"), (20, "Yew"), (30, "Box")]);
    ws.update(cx, |ws, cx| ws.account_event(1, other, cx));
    let (from, to) = (on_space(&ws, cx, 10, 0.5), on_space(&ws, cx, 30, 0.8));
    let none = Modifiers::default();
    cx.simulate_mouse_down(from, MouseButton::Left, none);
    for _ in 0..2 {
        cx.simulate_mouse_move(to, MouseButton::Left, none);
        cx.run_until_parked();
    }
    assert!(cx.debug_bounds("rail-drop").is_some());
    ws.update(cx, |ws, cx| ws.browse_account(1, cx));
    cx.run_until_parked();
    cx.simulate_mouse_move(to, MouseButton::Left, none);
    cx.run_until_parked();
    cx.simulate_mouse_up(to, MouseButton::Left, none);
    cx.run_until_parked();
    assert_eq!(spaces(&ws, cx), ["Fir", "Yew", "Box"]);

    let of = |cx: &mut VisualTestContext, account: usize| {
        let tab = "20".to_owned();
        cx.dispatch_action(Open {
            on: Some(Subject::Space { account, tab }),
            at: None,
        });
        let offered = entries(&ws, cx);
        cx.simulate_keystrokes("escape");
        ["back", "on", "unpin"].map(|id| offered.contains(&id))
    };
    assert_eq!(of(cx, 2), [true; 3]);
    assert_eq!(of(cx, 1), [false; 3]);
    assert!(account.quiet());
}

/// The keys move the space shown one place and stop at the ends, and the
/// entries of its menu do the same.
#[gpui::test]
fn a_space_moves_by_keys_and_menu(cx: &mut TestAppContext) {
    let (ws, account, cx) = window(cx, 1);
    cx.simulate_keystrokes("}");
    assert!(account.quiet());
    assert!(status(&ws, cx).contains("show the space"));

    ws.update(cx, |ws, cx| ws.browse_tab(Tab::Space(RoomKey(10)), cx));
    cx.simulate_keystrokes("{");
    assert!(account.quiet(), "the first goes no further up");
    cx.simulate_keystrokes("} alt-down");
    assert_eq!(spaces(&ws, cx), ["Elm", "Oak", "Ash"]);
    assert_eq!(account.next().what(), (10, Ok(1)));
    assert_eq!(account.next().what(), (10, Ok(2)));
    cx.simulate_keystrokes("}");
    assert!(account.quiet(), "nor the last down");
    report(&ws, cx, &[20, 30, 10]);

    // Moving a space from its menu does not show it.
    choose(cx, &ws, |ws| ws.space_menu(30), "back");
    let asked = account.next();
    assert_eq!(asked.what(), (30, Ok(0)));
    asked.done();
    cx.run_until_parked();
    assert_eq!(
        ws.read_with(cx, |ws, _| ws.nav.tab),
        Tab::Space(RoomKey(10))
    );

    cx.dispatch_action(nav::MoveSpace {
        space: 30,
        place: 4,
    });
    assert!(status(&ws, cx).contains("no such place"));
    assert!(account.quiet());
}

impl Workspace {
    fn space_menu(&self, key: u64) -> Subject {
        Subject::Space {
            account: self.nav.account + 1,
            tab: key.to_string(),
        }
    }
}

/// Opens the menu of a subject and chooses the entry called `id`.
fn choose(
    cx: &mut VisualTestContext,
    ws: &Entity<Workspace>,
    subject: impl Fn(&Workspace) -> Subject,
    id: &str,
) {
    let subject = ws.read_with(cx, |ws, _| subject(ws));
    cx.dispatch_action(Open {
        on: Some(subject),
        at: None,
    });
    cx.run_until_parked();
    pick(cx, id);
}

/// A top-level space taken off the rail becomes a folded entry of the tab of
/// rooms outside spaces, whose mark counts its rooms, and is pinned again
/// from there.
#[gpui::test]
fn a_space_leaves_the_rail_and_comes_back(cx: &mut TestAppContext) {
    let (ws, account, cx) = window(cx, 1);
    ws.update(cx, |ws, cx| {
        let model = ws.accounts.first_mut().expect("one account");
        let mut inside = entry(2, "hall", false);
        inside.highlights = 1;
        inside.notifications = 1;
        inside.messages = 1;
        model.rooms = [
            entry(1, "general", false),
            entry(20, "Elm", true),
            inside,
            entry(3, "yard", false),
        ]
        .into_iter()
        .collect();
        model.space_children = vec![SpaceChildren {
            space: 20,
            children: vec![2],
        }];
        model.tab_rooms = [entry(1, "general", false), entry(3, "yard", false)]
            .into_iter()
            .collect();
        model.tab_rooms_for = Some(Tab::Outside);
        cx.notify();
    });
    assert_eq!(tree(&ws, cx).0, ["general", "yard"]);
    let outside_marks = |cx: &mut VisualTestContext| {
        ws.read_with(cx, |ws, _| {
            ws.pinned_mark(0, &ws.marked_rooms(0), Tab::Outside).unread
        })
    };
    assert!(!outside_marks(cx));

    choose(cx, &ws, |ws| ws.space_menu(20), "unpin");
    let asked = account.next();
    assert_eq!(asked.what(), (20, Err(false)));
    report(&ws, cx, &[10, 30]);
    asked.done();
    cx.run_until_parked();
    assert_eq!(spaces(&ws, cx), ["Ash", "Oak"]);
    assert!(status(&ws, cx).contains("outside spaces"));
    let mut rows = tree(&ws, cx).0;
    rows.sort_unstable();
    assert_eq!(rows, ["> Elm", "general", "yard"]);
    assert!(outside_marks(cx), "the rooms in it count");

    let rows = tree(&ws, cx).0;
    let [room, space] = ["yard", "> Elm"].map(|name| rows.iter().position(|r| r == name));
    ws.update(cx, |ws, cx| ws.select_nav_row(room.expect("its row"), cx));
    cx.dispatch_action(nav::PinSpace::default());
    assert!(status(&ws, cx).contains("select a space"));
    assert!(account.quiet(), "a room is no space");
    ws.update(cx, |ws, cx| ws.select_nav_row(space.expect("its row"), cx));
    cx.dispatch_action(nav::PinSpace::default());
    cx.run_until_parked();
    let asked = account.next();
    assert_eq!(asked.what(), (20, Err(true)));
    asked.done();
    cx.run_until_parked();
    cx.dispatch_action(nav::PinSpace { space: Some(10) });
    assert!(status(&ws, cx).contains("already"));
    assert!(account.quiet());
}

/// An account dropped on another's right half stands after it. The keys, the
/// digits and the palette count the rail, and each account keeps its number.
#[gpui::test]
fn an_account_is_moved_along_the_rail(cx: &mut TestAppContext) {
    let (ws, _, cx) = window(cx, 3);
    let side = |ws: &Entity<Workspace>, cx: &mut VisualTestContext, n: usize, across: f32| {
        let chip = part(ws, cx, &format!("rail-{{p}}-{n}"));
        gpui::point(chip.left() + chip.size.width * across, chip.center().y)
    };
    let (from, to) = (side(&ws, cx, 1, 0.5), side(&ws, cx, 2, 0.8));
    assert!(drag(cx, from, to));
    assert_eq!(snap(&ws, cx).1, [2, 1, 3]);
    let drawn = [2, 1, 3].map(|n| side(&ws, cx, n, 0.5).x);
    assert!(drawn.is_sorted(), "{drawn:?}");
    assert_eq!(ws.read_with(cx, |ws, _| ws.nav.account), 0);

    cx.simulate_keystrokes("1");
    assert_eq!(ws.read_with(cx, |ws, _| ws.nav.account), 1);
    cx.simulate_keystrokes("a");
    assert_eq!(ws.read_with(cx, |ws, _| ws.nav.account), 0);
    cx.simulate_keystrokes("> >");
    assert_eq!(snap(&ws, cx).1, [2, 3, 1]);
    cx.simulate_keystrokes("<");
    assert_eq!(snap(&ws, cx).1, [2, 1, 3]);
    choose(cx, &ws, |_| Subject::Account { account: 3 }, "back");
    assert_eq!(snap(&ws, cx).1, [2, 3, 1]);
    cx.dispatch_action(nav::MoveAccount {
        account: 9,
        place: 1,
    });
    assert!(status(&ws, cx).contains("no such account"));
}

/// The account rail goes to the bottom of the navigator and back, as the
/// profile's file then says, and the mark of the chosen account stays on the
/// side of the rooms.
#[gpui::test]
fn the_account_rail_goes_to_the_bottom(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("kyubi-rails-{}", AcctId::new_random()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let (ws, _, cx) = window(cx, 2);
    cx.update(|_, cx| {
        let mut store = settings(&dir);
        for model in &ws.read(cx).accounts {
            store.set_account(
                &model.acct.to_string(),
                kyubi_settings::store::AccountInfo {
                    profile: model.profile.clone(),
                    network: model.policy,
                },
            );
        }
        cx.set_global(SettingsGlobal(store));
    });
    let places = |cx: &mut VisualTestContext| {
        let strip = part(&ws, cx, "rail-{p}-strip");
        let tile = part(&ws, cx, "navtab-{p}-10-tile");
        let mark = part(&ws, cx, "rail-{p}-1-indicator");
        let avatar = part(&ws, cx, "rail-{p}-1-avatar");
        (strip.top() > tile.bottom(), mark.top() < avatar.top())
    };
    assert_eq!(places(cx), (false, false));
    cx.dispatch_action(nav::ToggleAccountRail);
    cx.run_until_parked();
    assert_eq!(status(&ws, cx), "");
    assert_eq!(places(cx), (true, true));
    let written = std::fs::read_dir(dir.join("profiles/default")).map(Iterator::count);
    assert!(
        written.is_ok_and(|n| n > 0),
        "the profile's file is written"
    );
    choose(cx, &ws, |_| Subject::Account { account: 1 }, "rail");
    assert_eq!(places(cx), (false, false));
    let _left_behind = std::fs::remove_dir_all(&dir);
}
