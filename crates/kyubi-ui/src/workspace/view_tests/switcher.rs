// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the quick switcher (`switcher.rs`, D370): `secondary-k`
//! from the composer finds a room of another account and leaves the
//! keyboard in that room's composer, `enter` alone goes back and forth,
//! `#` and `@` narrow the list, the modifiers choose where a room opens,
//! a space, a panel and a view are gone to, and nothing asks an account
//! anything until it is chosen, nor names a Matrix identifier.

use std::sync::{Arc, Mutex};

use gpui::{
    Entity, Focusable as _, KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext,
};
use kyubi_core::layout::{NodeView, OpenKind, Region};
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command, Tab};
use kyubi_matrix::account::avatars::Face;
use kyubi_matrix::account::rows::{Membership, RoomActivity, RoomEntry, RoomKey, SpaceTab};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::{Keymap, KeymapPreset};

use super::super::{PanelKind, SettingsOf, Workspace};
use super::MAC;
use crate::a11y::Pressables;
use crate::actions;
use crate::views::ViewKind;

/// The rooms and spaces asked for, each as its account's place and its key.
type Asked = Arc<Mutex<Vec<(usize, u64)>>>;

/// An actor that notes which timelines are opened, which spaces are browsed
/// and that messages are sent through it.
struct Noting {
    acct: AcctId,
    account: usize,
    asked: Asked,
}

impl AccountHandle for Noting {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let key = match command {
            Command::OpenTimeline { room, .. } => Some(room),
            Command::BrowseTab {
                tab: Tab::Space(space),
            } => Some(space),
            // A message sent, as a room that is none.
            Command::SendText { .. } => Some(RoomKey(0)),
            _ => None,
        };
        if let (Some(key), Ok(mut asked)) = (key, self.asked.lock()) {
            asked.push((self.account, key.0));
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

fn room(key: u64, name: &str, address: &str) -> RoomEntry {
    RoomEntry {
        membership: Membership::Joined,
        messages: 0,
        notifications: 0,
        room: RoomKey(key),
        name: name.to_owned(),
        direct: false,
        highlights: 0,
        everyone: 0,
        space: false,
        encrypted: true,
        topic: None,
        face: Face::default(),
        address: address.to_owned(),
        direct_with: Vec::new(),
        latest: None,
    }
}

/// Two accounts under `preset`. The first is in "general", "garden" and a
/// direct message with "bob", and in the space "work"; the second in a
/// "general" of its own, "kernel", which has something unread, and "ship",
/// which has a mention. The first's "general" is open and its composer has
/// the keys.
fn at_home(
    cx: &mut TestAppContext,
    preset: impl Into<Keymap>,
) -> (Entity<Workspace>, Asked, &mut VisualTestContext) {
    let asked = Asked::default();
    let handle = |account| -> Arc<dyn AccountHandle> {
        Arc::new(Noting {
            acct: AcctId::new_random(),
            account,
            asked: Arc::clone(&asked),
        })
    };
    let (workspace, cx) = super::workspace_in(cx, vec![handle(0), handle(1)], preset);
    workspace.update_in(cx, |ws, window, cx| {
        if let Some(model) = ws.accounts.get_mut(0) {
            let mut bob = room(2, "bob", "!bob:example.org");
            bob.direct = true;
            model.rooms.push_back(bob);
            model
                .rooms
                .push_back(room(3, "garden", "#plants:example.org"));
            let mut work = room(10, "work", "!work:example.org");
            work.space = true;
            model.rooms.push_back(work);
            model.strip.push_back(SpaceTab {
                space: RoomKey(10),
                name: "work".to_owned(),
                face: Face::default(),
            });
        }
        if let Some(model) = ws.accounts.get_mut(1) {
            let mut kernel = room(4, "kernel", "#kernel:example.org");
            kernel.messages = 2;
            kernel.notifications = 2;
            model.rooms.push_back(kernel);
            let mut ship = room(5, "ship", "!ship:example.org");
            ship.messages = 1;
            ship.notifications = 1;
            ship.highlights = 1;
            model.rooms.push_back(ship);
        }
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    workspace.update_in(cx, Workspace::focus_composer);
    cx.run_until_parked();
    take(&asked);
    (workspace, asked, cx)
}

/// Takes what was asked for so far.
fn take(asked: &Asked) -> Vec<(usize, u64)> {
    asked
        .lock()
        .map_or_else(|_| Vec::new(), |mut a| std::mem::take(&mut *a))
}

/// Presses `keys` and lets the window settle.
fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

/// The names the open switcher lists, in order; none when it is closed.
fn listed(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<Vec<String>> {
    cx.update(|_, cx| {
        let palette = workspace.read(cx).palette.as_ref()?;
        Some(palette.read(cx).shown_titles())
    })
}

/// The accessibility IDs the open switcher lists, in order.
fn ids(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|_, cx| {
        let palette = workspace.read(cx).palette.as_ref();
        palette.expect("it is open").read(cx).shown_ids()
    })
}

/// What the focused panel shows, and whether it is a preview.
fn focused(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> (PanelKind, bool) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel();
        (ws.panel_kind(panel), ws.layout.is_preview(panel))
    })
}

/// Whether the focused panel's composer has the keys.
fn writing(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel().raw();
        ws.composers
            .get(&panel)
            .is_some_and(|c| c.read(cx).focus_handle(cx).is_focused(window))
    })
}

/// How many tab groups the centre has.
fn groups(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> usize {
    cx.update(|_, cx| {
        let layout = &workspace.read(cx).layout;
        layout.reading_order(Region::Centre).len()
    })
}

/// How many tabs the focused group has.
fn tabs(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> usize {
    cx.update(|_, cx| {
        let layout = &workspace.read(cx).layout;
        match layout.node(layout.focus()) {
            Some(NodeView::TabGroup { panels, .. }) => panels.len(),
            _ => 0,
        }
    })
}

/// `secondary-k` in the composer opens the switcher, which lists the second
/// account's rooms too; a few letters and `enter` open one as the
/// navigator's preview, with the keyboard in its composer. The second
/// account alone is asked, and only once the room is chosen.
#[gpui::test]
fn a_few_letters_go_to_a_room_of_another_account(cx: &mut TestAppContext) {
    let (workspace, asked, cx) = at_home(cx, KeymapPreset::Kyubi);
    assert!(writing(&workspace, cx));
    press(cx, "secondary-k");
    cx.simulate_input("kern");
    cx.run_until_parked();
    assert_eq!(listed(&workspace, cx), Some(vec!["kernel".to_owned()]));
    assert_eq!(take(&asked), [], "listing and typing ask nothing");

    press(cx, "enter");
    assert_eq!(listed(&workspace, cx), None, "it closed");
    assert_eq!(
        focused(&workspace, cx),
        (PanelKind::Timeline(1, RoomKey(4)), true)
    );
    assert!(writing(&workspace, cx), "the room's composer has the keys");
    assert_eq!(take(&asked), [(1, 4)]);
}

/// How well a room fits decides first, a sign before its name aside, then
/// which was written in last, whichever account it is of (D551); an alias
/// typed in full finds its room before names that only have it inside.
#[gpui::test]
fn rooms_stand_by_fit_and_then_by_the_last_message(cx: &mut TestAppContext) {
    let (workspace, _asked, cx) = at_home(cx, KeymapPreset::Kyubi);
    workspace.update(cx, |ws, _| {
        let rooms = [
            (0, 20, "notes one", 3),
            (0, 21, "old notes", 9),
            (1, 22, "notes two", 5),
            (1, 23, "#notes three", 7),
            (1, 24, "implants", 8),
        ];
        for (account, key, name, at) in rooms {
            let model = ws.accounts.get_mut(account).expect("an account");
            model.rooms.push_back(room(key, name, "!r:example.org"));
            let activity = RoomActivity {
                at,
                silenced: false,
            };
            ws.inbox
                .heard_activity(account, vec![(RoomKey(key), activity)]);
        }
    });
    press(cx, "secondary-k");
    cx.simulate_input("notes");
    cx.run_until_parked();
    let names = listed(&workspace, cx).expect("it is open");
    let expected = ["#notes three", "notes two", "notes one", "old notes"];
    assert_eq!(names, expected);
    press(cx, "secondary-a");
    cx.simulate_input("plants");
    cx.run_until_parked();
    let names = listed(&workspace, cx).expect("it is open");
    assert_eq!(names, ["garden", "implants"]);
}

/// With nothing typed the place left last is first, so that `secondary-k`
/// `enter` goes back and forth; then the room with a mention, the one with
/// something unread, the rest, and last the room the focus is in.
#[gpui::test]
fn enter_alone_goes_back_and_forth(cx: &mut TestAppContext) {
    let (workspace, _, cx) = at_home(cx, KeymapPreset::Kyubi);
    press(cx, "secondary-k");
    let names = listed(&workspace, cx).expect("it is open");
    assert_eq!(names.first().map(String::as_str), Some("ship"));
    assert_eq!(names.get(1).map(String::as_str), Some("kernel"));
    assert_eq!(names.last().map(String::as_str), Some("general"));
    cx.simulate_input("garden");
    press(cx, "enter");
    let garden = PanelKind::Timeline(0, RoomKey(3));
    let general = PanelKind::Timeline(0, RoomKey(1));
    assert_eq!(focused(&workspace, cx).0, garden);

    press(cx, "secondary-k");
    assert_eq!(
        ids(&workspace, cx).first().map(String::as_str),
        Some("kyubi.switcher.item.room.1.1")
    );
    press(cx, "enter");
    assert_eq!(focused(&workspace, cx).0, general);
    press(cx, "secondary-k enter");
    assert_eq!(focused(&workspace, cx).0, garden);
    press(cx, "secondary-k enter");
    assert_eq!(focused(&workspace, cx).0, general);
}

/// `#` lists the rooms that are no direct messages and `@` those that are;
/// an alias typed as it is written finds its room.
#[gpui::test]
fn a_sigil_narrows_the_list(cx: &mut TestAppContext) {
    let (workspace, _, cx) = at_home(cx, KeymapPreset::Kyubi);
    press(cx, "secondary-k");
    cx.simulate_input("@");
    cx.run_until_parked();
    assert_eq!(listed(&workspace, cx), Some(vec!["bob".to_owned()]));
    press(cx, "backspace");
    cx.simulate_input("#");
    cx.run_until_parked();
    let names = listed(&workspace, cx).expect("it is open");
    assert_eq!(names.len(), 5, "{names:?}");
    assert!(!names.contains(&"bob".to_owned()) && !names.contains(&"work".to_owned()));
    cx.simulate_input("plants:example.org");
    cx.run_until_parked();
    assert_eq!(listed(&workspace, cx), Some(vec!["garden".to_owned()]));
}

/// `shift-enter` opens a room in a tab that is kept, `secondary-enter` in a
/// new group to the right and `secondary-shift-enter` in one below.
#[gpui::test]
fn the_modifiers_choose_where_a_room_opens(cx: &mut TestAppContext) {
    let (workspace, _, cx) = at_home(cx, KeymapPreset::Kyubi);
    let kernel = PanelKind::Timeline(1, RoomKey(4));
    press(cx, "secondary-k");
    cx.simulate_input("kernel");
    press(cx, "shift-enter");
    assert_eq!(focused(&workspace, cx), (kernel, false), "kept");
    assert_eq!((groups(&workspace, cx), tabs(&workspace, cx)), (1, 2));

    press(cx, "secondary-k");
    cx.simulate_input("ship");
    press(cx, "secondary-enter");
    let ship = PanelKind::Timeline(1, RoomKey(5));
    assert_eq!(focused(&workspace, cx), (ship, false));
    assert_eq!(groups(&workspace, cx), 2, "a group to the right");

    press(cx, "secondary-k");
    cx.simulate_input("garden");
    press(cx, "secondary-shift-enter");
    let garden = PanelKind::Timeline(0, RoomKey(3));
    assert_eq!(focused(&workspace, cx), (garden, false));
    assert_eq!(groups(&workspace, cx), 3, "and one below");
    assert!(writing(&workspace, cx));
}

/// Going from room to room by name leaves one preview behind, not a row of
/// tabs.
#[gpui::test]
fn room_after_room_takes_one_tab(cx: &mut TestAppContext) {
    let (workspace, _, cx) = at_home(cx, KeymapPreset::Kyubi);
    for (name, account, key) in [("kernel", 1, 4), ("ship", 1, 5), ("garden", 0, 3)] {
        press(cx, "secondary-k");
        cx.simulate_input(name);
        press(cx, "enter");
        let shown = (PanelKind::Timeline(account, RoomKey(key)), true);
        assert_eq!(focused(&workspace, cx), shown, "{name}");
    }
    assert_eq!((groups(&workspace, cx), tabs(&workspace, cx)), (1, 2));
}

/// A space is shown in the navigator, under its own account, a panel that
/// is open is focused, and a view opens.
#[gpui::test]
fn a_space_a_panel_and_a_view_are_gone_to(cx: &mut TestAppContext) {
    let (workspace, _, cx) = at_home(cx, KeymapPreset::Kyubi);
    workspace.update(cx, |ws, cx| ws.browse_account(1, cx));
    press(cx, "secondary-k");
    cx.simulate_input("work");
    press(cx, "enter");
    assert_eq!(
        focused(&workspace, cx).0,
        PanelKind::View(ViewKind::Navigator)
    );
    let browsed = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        (ws.nav.account, ws.nav.tab)
    });
    assert_eq!(browsed, (0, Tab::Space(RoomKey(10))));

    let settings = PanelKind::Settings(SettingsOf::Window);
    press(cx, "secondary-k");
    cx.simulate_input("settings");
    assert_eq!(ids(&workspace, cx), ["kyubi.switcher.item.view.settings"]);
    press(cx, "enter");
    assert_eq!(focused(&workspace, cx).0, settings);
    press(cx, "secondary-k");
    cx.simulate_input("garden");
    // A tab of its own: a preview would take the settings' place (D205).
    press(cx, "shift-enter");

    // Open now, so it is listed as the panel it is, and once.
    press(cx, "secondary-k");
    cx.simulate_input("settings");
    let found = ids(&workspace, cx);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found
            .iter()
            .all(|id| id.starts_with("kyubi.switcher.item.panel.")),
        "{found:?}"
    );
    press(cx, "enter");
    assert_eq!(focused(&workspace, cx).0, settings);
}

/// The switcher's key closes it, `palette::Open` changes it to the command
/// palette and the key changes that back; `escape` returns the keyboard to
/// the composer it came from.
#[gpui::test]
fn its_key_closes_it_and_changes_from_the_palette(cx: &mut TestAppContext) {
    let (workspace, _, cx) = at_home(cx, KeymapPreset::Kyubi);
    press(cx, "secondary-k");
    assert!(listed(&workspace, cx).is_some());
    press(cx, "secondary-k");
    assert_eq!(listed(&workspace, cx), None);
    assert!(writing(&workspace, cx), "the composer has the keys again");

    press(cx, "secondary-shift-p");
    let is_place = |id: &String| id.starts_with("kyubi.switcher.");
    assert!(!ids(&workspace, cx).iter().any(is_place));
    press(cx, "secondary-k");
    assert!(ids(&workspace, cx).iter().all(is_place));
    press(cx, "secondary-shift-p");
    assert!(!ids(&workspace, cx).iter().any(is_place));
    press(cx, "secondary-k escape");
    assert_eq!(listed(&workspace, cx), None);
    assert!(writing(&workspace, cx));
    assert_eq!(
        focused(&workspace, cx).0,
        PanelKind::Timeline(0, RoomKey(1))
    );
}

/// The left half of the field in the window bar opens the switcher and the
/// right half the command palette, as their keys do.
#[gpui::test]
fn the_window_bars_field_opens_either(cx: &mut TestAppContext) {
    let (workspace, _, cx) = at_home(cx, KeymapPreset::Kyubi);
    for (half, places) in [("kyubi.bar.switcher", true), ("kyubi.bar.palette", false)] {
        let at = cx.update(|window, cx| {
            let mut drawn = Pressables::drawn(window, cx).into_iter();
            drawn.find(|p| p.id == half).expect("it is drawn").bounds
        });
        cx.simulate_click(at.center(), Modifiers::default());
        cx.run_until_parked();
        let first = ids(&workspace, cx).remove(0);
        assert_eq!(first.starts_with("kyubi.switcher."), places, "{first}");
        press(cx, "escape");
    }
}

/// With nothing found, `enter` leaves the switcher open, so that the query
/// can be mended.
#[gpui::test]
fn enter_on_nothing_keeps_it_open(cx: &mut TestAppContext) {
    let (workspace, _, cx) = at_home(cx, KeymapPreset::Kyubi);
    press(cx, "secondary-k");
    cx.simulate_input("zzz");
    press(cx, "enter");
    assert_eq!(listed(&workspace, cx), Some(Vec::new()));
}

/// Vim's keys open it with `space space` outside text, and with
/// `secondary-k` in text too.
#[gpui::test]
fn vims_keys_have_both(cx: &mut TestAppContext) {
    let (workspace, _, cx) = at_home(cx, KeymapPreset::Vim);
    press(cx, "secondary-k");
    assert!(listed(&workspace, cx).is_some());
    press(cx, "secondary-k");
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_view(ViewKind::Navigator, window, cx);
    });
    cx.run_until_parked();
    press(cx, "space space");
    assert!(listed(&workspace, cx).is_some());
}

/// A click goes to a place as `enter` does, and with `shift` it keeps the
/// room's tab.
#[gpui::test]
fn a_click_takes_the_same_modifiers(cx: &mut TestAppContext) {
    let (workspace, _, cx) = at_home(cx, KeymapPreset::Kyubi);
    for (modifiers, preview) in [(Modifiers::shift(), false), (Modifiers::default(), true)] {
        let name = if preview { "ship" } else { "kernel" };
        press(cx, "secondary-k");
        cx.simulate_input(name);
        cx.run_until_parked();
        let id = ids(&workspace, cx).remove(0);
        let row = cx.update(|window, cx| {
            let mut drawn = Pressables::drawn(window, cx).into_iter();
            drawn.find(|p| p.id == id).expect("it is drawn").bounds
        });
        cx.simulate_click(row.center(), modifiers);
        cx.run_until_parked();
        assert_eq!(focused(&workspace, cx).1, preview, "{name}");
        assert_eq!(listed(&workspace, cx), None);
        assert!(writing(&workspace, cx), "{name}");
    }
}

/// A place that is gone since it was listed is refused, and no account is
/// asked for it: a room and a space that were left, and a space of an
/// account that was removed, whose key may be another account's too.
#[gpui::test]
fn a_place_that_is_gone_is_refused(cx: &mut TestAppContext) {
    let (workspace, asked, cx) = at_home(cx, KeymapPreset::Kyubi);
    let general = PanelKind::Timeline(0, RoomKey(1));
    for name in ["garden", "work", "work"] {
        press(cx, "secondary-k");
        cx.simulate_input(name);
        cx.run_until_parked();
        workspace.update(cx, |ws, _| {
            let removed = ws.nav.account == 1;
            let model = &mut ws.accounts[0];
            if name == "garden" {
                model.rooms.retain(|r| r.name != "garden");
            } else if removed {
                model.removed = true;
            } else {
                model.strip.clear();
            }
        });
        press(cx, "enter");
        assert_eq!(listed(&workspace, cx), None);
        assert_eq!(focused(&workspace, cx).0, general, "{name}");
        assert_eq!(take(&asked), [], "{name}");
        let status = cx.update(|_, cx| workspace.read(cx).status.as_ref().map(ToString::to_string));
        assert_eq!(status.as_deref(), Some("Refused: that place is gone"));
        // The space is there again, and the navigator browses the second
        // account, as after the first one's removal.
        workspace.update(cx, |ws, cx| {
            if name == "work" && ws.nav.account == 0 {
                ws.accounts[0].strip.push_back(SpaceTab {
                    space: RoomKey(10),
                    name: "work".to_owned(),
                    face: Face::default(),
                });
                ws.browse_account(1, cx);
            }
        });
        cx.run_until_parked();
        take(&asked);
    }
}

/// `enter` held down goes to the room once: its repeats neither send the
/// draft that waits there nor break a line in it, also when the modifier is
/// let go first. Pressed again, it sends.
#[gpui::test]
fn a_held_enter_does_not_send_the_draft_it_leads_to(cx: &mut TestAppContext) {
    let (workspace, asked, cx) = at_home(cx, KeymapPreset::Kyubi);
    let draft = |cx: &mut VisualTestContext, text: Option<&str>| {
        workspace.update_in(cx, |ws, window, cx| {
            let panel = ws.layout.focused_panel().raw();
            let composer = ws.composers[&panel].clone();
            if let Some(text) = text {
                composer.update(cx, |state, cx| state.set_value(text.to_owned(), window, cx));
            }
            composer.read(cx).value().to_string()
        })
    };
    let release = |cx: &mut VisualTestContext, key: &'static str| {
        let keystroke = Keystroke::parse(key).expect("a key");
        cx.simulate_event(KeyUpEvent { keystroke });
    };
    draft(cx, Some("not yet"));
    release(cx, "a");
    for keys in ["enter", "shift-enter", "secondary-enter"] {
        // From another room, back to the one with the draft.
        press(cx, "secondary-k");
        cx.simulate_input("garden");
        press(cx, "enter");
        release(cx, "enter");
        press(cx, "secondary-k");
        cx.simulate_input("general");
        press(cx, keys);
        assert_eq!(
            focused(&workspace, cx).0,
            PanelKind::Timeline(0, RoomKey(1))
        );
        press(cx, keys);
        cx.simulate_modifiers_change(Modifiers::default());
        // macOS tells no release of a key let go while `cmd` is held, so
        // there the next one is another press.
        if !MAC || keys != "secondary-enter" {
            press(cx, "enter enter");
        }
        assert_eq!(draft(cx, None), "not yet", "{keys}");
        assert!(!take(&asked).contains(&(0, 0)), "{keys}");
        release(cx, "enter");
    }
    press(cx, "enter");
    assert_eq!(take(&asked), [(0, 0)], "pressed again, it sends");
}

/// No ID and no label of an entry holds a Matrix identifier: rooms of one
/// name are told apart by their address on screen alone.
#[gpui::test]
fn no_entry_names_a_matrix_identifier(cx: &mut TestAppContext) {
    let (workspace, _, cx) = at_home(cx, KeymapPreset::Kyubi);
    workspace.update(cx, |ws, _| {
        for (account, user) in ["@ada:example.org", "@eve:example.org"].iter().enumerate() {
            ws.accounts[account].user_id = Some((*user).to_owned());
        }
    });
    press(cx, "secondary-k");
    let labels = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let palette = ws.palette.as_ref().expect("it is open").read(cx);
        let mut all = palette.place_labels(ws);
        all.extend(palette.shown_ids());
        all
    });
    assert!(labels.len() > 14, "{labels:?}");
    for label in labels {
        assert!(
            !label.contains("example.org") && !label.contains(['#', '!', '@']),
            "{label}"
        );
    }
}

/// An invitation, to a room or to a space, is listed with the unread and
/// says what it is; going there shows it, without asking for a timeline.
#[gpui::test]
fn an_invitation_is_gone_to_and_not_opened(cx: &mut TestAppContext) {
    let (workspace, asked, cx) = at_home(cx, KeymapPreset::Kyubi);
    workspace.update(cx, |ws, _| {
        let mut attic = room(6, "attic", "!attic:example.org");
        attic.membership = Membership::Invited;
        let mut club = room(7, "club", "!club:example.org");
        club.membership = Membership::Invited;
        club.space = true;
        ws.accounts[0].rooms.push_back(attic);
        ws.accounts[0].rooms.push_back(club);
    });
    press(cx, "secondary-k");
    let names = listed(&workspace, cx).expect("it is open");
    assert_eq!(names[..4], ["ship", "attic", "club", "kernel"]);
    let labels = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.palette.as_ref().map(|p| p.read(cx).place_labels(ws))
    });
    let labels = labels.expect("it is open");
    assert!(labels[1].starts_with("attic, Invited, as "), "{labels:?}");
    for (name, key) in [("attic", 6), ("club", 7)] {
        press(cx, "escape secondary-k");
        cx.simulate_input(name);
        press(cx, "enter");
        let kind = PanelKind::Timeline(0, RoomKey(key));
        assert_eq!(focused(&workspace, cx).0, kind);
        assert_eq!(take(&asked), [], "{name}");
    }
}

/// The new-tab panel lists the switcher's rooms and views in the
/// switcher's order, and neither its spaces nor its open panels, which are
/// gone to and do not open in a tab's place.
#[gpui::test]
fn the_new_tab_panel_lists_the_same_rooms(cx: &mut TestAppContext) {
    let (workspace, _, cx) = at_home(cx, KeymapPreset::Kyubi);
    cx.dispatch_action(actions::NewTab);
    cx.run_until_parked();
    let offered = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(crate::snapshot::ModelSnap::NewTab { entries, .. }) => {
                entries.into_iter().map(|e| e.name).collect::<Vec<_>>()
            }
            _ => panic!("the focused panel is not a new-tab panel"),
        }
    });
    press(cx, "secondary-k");
    let rooms_and_views: Vec<String> = ids(&workspace, cx)
        .into_iter()
        .zip(listed(&workspace, cx).expect("it is open"))
        .filter(|(id, _)| id.contains(".room.") || id.contains(".view."))
        .map(|(_, name)| name)
        .collect();
    assert_eq!(offered, rooms_and_views);
    assert!(!offered.contains(&"work".to_owned()));
}

/// LT-58: the layout names the rooms focused, in that order, by the
/// contexts their panels have.
#[gpui::test]
fn the_layout_names_the_rooms_in_the_order_visited(cx: &mut TestAppContext) {
    let (workspace, _, cx) = at_home(cx, KeymapPreset::Kyubi);
    let mut went = Vec::new();
    for (account, key) in [(0, 1), (1, 4), (0, 3), (0, 1), (1, 5)] {
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_room(account, RoomKey(key), OpenKind::Target, window, cx);
        });
        cx.run_until_parked();
        went.push((account, RoomKey(key)));
    }
    let visited: Vec<(usize, RoomKey)> = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let named = ws.layout.visited().into_iter();
        named
            .filter_map(|context| ws.timeline_contexts.get(&context.raw()).copied())
            .collect()
    });
    assert_eq!(visited, went);
}
