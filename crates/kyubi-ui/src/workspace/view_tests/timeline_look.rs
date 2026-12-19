// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of how a timeline panel looks (`timeline_view.rs`,
//! `chrome.rs`): a row's hover background, drawn as soon as the pointer
//! reaches it (bug B3); rows as wide as their panel; the selection drawn
//! only while the list holds the keys; the composer's draft and a direct
//! room's hint (D104); the room avatars on tabs; and a second panel on a
//! room, which leaves the first where it was scrolled to.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use eyeball_im::VectorDiff;
use gpui::{
    Bounds, Entity, ListOffset, Modifiers, MouseButton, Pixels, Point, TestAppContext,
    VisualTestContext, point, px,
};
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::rows::{RoomKey, TimelineRow};
use kyubi_matrix::storage::AcctId;

use super::super::Workspace;
use super::rich::Quiet;
use super::{feed, message_row, workspace};
use crate::snapshot::ModelSnap;

/// Room 1 open in a timeline panel of account 0 holding `rows`, drawn.
fn shown(
    cx: &mut TestAppContext,
    rows: Vec<TimelineRow>,
) -> (Entity<Workspace>, &mut VisualTestContext, u64) {
    let (workspace, cx) = workspace(
        cx,
        Arc::new(Quiet {
            acct: AcctId::new_random(),
        }),
    );
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    feed(
        &workspace,
        cx,
        vec![VectorDiff::Reset {
            values: rows.into_iter().collect(),
        }],
    );
    draw(cx);
    (workspace, cx, panel)
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
}

/// Where the last frame drew the inner frame of row `key` of timeline
/// panel `panel`, the element that carries the row's background.
fn frame_of(cx: &mut VisualTestContext, panel: u64, key: u64) -> Bounds<Pixels> {
    let selector: &'static str = format!("row-{panel}-{key}-frame").leak();
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("row {key} is drawn"))
}

fn move_to(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_move(at, None::<MouseButton>, Modifiers::default());
    cx.run_until_parked();
}

/// B3: the pointer that reaches a row, or leaves it, notifies the
/// workspace, so the row's hover background is drawn in the next frame
/// with nothing else asking for one; a move inside the row asks for none.
/// An own row and a mention row, which have a background of their own,
/// have a hover too.
#[gpui::test]
fn a_row_s_hover_is_drawn_as_the_pointer_reaches_it(cx: &mut TestAppContext) {
    let mut own = message_row(2, false);
    own.own = true;
    let mut mention = message_row(3, false);
    mention.mention = true;
    let (workspace, cx, panel) = shown(cx, vec![message_row(1, false), own, mention]);
    let notified = Rc::new(Cell::new(0_usize));
    let _counting = cx.update(|_, cx| {
        let notified = Rc::clone(&notified);
        cx.observe(&workspace, move |_, _| notified.set(notified.get() + 1))
    });

    let first = frame_of(cx, panel, 1).center();
    move_to(cx, first);
    draw(cx);
    let settled = notified.get();
    move_to(cx, first + point(px(3.), px(1.)));
    assert_eq!(
        notified.get(),
        settled,
        "a move inside the row repaints nothing"
    );

    for key in [2, 3] {
        let before = notified.get();
        let at = frame_of(cx, panel, key).center();
        move_to(cx, at);
        assert!(
            notified.get() > before,
            "the pointer reaching row {key} notifies the workspace"
        );
        draw(cx);
    }
}

/// D104: a row takes its panel's whole width, so a long message wraps
/// where the panel ends. With the left dock hidden the centre is the
/// window's width: at 1600 and at 1000 pixels the row ends within its
/// padding of the window's right edge, past the old 760 px measure, and the
/// narrower panel wraps the message into more lines.
#[gpui::test]
fn a_long_message_wraps_at_its_panel_s_width(cx: &mut TestAppContext) {
    use kyubi_matrix::account::rows::RowContent;
    let mut long = message_row(1, false);
    long.content = RowContent::Message {
        body: "a message long enough to wrap ".repeat(40),
    };
    let (_workspace, cx, panel) = shown(cx, vec![long]);
    cx.dispatch_action(crate::actions::ToggleDock {
        side: crate::actions::Side::Left,
    });
    let mut heights = Vec::new();
    for width in [1600., 1000.] {
        cx.simulate_resize(gpui::size(px(width), px(900.)));
        draw(cx);
        let frame = frame_of(cx, panel, 1);
        assert!(
            frame.size.width > px(760.),
            "at {width} px the row is {:?} wide",
            frame.size.width
        );
        assert!(
            frame.right() > px(width - 40.),
            "at {width} px the row ends at {:?}",
            frame.right()
        );
        heights.push(frame.size.height);
    }
    assert!(
        heights[1] > heights[0],
        "the narrower panel wraps into more lines: {heights:?}"
    );
}

/// The room panels of the window, by number.
fn room_panels(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<u64> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.layout
            .panels()
            .into_iter()
            .filter(|p| ws.panel_room(*p).is_some())
            .map(|p| p.raw())
            .collect()
    })
}

/// The selected row of timeline panel `panel` in its snapshot, and whether
/// it is drawn as selected.
fn selection(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    panel: u64,
) -> (Option<u64>, bool) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let id = ws
            .layout
            .panels()
            .into_iter()
            .find(|p| p.raw() == panel)
            .expect("the panel");
        match ws.panel_model(id, cx) {
            Some(ModelSnap::Timeline {
                selected,
                selection_shown,
                ..
            }) => (selected, selection_shown),
            other => panic!("panel {panel} is no timeline: {other:?}"),
        }
    })
}

/// A timeline's selection is drawn only while its list holds the keys: with
/// the keys in its composer, or in another panel, the row keeps its
/// selection but is not drawn as selected; back in the list it is drawn
/// where it was. `j` from no selection takes the oldest row on screen
/// (TL-18), the first of the three.
#[gpui::test]
fn the_selection_shows_only_while_the_list_has_the_keys(cx: &mut TestAppContext) {
    use gpui::Focusable as _;
    let rows = (1..=3).map(|k| message_row(k, false)).collect();
    let (workspace, cx, panel) = shown(cx, rows);
    cx.dispatch_action(crate::accounts::SelectNextRow);
    draw(cx);
    assert_eq!(
        selection(&workspace, cx, panel),
        (Some(1), true),
        "in the list"
    );

    workspace.update_in(cx, |ws, window, cx| {
        let composer = ws.composers.get(&panel).cloned().expect("a composer");
        let focus = composer.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    });
    draw(cx);
    assert_eq!(
        selection(&workspace, cx, panel),
        (Some(1), false),
        "in the composer"
    );

    // `escape` in the composer.
    cx.dispatch_action(crate::accounts::composer::Leave);
    draw(cx);
    assert_eq!(
        selection(&workspace, cx, panel),
        (Some(1), true),
        "back in the list"
    );

    cx.dispatch_action(crate::actions::OpenNavigator);
    draw(cx);
    let focused = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    assert_ne!(focused, panel, "the navigator has the keys");
    assert_eq!(
        selection(&workspace, cx, panel),
        (Some(1), false),
        "in another panel"
    );

    cx.dispatch_action(crate::actions::ActivatePanel { panel });
    draw(cx);
    assert_eq!(
        selection(&workspace, cx, panel),
        (Some(1), true),
        "back again"
    );
}

/// A second panel on a room the first shows scrolled back: opening it has
/// the actor send the timeline's rows again as a reset (`resend` in
/// `kyubi-matrix`'s actor), which every panel of the room applies. The
/// first list reads where it stood before the reset and is put back there
/// (`timeline_list.rs`), so it stays at the row and as far into it.
#[gpui::test]
fn a_second_panel_on_a_room_keeps_the_first_one_s_place(cx: &mut TestAppContext) {
    let rows = |cx: &mut VisualTestContext, workspace: &Entity<Workspace>| {
        feed(
            workspace,
            cx,
            vec![VectorDiff::Reset {
                values: (1..=200).map(|k| message_row(k, false)).collect(),
            }],
        );
        draw(cx);
    };
    let (workspace, cx, panel) = shown(cx, (1..=200).map(|k| message_row(k, false)).collect());
    let list = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            workspace
                .read(cx)
                .lists
                .list(panel)
                .cloned()
                .expect("the panel's list")
        })
    };
    list(cx).scroll_to(ListOffset {
        item_ix: 50,
        offset_in_item: px(2.),
    });
    draw(cx);
    assert!(!list(cx).is_following_tail(), "scrolled back");

    // The split shows a new-tab panel (D105), whose first entry is the
    // room; choosing it makes the second panel (D112).
    cx.dispatch_action(crate::actions::SplitRight);
    draw(cx);
    cx.dispatch_action(crate::actions::palette::Confirm);
    draw(cx);
    assert_eq!(
        room_panels(&workspace, cx).len(),
        2,
        "a second panel on the room"
    );
    // What the actor sends when the second panel opens the timeline.
    rows(cx, &workspace);
    let top = list(cx).logical_scroll_top();
    assert_eq!(
        (top.item_ix, top.offset_in_item),
        (50, px(2.)),
        "the first panel stays where it was"
    );
    assert!(
        !list(cx).is_following_tail(),
        "and does not follow the tail"
    );
}

/// D104: in a direct room the empty composer names the other people by
/// their user IDs, three at most and then how many more, and not the
/// room's address; in any other room it keeps the address. The IDs stay
/// out of the entry's `Debug`, as the address does (D92).
#[gpui::test]
fn a_direct_room_s_hint_names_its_people(cx: &mut TestAppContext) {
    let (workspace, cx, _panel) = shown(cx, vec![message_row(1, false)]);
    let hint = |cx: &mut VisualTestContext, direct: bool, with: &[&str]| {
        workspace.update(cx, |ws, _| {
            let model = ws.accounts.get_mut(0).expect("the account");
            let entry = model.rooms.get_mut(0).expect("room 1");
            entry.direct = direct;
            entry.direct_with = with.iter().map(|id| (*id).to_owned()).collect();
            let logged = format!("{:?}", model.rooms);
            assert!(!logged.contains("example.org"), "{logged}");
            Workspace::composer_hint(model, RoomKey(1))
        })
    };
    assert_eq!(
        hint(cx, true, &["@bob:example.org"]),
        "Send encrypted as Account 1 to @bob:example.org"
    );
    assert_eq!(
        hint(cx, true, &["@bob:example.org", "@eve:example.org"]),
        "Send encrypted as Account 1 to @bob:example.org and @eve:example.org"
    );
    assert_eq!(
        hint(
            cx,
            true,
            &["@a:x.org", "@b:x.org", "@c:x.org", "@d:x.org", "@e:x.org"]
        ),
        "Send encrypted as Account 1 to @a:x.org, @b:x.org, @c:x.org and 2 more"
    );
    assert_eq!(
        hint(cx, true, &[]),
        "Send encrypted as Account 1 to #room:example.org",
        "a direct room whose people are not known keeps its address"
    );
    assert_eq!(
        hint(cx, false, &[]),
        "Send encrypted as Account 1 to #room:example.org"
    );
}

/// D104: a draft stands alone in the composer, with no user ID before it:
/// the input starts where it started while the composer was empty.
#[gpui::test]
fn a_draft_has_no_user_id_before_it(cx: &mut TestAppContext) {
    use gpui::Focusable as _;
    let (workspace, cx, panel) = shown(cx, vec![message_row(1, false)]);
    workspace.update(cx, |ws, cx| {
        let model = ws.accounts.get_mut(0).expect("the account");
        model.user_id = Some("@ada:example.org".to_owned());
        cx.notify();
    });
    draw(cx);
    let selector: &'static str = format!("composer-input-{panel}").leak();
    let empty = cx.debug_bounds(selector).expect("the input is drawn");
    workspace.update_in(cx, |ws, window, cx| {
        let composer = ws.composers.get(&panel).cloned().expect("a composer");
        composer.update(cx, |state, cx| state.set_value("a draft", window, cx));
        let focus = composer.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    });
    draw(cx);
    let typed = cx.debug_bounds(selector).expect("the input is drawn");
    assert_eq!(
        typed.left(),
        empty.left(),
        "nothing stands before the draft"
    );
}

/// Whether the last frame drew the avatar `which` (`room` or `account`)
/// on the tab of panel `p`.
fn tab_avatar(cx: &mut VisualTestContext, p: u64, which: &str) -> bool {
    let selector: &'static str = format!("tab-{p}-{which}").leak();
    cx.debug_bounds(selector)
        .is_some_and(|b| b.size.width > px(0.))
}

/// Tabs lead with their room's avatar (its initials here, as the rooms
/// have no image): two rooms of one account show only the rooms', and once
/// a room of a second account joins the group every tab shows its
/// account's avatar too.
#[gpui::test]
fn tabs_lead_with_their_room_s_avatar(cx: &mut TestAppContext) {
    let quiet = || -> Arc<dyn kyubi_matrix::account::actor::AccountHandle> {
        Arc::new(Quiet {
            acct: AcctId::new_random(),
        })
    };
    let (workspace, cx) = super::workspace_of(cx, vec![quiet(), quiet()]);
    workspace.update(cx, |ws, _| {
        let model = ws.accounts.get_mut(0).expect("account 1");
        let mut second = model.rooms.get(0).cloned().expect("room 1");
        second.room = RoomKey(2);
        second.name = "random".to_owned();
        model.rooms.push_back(second);
    });
    // Each from the navigator, whose opens land in the centre's group,
    // where one from a timeline would open a group beside it.
    let open = |cx: &mut VisualTestContext, account: usize, room: u64| {
        cx.dispatch_action(crate::actions::OpenNavigator);
        cx.run_until_parked();
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_room(account, RoomKey(room), OpenKind::Target, window, cx);
        });
        draw(cx);
    };
    let groups = |cx: &mut VisualTestContext, panels: &[u64]| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let mut groups: Vec<_> = ws
                .layout
                .panels()
                .into_iter()
                .filter(|p| panels.contains(&p.raw()))
                .filter_map(|p| ws.layout.group_of(p))
                .collect();
            groups.dedup();
            groups.len()
        })
    };
    open(cx, 0, 1);
    open(cx, 0, 2);
    let one = room_panels(&workspace, cx);
    assert_eq!(one.len(), 2, "two rooms open");
    assert_eq!(groups(cx, &one), 1, "as tabs of one group");
    for p in &one {
        assert!(
            tab_avatar(cx, *p, "room"),
            "panel {p}'s tab has its room's avatar"
        );
        assert!(
            !tab_avatar(cx, *p, "account"),
            "and no account's, of one account"
        );
    }

    open(cx, 1, 1);
    let mixed = room_panels(&workspace, cx);
    assert_eq!(mixed.len(), 3, "a room of the second account joins them");
    assert_eq!(groups(cx, &mixed), 1, "in the same group");
    for p in &mixed {
        assert!(
            tab_avatar(cx, *p, "room"),
            "panel {p}'s tab has its room's avatar"
        );
        assert!(
            tab_avatar(cx, *p, "account"),
            "and its account's, as tabs mix accounts"
        );
    }
}
