// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the absolute selection actions behind the accessibility
//! Click (`select.rs`; D25): `tab_group::ActivatePanel` brings a panel of
//! an unfocused group forward, `navigator::ShowTab` and `navigator::Select`
//! choose a tab and an entry by the keys their accessibility IDs carry,
//! and `timeline::SelectRow` selects a listed row of the focused timeline.
//! Each refuses a key it cannot find and leaves the selection as it was.
//! `tab_group::ResizeSplit`, behind a divider's Increment, Decrement and
//! `SetValue` (`dividers.rs`), moves the divider it names.
//! The accessibility tree itself is not built under GPUI's test platform;
//! the GUI tier presses the elements through UI Automation.

use std::sync::Arc;

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::layout::{MIN_WEIGHT, NodeView, OpenKind, PanelId, Region, WEIGHT_TOTAL};
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command, Tab};
use kyubi_matrix::account::rows::{
    RoomEntry, RoomKey, RowContent, RowKey, SendState, SentAs, TimelineRow,
};
use kyubi_matrix::storage::AcctId;

use super::Workspace;
use crate::accounts::{AccountModel, Marker, navigator};
use crate::actions::{self, ActivatePanel, ResizeSplit};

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

/// A workspace in a test window with one account, `Account 1`, whose
/// pinned tab lists rooms 1 and 2.
fn workspace(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::keymap::bind_preset(cx, kyubi_settings::groups::KeymapPreset::Vim);
    });
    let (workspace, cx) = cx.add_window_view(Workspace::new);
    super::contract_tests::hold(&workspace, cx);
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
            profile: "default".to_owned(),
            marker: Marker::default(),
            navigator: kyubi_settings::groups::Navigator::default(),
            space_orders: std::collections::HashMap::new(),
            levels: std::collections::HashMap::new(),
            ordinary_everyone: std::collections::HashSet::new(),
            muted_by_level: false,
            silenced: std::collections::HashSet::new(),
            heard: crate::heard::HeardNotes::default(),
            homeserver: "https://hs.invalid".to_owned(),
            state: kyubi_matrix::account::actor::AccountState::Syncing,
            rooms: eyeball_im::Vector::new(),
            timelines: std::collections::HashMap::new(),
            typing: std::collections::HashMap::new(),
            redact_rights: std::collections::HashMap::new(),
            held: std::collections::HashMap::new(),
            identities: std::collections::HashMap::new(),
            spaces: eyeball_im::Vector::new(),
            strip: eyeball_im::Vector::new(),
            space_moves: 0,
            outside_spaces: Vec::new(),
            order: 0,
            tab_rooms: eyeball_im::Vector::new(),
            out: Vec::new(),
            deleted: Vec::new(),
            tab_rooms_for: Some(Tab::Outside),
            space_children: Vec::new(),
            told: crate::accounts::Told::default(),
            own_profile: None,
            most_used: Vec::new(),
            gone: Vec::new(),
            user_id: None,
        };
        for (key, name) in [(1, "general"), (2, "random")] {
            let entry = RoomEntry {
                membership: kyubi_matrix::account::rows::Membership::Joined,
                messages: 0,
                notifications: 0,
                room: RoomKey(key),
                name: name.to_owned(),
                direct: false,
                highlights: 0,
                everyone: 0,
                silent: 0,
                space: false,
                encrypted: true,
                topic: None,
                face: kyubi_matrix::account::avatars::Face::default(),
                address: "#room:example.org".to_owned(),
                direct_with: Vec::new(),
                latest: None,
            };
            model.rooms.push_back(entry.clone());
            model.tab_rooms.push_back(entry);
        }
        ws.accounts.push(model);
    });
    cx.run_until_parked();
    (workspace, cx)
}

fn message(key: u64) -> TimelineRow {
    TimelineRow {
        time: None,
        key: RowKey(key),
        sender: None,
        sender_name: "Carol".to_owned(),
        sender_id: None,
        own: false,
        send_state: SendState::Remote,
        content: RowContent::Message {
            body: format!("message {key}"),
            sent_as: SentAs::Text,
        },
        pool: None,
        source: None,
        pooled_html: None,
        fallback: None,
        poll: None,
        thread: None,
        pinned: false,
        face: kyubi_matrix::account::avatars::Face::default(),
        mention: false,
        everyone: false,
        edited: false,
        reply: None,
        reactions: Vec::new(),
        readers: Vec::new(),
    }
}

/// The focused panel.
fn focus(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> PanelId {
    cx.update(|_, cx| workspace.read(cx).layout.focused_panel())
}

/// `tab_group::ActivatePanel` focuses an unfocused group and makes the
/// panel its active tab; a panel number no panel has is refused and moves
/// nothing.
#[gpui::test]
fn activate_panel_brings_a_panel_of_another_group_forward(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    // A timeline to split, beside which the split opens a new tab.
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let first = focus(&workspace, cx);
    cx.dispatch_action(actions::SplitRight);
    cx.run_until_parked();
    let second = focus(&workspace, cx);
    assert_ne!(first, second, "the split focuses its new tab");

    cx.dispatch_action(ActivatePanel { panel: first.raw() });
    cx.run_until_parked();
    assert_eq!(focus(&workspace, cx), first, "the first group's panel");

    cx.dispatch_action(ActivatePanel { panel: u64::MAX });
    cx.run_until_parked();
    assert_eq!(focus(&workspace, cx), first, "nothing moved");
    let status = cx.update(|_, cx| workspace.read(cx).status.clone());
    assert!(
        status.is_some_and(|s| s.starts_with("Refused")),
        "the refusal is in the status line"
    );
}

/// `navigator::Select` selects the entry its interned key names, and
/// `navigator::ShowTab` shows the tab its key names; unknown keys are
/// refused and leave the selection.
#[gpui::test]
fn the_navigator_selects_an_entry_and_a_tab_by_key(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    let random = workspace.update_in(cx, |ws, window, cx| {
        ws.open_view(crate::views::ViewKind::Navigator, window, cx);
        ws.timeline_context(0, RoomKey(2)).raw()
    });
    cx.run_until_parked();
    let selection =
        |cx: &mut VisualTestContext| cx.update(|_, cx| workspace.read(cx).nav.selection);
    assert_eq!(selection(cx), 0);

    cx.dispatch_action(navigator::Select {
        entry: random,
        under: None,
    });
    cx.run_until_parked();
    assert_eq!(selection(cx), 1, "random, the second entry");

    cx.dispatch_action(navigator::Select {
        entry: u64::MAX,
        under: None,
    });
    cx.run_until_parked();
    assert_eq!(selection(cx), 1, "an unknown entry moves nothing");

    cx.dispatch_action(navigator::ShowTab {
        tab: "outside".to_owned(),
    });
    cx.run_until_parked();
    let tab = cx.update(|_, cx| workspace.read(cx).nav.tab);
    assert_eq!(tab, Tab::Outside);
    assert_eq!(selection(cx), 0, "a shown tab starts at its first entry");

    cx.dispatch_action(navigator::ShowTab {
        tab: "no-such-tab".to_owned(),
    });
    cx.run_until_parked();
    let status = cx.update(|_, cx| workspace.read(cx).status.clone());
    assert!(status.is_some_and(|s| s.starts_with("Refused")));
}

/// `timeline::SelectRow` selects a row the focused timeline lists, by its
/// interned key, and refuses one it does not list.
#[gpui::test]
fn select_row_selects_a_listed_row_of_the_focused_timeline(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    let panel = workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        let mut rows = eyeball_im::Vector::new();
        rows.push_back(message(6));
        rows.push_back(message(7));
        if let Some(model) = ws.accounts.get_mut(0) {
            model.timelines.insert(RoomKey(1), rows);
        }
        ws.layout.focused_panel().raw()
    });
    cx.run_until_parked();
    let selected = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            workspace
                .read(cx)
                .timeline_ui
                .get(&panel)
                .and_then(|u| u.selected)
        })
    };

    cx.dispatch_action(crate::accounts::SelectRow { row: 6 });
    cx.run_until_parked();
    assert_eq!(selected(cx), Some(RowKey(6)));

    cx.dispatch_action(crate::accounts::SelectRow { row: 99 });
    cx.run_until_parked();
    // What a press or a script does next is for the row it named (B615).
    assert_eq!(selected(cx), None, "an unlisted row leaves none selected");
}

/// The centre's root split, by the name its dividers' IDs carry, and its
/// weights.
fn centre_split(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> (String, Vec<u32>) {
    cx.update(|_, cx| {
        let layout = &workspace.read(cx).layout;
        let root = layout.root(Region::Centre).expect("the centre has a tree");
        match layout.node(root) {
            Some(NodeView::Split { weights, .. }) => (super::node_name(root), weights),
            _ => (String::new(), Vec::new()),
        }
    })
}

/// `tab_group::ResizeSplit`, what a divider's Increment, Decrement and
/// `SetValue` dispatch, moves weight across the divider it names through the
/// core's `resize`, which clamps it; a split name no split has, and a
/// child with no divider after it, are refused and change nothing.
#[gpui::test]
fn resize_split_moves_the_divider_it_names(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    // A timeline to split, beside which the split opens a new tab.
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    cx.dispatch_action(actions::SplitRight);
    cx.run_until_parked();
    let (split, before) = centre_split(&workspace, cx);
    assert_eq!(before.len(), 2, "two groups side by side: {before:?}");
    assert_eq!(before.iter().sum::<u32>(), WEIGHT_TOTAL);

    let resize = |split: &str, child: usize, delta: i64| ResizeSplit {
        split: split.to_owned(),
        child,
        delta,
    };
    cx.dispatch_action(resize(&split, 0, 500));
    cx.run_until_parked();
    let (_, grown) = centre_split(&workspace, cx);
    assert_eq!(grown, vec![before[0] + 500, before[1] - 500]);

    cx.dispatch_action(resize(&split, 0, -1000));
    cx.run_until_parked();
    let (_, shrunk) = centre_split(&workspace, cx);
    assert_eq!(shrunk, vec![before[0] - 500, before[1] + 500]);

    // The core clamps: the second child keeps the minimum weight.
    cx.dispatch_action(resize(&split, 0, i64::from(WEIGHT_TOTAL)));
    cx.run_until_parked();
    let (_, clamped) = centre_split(&workspace, cx);
    assert_eq!(clamped, vec![WEIGHT_TOTAL - MIN_WEIGHT, MIN_WEIGHT]);

    let refused = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).status.clone())
            .is_some_and(|s| s.starts_with("Refused"))
    };
    cx.dispatch_action(resize("999.999", 0, 500));
    cx.run_until_parked();
    assert!(refused(cx), "no split has that name");
    cx.dispatch_action(resize(&split, 1, 500));
    cx.run_until_parked();
    assert!(refused(cx), "the last child has no divider after it");
    assert_eq!(centre_split(&workspace, cx).1, clamped, "nothing moved");
}
