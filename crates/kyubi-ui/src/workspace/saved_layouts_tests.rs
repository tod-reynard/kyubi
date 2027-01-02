// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the layouts a profile keeps (D480;
//! [ui-and-keyboard.md, Layout presets and saved layouts](../../../../docs/ui-and-keyboard.md#layout-presets-and-saved-layouts)):
//! saving, opening, renaming, replacing and deleting them by keys alone and
//! by the mouse alone, going back to the previous one, what is kept of an
//! account that leaves the profile, and what a file that this build cannot
//! read in full keeps. What a name may be is `saved_layout_name_tests`'.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};
use kyubi_core::layout::{Axis, OpenKind, PanelId, Region, Side};
use kyubi_core::room_sidebar::SidebarList;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::manager::WindowsRead;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::saved::{Found, Names, SavedCommand, SavedId};
use kyubi_matrix::storage::AcctId;
use serde_json::{Value, json};

use super::context_menu::actions::Subject;
use super::layout_list::{Asking, Kept};
use super::session_file::{self, LayoutFile, SavedLayouts, Windows};
use super::session_plan::Saving;
use super::view_tests::vim_workspace_of;
use super::{PanelKind, Workspace};
use crate::actions;
use crate::views::ViewKind;

/// A fake actor that names room `n` `!n:hs.test` and finds it by that name,
/// but for the rooms it has left.
pub(super) struct Rooms {
    acct: AcctId,
    left: Mutex<HashSet<u64>>,
    /// Whether it keeps a question for the names of rooms, to be answered
    /// with [`Rooms::name`].
    pub(super) slow: AtomicBool,
    /// Whether it keeps a question for the rooms of names, to be answered
    /// with [`Rooms::answer_find`].
    pub(super) seeks: AtomicBool,
    /// What it was asked and has not answered.
    held: Mutex<Vec<Command>>,
}

impl Rooms {
    pub(super) fn new(acct: AcctId) -> Arc<Self> {
        Arc::new(Self {
            acct,
            left: Mutex::default(),
            slow: AtomicBool::new(false),
            seeks: AtomicBool::new(false),
            held: Mutex::default(),
        })
    }

    /// Takes the first command that is `which` out of those not answered.
    pub(super) fn take(&self, which: impl Fn(&Command) -> bool) -> Option<Command> {
        let mut held = self.held.lock().expect("not poisoned");
        let at = held.iter().position(which)?;
        Some(held.remove(at))
    }

    fn hold(&self, command: Command) {
        self.held.lock().expect("not poisoned").push(command);
    }

    /// Answers a question for the names of rooms that it kept.
    pub(super) fn name(&self) -> bool {
        self.slow.store(false, Ordering::Relaxed);
        let name = |c: &Command| matches!(c, Command::Saved(SavedCommand::Name { .. }));
        self.take(name).is_some_and(|ask| self.command(ask).is_ok())
    }

    /// Answers a question for the rooms of names that it kept.
    pub(super) fn answer_find(&self) -> bool {
        self.seeks.store(false, Ordering::Relaxed);
        let find = |c: &Command| matches!(c, Command::Saved(SavedCommand::Find { .. }));
        self.take(find).is_some_and(|ask| self.command(ask).is_ok())
    }

    fn find(&self, id: &SavedId) -> Option<RoomKey> {
        let number = id.as_str().strip_prefix('!')?.strip_suffix(":hs.test")?;
        let number = number.parse().ok()?;
        let left = self.left.lock().expect("not poisoned").contains(&number);
        (!left).then_some(RoomKey(number))
    }
}

impl AccountHandle for Rooms {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        match command {
            Command::Saved(SavedCommand::Name { .. }) if self.slow.load(Ordering::Relaxed) => {
                self.hold(command);
            }
            Command::Saved(SavedCommand::Find { .. }) if self.seeks.load(Ordering::Relaxed) => {
                self.hold(command);
            }
            Command::Saved(SavedCommand::Find {
                rooms,
                threads,
                people,
                done,
            }) => {
                let rooms = rooms.iter().map(|id| self.find(id)).collect();
                let threads = threads.iter().map(|_| None).collect();
                let people = people.iter().map(|_| None).collect();
                let _sent = done.send(Found {
                    rooms,
                    threads,
                    people,
                });
            }
            Command::Saved(SavedCommand::Name {
                rooms,
                threads,
                people,
                done,
            }) => {
                let name = |room: &RoomKey| Some(SavedId::new(format!("!{}:hs.test", room.0)));
                let rooms = rooms.iter().map(name).collect();
                let threads = threads.iter().map(|_| None).collect();
                let people = people.iter().map(|_| None).collect();
                let _sent = done.send(Names {
                    rooms,
                    threads,
                    people,
                });
            }
            other => self.hold(other),
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A workspace of the accounts `handles`, whose saves are on.
pub(super) fn started(
    cx: &mut TestAppContext,
    handles: Vec<Arc<Rooms>>,
) -> (Entity<Workspace>, &mut VisualTestContext) {
    let handles = handles.into_iter().map(|h| h as Arc<dyn AccountHandle>);
    let (workspace, cx) = vim_workspace_of(cx, handles.collect());
    workspace.update(cx, |ws, _| ws.session.saving = Saving::On);
    (workspace, cx)
}

/// One account's workspace.
pub(super) fn alone(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    started(cx, vec![Rooms::new(AcctId::new_random())])
}

pub(super) fn open(
    workspace: &Entity<Workspace>,
    account: usize,
    room: u64,
    cx: &mut VisualTestContext,
) {
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(account, RoomKey(room), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
}

/// Opens a room to the right of what is focused.
pub(super) fn beside(
    workspace: &Entity<Workspace>,
    account: usize,
    room: u64,
    cx: &mut VisualTestContext,
) {
    workspace.update_in(cx, |ws, window, cx| {
        let right = OpenKind::Beside(Axis::Horizontal, Side::After);
        ws.open_room(account, RoomKey(room), right, window, cx);
    });
    cx.run_until_parked();
}

/// What the centre shows, group by group in reading order.
pub(super) fn centre(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Vec<Vec<PanelKind>> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let groups = ws.layout.reading_order(Region::Centre).into_iter();
        groups
            .map(|group| {
                let panels = ws.layout.panels().into_iter();
                panels
                    .filter(|p| ws.layout.group_of(*p) == Some(group))
                    .map(|p| ws.panel_kind(p))
                    .collect()
            })
            .collect()
    })
}

pub(super) fn names(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|_, cx| workspace.read(cx).session.layouts.names())
}

/// What the list asks for; none while it is closed.
pub(super) fn asking(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<Asking> {
    cx.update(|_, cx| {
        let list = workspace.read(cx).layout_list.clone()?;
        Some(list.read(cx).asking().clone())
    })
}

pub(super) fn listed(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|_, cx| {
        let list = workspace.read(cx).layout_list.clone();
        list.expect("the list is open").read(cx).shown()
    })
}

pub(super) fn refusal(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| {
        let list = workspace.read(cx).layout_list.clone()?;
        list.read(cx).refusal().map(str::to_owned)
    })
}

pub(super) fn keys(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

pub(super) fn types(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
    cx.run_until_parked();
}

/// Presses the middle of what was drawn with the debug selector `id`.
pub(super) fn click(cx: &mut VisualTestContext, id: &'static str) {
    let at = cx
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("{id} is drawn"));
    cx.simulate_mouse_move(at.center(), None::<MouseButton>, Modifiers::default());
    cx.simulate_click(at.center(), Modifiers::default());
    cx.run_until_parked();
}

pub(super) fn run(cx: &mut VisualTestContext, action: impl gpui::Action) {
    cx.dispatch_action(action);
    cx.run_until_parked();
}

pub(super) fn save(cx: &mut VisualTestContext, name: &str) {
    run(
        cx,
        actions::SaveLayout {
            name: Some(name.to_owned()),
            ..actions::SaveLayout::default()
        },
    );
}

pub(super) fn open_named(cx: &mut VisualTestContext, name: &str) {
    let name = Some(name.to_owned());
    run(cx, actions::OpenLayout { name, place: None });
}

pub(super) fn focused(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> PanelId {
    cx.update(|_, cx| workspace.read(cx).layout.focused_panel())
}

pub(super) fn draft(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    let panel = focused(workspace, cx).raw();
    cx.update(|_, cx| {
        let composer = workspace.read(cx).composers.get(&panel).cloned()?;
        Some(composer.read(cx).value().to_string())
    })
}

pub(super) fn write(workspace: &Entity<Workspace>, text: &str, cx: &mut VisualTestContext) {
    let panel = focused(workspace, cx).raw();
    workspace.update_in(cx, |ws, window, cx| {
        let composer = ws.composers.get(&panel).cloned().expect("a composer");
        composer.update(cx, |state, cx| state.set_value(text, window, cx));
    });
    cx.run_until_parked();
}

pub(super) const START: PanelKind = PanelKind::View(ViewKind::Start);

pub(super) fn kept(name: &str, place: usize) -> Kept {
    let name = name.to_owned();
    Kept { name, place }
}

pub(super) fn room(account: usize, room: u64) -> PanelKind {
    PanelKind::Timeline(account, RoomKey(room))
}

/// By keys alone: two rooms side by side are saved, left, and opened again as
/// they were, though another room is read by then; and the previous layout,
/// with the draft in it, is one more open away, as often as is wanted.
#[gpui::test]
fn a_layout_is_saved_and_opened_by_keys(cx: &mut TestAppContext) {
    let (workspace, cx) = alone(cx);
    open(&workspace, 0, 1, cx);
    beside(&workspace, 0, 2, cx);
    let two = vec![vec![room(0, 1)], vec![room(0, 2)]];
    assert_eq!(centre(&workspace, cx), two);

    keys(cx, "space w s");
    assert_eq!(asking(&workspace, cx), Some(Asking::Save));
    types(cx, "  Night   shift ");
    keys(cx, "enter");
    assert_eq!(names(&workspace, cx), ["Night shift"]);
    assert_eq!(asking(&workspace, cx), None, "the list closed");
    assert_eq!(centre(&workspace, cx), two, "saving moves nothing");

    keys(cx, "space w r");
    open(&workspace, 0, 3, cx);
    write(&workspace, "half a thought", cx);
    let one = centre(&workspace, cx);
    keys(cx, "space w o");
    assert_eq!(
        listed(&workspace, cx),
        ["Previous layout", "Night shift", "Classic", "Two chats"]
    );
    types(cx, "night");
    assert_eq!(
        listed(&workspace, cx).first().map(String::as_str),
        Some("Night shift")
    );
    keys(cx, "enter");
    assert_eq!(asking(&workspace, cx), None);
    assert_eq!(centre(&workspace, cx), two, "as it was saved");

    keys(cx, "space w o");
    keys(cx, "enter");
    assert_eq!(centre(&workspace, cx), one, "the previous layout");
    assert_eq!(draft(&workspace, cx).as_deref(), Some("half a thought"));
    open_named(cx, "previous");
    assert_eq!(centre(&workspace, cx), two, "and back again");
}

/// By the mouse alone: the entry of a tab's menu lists the layouts, and rows
/// and buttons save, rename, replace, delete and open them.
#[gpui::test]
fn a_layout_is_kept_by_the_mouse(cx: &mut TestAppContext) {
    let (workspace, cx) = alone(cx);
    open(&workspace, 0, 1, cx);
    let panel = focused(&workspace, cx).raw();
    let entries = workspace.update_in(cx, |ws, window, cx| {
        ws.menu_entries(&Subject::Panel { panel }, window, cx)
    });
    assert!(entries.contains(&"save_layout") && entries.contains(&"layouts"));
    run(cx, actions::OpenLayout::default());

    click(cx, "layouts-save");
    assert_eq!(asking(&workspace, cx), Some(Asking::Save));
    types(cx, "reading");
    click(cx, "layouts-yes");
    assert_eq!(names(&workspace, cx), ["reading"]);

    run(cx, actions::OpenLayout::default());
    click(cx, "kyubi.layouts.rename.0");
    assert_eq!(
        asking(&workspace, cx),
        Some(Asking::Rename(kept("reading", 0)))
    );
    types(cx, " room");
    click(cx, "layouts-yes");
    assert_eq!(names(&workspace, cx), ["reading room"]);
    assert_eq!(
        asking(&workspace, cx),
        Some(Asking::Which),
        "back to the list"
    );

    click(cx, "layouts-preset.1");
    assert_eq!(centre(&workspace, cx), [vec![room(0, 1)], vec![START]]);
    run(cx, actions::OpenLayout::default());
    click(cx, "kyubi.layouts.replace.0");
    click(cx, "layouts-yes");
    run(cx, actions::ResetLayout);
    run(cx, actions::OpenLayout::default());
    click(cx, "layouts-saved.0");
    assert_eq!(
        centre(&workspace, cx),
        [vec![room(0, 1)], vec![START]],
        "replaced"
    );

    run(cx, actions::OpenLayout::default());
    click(cx, "kyubi.layouts.delete.0");
    assert_eq!(names(&workspace, cx), ["reading room"], "it asks first");
    click(cx, "layouts-cancel");
    assert_eq!(asking(&workspace, cx), Some(Asking::Which));
    click(cx, "kyubi.layouts.delete.0");
    click(cx, "layouts-yes");
    assert_eq!(names(&workspace, cx), Vec::<String>::new());
    assert_eq!(
        centre(&workspace, cx),
        [vec![room(0, 1)], vec![START]],
        "nothing moved"
    );
}

/// The list's own keys rename, save over and delete the selected layout, and
/// say why not on one that comes with kyubi.
#[gpui::test]
fn the_lists_keys_act_on_the_selected_layout(cx: &mut TestAppContext) {
    let (workspace, cx) = alone(cx);
    open(&workspace, 0, 1, cx);
    save(cx, "one");
    keys(cx, "space w o");
    keys(cx, "f2");
    types(cx, " more");
    keys(cx, "enter");
    assert_eq!(names(&workspace, cx), ["one more"]);
    keys(cx, "secondary-enter");
    assert!(matches!(
        asking(&workspace, cx),
        Some(Asking::Replace { rooms: true, .. })
    ));
    keys(cx, "escape");
    keys(cx, "ctrl-d");
    assert_eq!(
        asking(&workspace, cx),
        Some(Asking::Delete(kept("one more", 0)))
    );
    keys(cx, "enter");
    assert_eq!(names(&workspace, cx), Vec::<String>::new());
    assert_eq!(asking(&workspace, cx), Some(Asking::Which));
    for key in ["f2", "secondary-enter", "ctrl-d"] {
        keys(cx, key);
        assert_eq!(asking(&workspace, cx), Some(Asking::Which), "{key}");
        assert!(refusal(&workspace, cx).is_some(), "{key}");
    }
    keys(cx, "secondary-s");
    assert_eq!(asking(&workspace, cx), Some(Asking::Save));
    keys(cx, "escape");
    keys(cx, "escape");
    assert_eq!(asking(&workspace, cx), None);
    keys(cx, "space w o");
    assert!(
        asking(&workspace, cx).is_some(),
        "the panel had the keys back"
    );
}

/// The arrangement alone keeps no room, and opens with the room being read,
/// as a preset does.
#[gpui::test]
fn an_arrangement_keeps_no_room(cx: &mut TestAppContext) {
    let (workspace, cx) = alone(cx);
    open(&workspace, 0, 1, cx);
    beside(&workspace, 0, 2, cx);
    keys(cx, "space w s");
    types(cx, "halves");
    let keeps = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let list = workspace.read(cx).layout_list.clone();
            list.expect("open").read(cx).keeps_rooms()
        })
    };
    assert!(keeps(cx));
    keys(cx, "secondary-r");
    assert!(!keeps(cx));
    keys(cx, "enter");
    let kept = cx.update(|_, cx| workspace.read(cx).session.layouts.clone());
    let text = serde_json::to_string(&kept).expect("written");
    assert!(
        !text.contains("hs.test") && !text.contains("acct-"),
        "{text}"
    );
    assert!(!kept.layout(0).expect("read").rooms);

    keys(cx, "space w r");
    open(&workspace, 0, 3, cx);
    write(&workspace, "still here", cx);
    open_named(cx, "HALVES");
    let shown = centre(&workspace, cx);
    assert_eq!(shown.len(), 2);
    assert_eq!(
        shown.concat().iter().filter(|k| **k == room(0, 3)).count(),
        1
    );
    assert_eq!(draft(&workspace, cx).as_deref(), Some("still here"));
}

/// A name that is taken asks before it replaces the layout: `escape` goes
/// back to the name as it was typed, and `enter` replaces.
#[gpui::test]
fn a_taken_name_asks_before_it_replaces(cx: &mut TestAppContext) {
    let (workspace, cx) = alone(cx);
    open(&workspace, 0, 1, cx);
    save(cx, "Work");
    beside(&workspace, 0, 2, cx);
    let first = cx.update(|_, cx| workspace.read(cx).session.layouts.clone());

    keys(cx, "space w s");
    types(cx, "work");
    keys(cx, "enter");
    let name = "work".to_owned();
    assert_eq!(
        asking(&workspace, cx),
        Some(Asking::Replace {
            kept: Kept { name, place: 0 },
            rooms: true
        })
    );
    keys(cx, "escape");
    assert_eq!(asking(&workspace, cx), Some(Asking::Save));
    let now = cx.update(|_, cx| workspace.read(cx).session.layouts.clone());
    assert_eq!(now, first, "nothing was replaced");
    keys(cx, "enter enter");
    assert_eq!(
        names(&workspace, cx),
        ["work"],
        "one layout, by its new name"
    );
    let file = cx.update(|_, cx| workspace.read(cx).session.layouts.layout(0));
    let rooms = file
        .expect("read")
        .panels()
        .iter()
        .filter(|p| p.room.is_some())
        .count();
    assert_eq!(rooms, 2);
}

/// What cannot be done says why, in the list, and changes nothing.
#[gpui::test]
fn a_refusal_says_why_and_changes_nothing(cx: &mut TestAppContext) {
    let (workspace, cx) = alone(cx);
    open(&workspace, 0, 1, cx);
    let before = centre(&workspace, cx);
    for name in ["", "   ", "Previous", "two  CHATS", &"x".repeat(41)] {
        run(cx, actions::SaveLayout::default());
        save(cx, name);
        assert_eq!(asking(&workspace, cx), Some(Asking::Save), "{name:?}");
        assert!(refusal(&workspace, cx).is_some(), "{name:?}");
        keys(cx, "escape");
    }
    assert_eq!(names(&workspace, cx), Vec::<String>::new());
    save(cx, "a");
    save(cx, "b");
    let to = |to: &str| actions::RenameLayout {
        name: "a".to_owned(),
        to: Some(to.to_owned()),
        place: None,
    };
    for name in ["B", "classic", ""] {
        run(cx, to(name));
        assert_eq!(names(&workspace, cx), ["a", "b"], "{name:?}");
    }
    run(cx, to("A"));
    assert_eq!(
        names(&workspace, cx),
        ["A", "b"],
        "its own name, in another case"
    );
    for name in ["classic", "previous", "c"] {
        run(
            cx,
            actions::DeleteLayout {
                name: name.to_owned(),
                place: None,
            },
        );
    }
    assert_eq!(names(&workspace, cx), ["A", "b"]);
    for name in ["previous", "c"] {
        open_named(cx, name);
        assert!(
            cx.update(|_, cx| workspace.read(cx).status.is_some()),
            "{name}"
        );
    }
    assert_eq!(centre(&workspace, cx), before);
    // Nothing is kept while the file could not be read, since nothing is
    // written.
    workspace.update(cx, |ws, _| ws.session.saving = Saving::Off);
    save(cx, "c");
    assert_eq!(names(&workspace, cx), ["A", "b"]);
}

/// A room the account has left by then drops out of the layout that opens,
/// and the rest of it stays.
#[gpui::test]
fn a_room_that_was_left_drops_out(cx: &mut TestAppContext) {
    let rooms = Rooms::new(AcctId::new_random());
    let (workspace, cx) = started(cx, vec![Arc::clone(&rooms)]);
    open(&workspace, 0, 1, cx);
    beside(&workspace, 0, 2, cx);
    save(cx, "both");
    rooms.left.lock().expect("not poisoned").insert(1);
    run(cx, actions::ResetLayout);
    open_named(cx, "both");
    assert_eq!(centre(&workspace, cx).concat(), [room(0, 2)]);
}

/// The list at a timeline's side comes back with the previous layout and
/// with a saved one.
#[gpui::test]
fn the_list_at_a_timelines_side_comes_back(cx: &mut TestAppContext) {
    let (workspace, cx) = alone(cx);
    let shown = |cx: &mut VisualTestContext| {
        let panel = focused(&workspace, cx).raw();
        cx.update(|_, cx| workspace.read(cx).sidebar_to_save(panel))
    };
    for (list, name) in [
        (SidebarList::Members, "with members"),
        (SidebarList::Threads, "with threads"),
    ] {
        open(&workspace, 0, 1, cx);
        let panel = focused(&workspace, cx).raw();
        workspace.update(cx, |ws, cx| {
            ws.show_sidebar(panel, list, 0, RoomKey(1), cx);
        });
        save(cx, name);
        run(cx, actions::ResetLayout);
        assert_eq!(shown(cx), None);
        open_named(cx, "previous");
        assert_eq!(shown(cx), Some(list), "previous");
        run(cx, actions::ResetLayout);
        open_named(cx, name);
        assert_eq!(shown(cx), Some(list), "saved");
        run(cx, actions::ResetLayout);
    }
}

/// An account that leaves the profile takes its panels out of every kept
/// layout and of the previous one; the other account's stay, and so does a
/// layout that holds none of its panels.
#[gpui::test]
fn an_account_that_leaves_takes_its_panels_along(cx: &mut TestAppContext) {
    let (a, b) = (AcctId::new_random(), AcctId::new_random());
    let (workspace, cx) = started(cx, vec![Rooms::new(a), Rooms::new(b)]);
    open(&workspace, 1, 5, cx);
    save(cx, "other");
    let other = cx.update(|_, cx| workspace.read(cx).session.layouts.layout(0));
    beside(&workspace, 0, 1, cx);
    save(cx, "both");
    run(cx, actions::ResetLayout);
    workspace.update_in(cx, |ws, window, cx| {
        assert!(ws.part_with(0, window, cx).is_some());
    });
    cx.run_until_parked();
    let layouts = cx.update(|_, cx| workspace.read(cx).session.layouts.clone());
    assert_eq!(
        layouts.names().len(),
        2,
        "it may come back until it has moved"
    );
    let still = serde_json::to_string(&layouts).expect("written");
    assert!(still.contains(&a.to_string()));
    workspace.update(cx, |ws, cx| ws.drop_layout_account(&a.to_string(), cx));
    let layouts = cx.update(|_, cx| workspace.read(cx).session.layouts.clone());
    let text = serde_json::to_string(&layouts).expect("written");
    assert!(!text.contains(&a.to_string()) && !text.contains("!1:hs.test"));
    assert_eq!(layouts.names(), ["other", "both"]);
    assert_eq!(layouts.layout(0), other, "untouched");
    let both = layouts.layout(1).expect("read");
    let kept: Vec<_> = both
        .panels()
        .iter()
        .filter_map(|p| p.account.clone())
        .collect();
    assert_eq!(kept, [b.to_string()]);

    open_named(cx, "previous");
    assert_eq!(centre(&workspace, cx).concat(), [room(1, 5)]);
    run(cx, actions::ResetLayout);
    open_named(cx, "both");
    assert_eq!(centre(&workspace, cx).concat(), [room(1, 5)]);
}

/// A layout that opens shows no panel of an account that lives in another
/// profile, whatever the file says.
#[gpui::test]
fn another_profiles_account_stays_out(cx: &mut TestAppContext) {
    let accounts = [AcctId::new_random(), AcctId::new_random()];
    let (workspace, cx) = started(cx, accounts.map(Rooms::new).to_vec());
    open(&workspace, 1, 5, cx);
    beside(&workspace, 0, 1, cx);
    save(cx, "both");
    run(cx, actions::ResetLayout);
    workspace.update(cx, |ws, _| ws.accounts[1].profile = "work".to_owned());
    open_named(cx, "both");
    assert_eq!(centre(&workspace, cx).concat(), [room(0, 1)]);
}

/// The file of `workspace` as a save writes it.
pub(super) fn written(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Value {
    let bytes = cx.update(|_, cx| workspace.read(cx).session_bytes());
    serde_json::from_slice(&bytes.expect("a save")).expect("JSON")
}

/// A layout goes through the file: a later start lists it and opens it.
#[gpui::test]
fn a_layout_outlives_the_run(cx: &mut TestAppContext) {
    let acct = AcctId::new_random();
    let file = {
        let (workspace, cx) = started(cx, vec![Rooms::new(acct)]);
        open(&workspace, 0, 1, cx);
        save(cx, "kept");
        run(cx, actions::ResetLayout);
        written(&workspace, cx)
    };
    assert_eq!(file["windows"][0]["layouts"][0]["name"], "kept");
    let (workspace, cx) = started(cx, vec![Rooms::new(acct)]);
    let bytes = serde_json::to_vec(&file).expect("written");
    workspace.update_in(cx, |ws, window, cx| {
        ws.session.saving = Saving::Waiting;
        let read = Some(WindowsRead::Read(bytes.into()));
        assert!(ws.layout_read(read, window, cx).is_some());
    });
    assert_eq!(names(&workspace, cx), ["kept"]);
    open_named(cx, "kept");
    assert_eq!(centre(&workspace, cx).concat(), [room(0, 1)]);
    assert_eq!(
        written(&workspace, cx)["windows"][0]["layouts"],
        file["windows"][0]["layouts"]
    );
}

/// The layouts of a file this build cannot read in full: one of a later
/// form is listed, refused when opened and written back as it was read; an
/// entry whose window is not of the form still gives its layouts; and a
/// profile sees its own alone.
#[gpui::test]
fn what_cannot_be_read_is_kept(cx: &mut TestAppContext) {
    let later = json!({ "name": "later", "rooms": true, "spiral": [1, 2] });
    let nameless = json!({ "spiral": 3 });
    let file = json!({ "version": 1, "windows": [
        { "profile": "work", "layouts": [{ "name": "works" }] },
        { "regions": "a later form", "layouts": [nameless, later] },
    ]});
    let bytes = serde_json::to_vec(&file).expect("written");
    let windows = Windows::parse(&bytes);
    assert_eq!(windows.layouts(Some("work")).names(), ["works"]);
    assert_eq!(windows.layouts(Some("home")).names(), Vec::<String>::new());

    let (workspace, cx) = alone(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.session.saving = Saving::Waiting;
        assert!(
            ws.layout_read(Some(WindowsRead::Read(bytes.into())), window, cx)
                .is_none()
        );
        ws.session.saving = Saving::On;
    });
    assert_eq!(names(&workspace, cx), ["later"]);
    let before = centre(&workspace, cx);
    open_named(cx, "later");
    assert_eq!(centre(&workspace, cx), before);
    let now = written(&workspace, cx);
    assert_eq!(now["windows"][0], file["windows"][0], "the other profile's");
    assert_eq!(now["windows"][1]["layouts"], file["windows"][1]["layouts"]);

    // A new name is all that changes.
    let to = Some("sooner".to_owned());
    let name = "later".to_owned();
    run(
        cx,
        actions::RenameLayout {
            name,
            to,
            place: None,
        },
    );
    let now = written(&workspace, cx);
    assert_eq!(
        now["windows"][1]["layouts"][1],
        json!({ "name": "sooner", "rooms": true, "spiral": [1, 2] })
    );
}

/// A damaged layout is refused, and leaves nothing behind in the window.
#[gpui::test]
fn a_damaged_layout_is_refused(cx: &mut TestAppContext) {
    let (workspace, cx) = alone(cx);
    open(&workspace, 0, 1, cx);
    save(cx, "good");
    let before = centre(&workspace, cx);
    workspace.update(cx, |ws, _| {
        let mut file = ws.session.layouts.layout(0).expect("read");
        file.focus.1 = vec![9, 9];
        ws.session.layouts.replace(0, &file).expect("written");
    });
    open_named(cx, "good");
    assert_eq!(centre(&workspace, cx), before);
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        assert!(ws.status.is_some());
        assert!(ws.session.kept.is_empty());
        assert!(ws.session.previous.is_none());
    });
}

/// Taking an account out of layouts that cannot be loaded: nothing of the
/// layout stays but its name, and one without a name goes.
#[test]
fn an_account_goes_from_what_cannot_be_read() {
    let of = |account: &str| json!({ "deep": [{ "account": account, "room": "!r:hs.test" }] });
    let named = |name: &str, account: &str| json!({ "name": name, "later": of(account) });
    let all = json!([
        named("a", "gone"),
        of("gone"),
        named("b", "here"),
        of("here")
    ]);
    let mut layouts: SavedLayouts = serde_json::from_value(all).expect("read");
    let gone = |acct: &str| acct == "gone";
    let without = |file: LayoutFile| super::saved_layouts::without_accounts(file, &gone);
    assert!(layouts.drop_accounts(&gone, &without));
    let left = serde_json::to_value(&layouts).expect("written");
    assert_eq!(
        left,
        json!([{ "name": "a" }, named("b", "here"), of("here")])
    );
    assert!(
        !layouts.drop_accounts(&gone, &without),
        "nothing more to do"
    );
}

/// The list says how many rooms a layout holds, and of its views those that
/// are not in every window.
#[gpui::test]
fn the_list_says_what_a_layout_holds(cx: &mut TestAppContext) {
    let (workspace, cx) = alone(cx);
    save(cx, "bare");
    open(&workspace, 0, 1, cx);
    save(cx, "one");
    beside(&workspace, 0, 2, cx);
    run(cx, actions::SplitRight);
    save(cx, "more");
    let arrangement = actions::SaveLayout {
        name: Some("shape".to_owned()),
        rooms: Some(false),
        ..actions::SaveLayout::default()
    };
    run(cx, arrangement);
    let rows = cx.update(|_, cx| workspace.read(cx).layout_rows());
    let says: Vec<&str> = rows.iter().take(4).map(|row| row.says.as_str()).collect();
    assert_eq!(
        says,
        [
            "1 view",
            "1 room",
            "2 rooms, 1 view",
            "The arrangement only, 3 panels"
        ]
    );
}

/// Layouts that are no list do not cost the window its own layout.
#[test]
fn layouts_that_are_no_list_are_none() {
    let read: SavedLayouts = serde_json::from_value(json!({ "a": 1 })).expect("read");
    assert!(read.is_empty());
    assert_eq!(session_file::VERSION, 1, "a field more is the same form");
}

/// Neither the names nor the rooms of layouts are in what `Debug` prints.
#[test]
fn debug_shows_no_name() {
    let read: SavedLayouts =
        serde_json::from_value(json!([{ "name": "secret plan" }])).expect("read");
    assert_eq!(format!("{read:?}"), "SavedLayouts(1)");
}
