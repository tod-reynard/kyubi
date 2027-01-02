// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the navigator (`navigator.rs`) with a fake account: a
//! space's rooms and subspaces as a tree whose folds are the user's, a room
//! under every subspace that holds it (D38), the filter, and
//! `navigator::RevealFocused`. With it, the avatars (`avatars.rs`), each
//! asked for once and through the account that shows it, the member
//! sidebar of a timeline (`members.rs`), and the theme `appearance.colours.mode`
//! chooses.

use std::sync::{Arc, Mutex};

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::appearance::ThemeMode;
use kyubi_core::layout::{Axis, OpenKind, Side};
use kyubi_core::room_order::LatestNames;
use kyubi_core::room_tree::SpaceChildren;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command, Tab};
use kyubi_matrix::account::avatars::{AvatarAsk, AvatarImage, AvatarKey, AvatarWant, Face};
use kyubi_matrix::account::members::MembersCommand;
use kyubi_matrix::account::rows::{Person, RoomEntry, RoomKey, SpaceTab, UserKey};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{Options, Settings};

use super::super::members::actions as members;
use super::super::{PanelKind, Workspace};
use super::{members_two, vim_workspace as workspace, vim_workspace_of as workspace_of};
use crate::accounts::navigator as nav;
use crate::snapshot::ModelSnap;

/// What the fake heard that these tests are about.
#[derive(Debug, PartialEq, Eq, Clone)]
pub(super) enum Said {
    Browse(Tab),
    Avatars(Vec<AvatarAsk>),
    Members(&'static str, u64),
}

pub(super) type Heard = Arc<Mutex<Vec<Said>>>;

struct Hearing {
    acct: AcctId,
    heard: Heard,
}

impl AccountHandle for Hearing {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let said = match command {
            Command::BrowseTab { tab } => Said::Browse(tab),
            Command::LoadAvatars { asks } => Said::Avatars(asks),
            Command::Members(MembersCommand::Open { room }) => Said::Members("open", room.0),
            Command::Members(MembersCommand::Close { room }) => Said::Members("close", room.0),
            _ => return Ok(()),
        };
        if let Ok(mut heard) = self.heard.lock() {
            heard.push(said);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

pub(super) fn hearing() -> (Arc<dyn AccountHandle>, Heard) {
    let heard = Heard::default();
    let handle = Arc::new(Hearing {
        acct: AcctId::new_random(),
        heard: Arc::clone(&heard),
    });
    (handle, heard)
}

/// Takes what was heard so far.
/// An avatar as an actor sends it: a PNG kyubi wrote, here of one pixel.
fn avatar_png() -> AvatarImage {
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image::RgbaImage::new(1, 1))
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("a PNG of one pixel encodes");
    AvatarImage(Arc::from(png.into_inner()))
}

pub(super) fn take(heard: &Heard) -> Vec<Said> {
    heard
        .lock()
        .map_or_else(|_| Vec::new(), |mut h| std::mem::take(&mut *h))
}

pub(super) fn entry(key: u64, name: &str, space: bool) -> RoomEntry {
    RoomEntry {
        membership: kyubi_matrix::account::rows::Membership::Joined,
        messages: 0,
        notifications: 0,
        room: RoomKey(key),
        name: name.to_owned(),
        direct: false,
        highlights: 0,
        everyone: 0,
        silent: 0,
        space,
        encrypted: true,
        topic: None,
        face: Face::default(),
        address: "#room:example.org".to_owned(),
        direct_with: Vec::new(),
        latest: None,
    }
}

/// The rooms of the test's space 10, "work": a room, "general", and two
/// subspaces, "design" and "code", which both hold "reviews"; "design"
/// holds "sketches" too, and "code" the subspace "deep" with "kernel".
/// Room 2, "bob", is in no space.
fn rooms() -> Vec<RoomEntry> {
    vec![
        entry(1, "general", false),
        entry(2, "bob", false),
        entry(10, "work", true),
        entry(11, "design", true),
        entry(12, "code", true),
        entry(13, "deep", true),
        entry(21, "reviews", false),
        entry(22, "sketches", false),
        entry(23, "kernel", false),
    ]
}

/// Gives account 0 those rooms and answers the tab it browses, as its
/// actor would.
pub(super) fn fill(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    workspace.update(cx, |ws, cx| {
        let tab = ws.nav.tab;
        if let Some(model) = ws.accounts.get_mut(0) {
            let held = |space: u64, children: &[u64]| SpaceChildren {
                space,
                children: children.to_vec(),
            };
            model.rooms = rooms().into_iter().collect();
            model.space_children = vec![
                held(10, &[1, 11, 12]),
                held(11, &[21, 22]),
                held(12, &[21, 13]),
                held(13, &[23]),
            ];
            let spaces: eyeball_im::Vector<SpaceTab> = std::iter::once(SpaceTab {
                space: RoomKey(10),
                name: "work".to_owned(),
                face: Face::default(),
            })
            .collect();
            model.spaces = spaces.clone();
            model.strip = spaces;
            model.told = crate::accounts::Told {
                spaces: true,
                children: true,
            };
            let shown: &[u64] = match tab {
                Tab::Outside => &[2],
                Tab::Direct => &[],
                Tab::Space(_) => &[1, 11, 12],
            };
            model.tab_rooms = rooms()
                .into_iter()
                .filter(|r| shown.contains(&r.room.0))
                .collect();
            model.tab_rooms_for = Some(tab);
        }
        ws.settle_reveal(cx);
        cx.notify();
    });
    cx.run_until_parked();
}

/// A workspace whose navigator is focused and browses space 10.
pub(super) fn browsing(
    cx: &mut TestAppContext,
    handle: Arc<dyn AccountHandle>,
) -> (Entity<Workspace>, &mut VisualTestContext) {
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_view(crate::views::ViewKind::Navigator, window, cx);
        ws.browse_tab(Tab::Space(RoomKey(10)), cx);
    });
    fill(&workspace, cx);
    (workspace, cx)
}

/// The navigator's rows, each as its name under its indentation, `>` for a
/// folded space and `v` for an unfolded one, and the selected row's place.
pub(super) fn tree(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (Vec<String>, Option<usize>) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let navigator = ws
            .layout
            .panels()
            .into_iter()
            .find_map(|p| match ws.panel_model(p, cx) {
                Some(ModelSnap::Navigator { entries, .. }) => Some(entries),
                _ => None,
            });
        let entries = navigator.unwrap_or_default();
        let selected = entries.iter().position(|e| e.selected);
        let rows = entries
            .iter()
            .map(|e| {
                let mark = match (e.space, e.open) {
                    (false, _) => "",
                    (true, true) => "v ",
                    (true, false) => "> ",
                };
                format!("{}{mark}{}", "  ".repeat(e.depth), e.name)
            })
            .collect();
        (rows, selected)
    })
}

/// A space's tree: its rooms before its subspaces, each subspace's rooms
/// under it, and a room two subspaces hold under both. `h` folds a
/// subspace or goes up to it, `l` unfolds it, `z` does either, `enter` on
/// a subspace folds it and opens nothing, and the selection stays on what
/// was folded.
#[gpui::test]
fn a_spaces_rooms_are_a_tree_that_folds(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    let whole = [
        "general",
        "v design",
        "  reviews",
        "  sketches",
        "v code",
        "  reviews",
        "  v deep",
        "    kernel",
    ];
    assert_eq!(
        tree(&workspace, cx),
        (whole.map(String::from).to_vec(), Some(0))
    );

    // Down to "sketches": up to its subspace, then fold that.
    for _ in 0..3 {
        cx.dispatch_action(nav::SelectNext);
    }
    cx.dispatch_action(nav::Collapse);
    assert_eq!(tree(&workspace, cx).1, Some(1), "design, above sketches");
    cx.dispatch_action(nav::Collapse);
    let folded = [
        "general",
        "> design",
        "v code",
        "  reviews",
        "  v deep",
        "    kernel",
    ];
    assert_eq!(
        tree(&workspace, cx),
        (folded.map(String::from).to_vec(), Some(1))
    );

    cx.dispatch_action(nav::Expand);
    assert_eq!(tree(&workspace, cx).0, whole.map(String::from));
    cx.dispatch_action(nav::ToggleFold);
    assert_eq!(tree(&workspace, cx).0, folded.map(String::from));
    let open = cx.update(|_, cx| workspace.read(cx).layout.panels().len());
    cx.dispatch_action(nav::Open);
    cx.run_until_parked();
    assert_eq!(tree(&workspace, cx).0, whole.map(String::from));
    assert_eq!(
        cx.update(|_, cx| workspace.read(cx).layout.panels().len()),
        open,
        "a space opens no panel"
    );

    // A plain room does not fold.
    cx.dispatch_action(nav::SelectPrev);
    cx.dispatch_action(nav::ToggleFold);
    let status = cx.update(|_, cx| workspace.read(cx).status.clone());
    assert_eq!(
        status.as_deref(),
        Some("Refused: the selected entry is no space")
    );
}

/// Every row of the tree has a chevron column, a room's empty, so every
/// avatar of one depth stands at one x, a subspace's where a room's does,
/// and a subspace's children stand one step right of it (Q345, D105).
#[gpui::test]
fn every_avatar_of_one_depth_lines_up(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    cx.update(|window, cx| window.draw(cx).clear(cx));
    // Each row of the tree as (room, the subspace it stands under, depth).
    let rows: [(u64, Option<u64>, f32); 8] = [
        (1, None, 0.),
        (11, None, 0.),
        (21, Some(11), 1.),
        (22, Some(11), 1.),
        (12, None, 0.),
        (21, Some(12), 1.),
        (13, Some(12), 1.),
        (23, Some(13), 2.),
    ];
    let selectors: Vec<(&'static str, f32)> = workspace.update(cx, |ws, _| {
        let p = ws
            .layout
            .panels()
            .into_iter()
            .find(|p| ws.panel_kind(*p) == PanelKind::View(crate::views::ViewKind::Navigator))
            .map(|p| p.raw());
        rows.iter()
            .map(|&(room, under, depth)| {
                let k = ws.timeline_context(0, RoomKey(room)).raw();
                let place = under.map_or_else(
                    || k.to_string(),
                    |s| format!("{k}.under.{}", ws.timeline_context(0, RoomKey(s)).raw()),
                );
                let selector = format!("navigator-{}-avatar-{place}", p.unwrap_or_default());
                let selector: &'static str = Box::leak(selector.into_boxed_str());
                (selector, depth)
            })
            .collect()
    });
    let xs: Vec<(f32, f32)> = selectors
        .into_iter()
        .map(|(selector, depth)| {
            let bounds = cx.debug_bounds(selector);
            assert!(bounds.is_some(), "{selector} is drawn");
            (bounds.map_or(0., |b| f32::from(b.origin.x)), depth)
        })
        .collect();
    let first = xs.first().map_or(0., |(x, _)| *x);
    for (at, (x, depth)) in xs.iter().enumerate() {
        let want = first + 14. * depth;
        assert!((x - want).abs() < 0.01, "row {at}: {x} where {want}");
    }
}

/// What the focused panel shows.
fn focused(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> PanelKind {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_kind(ws.layout.focused_panel())
    })
}

/// The focused group's panels and the active tab's place.
fn focused_group(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (Vec<kyubi_core::layout::PanelId>, usize) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.layout.node(ws.layout.focus()) {
            Some(kyubi_core::layout::NodeView::TabGroup { panels, active, .. }) => (panels, active),
            _ => (Vec::new(), 0),
        }
    })
}

/// The `kyubi` preset's digit and home chords (D119): `ctrl` and a
/// digit shows that space, counted from the first space and not the tab of
/// rooms outside any, `ctrl-9` the last space, and `secondary-shift-h`
/// the rooms outside any space; `alt-shift` and a digit opens that room of
/// the shown space as the navigator's preview and focuses it, subspace rows
/// not counted, on Linux also as a US layout types it, and is refused while
/// the tab's rooms are not here yet; `alt` and a digit brings that tab of
/// the focused group forward. On macOS the rooms take `ctrl-alt` and the
/// tabs `cmd` (D860). From a panel of another account they act on what the
/// navigator shows, and do not browse that account (Q344).
#[gpui::test]
fn the_digit_chords_choose_a_space_a_room_and_a_tab(cx: &mut TestAppContext) {
    use kyubi_settings::groups::KeymapPreset;

    use super::super::PanelKind;
    let mac = crate::keymap::host_os() == gpui::OperatingSystem::Mac;
    let (tabs, rooms) = if mac {
        ("cmd-", "ctrl-alt-")
    } else {
        ("alt-", "alt-shift-")
    };
    let (first, heard) = hearing();
    let (second, _) = hearing();
    let (workspace, cx) = super::workspace_in(cx, vec![first, second], KeymapPreset::Kyubi);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_view(crate::views::ViewKind::Navigator, window, cx);
    });
    fill(&workspace, cx);
    take(&heard);
    let browsed = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            (ws.nav.account, ws.nav.tab)
        })
    };
    let status = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).status.clone())
    };

    // The first space is "work", the strip's second tab.
    cx.simulate_keystrokes("ctrl-1");
    cx.run_until_parked();
    assert_eq!(browsed(&workspace, cx), (0, Tab::Space(RoomKey(10))));
    let asked: Vec<Said> = take(&heard)
        .into_iter()
        .filter(|s| matches!(s, Said::Browse(_)))
        .collect();
    assert_eq!(asked, [Said::Browse(Tab::Space(RoomKey(10)))]);
    fill(&workspace, cx);

    // There is no second space: refused, the navigator stays.
    cx.simulate_keystrokes("ctrl-2");
    cx.run_until_parked();
    assert_eq!(browsed(&workspace, cx), (0, Tab::Space(RoomKey(10))));
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: the navigator has no space at that place")
    );

    // The second room of "work" is "reviews" under "design": the subspace's
    // row is not counted. It opens and has focus.
    cx.simulate_keystrokes(&format!("{rooms}2"));
    cx.run_until_parked();
    assert_eq!(focused(&workspace, cx), PanelKind::Timeline(0, RoomKey(21)));

    // No ninth room: refused, nothing moves.
    cx.simulate_keystrokes(&format!("{rooms}9"));
    cx.run_until_parked();
    assert_eq!(focused(&workspace, cx), PanelKind::Timeline(0, RoomKey(21)));
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: the navigator shows no room at that place")
    );

    // From the timeline: the rooms outside spaces are not here yet, so the
    // room chord is refused, and nothing opens when they come. Once they
    // are here it opens "bob".
    cx.simulate_keystrokes("secondary-shift-h");
    cx.simulate_keystrokes(&format!("{rooms}1"));
    cx.run_until_parked();
    assert_eq!(browsed(&workspace, cx), (0, Tab::Outside));
    assert_eq!(focused(&workspace, cx), PanelKind::Timeline(0, RoomKey(21)));
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: the navigator's rooms are not here yet")
    );
    fill(&workspace, cx);
    cx.run_until_parked();
    assert_eq!(focused(&workspace, cx), PanelKind::Timeline(0, RoomKey(21)));
    cx.simulate_keystrokes(&format!("{rooms}1"));
    cx.run_until_parked();
    assert_eq!(focused(&workspace, cx), PanelKind::Timeline(0, RoomKey(2)));

    // The last space, from the rooms outside spaces.
    cx.simulate_keystrokes("ctrl-9");
    cx.run_until_parked();
    assert_eq!(browsed(&workspace, cx), (0, Tab::Space(RoomKey(10))));
    fill(&workspace, cx);

    // Tabs of the focused group.
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(22), OpenKind::Target, window, cx);
        ws.open_room(0, RoomKey(23), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let (panels, _) = focused_group(&workspace, cx);
    assert!(panels.len() >= 2, "{panels:?}");
    cx.simulate_keystrokes(&format!("{tabs}1"));
    cx.run_until_parked();
    assert_eq!(focused_group(&workspace, cx).1, 0);
    cx.simulate_keystrokes(&format!("{tabs}2"));
    cx.run_until_parked();
    assert_eq!(focused_group(&workspace, cx).1, 1);
    assert_eq!(focused_group(&workspace, cx).0, panels);

    // From a panel of the second account, the space chord acts on the
    // navigator as it is: it still browses the first account.
    workspace.update_in(cx, |ws, window, cx| {
        ws.browse_tab(Tab::Outside, cx);
        ws.open_room(1, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(focused(&workspace, cx), PanelKind::Timeline(1, RoomKey(1)));
    cx.simulate_keystrokes("ctrl-1");
    cx.run_until_parked();
    assert_eq!(browsed(&workspace, cx), (0, Tab::Space(RoomKey(10))));
    // And the room chord opens the first account's room there.
    fill(&workspace, cx);
    cx.run_until_parked();
    // Where the platform reports a shifted digit as its character, as
    // typed.
    let second = if crate::keymap::host_os() == gpui::OperatingSystem::Linux {
        "alt-@".to_owned()
    } else {
        format!("{rooms}2")
    };
    cx.simulate_keystrokes(&second);
    cx.run_until_parked();
    assert_eq!(focused(&workspace, cx), PanelKind::Timeline(0, RoomKey(21)));
}

/// The page keys step where the digits jump (D860): with `alt` through the
/// strip's tabs, with `alt-shift` through the rooms the navigator draws,
/// from the one in view, stopping at the ends, and with `secondary` through
/// the tabs of the group; on macOS `cmd-alt` stands for `alt`. From the
/// navigator the tab keys choose among the tabs its rooms open in, and go
/// there.
#[gpui::test]
fn the_page_keys_step_through_spaces_rooms_and_tabs(cx: &mut TestAppContext) {
    use kyubi_settings::groups::KeymapPreset;

    use super::super::PanelKind;
    let mac = crate::keymap::host_os() == gpui::OperatingSystem::Mac;
    let (page, tabs) = if mac {
        ("cmd-alt-", "cmd-")
    } else {
        ("alt-", "alt-")
    };
    let (handle, _) = hearing();
    let (workspace, cx) = super::workspace_in(cx, vec![handle], KeymapPreset::Kyubi);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_view(crate::views::ViewKind::Navigator, window, cx);
        ws.browse_tab(Tab::Direct, cx);
    });
    fill(&workspace, cx);
    let press = |cx: &mut VisualTestContext, keys: &str| {
        cx.simulate_keystrokes(&keys.replace("P-", page).replace("T-", tabs));
        cx.run_until_parked();
    };
    let tab = |cx: &mut VisualTestContext| cx.update(|_, cx| workspace.read(cx).nav.tab);
    let status = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).status.as_deref().map(str::to_owned))
    };

    press(cx, "P-pagedown");
    assert_eq!(tab(cx), Tab::Space(RoomKey(10)));
    press(cx, "P-shift-pagedown");
    assert_eq!(
        status(cx).as_deref(),
        Some("Refused: the navigator's rooms are not here yet")
    );
    press(cx, "P-pageup");
    assert_eq!(tab(cx), Tab::Direct);
    press(cx, "P-pagedown");
    fill(&workspace, cx);

    // The rooms as drawn, subspace rows passed over.
    let rooms: Vec<PanelKind> = cx.update(|_, cx| {
        let rows = workspace.read(cx).nav_rows();
        let rooms = rows.iter().filter(|row| !row.space);
        rooms.map(|row| PanelKind::Timeline(0, row.room)).collect()
    });
    assert!(rooms.len() >= 2, "{rooms:?}");
    // No room is in view: the first. Then each in turn, and no further.
    for room in rooms.iter().chain(rooms.last()) {
        press(cx, "P-shift-pagedown");
        assert_eq!(focused(&workspace, cx), *room);
    }
    // From the composer too, and back up to the first.
    workspace.update_in(cx, Workspace::focus_composer);
    for room in rooms.iter().rev().skip(1).chain(rooms.first()) {
        press(cx, "P-shift-pageup");
        assert_eq!(focused(&workspace, cx), *room);
    }

    workspace.update_in(cx, |ws, window, cx| {
        // Each opens in the group that has no focus: two groups fill in turn.
        for room in [2, 22, 23, 21] {
            ws.open_room(0, RoomKey(room), OpenKind::Target, window, cx);
        }
    });
    cx.run_until_parked();
    let (panels, last) = focused_group(&workspace, cx);
    assert!(panels.len() >= 3, "{panels:?}");
    assert_eq!(last, panels.len() - 1);
    press(cx, "secondary-pageup");
    assert_eq!(focused_group(&workspace, cx), (panels.clone(), last - 1));
    press(cx, "secondary-pagedown");
    assert_eq!(focused_group(&workspace, cx), (panels.clone(), last));
    for (keys, at) in [("T-1", 0), ("secondary-pagedown", 1), ("ctrl-shift-tab", 0)] {
        cx.dispatch_action(crate::actions::OpenNavigator);
        cx.run_until_parked();
        assert_eq!(
            focused(&workspace, cx),
            PanelKind::View(crate::views::ViewKind::Navigator)
        );
        press(cx, keys);
        assert_eq!(
            focused_group(&workspace, cx),
            (panels.clone(), at),
            "{keys}"
        );
    }
}

/// `navigator::FindRoom` finds a room of the shown tab from the composer
/// (D119; without a key of its own since D370): it shows the navigator's hidden dock, focuses the navigator and
/// puts focus in its filter field, so the next keys filter the rooms.
#[gpui::test]
fn find_room_focuses_the_filter_from_anywhere(cx: &mut TestAppContext) {
    use kyubi_core::layout::{Region, Visibility};
    use kyubi_settings::groups::KeymapPreset;

    use super::super::PanelKind;
    let (handle, _) = hearing();
    let (workspace, cx) = super::workspace_in(cx, vec![handle], KeymapPreset::Kyubi);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_view(crate::views::ViewKind::Navigator, window, cx);
        ws.browse_tab(Tab::Space(RoomKey(10)), cx);
    });
    fill(&workspace, cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(focused(&workspace, cx), PanelKind::Timeline(0, RoomKey(1)));
    let p = crate::keymap::panel_modifier(crate::keymap::host_os());
    let visibility = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).layout.dock_visibility(Region::Left))
    };
    if visibility(&workspace, cx) != Visibility::Hidden {
        cx.simulate_keystrokes(&format!("{p}n"));
        cx.run_until_parked();
    }
    assert_eq!(visibility(&workspace, cx), Visibility::Hidden, "{p}n");
    workspace.update_in(cx, Workspace::focus_composer);
    cx.run_until_parked();

    cx.dispatch_action(nav::FindRoom);
    cx.run_until_parked();
    assert_ne!(visibility(&workspace, cx), Visibility::Hidden);
    assert_eq!(
        focused(&workspace, cx),
        PanelKind::View(crate::views::ViewKind::Navigator)
    );
    cx.simulate_input("rev");
    cx.run_until_parked();
    assert_eq!(tree(&workspace, cx), (vec!["reviews".to_owned()], Some(0)));
}

/// With no navigator open, the room chord is refused and opens nothing
/// (Q344).
#[gpui::test]
fn a_room_chord_without_a_navigator_is_refused(cx: &mut TestAppContext) {
    use kyubi_settings::groups::KeymapPreset;

    let (handle, _) = hearing();
    let (workspace, cx) = super::workspace_in(cx, vec![handle], KeymapPreset::Kyubi);
    fill(&workspace, cx);
    // The classic layout's sidebar holds a navigator: close it.
    workspace.update_in(cx, |ws, window, cx| {
        if let Some(navigator) = ws.layout.find(crate::views::ViewKind::Navigator.key()) {
            ws.edit(window, cx, |l| l.close(navigator));
        }
    });
    cx.run_until_parked();
    let navigator = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.layout.find(crate::views::ViewKind::Navigator.key())
    });
    assert_eq!(navigator, None);
    let before = focused(&workspace, cx);
    let mac = crate::keymap::host_os() == gpui::OperatingSystem::Mac;
    let (nth, next) = if mac {
        ("ctrl-alt-1", "cmd-alt-shift-pagedown")
    } else {
        ("alt-shift-1", "alt-shift-pagedown")
    };
    cx.simulate_keystrokes(nth);
    cx.run_until_parked();
    assert_eq!(focused(&workspace, cx), before);
    let status = cx.update(|_, cx| workspace.read(cx).status.clone());
    assert_eq!(status.as_deref(), Some("Refused: open the navigator first"));
    cx.simulate_keystrokes(next);
    cx.run_until_parked();
    assert_eq!(focused(&workspace, cx), before);
}

/// The solid colours painted exactly over the element `selector` names.
pub(super) fn painted_over(cx: &mut VisualTestContext, selector: &'static str) -> Vec<gpui::Hsla> {
    let bounds = cx.debug_bounds(selector);
    assert!(bounds.is_some(), "{selector} is drawn");
    cx.update(|window, _| {
        let Some(bounds) = bounds else {
            return Vec::new();
        };
        let want = bounds.scale(window.scale_factor());
        let near = |a: gpui::ScaledPixels, b: gpui::ScaledPixels| (a.0 - b.0).abs() < 0.5;
        window
            .painted_quads()
            .into_iter()
            .filter(|q| {
                near(q.bounds.origin.x, want.origin.x)
                    && near(q.bounds.origin.y, want.origin.y)
                    && near(q.bounds.size.width, want.size.width)
                    && near(q.bounds.size.height, want.size.height)
            })
            .filter_map(|q| q.background.as_solid())
            .collect()
    })
}

/// A room's, a subspace's and a space's avatar without an image are their
/// initials on the hashed colour the core picks by their seed, as a
/// person's are (D106).
#[gpui::test]
fn fallback_avatars_take_the_hashed_colour_of_their_seed(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    // Seeds are whole degrees: three far apart on the wheel.
    let seeded = |room: u64| match room {
        1 => Some(0),
        11 => Some(120),
        10 => Some(240),
        _ => None,
    };
    workspace.update(cx, |ws, cx| {
        if let Some(model) = ws.accounts.get_mut(0) {
            let entry = |mut e: RoomEntry| {
                if let Some(seed) = seeded(e.room.0) {
                    e.face.seed = seed;
                }
                e
            };
            model.rooms = model.rooms.iter().cloned().map(entry).collect();
            model.tab_rooms = model.tab_rooms.iter().cloned().map(entry).collect();
            let tab = |mut s: SpaceTab| {
                if let Some(seed) = seeded(s.space.0) {
                    s.face.seed = seed;
                }
                s
            };
            model.strip = model.strip.iter().cloned().map(tab).collect();
        }
        cx.notify();
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let (want, selectors) = workspace.update(cx, |ws, _| {
        let p = ws
            .layout
            .panels()
            .into_iter()
            .find(|p| ws.panel_kind(*p) == PanelKind::View(crate::views::ViewKind::Navigator))
            .map_or(0, |p| p.raw());
        let room = ws.timeline_context(0, RoomKey(1)).raw();
        let subspace = ws.timeline_context(0, RoomKey(11)).raw();
        let want = [0, 120, 240].map(|seed| ws.tokens.hashed(seed));
        let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let selectors = [
            leak(format!("navigator-{p}-avatar-{room}")),
            leak(format!("navigator-{p}-avatar-{subspace}")),
            leak(format!("navigator-{p}-space-0")),
        ];
        (want, selectors)
    });
    let [room, subspace, space] = want;
    assert!(room != subspace && subspace != space && room != space);
    for (selector, colour) in selectors.into_iter().zip(want) {
        let painted = painted_over(cx, selector);
        assert!(painted.contains(&colour), "{selector}: {painted:?}");
    }
}

/// The filter lists the matching rooms flat, once each and from folded
/// subspaces too; clearing it gives the tree and its folds back.
#[gpui::test]
fn the_filter_lists_each_matching_room_once(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    cx.dispatch_action(nav::SelectNext);
    cx.dispatch_action(nav::ToggleFold);
    let folded = tree(&workspace, cx).0;
    cx.dispatch_action(nav::FocusFilter);
    cx.run_until_parked();
    cx.simulate_input("rev");
    cx.run_until_parked();
    assert_eq!(tree(&workspace, cx), (vec!["reviews".to_owned()], Some(0)));
    cx.dispatch_action(nav::ClearFilter);
    cx.run_until_parked();
    assert_eq!(tree(&workspace, cx), (folded, Some(0)));
}

/// What the filter found nowhere here is what the switcher opens with, by
/// its key and by the button under the empty list; what it did find is not.
#[gpui::test]
fn a_filter_without_a_match_goes_on_in_the_switcher(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    for (typed, carried) in [("rev", ""), ("orchard", "orchard")] {
        cx.dispatch_action(nav::FocusFilter);
        cx.run_until_parked();
        cx.simulate_input(typed);
        cx.run_until_parked();
        cx.dispatch_action(crate::actions::switcher::Open);
        cx.run_until_parked();
        let query = workspace.read_with(cx, |ws, cx| {
            ws.palette.as_ref().map(|p| p.read(cx).query(cx))
        });
        assert_eq!(query.as_deref(), Some(carried), "{typed}");
        workspace.update_in(cx, Workspace::close_palette);
        cx.dispatch_action(nav::ClearFilter);
        cx.run_until_parked();
    }
}

/// An open create-or-join form stands where the filter is, so finding a
/// room gives the form the keys rather than a field that is not drawn, and
/// leaves what was typed there (B156).
#[gpui::test]
fn finding_a_room_keeps_to_an_open_form(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    cx.dispatch_action(crate::workspace::create_join_actions::OpenCreateJoin);
    cx.run_until_parked();
    cx.simulate_input("ab");
    for find in [
        Box::new(nav::FindRoom) as Box<dyn gpui::Action>,
        Box::new(nav::FocusFilter),
    ] {
        cx.update(|window, cx| window.dispatch_action(find, cx));
        cx.run_until_parked();
        cx.simulate_input("c");
    }
    let (typed, filter) = workspace.read_with(cx, |ws, cx| {
        let field = ws.create_field().map(|f| f.read(cx).value().to_string());
        (field, ws.nav_filter(cx))
    });
    assert_eq!(typed.as_deref(), Some("abcc"));
    assert_eq!(filter, "");
}

/// `navigator::RevealFocused` browses a space that holds the open room,
/// unfolds what is above it and selects it once the tab's rooms are here.
#[gpui::test]
fn the_open_room_is_revealed(cx: &mut TestAppContext) {
    let (handle, heard) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    // Fold "deep", above "kernel", then look at the rooms outside spaces.
    for _ in 0..6 {
        cx.dispatch_action(nav::SelectNext);
    }
    cx.dispatch_action(nav::ToggleFold);
    assert!(tree(&workspace, cx).0.contains(&"  > deep".to_owned()));
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(23), OpenKind::Target, window, cx);
        ws.browse_tab(Tab::Outside, cx);
    });
    fill(&workspace, cx);
    assert_eq!(tree(&workspace, cx), (vec!["bob".to_owned()], Some(0)));
    take(&heard);

    cx.dispatch_action(nav::RevealFocused);
    cx.run_until_parked();
    let browsed: Vec<Said> = take(&heard)
        .into_iter()
        .filter(|s| matches!(s, Said::Browse(_)))
        .collect();
    assert_eq!(browsed, [Said::Browse(Tab::Space(RoomKey(10)))]);
    assert_eq!(
        tree(&workspace, cx).0,
        Vec::<String>::new(),
        "its rooms are not here yet"
    );
    fill(&workspace, cx);
    let (rows, selected) = tree(&workspace, cx);
    assert_eq!(
        selected.and_then(|at| rows.get(at)).map(String::as_str),
        Some("    kernel")
    );
}

/// The rows of the room tree that show a line under the name, each with it.
pub(super) fn latest(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Vec<(String, String)> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.layout
            .panels()
            .into_iter()
            .find_map(|p| match ws.panel_model(p, cx) {
                Some(ModelSnap::Navigator { entries, .. }) => Some(entries),
                _ => None,
            })
            .unwrap_or_default()
            .into_iter()
            .filter_map(|e| Some((e.name, e.latest?)))
            .collect()
    })
}

/// The navigator's order and rows, as its snapshot names them.
fn style(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (&'static str, &'static str) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.layout
            .panels()
            .into_iter()
            .find_map(|p| match ws.panel_model(p, cx) {
                Some(ModelSnap::Navigator { sort, rows, .. }) => Some((sort, rows)),
                _ => None,
            })
            .expect("a navigator")
    })
}

/// D176: `navigator::ShowDirect` browses the tab of direct messages, and
/// revealing a direct room that no space holds goes there.
#[gpui::test]
fn the_direct_messages_have_a_tab(cx: &mut TestAppContext) {
    let (handle, heard) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    take(&heard);
    cx.simulate_keystrokes("space n m");
    cx.run_until_parked();
    assert_eq!(take(&heard), [Said::Browse(Tab::Direct)]);

    workspace.update_in(cx, |ws, window, cx| {
        if let Some(model) = ws.accounts.get_mut(0) {
            for mut room in rooms() {
                room.direct = room.room == RoomKey(2);
                let at = model.rooms.iter().position(|r| r.room == room.room);
                if let Some(at) = at {
                    model.rooms.set(at, room);
                }
            }
        }
        ws.open_room(0, RoomKey(2), OpenKind::Target, window, cx);
        ws.browse_tab(Tab::Outside, cx);
        ws.reveal_focused(window, cx);
        assert_eq!(ws.nav.tab, Tab::Direct);
    });
}

/// A person by their display name.
pub(super) fn someone(name: &str) -> Person {
    Person {
        user: UserKey(7),
        name: name.to_owned(),
        id: Some("@hana:example.org".to_owned()),
        face: Face::default(),
    }
}

/// D175: the order and the rows are settings of the browsed account's
/// profile until its own file sets them, every way to change them keeps the
/// selected room selected, and a typed filter ranks as before.
#[gpui::test]
fn the_order_and_the_rows_are_settings(cx: &mut TestAppContext) {
    use kyubi_matrix::account::latest::{Latest, LatestKind};

    let (handle, _) = hearing();
    let acct = handle.acct().to_string();
    let (workspace, cx) = browsing(cx, handle);
    let dir = std::env::temp_dir().join(format!("kyubi-navigator-style-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a directory");
    let mut store = settings(&dir);
    store.set_account(
        &acct,
        kyubi_settings::store::AccountInfo {
            profile: "default".to_owned(),
            network: kyubi_core::egress::NetworkPolicy::Direct,
        },
    );
    cx.update(|_, cx| cx.set_global(crate::settings::SettingsGlobal(store)));
    workspace.update(cx, |ws, cx| {
        // On another tab than a space's, which would take the order for
        // itself (D450), with the same rooms for their tree.
        ws.nav.tab = Tab::Outside;
        if let Some(model) = ws.accounts.get_mut(0) {
            model.tab_rooms_for = Some(Tab::Outside);
            for list in [&mut model.rooms, &mut model.tab_rooms] {
                let at = list.iter().position(|r| r.room == RoomKey(1));
                if let Some(at) = at {
                    let mut room = list[at].clone();
                    room.latest = Some(Latest {
                        kind: LatestKind::Text,
                        by: Some(someone("Hana")),
                        names: LatestNames::Before,
                        body: "see  you\nthere".to_owned(),
                        html: None,
                    });
                    list.set(at, room);
                }
            }
        }
        ws.refresh_markers(cx);
    });
    assert_eq!(style(&workspace, cx), ("recent", "compact"));
    assert_eq!(latest(&workspace, cx), []);
    let names = |cx: &mut VisualTestContext| {
        tree(&workspace, cx)
            .0
            .iter()
            .map(|row| row.trim_start().trim_start_matches("v ").to_owned())
            .collect::<Vec<_>>()
    };
    let recent = names(cx);
    assert_eq!(recent.get(1).map(String::as_str), Some("design"));
    cx.dispatch_action(nav::SelectNext);
    let selected = |cx: &mut VisualTestContext| {
        let (rows, at) = tree(&workspace, cx);
        at.and_then(|at| rows.get(at).cloned())
    };
    assert_eq!(selected(cx).as_deref(), Some("v design"));

    cx.simulate_keystrokes("space n s");
    cx.run_until_parked();
    let said = workspace.update(cx, |ws, _| ws.status.as_ref().map(|s| s.text().to_string()));
    assert_eq!(style(&workspace, cx).0, "name", "{said:?}");
    let by_name = names(cx);
    assert_eq!(by_name.get(1).map(String::as_str), Some("code"));
    assert_eq!(selected(cx).as_deref(), Some("v design"), "still selected");
    let profile = std::fs::read_dir(dir.join("profiles"))
        .expect("the profile's file")
        .count();
    assert_eq!(profile, 1, "the profile sets it");
    assert!(
        !dir.join("accounts").join(&acct).exists(),
        "the account's file does not"
    );

    cx.simulate_keystrokes("space n v");
    cx.run_until_parked();
    assert_eq!(style(&workspace, cx).1, "preview");
    assert_eq!(
        latest(&workspace, cx),
        [("general".to_owned(), "Hana: see you there".to_owned())]
    );
    for (sort, rows) in [("space-order", "compact"), ("recent", "preview")] {
        cx.dispatch_action(nav::NextSort);
        cx.dispatch_action(nav::ToggleRows);
        cx.run_until_parked();
        assert_eq!(style(&workspace, cx), (sort, rows));
    }
    assert_eq!(names(cx), recent);

    // D450: the program starts again and reads the files once more.
    cx.dispatch_action(nav::NextSort);
    cx.run_until_parked();
    let mut store = settings(&dir);
    store.set_account(
        &acct,
        kyubi_settings::store::AccountInfo {
            profile: "default".to_owned(),
            network: kyubi_core::egress::NetworkPolicy::Direct,
        },
    );
    cx.update(|_, cx| cx.set_global(crate::settings::SettingsGlobal(store)));
    workspace.update(cx, |ws, cx| {
        if let Some(model) = ws.accounts.get_mut(0) {
            model.navigator = kyubi_settings::groups::Navigator::default();
        }
        ws.refresh_markers(cx);
    });
    assert_eq!(style(&workspace, cx), ("name", "preview"));
    assert_eq!(names(cx), by_name);
    let _left_behind = std::fs::remove_dir_all(&dir);
}

/// D452: under a room's name the sender stands before the message, whole
/// where it is short and cut at two fifths of the line where it is long. In
/// the narrowest list the sender gives way before the message. A line that
/// names nobody is the message alone. The message begins where the name
/// ends, also where the name is cut (B395).
#[gpui::test]
fn a_long_sender_leaves_the_message_the_larger_part(cx: &mut TestAppContext) {
    use kyubi_core::layout::Region;
    use kyubi_matrix::account::latest::{Latest, LatestKind};

    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    let message = |name: Option<&str>| Latest {
        kind: LatestKind::Text,
        by: Some(name.map_or_else(
            || Person {
                id: None,
                name: format!("@{}:example.org", "h".repeat(60)),
                ..someone("")
            },
            someone,
        )),
        names: if name == Some("") {
            LatestNames::Nobody
        } else {
            LatestNames::Before
        },
        body: "a message much longer than any list is wide ".repeat(4),
        html: None,
    };
    let long = "Hana of the very long name ".repeat(4);
    let said = [
        (1, Some("Ha")),
        (21, Some(long.as_str())),
        (22, None),
        (23, Some("")),
    ];
    let (panel, places) = workspace.update(cx, |ws, cx| {
        if let Some(model) = ws.accounts.get_mut(0) {
            model.navigator.rows = kyubi_settings::groups::RoomRows::Preview;
            for list in [&mut model.rooms, &mut model.tab_rooms] {
                let with = |mut entry: RoomEntry| {
                    let line = said.iter().find(|(room, _)| entry.room == RoomKey(*room));
                    entry.latest = line.map(|(_, name)| message(*name));
                    entry
                };
                *list = list.iter().cloned().map(with).collect();
            }
        }
        cx.notify();
        let kind = PanelKind::View(crate::views::ViewKind::Navigator);
        let panels = ws.layout.panels();
        let panel = panels.into_iter().find(|p| ws.panel_kind(*p) == kind);
        let places = said.map(|(room, _)| {
            let rows = ws.nav_rows();
            let row = rows.iter().find(|r| r.room == RoomKey(room));
            let row = row.expect("the room is listed");
            let key = |room| ws.interned_context(0, room).expect("a drawn row");
            row.parent.map_or_else(
                || key(row.room).to_string(),
                |s| format!("{}.under.{}", key(row.room), key(s)),
            )
        });
        (panel.expect("the navigator").raw(), places)
    });
    let (mut widths, mut shorts) = (Vec::new(), Vec::new());
    for change in [0, 20, -100] {
        workspace.update_in(cx, |ws, window, cx| {
            ws.edit(window, cx, |l| l.resize_dock(Region::Left, change));
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let mut part = |place: &str, part: &str| {
            let name = format!("navigator-{panel}-latest-{place}{part}");
            cx.debug_bounds(name.leak())
        };
        let [short, long, by_id, nobody] = places.each_ref().map(|place| {
            let line = part(place, "").expect("the line is drawn");
            let what = part(place, "-what").expect("the message is drawn");
            let who = part(place, "-who");
            let begins = who.map_or(line.left(), |who| who.right());
            assert_eq!(what.left(), begins, "no gap");
            let width = |b: gpui::Bounds<gpui::Pixels>| f32::from(b.size.width);
            (width(line), who.map(width), width(what))
        });
        for (line, who, what) in [short, long, by_id] {
            if change < 0 {
                assert_eq!((who, what), (None, line), "the message has the line alone");
            } else {
                let who = who.expect("the sender has a place");
                // Widths are rounded to half a pixel.
                assert!(who <= 0.4 * line + 0.5, "{who} of {line}");
                assert!(what > 0.5 * line, "{what} of {line}");
            }
        }
        if change >= 0 {
            assert!(long.1 > Some(0.25 * long.0), "{long:?}");
            // The name's place is as wide as what is left of the name, and
            // not as wide as it may be.
            assert!(long.1 < Some(0.4 * long.0 - 0.2), "{long:?}");
            shorts.push(short.1);
        }
        assert_eq!((nobody.1, nobody.2), (None, nobody.0));
        widths.push(long.0);
    }
    assert!(
        widths[1] > widths[0] + 100. && widths[2] < widths[0] - 20.,
        "three widths: {widths:?}"
    );
    assert!(
        shorts[0] > Some(5.) && shorts[0] == shorts[1],
        "a short name is whole in both: {shorts:?}"
    );
}

/// D175: the usual order is kept in the account's own profile, beside what
/// its file already holds, and is there when the files are read again.
#[gpui::test]
fn the_usual_order_is_kept_in_any_profile(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let acct = handle.acct().to_string();
    let (workspace, cx) = browsing(cx, handle);
    let dir = std::env::temp_dir().join(format!("kyubi-navigator-kept-{}", std::process::id()));
    let file = dir.join("profiles").join("work").join("settings.jsonc");
    std::fs::create_dir_all(file.parent().expect("a profile")).expect("a directory");
    std::fs::write(
        &file,
        "{\n  // mine\n  \"appearance.colours.mode\": \"dark\",\n  \"interface.navigator\": { \"rows\": \"preview\", },\n}\n",
    )
    .expect("a file");
    let start = |cx: &mut VisualTestContext| {
        let mut store = settings(&dir);
        store.set_account(
            &acct,
            kyubi_settings::store::AccountInfo {
                profile: "work".to_owned(),
                network: kyubi_core::egress::NetworkPolicy::Direct,
            },
        );
        cx.update(|_, cx| cx.set_global(crate::settings::SettingsGlobal(store)));
        workspace.update(cx, |ws, cx| {
            ws.nav.tab = Tab::Outside;
            if let Some(model) = ws.accounts.get_mut(0) {
                model.profile = "work".to_owned();
                model.navigator = kyubi_settings::groups::Navigator::default();
            }
            ws.refresh_markers(cx);
        });
    };
    start(cx);
    assert_eq!(style(&workspace, cx), ("recent", "preview"));
    for sort in ["name", "space-order", "recent", "name"] {
        cx.dispatch_action(nav::NextSort);
        cx.run_until_parked();
        assert_eq!(style(&workspace, cx).0, sort);
        start(cx);
        assert_eq!(style(&workspace, cx), (sort, "preview"), "read again");
    }
    let text = std::fs::read_to_string(&file).expect("the file");
    assert!(
        text.contains("// mine") && text.contains("\"dark\""),
        "{text}"
    );
    assert!(
        !dir.join("profiles").join("default").exists(),
        "no other profile's file is written"
    );
    let _left_behind = std::fs::remove_dir_all(&dir);
}

/// An avatar is asked for through the account that shows it and no other,
/// for the room it is shown for, and once, whether or not it comes;
/// `ask_again` asks for what has not come. An image belongs to the account
/// that fetched it.
#[gpui::test]
fn an_avatar_is_asked_for_once_through_its_own_account(cx: &mut TestAppContext) {
    let (first, heard) = hearing();
    let (second, other) = hearing();
    let (workspace, cx) = workspace_of(cx, vec![first, second]);
    let avatar = AvatarKey(7);
    workspace.update_in(cx, |ws, window, cx| {
        if let Some(model) = ws.accounts.get_mut(0) {
            let space = SpaceTab {
                space: RoomKey(10),
                name: "work".to_owned(),
                face: Face {
                    avatar: Some(avatar),
                    seed: 3,
                    ..Face::default()
                },
            };
            model.spaces = std::iter::once(space.clone()).collect();
            model.strip = std::iter::once(space).collect();
        }
        ws.open_view(crate::views::ViewKind::Navigator, window, cx);
    });
    cx.run_until_parked();
    let want = Said::Avatars(vec![AvatarAsk {
        want: AvatarWant {
            avatar,
            room: Some(RoomKey(10)),
            asks: true,
        },
        anew: true,
    }]);
    let asked = |heard: &Heard| {
        take(heard)
            .into_iter()
            .filter(|s| matches!(s, Said::Avatars(_)))
            .collect::<Vec<_>>()
    };
    let redraw = |cx: &mut VisualTestContext| {
        workspace.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
    };
    assert_eq!(asked(&heard), std::slice::from_ref(&want));
    redraw(cx);
    assert_eq!(asked(&heard), [], "asked for once");

    workspace.update(cx, |ws, _| ws.avatars.ask_again(Some(1)));
    redraw(cx);
    assert_eq!(asked(&heard), [], "another account's state is not why");
    workspace.update(cx, |ws, _| ws.avatars.ask_again(Some(0)));
    redraw(cx);
    assert_eq!(asked(&heard), [want], "it had not come");
    workspace.update(cx, |ws, _| {
        ws.avatar_loaded(0, avatar, &AvatarImage(Arc::from([0_u8; 4])));
        assert!(
            !ws.avatars.holds(0, avatar),
            "bytes that are no PNG are dropped"
        );
        ws.avatar_loaded(0, avatar, &avatar_png());
        ws.avatars.ask_again(None);
        assert!(ws.avatars.holds(0, avatar));
        assert!(!ws.avatars.holds(1, avatar), "the other account has none");
    });
    redraw(cx);
    assert_eq!(asked(&heard), [], "it is here");
    assert_eq!(asked(&other), [], "never through the other account");
    workspace.update(cx, |ws, _| {
        ws.avatars.forget_account(0);
        assert!(!ws.avatars.holds(0, avatar));
        if let Some(model) = ws.accounts.get_mut(0) {
            model.removed = true;
        }
        // One its actor had sent before it stopped.
        ws.avatar_loaded(0, avatar, &avatar_png());
        assert!(!ws.avatars.holds(0, avatar), "the account is removed");
    });
    redraw(cx);
    assert_eq!(asked(&heard), [], "a removed account is asked for nothing");
}

/// D1155: each frame names every avatar it draws and lacks, and only where
/// that is not what the frame before named. One that was put off is asked for
/// again by the next frame, and being put off draws none.
#[gpui::test]
fn a_frame_names_all_the_avatars_it_lacks(cx: &mut TestAppContext) {
    let (handle, heard) = hearing();
    let (workspace, cx) = workspace(cx, handle);
    let want = |n: u64| AvatarWant {
        avatar: AvatarKey(n),
        room: Some(RoomKey(n)),
        asks: true,
    };
    let strip = |cx: &mut VisualTestContext, spaces: &[u64]| {
        workspace.update(cx, |ws, cx| {
            if let Some(model) = ws.accounts.get_mut(0) {
                let tabs = spaces.iter().map(|n| SpaceTab {
                    space: RoomKey(*n),
                    name: "work".to_owned(),
                    face: Face {
                        avatar: Some(AvatarKey(*n)),
                        seed: 3,
                        ..Face::default()
                    },
                });
                model.spaces = tabs.clone().collect();
                model.strip = tabs.collect();
            }
            cx.notify();
        });
        cx.run_until_parked();
    };
    // Each list heard, as the avatars with a mark on those asked for anew. Of
    // the spaces alone: nothing else here has an avatar.
    let named = |heard: &Heard| -> Vec<Vec<(u64, bool)>> {
        take(heard)
            .into_iter()
            .filter_map(|said| match said {
                Said::Avatars(asks) => Some(
                    asks.iter()
                        .map(|ask| (ask.want.avatar.0, ask.anew))
                        .collect(),
                ),
                _ => None,
            })
            .collect()
    };
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_view(crate::views::ViewKind::Navigator, window, cx);
    });
    cx.run_until_parked();
    strip(cx, &[20, 21]);
    assert_eq!(named(&heard), [[(20, true), (21, true)]]);
    strip(cx, &[20, 21]);
    assert_eq!(named(&heard), Vec::<Vec<_>>::new(), "the actor knows");
    strip(cx, &[21, 22]);
    assert_eq!(
        named(&heard),
        [[(21, false), (22, true)]],
        "one is drawn still, and it goes first with the new one"
    );
    strip(cx, &[20, 21]);
    assert_eq!(
        named(&heard),
        [[(20, false), (21, false)]],
        "one scrolled back to was asked for already"
    );

    let frames = |cx: &mut VisualTestContext| workspace.read_with(cx, |ws, _| ws.frames());
    let before = frames(cx);
    workspace.update(cx, |ws, cx| {
        let wants = vec![want(20)];
        ws.account_event(0, AccountEvent::AvatarsPutOff { wants }, cx);
    });
    cx.run_until_parked();
    assert_eq!(frames(cx), before, "nothing that is drawn changed");
    assert_eq!(named(&heard), Vec::<Vec<_>>::new());
    strip(cx, &[20, 21]);
    assert_eq!(named(&heard), [[(20, true), (21, false)]]);
}

/// D1155: a window keeps 1,024 images. Of more, the one drawn longest ago
/// goes, never one on the screen, and it is asked for again once drawn.
#[gpui::test]
fn the_avatar_drawn_longest_ago_is_dropped(cx: &mut TestAppContext) {
    let (handle, heard) = hearing();
    let (workspace, cx) = workspace(cx, handle);
    let shown = AvatarKey(7);
    workspace.update_in(cx, |ws, window, cx| {
        if let Some(model) = ws.accounts.get_mut(0) {
            let space = SpaceTab {
                space: RoomKey(10),
                name: "work".to_owned(),
                face: Face {
                    avatar: Some(shown),
                    seed: 3,
                    ..Face::default()
                },
            };
            model.spaces = std::iter::once(space.clone()).collect();
            model.strip = std::iter::once(space).collect();
        }
        ws.open_view(crate::views::ViewKind::Navigator, window, cx);
        ws.avatar_loaded(0, shown, &avatar_png());
    });
    cx.run_until_parked();
    let fill = |cx: &mut VisualTestContext, keys: std::ops::Range<u64>| {
        let png = avatar_png();
        workspace.update(cx, |ws, cx| {
            for key in keys {
                ws.avatar_loaded(0, AvatarKey(key), &png);
            }
            cx.notify();
        });
        cx.run_until_parked();
    };
    let kept = |cx: &mut VisualTestContext, keys: std::ops::Range<u64>| {
        workspace.read_with(cx, |ws, _| {
            keys.filter(|key| ws.avatars.holds(0, AvatarKey(*key)))
                .count()
        })
    };
    fill(cx, 100..200);
    fill(cx, 200..1_123);
    assert_eq!(kept(cx, 0..2_000), 1_024, "as many as may be");
    fill(cx, 1_123..1_133);
    assert_eq!(kept(cx, 0..2_000), 1_024);
    assert_eq!(kept(cx, 100..200), 90, "of those drawn longest ago");
    assert_eq!(kept(cx, 200..1_133), 933, "and of no others");
    assert_eq!(kept(cx, 7..8), 1, "nor the one on the screen");

    // What was dropped is asked for again when it is drawn.
    let gone = workspace.read_with(cx, |ws, _| {
        (100..200)
            .map(AvatarKey)
            .find(|key| !ws.avatars.holds(0, *key))
    });
    let gone = gone.expect("ten of them went");
    take(&heard);
    workspace.update(cx, |ws, cx| {
        if let Some(model) = ws.accounts.get_mut(0) {
            for tab in model.spaces.iter_mut().chain(&mut model.strip) {
                tab.face.avatar = Some(gone);
            }
        }
        cx.notify();
    });
    cx.run_until_parked();
    let asked: Vec<_> = take(&heard)
        .into_iter()
        .filter(|said| matches!(said, Said::Avatars(_)))
        .collect();
    let want = AvatarWant {
        avatar: gone,
        room: Some(RoomKey(10)),
        asks: true,
    };
    assert_eq!(asked, [Said::Avatars(vec![AvatarAsk { want, anew: true }])]);
}

/// `timeline::ToggleMembers` shows the room's members beside its messages
/// and follows them through the panel's account, and hides them again;
/// `timeline::FocusMembers` sends the keys there, where the members view's
/// own actions work, and `members::LeaveSidebar` sends them back. The panel
/// stays the timeline throughout.
#[gpui::test]
fn the_members_stand_beside_the_messages(cx: &mut TestAppContext) {
    let (handle, heard) = hearing();
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    let followed = |heard: &Heard| {
        take(heard)
            .into_iter()
            .filter(|s| matches!(s, Said::Members(..)))
            .collect::<Vec<_>>()
    };
    let state = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            assert_eq!(ws.layout.focused_panel(), panel, "the timeline keeps focus");
            (
                ws.members_shown(panel.raw()),
                ws.active_sidebar(panel.raw()).is_some(),
                ws.selected_member(panel.raw()).map(|m| m.user.0),
            )
        })
    };

    cx.dispatch_action(members::ToggleMembers);
    cx.run_until_parked();
    assert_eq!(state(cx), (true, false, None));
    assert_eq!(followed(&heard), [Said::Members("open", 1)]);
    workspace.update(cx, |ws, cx| ws.members_event(0, members_two(), cx));
    cx.run_until_parked();

    cx.dispatch_action(members::FocusMembers);
    cx.run_until_parked();
    let (_, active, first) = state(cx);
    assert!(active && first.is_some(), "the first member is selected");
    let sidebar = cx.update(|_, cx| match workspace.read(cx).panel_model(panel, cx) {
        Some(ModelSnap::Timeline { members, .. }) => members,
        _ => None,
    });
    assert!(
        matches!(
            sidebar.as_deref(),
            Some(ModelSnap::Members { members, selected, .. })
                if members.len() == 2 && *selected == first
        ),
        "the timeline's snapshot has the sidebar"
    );
    cx.dispatch_action(members::SelectNext);
    cx.run_until_parked();
    let second = state(cx).2;
    assert!(second.is_some() && second != first);
    cx.dispatch_action(members::LeaveSidebar);
    cx.run_until_parked();
    assert_eq!(state(cx), (true, false, second));

    cx.dispatch_action(members::ToggleMembers);
    cx.run_until_parked();
    assert!(!state(cx).0);
    assert_eq!(followed(&heard), [Said::Members("close", 1)]);
}

/// Where the panel has no room for both, the members stand over the right
/// part of the messages, which keep their width.
#[gpui::test]
fn the_members_stand_over_the_messages_of_a_narrow_panel(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    // The navigator would give way at some width of its own.
    cx.dispatch_action(crate::actions::ToggleDock {
        side: crate::actions::Side::Left,
    });
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    let places = |cx: &mut VisualTestContext, width: f32| {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(700.)));
        cx.run_until_parked();
        let mut at = |name: String| cx.debug_bounds(name.leak());
        (
            at(format!("rows-{}", panel.raw())).expect("the messages are drawn"),
            at(format!("members-{}-sidebar", panel.raw())),
        )
    };
    let (alone, none) = places(cx, 400.);
    assert!(none.is_none());
    cx.dispatch_action(members::ToggleMembers);
    let (rows, sidebar) = places(cx, 400.);
    let sidebar = sidebar.expect("the members are drawn");
    assert_eq!(rows, alone, "the messages keep their width");
    assert!(sidebar.left() > rows.left() && sidebar.right() <= rows.right());
    let (rows, sidebar) = places(cx, 900.);
    let sidebar = sidebar.expect("the members are drawn");
    assert!(sidebar.left() >= rows.right(), "beside them where both fit");
}

/// The shown tab is in view however many tabs there are: when a room opens
/// past the bar's end, when another tab is chosen, when its name grows, and
/// in a narrower window.
#[gpui::test]
fn the_shown_tab_is_in_view(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    cx.simulate_resize(gpui::size(gpui::px(500.), gpui::px(700.)));
    // Without a frame asked for here: the bar asks for its own.
    let in_view = |cx: &mut VisualTestContext, when: &str| {
        cx.run_until_parked();
        let p = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
        let tab = cx
            .debug_bounds(format!("tab-{p}-rule").leak())
            .unwrap_or_else(|| panic!("{when}: the tab is not drawn"));
        let bar = cx
            .debug_bounds(format!("tabs-of-{p}").leak())
            .unwrap_or_else(|| panic!("{when}: no bar"));
        assert!(tab.left() >= bar.left(), "{when}: {tab:?} {bar:?}");
        assert!(tab.right() <= bar.right(), "{when}: {tab:?} {bar:?}");
        tab
    };
    let mut opened = Vec::new();
    for room in [1, 2, 21, 22, 23] {
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_room(0, RoomKey(room), OpenKind::Target, window, cx);
        });
        cx.dispatch_action(crate::actions::panel::KeepOpen { panel: None });
        cx.run_until_parked();
        opened.push(cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw()));
    }
    let last = in_view(cx, "opened last");
    let first = opened.first().copied().expect("a panel");
    cx.dispatch_action(crate::actions::ActivatePanel { panel: first });
    let at = in_view(cx, "chosen");
    let bar = cx.debug_bounds("window-bar").expect("the bar");
    assert!(at.left() >= bar.left() && at.left() < last.left());
    let end = opened.last().copied().expect("a panel");
    cx.dispatch_action(crate::actions::ActivatePanel { panel: end });
    let short = in_view(cx, "chosen again");
    // Its name comes late, or it is given a longer one.
    workspace.update(cx, |ws, cx| {
        let mut room = ws.accounts[0].rooms[0].clone();
        ws.accounts[0].rooms.retain(|r| r.room != RoomKey(23));
        room.room = RoomKey(23);
        room.name = "a longer name".to_owned();
        ws.accounts[0].rooms.push_back(room);
        cx.notify();
    });
    let long = in_view(cx, "renamed");
    assert!(long.size.width > short.size.width);
    cx.simulate_resize(gpui::size(gpui::px(420.), gpui::px(700.)));
    in_view(cx, "narrower");
}

/// An edit of the layout that cannot be made says why in words, not by the
/// refusal's name in the code (B491).
#[gpui::test]
fn a_refused_layout_edit_says_why_in_words(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.dispatch_action(crate::actions::Collapse);
    cx.run_until_parked();
    let said = cx.update(|_, cx| {
        let status = workspace.read(cx).status.as_ref();
        status.map(|line| line.text().to_string())
    });
    let words = "Refused: the last open group cannot be collapsed";
    assert_eq!(said.as_deref(), Some(words));
}

/// The tab of an account's own view leads with the account's avatar and
/// names the view, without the user ID that a tab has no room for (B469);
/// its full title still names the account.
#[gpui::test]
fn an_accounts_view_has_its_avatar_on_its_tab(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.dispatch_action(crate::actions::panel::KeepOpen { panel: None });
    cx.dispatch_action(super::super::verification::actions::Open { account: None });
    cx.run_until_parked();
    let (p, tab, title, account) = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel();
        assert_eq!(ws.panel_kind(panel), PanelKind::Verification(0));
        let account = ws.accounts[0].label.clone();
        (
            panel.raw(),
            ws.tab_title(panel),
            ws.panel_title(panel),
            account,
        )
    });
    assert_eq!(tab, "Verification");
    assert!(title.contains(&account), "{title}");
    let avatar = cx.debug_bounds(format!("tab-{p}-account").leak());
    assert!(avatar.is_some(), "the account's avatar is on the tab");
}

/// "On screen" lists the shown panels as they stand, from left to right,
/// whichever was opened last (B468).
#[gpui::test]
fn on_screen_is_in_reading_order(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    let open = |cx: &mut VisualTestContext, room: u64, kind: OpenKind| {
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_room(0, RoomKey(room), kind, window, cx);
        });
        cx.run_until_parked();
        cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw())
    };
    let right = open(cx, 1, OpenKind::Target);
    let newest = open(cx, 21, OpenKind::Beside(Axis::Horizontal, Side::Before));
    let nav = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panels = ws.layout.panels();
        let mut all = panels.iter();
        let nav =
            all.find(|p| ws.panel_kind(**p) == PanelKind::View(crate::views::ViewKind::Navigator));
        nav.expect("the navigator").raw()
    });
    let mut top = |panel: u64| {
        cx.debug_bounds(format!("onscreen-{nav}-{panel}-avatar").leak())
            .unwrap_or_else(|| panic!("{panel} is listed"))
            .top()
    };
    assert!(newest > right, "the panel opened last has the last number");
    assert!(top(newest) < top(right));
}

/// `appearance.colours.mode` chooses the theme over the system's, when the window
/// opens and again after a settings write.
#[gpui::test]
fn the_appearance_setting_chooses_the_theme(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = workspace(cx, handle);
    let dir = std::env::temp_dir().join(format!("kyubi-appearance-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a directory");
    for (mode, theme) in [("dark", ThemeMode::Dark), ("light", ThemeMode::Light)] {
        std::fs::write(
            dir.join("settings.jsonc"),
            format!("{{\"appearance\": {{\"mode\": \"{mode}\"}}}}"),
        )
        .expect("a written file");
        workspace.update_in(cx, |ws, window, cx| {
            cx.set_global(crate::settings::SettingsGlobal(settings(&dir)));
            ws.apply_appearance(window, cx);
            assert_eq!(ws.theme_mode(), theme);
        });
    }
    let _left_behind = std::fs::remove_dir_all(&dir);
}

pub(in crate::workspace) fn settings(dir: &std::path::Path) -> Settings {
    Settings::load(Options {
        config: dir.to_path_buf(),
        machine_policy: None,
        env: kyubi_core::network::EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Jsonc,
    })
    .expect("the settings load")
    .with_memory_accounts()
}
