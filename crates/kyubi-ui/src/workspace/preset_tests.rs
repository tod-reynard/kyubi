// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the chord-only `standard` keymap preset
//! ([ui-and-keyboard.md, The standard preset](../../../../docs/ui-and-keyboard.md#the-standard-preset),
//! D50): each of its chords for the common `space` actions runs its action,
//! typed from the composer, since the chords work in text too; and every
//! action the vim-like preset binds that `standard` leaves without a
//! binding is listed by the palette, except the actions with arguments the
//! palette cannot build yet, which the test names.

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

/// A workspace in a test window, with the `standard` preset bound and one
/// account, `Account 1`, that has joined room 1.
fn workspace(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::keymap::bind_preset(cx, KeymapPreset::Standard);
    });
    let (workspace, cx) = cx.add_window_view(Workspace::new);
    workspace.update(cx, |ws, _| {
        let handle: Arc<dyn AccountHandle> = Arc::new(Quiet {
            acct: AcctId::new_random(),
        });
        let mut model = AccountModel {
            removed: false,
            policy: kyubi_core::egress::NetworkPolicy::Direct,
            acct: handle.acct(),
            handle,
            label: "Account 1".to_owned(),
            order: 0,
            profile: "default".to_owned(),
            marker: Marker::new(&[0], 0, &kyubi_settings::groups::AccountMarkers::default()),
            muted: false,
            homeserver: "https://hs.invalid".to_owned(),
            state: kyubi_matrix::account::actor::AccountState::Syncing,
            rooms: eyeball_im::Vector::new(),
            timelines: std::collections::HashMap::new(),
            spaces: eyeball_im::Vector::new(),
            strip: eyeball_im::Vector::new(),
            tab_rooms: eyeball_im::Vector::new(),
            tab_rooms_for: Some(Tab::Outside),
        };
        model.rooms.push_back(RoomEntry {
            room: RoomKey(1),
            name: "general".to_owned(),
            direct: false,
            highlights: 0,
        });
        ws.accounts.push(model);
    });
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
    // A copy of the timeline in the right dock and another in the bottom
    // dock; the navigator is in the left dock from the start.
    for dock in [Region::Right, Region::Bottom] {
        workspace.update_in(cx, |ws, window, cx| {
            ws.activate_panel(timeline.raw(), window, cx);
        });
        cx.run_until_parked();
        cx.dispatch_action(actions::SplitRight);
        cx.run_until_parked();
        let copy = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
        assert_ne!(copy, timeline, "the split focuses its copy");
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

/// The actions the palette cannot reach yet: each takes arguments, and the
/// palette lists only actions that build without them (`timeline::React`
/// builds with its default key, a thumbs-up, so it is listed), until its preset
/// entries exist (ui-and-keyboard.md, Command palette; TODO.md, Workspace).
const NEEDS_ARGUMENTS: [&str; 5] = [
    "navigator::BrowseAccount",
    "workspace::MoveGroupToRegion",
    "workspace::MoveToRegion",
    "workspace::ToggleDock",
    "workspace::ToggleDockAutoHide",
];

/// Every action the vim-like preset binds that the `standard` preset does
/// not bind at all is listed by the palette, except those that take
/// arguments, which are exactly [`NEEDS_ARGUMENTS`].
#[gpui::test]
fn the_palette_lists_what_the_standard_preset_leaves_unbound(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    let names = |preset: KeymapPreset| -> BTreeSet<&'static str> {
        crate::keymap::defaults(preset)
            .iter()
            .map(|d| d.action.name())
            .collect()
    };
    let standard = names(KeymapPreset::Standard);
    let rest: BTreeSet<&'static str> = names(KeymapPreset::VimLike)
        .into_iter()
        .filter(|name| !standard.contains(name))
        .collect();
    assert!(!rest.is_empty());

    workspace.update_in(cx, Workspace::open_palette);
    cx.run_until_parked();
    let listed: BTreeSet<&'static str> = cx.update(|_, cx| {
        workspace
            .read(cx)
            .palette
            .as_ref()
            .map_or_default(|p| p.read(cx).names().into_iter().collect())
    });
    let unlisted: Vec<&'static str> = rest
        .iter()
        .copied()
        .filter(|name| !listed.contains(name))
        .collect();
    assert_eq!(unlisted, NEEDS_ARGUMENTS);
}
