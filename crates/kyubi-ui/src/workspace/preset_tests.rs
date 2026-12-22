// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the chord-only `standard` keymap preset
//! ([ui-and-keyboard.md, The standard preset](../../../../docs/ui-and-keyboard.md#the-standard-preset),
//! D50): each of its chords for the common `space` actions runs its action,
//! typed from the composer, since the chords work in text too; and every
//! action the vim-like preset binds that `standard` leaves without a
//! binding is listed by the palette, the actions with arguments through
//! their preset entries.

use std::collections::BTreeSet;
use std::sync::Arc;

use gpui::{Entity, Focusable as _, TestAppContext, VisualTestContext};
use kyubi_core::layout::{Dest, OpenKind, PanelId, Region};
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command, Tab};
use kyubi_matrix::account::rows::{RoomEntry, RoomKey};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::KeymapPreset;

use super::{PanelKind, Workspace};
use crate::accounts::{AccountModel, Marker};
use crate::actions::{self, Side};
use crate::views::ViewKind;

/// An actor that takes every command and answers none.
struct Quiet {
    acct: AcctId,
}

impl AccountHandle for Quiet {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, _command: Command) -> Result<(), ActorGone> {
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// `Account 1`, whose actor takes every command and answers none, and which
/// has joined room 1, `general`.
pub(super) fn account_one() -> AccountModel {
    let handle: Arc<dyn AccountHandle> = Arc::new(Quiet {
        acct: AcctId::new_random(),
    });
    let mut model = AccountModel {
        removed: false,
        policy: kyubi_core::egress::NetworkPolicy::Direct,
        acct: handle.acct(),
        handle,
        label: "Account 1".to_owned(),
        profile: "default".to_owned(),
        marker: Marker::default(),
        muted: false,
        navigator: kyubi_settings::groups::Navigator::default(),
        homeserver: "https://hs.invalid".to_owned(),
        state: kyubi_matrix::account::actor::AccountState::Syncing,
        rooms: eyeball_im::Vector::new(),
        timelines: std::collections::HashMap::new(),
        typing: std::collections::HashMap::new(),
        spaces: eyeball_im::Vector::new(),
        strip: eyeball_im::Vector::new(),
        tab_rooms: eyeball_im::Vector::new(),
        tab_rooms_for: Some(Tab::Outside),
        space_children: Vec::new(),
        own_profile: None,
        user_id: None,
    };
    model.rooms.push_back(RoomEntry {
        membership: kyubi_matrix::account::rows::Membership::Joined,
        messages: 0,
        notifications: 0,
        room: RoomKey(1),
        name: "general".to_owned(),
        direct: false,
        highlights: 0,
        space: false,
        encrypted: true,
        topic: None,
        face: kyubi_matrix::account::avatars::Face::default(),
        address: "#room:example.org".to_owned(),
        direct_with: Vec::new(),
        latest: None,
    });
    model
}

/// A workspace in a test window, with the `standard` preset bound and one
/// account, `Account 1`, that has joined room 1.
fn workspace(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    workspace_with(cx, KeymapPreset::Standard)
}

/// A workspace in a test window, with keymap preset `preset` bound and one
/// account, `Account 1`, that has joined room 1.
pub(super) fn workspace_with(
    cx: &mut TestAppContext,
    preset: KeymapPreset,
) -> (Entity<Workspace>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::keymap::bind_preset(cx, preset);
    });
    let (workspace, cx) = cx.add_window_view(Workspace::new);
    super::contract_tests::hold(&workspace, cx);
    workspace.update(cx, |ws, _| ws.accounts.push(account_one()));
    cx.run_until_parked();
    (workspace, cx)
}

/// The region of the focused group.
fn region(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<Region> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.layout.region_of(ws.layout.focus())
    })
}

/// What the focused panel shows.
fn shown(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> PanelKind {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_kind(ws.layout.focused_panel())
    })
}

/// Focuses `panel`, a timeline, and then its composer, and checks that
/// the composer has focus.
fn into_composer(workspace: &Entity<Workspace>, panel: PanelId, cx: &mut VisualTestContext) {
    workspace.update_in(cx, |ws, window, cx| {
        ws.activate_panel(panel.raw(), window, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, cx| workspace.read(cx).layout.focused_panel()),
        panel,
        "the timeline has focus"
    );
    workspace.update_in(cx, Workspace::focus_composer);
    cx.run_until_parked();
    let typing = cx.update(|window, cx| {
        let ws = workspace.read(cx);
        ws.composers
            .get(&panel.raw())
            .is_some_and(|c| c.read(cx).focus_handle(cx).is_focused(window))
    });
    assert!(typing, "the composer has focus");
}

/// D50's chords, typed in the composer: `secondary-shift-h`, `-l` and `-j`
/// focus the left, right and bottom dock, `secondary-shift-e` opens the
/// navigator, and `secondary-,` opens settings.
#[gpui::test]
fn each_standard_chord_runs_its_action_from_the_composer(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let timeline = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    // A new-tab panel from a split in the right dock and another in the bottom
    // dock; the navigator is in the left dock from the start.
    for dock in [Region::Right, Region::Bottom] {
        workspace.update_in(cx, |ws, window, cx| {
            ws.activate_panel(timeline.raw(), window, cx);
        });
        cx.run_until_parked();
        cx.dispatch_action(actions::SplitRight);
        cx.run_until_parked();
        let copy = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
        assert_ne!(copy, timeline, "the split focuses its new tab");
        workspace.update_in(cx, |ws, window, cx| {
            ws.edit(window, cx, |l| l.move_panel(copy, Dest::Region(dock)));
        });
        cx.run_until_parked();
    }
    // The setup, checked through the actions themselves, so that a failure
    // below is the chord's.
    for (side, dock) in [
        (Side::Left, Region::Left),
        (Side::Right, Region::Right),
        (Side::Bottom, Region::Bottom),
    ] {
        cx.dispatch_action(actions::FocusDock { side });
        cx.run_until_parked();
        assert_eq!(region(&workspace, cx), Some(dock), "{dock:?} holds a panel");
    }

    for (chord, dock) in [
        ("secondary-shift-h", Region::Left),
        ("secondary-shift-l", Region::Right),
        ("secondary-shift-j", Region::Bottom),
    ] {
        into_composer(&workspace, timeline, cx);
        cx.simulate_keystrokes(chord);
        cx.run_until_parked();
        assert_eq!(region(&workspace, cx), Some(dock), "{chord}");
    }

    into_composer(&workspace, timeline, cx);
    cx.simulate_keystrokes("secondary-shift-e");
    cx.run_until_parked();
    assert_eq!(
        shown(&workspace, cx),
        PanelKind::View(ViewKind::Navigator),
        "secondary-shift-e"
    );

    into_composer(&workspace, timeline, cx);
    cx.simulate_keystrokes("secondary-,");
    cx.run_until_parked();
    assert!(
        matches!(shown(&workspace, cx), PanelKind::Settings(_)),
        "secondary-,"
    );
}

/// `secondary-shift-o`, typed in the composer, lists the layouts in the
/// palette, and `ResetLayout`, which the `standard` preset leaves unbound,
/// is in the palette too.
#[gpui::test]
fn secondary_shift_o_lists_the_layouts_from_the_composer(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let timeline = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    into_composer(&workspace, timeline, cx);
    cx.simulate_keystrokes("secondary-shift-o");
    cx.run_until_parked();
    let palette = cx
        .update(|_, cx| workspace.read(cx).palette.clone())
        .expect("secondary-shift-o opens the palette");
    let shown = cx.update(|_, cx| palette.read(cx).shown_ids());
    for j in 0..super::layouts::Preset::ALL.len() {
        let id = format!("kyubi.palette.item.workspace::OpenLayout.{j}");
        assert!(shown.contains(&id), "{shown:?}");
    }
    let names = cx.update(|_, cx| palette.read(cx).names());
    assert!(names.contains(&"workspace::ResetLayout"));
}

/// A preset entry runs its action with its arguments: "Show or hide the
/// navigator" hides the shown left dock, and the entry's accessibility ID
/// carries its number among the action's entries.
#[gpui::test]
fn a_preset_entry_runs_its_action_with_its_arguments(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    let visibility = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).layout.dock_visibility(Region::Left))
    };
    assert_eq!(visibility(cx), kyubi_core::layout::Visibility::Shown);
    workspace.update_in(cx, Workspace::open_palette);
    cx.run_until_parked();
    let palette = cx
        .update(|_, cx| workspace.read(cx).palette.clone())
        .expect("the palette is open");
    let ran = palette.update_in(cx, |p, window, cx| {
        p.run_id("kyubi.palette.item.workspace::ToggleDock.0", window, cx)
    });
    assert!(ran, "the entry is listed");
    cx.run_until_parked();
    assert_eq!(visibility(cx), kyubi_core::layout::Visibility::Hidden);
}

/// The start panel names the keys of the keymap in force, not the vim-like
/// preset's, whose `ctrl-w` closes a panel in `kyubi` (D101): the panel
/// modifier's moves and `secondary-k` for the rooms (D119).
#[gpui::test]
fn the_start_panel_names_the_presets_own_keys(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_with(cx, KeymapPreset::Kyubi);
    workspace.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let leads: Vec<(String, &str)> = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let start = ws
            .layout
            .panels()
            .into_iter()
            .find(|p| ws.panel_kind(*p) == PanelKind::View(ViewKind::Start))
            .expect("a start panel");
        ws.frame_keys
            .start_leads(start.raw())
            .iter()
            .map(|(keys, what)| (keys.to_string(), *what))
            .collect()
    });
    assert!(!leads.is_empty(), "it names some");
    let p = crate::keymap::panel_modifier(crate::keymap::host_os());
    let around = format!("{p}h j k l");
    assert!(
        leads.contains(&(around, "move between panels")),
        "{leads:?}"
    );
    let rooms = ("secondary-k", "go to a room by name");
    let rooms_keys = cx.update(|_, cx| {
        gpui::Keystroke::parse_with_os(rooms.0, cx.platform_info().os)
            .expect("a keystroke")
            .unparse(cx.platform_info().os)
    });
    assert!(leads.contains(&(rooms_keys, rooms.1)), "{leads:?}");
    assert!(leads.iter().all(|(keys, _)| !keys.contains("ctrl-w")));
}

/// What the `kyubi` preset leaves to the palette (D119): it binds none of
/// these, and the palette offers each.
#[test]
fn the_palette_offers_what_the_kyubi_preset_leaves_unbound() {
    let bound: BTreeSet<&'static str> = crate::keymap::defaults(KeymapPreset::Kyubi)
        .iter()
        .map(|d| d.action.name())
        .collect();
    for gone in [
        "workspace::OpenLog",
        "workspace::ToggleDockAutoHide",
        "workspace::MoveToRegion",
        "workspace::ResetLayout",
        "workspace::FocusGroup",
        "link::SetTarget",
        "timeline::ShowPinned",
        "invite::Open",
    ] {
        assert!(!bound.contains(gone), "{gone} has no key in kyubi");
        let offered = crate::palette::catalogue::ROWS
            .iter()
            .any(|row| row.name == gone);
        assert!(offered, "{gone} is in the palette");
    }
}
