// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of how a timeline panel looks (`timeline_view.rs`,
//! `chrome.rs`): a row's hover background, drawn as soon as the pointer
//! reaches it (bug B3); rows as wide as their panel; the selection drawn
//! only while the list holds the keys; the composer's draft and a direct
//! room's hint (D104); the room avatars on tabs; a second panel on a
//! room, which leaves the first where it was scrolled to; the
//! identifiers drawn in the monospace face (D123); and a row's head on one
//! baseline, with the time at its right edge and the user ID cut only
//! where the row has no room for it (D125).

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use eyeball_im::VectorDiff;
use gpui::{
    Bounds, Entity, ListOffset, Modifiers, MouseButton, Pixels, Point, TestAppContext,
    VisualTestContext, point, px,
};
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::room_info::{RoomDetails, RoomInfoEvent};
use kyubi_matrix::account::rows::{RoomKey, RowKey, TimelineRow};
use kyubi_matrix::account::topic::Topic;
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
    use kyubi_matrix::account::rows::{RowContent, SentAs};
    let mut long = message_row(1, false);
    long.content = RowContent::Message {
        body: "a message long enough to wrap ".repeat(40),
        sent_as: SentAs::Text,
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

/// `ctrl-up` and `ctrl-down` in the composer select the newest message, and
/// go on from there among the messages (D860, D863; the panel modifier's
/// arrows on macOS). The reply they leave behind waits in the composer,
/// where one press of `escape` would have cleared it.
#[gpui::test]
fn ctrl_and_an_arrow_leave_the_composer_for_the_messages(cx: &mut TestAppContext) {
    use gpui::Focusable as _;
    let rows = (1..=4).map(|k| message_row(k, false)).collect();
    let (workspace, cx, panel) = shown(cx, rows);
    let mac = crate::keymap::host_os() == gpui::OperatingSystem::Mac;
    let arrow = |to: &str| format!("ctrl-{}{to}", if mac { "alt-" } else { "" });
    let press = |cx: &mut VisualTestContext, to: &str| {
        cx.simulate_keystrokes(&arrow(to));
        draw(cx);
    };
    let write = |cx: &mut VisualTestContext| {
        cx.dispatch_action(crate::accounts::FocusComposer);
        draw(cx);
    };
    let replying = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ui = workspace.read(cx).timeline_ui.get(&panel);
            ui.is_some_and(|ui| ui.reply_to.is_some())
        })
    };
    write(cx);
    press(cx, "up");
    assert_eq!(selection(&workspace, cx, panel), (Some(4), true));
    press(cx, "up");
    assert_eq!(selection(&workspace, cx, panel), (Some(3), true));
    press(cx, "down");
    assert_eq!(selection(&workspace, cx, panel), (Some(4), true));

    cx.dispatch_action(crate::accounts::Reply);
    draw(cx);
    assert!(replying(cx));
    let writing = workspace.update_in(cx, |ws, window, cx| {
        let composer = ws.composers.get(&panel).expect("a composer");
        composer.read(cx).focus_handle(cx).is_focused(window)
    });
    assert!(writing, "a reply is written in the composer");
    press(cx, "up");
    assert_eq!(selection(&workspace, cx, panel), (Some(4), true));
    assert!(replying(cx), "the reply waits");
}

/// Scrolled far up with an old message selected, `ctrl-up` from the composer
/// goes to the newest and shows it; `escape` takes the newest message on
/// screen and scrolls nothing; and `g b` leads back to the old one, and
/// again to where it came from (D863).
#[gpui::test]
fn the_composer_is_left_for_what_is_on_screen(cx: &mut TestAppContext) {
    let rows = (1..=200).map(|k| message_row(k, false)).collect();
    let (workspace, cx, panel) = shown(cx, rows);
    let list = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let list = workspace.read(cx).lists.list(panel).cloned();
            list.expect("the panel's list")
        })
    };
    let press = |cx: &mut VisualTestContext, keys: &str| {
        cx.simulate_keystrokes(keys);
        draw(cx);
    };
    let write = |cx: &mut VisualTestContext| {
        cx.dispatch_action(crate::accounts::FocusComposer);
        draw(cx);
    };
    // The last message in view, by its key, which is its place from 1.
    let last_seen = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).lists.screen_of(panel))
            .map(|(_, end)| end as u64)
    };
    let mac = crate::keymap::host_os() == gpui::OperatingSystem::Mac;
    let up = if mac { "ctrl-alt-up" } else { "ctrl-up" };

    write(cx);
    press(cx, "escape");
    assert_eq!(selection(&workspace, cx, panel), (Some(200), true));
    assert!(list(cx).is_following_tail(), "the end stays in view");
    press(cx, "g b");
    assert_eq!(
        selection(&workspace, cx, panel),
        (Some(200), true),
        "nothing was selected before"
    );

    press(cx, "g g");
    assert_eq!(selection(&workspace, cx, panel), (Some(1), true));
    write(cx);
    let before = list(cx).logical_scroll_top();
    press(cx, "escape");
    let seen = last_seen(cx).expect("the rows on screen");
    assert!((2..100).contains(&seen), "{seen}");
    assert_eq!(selection(&workspace, cx, panel), (Some(seen), true));
    let after = list(cx).logical_scroll_top();
    assert_eq!(
        (after.item_ix, after.offset_in_item),
        (before.item_ix, before.offset_in_item),
        "nothing scrolls"
    );
    press(cx, "g b");
    assert_eq!(selection(&workspace, cx, panel), (Some(1), true));
    press(cx, "g b");
    assert_eq!(selection(&workspace, cx, panel), (Some(seen), true));

    write(cx);
    press(cx, up);
    assert_eq!(selection(&workspace, cx, panel), (Some(200), true));
    assert!(list(cx).is_following_tail(), "and shows it");
    press(cx, up);
    assert_eq!(selection(&workspace, cx, panel), (Some(199), true));
    press(cx, "g b");
    assert_eq!(selection(&workspace, cx, panel), (Some(seen), true));
}

/// A timeline's selection is drawn only while its list holds the keys: with
/// the keys in its composer, or in another panel, the row keeps its
/// selection but is not drawn as selected; back from the other panel it is
/// drawn where it was, and from the composer the newest on screen is
/// selected (D863). `j` from no selection takes the oldest row on screen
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
        (Some(3), true),
        "back in the list, on the newest on screen (D863)"
    );

    cx.dispatch_action(crate::actions::OpenNavigator);
    draw(cx);
    let focused = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    assert_ne!(focused, panel, "the navigator has the keys");
    assert_eq!(
        selection(&workspace, cx, panel),
        (Some(3), false),
        "in another panel"
    );

    // Not by its tab, which would give the keys to the composer (D964).
    cx.dispatch_action(crate::actions::ToggleDockFocus);
    draw(cx);
    assert_eq!(
        selection(&workspace, cx, panel),
        (Some(3), true),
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

/// A row from a sender whose display name is `name` and whose user ID is
/// `id`, or who set no display name where `name` is `None`.
fn sent_by(key: u64, name: Option<&str>, id: &str) -> TimelineRow {
    let mut row = message_row(key, false);
    row.sender = Some(kyubi_matrix::account::rows::UserKey(40 + key));
    row.sender_name = name.unwrap_or(id).to_owned();
    row.sender_id = name.map(|_| id.to_owned());
    row
}

/// D123: a sender line draws the display name and then the user ID in the
/// monospace face, on the name's line; a sender who set no display name
/// has the user ID alone, in the monospace face too. Only the drawn text
/// carries the ID (D92, D25): a label names that sender as having no
/// display name, and the panel's snapshot holds no user ID. The test
/// platform draws every face alike, so the face is read from the parts the
/// line is drawn from, and the order from where they are drawn.
#[gpui::test]
fn a_sender_line_draws_the_user_id_after_the_name_in_monospace(cx: &mut TestAppContext) {
    use super::super::timeline_view::{SenderPart, sender_parts};
    use crate::accounts::{UNNAMED_SENDER, sender_label};
    use crate::assets::MONO;
    let named = sent_by(1, Some("Carol"), "@carol:example.org");
    let unnamed = sent_by(2, None, "@rn0:example.org");
    assert_eq!(
        sender_parts(&named),
        [
            SenderPart::Name("Carol"),
            SenderPart::Id {
                id: "@carol:example.org",
                alone: false
            }
        ]
    );
    assert_eq!(
        sender_parts(&unnamed),
        [SenderPart::Id {
            id: "@rn0:example.org",
            alone: true
        }]
    );
    let faces = || -> Vec<Option<gpui::SharedString>> {
        let parts = [sender_parts(&named), sender_parts(&unnamed)].concat();
        parts.into_iter().map(SenderPart::family).collect()
    };
    let mono = || Some(MONO.into());
    assert_eq!(faces(), [None, mono(), mono()]);
    // They follow the font of code (D1009).
    crate::theme::fonts::pretend_installed(&["Example Mono"]);
    let wanted = kyubi_settings::groups::AppearanceFonts {
        code: "Example Mono".to_owned().try_into().expect("a font's name"),
        ..Default::default()
    };
    cx.update(|cx| crate::theme::fonts::set(&wanted, &[None, None, None], cx));
    let example = || Some("Example Mono".into());
    assert_eq!(faces(), [None, example(), example()]);
    cx.update(|cx| {
        crate::theme::fonts::set(
            &kyubi_settings::groups::AppearanceFonts::default(),
            &[None, None, None],
            cx,
        )
    });
    assert_eq!(sender_label(&named), "Carol");
    assert_eq!(sender_label(&unnamed), UNNAMED_SENDER);

    let (workspace, cx, panel) = shown(cx, vec![named, unnamed]);
    let drawn = |cx: &mut VisualTestContext, what: &str| {
        let selector: &'static str = format!("row-{panel}-{what}").leak();
        cx.debug_bounds(selector)
    };
    let name = drawn(cx, "1-name").expect("the name is drawn");
    let id = drawn(cx, "1-user-id").expect("the user ID is drawn");
    assert!(
        id.left() >= name.right(),
        "the user ID {id:?} stands after the name {name:?}"
    );
    assert!(
        id.top() < name.bottom() && name.top() < id.bottom(),
        "the user ID {id:?} is on the name's line {name:?}"
    );
    assert!(
        drawn(cx, "2-user-id").is_some(),
        "the lone user ID is drawn"
    );
    assert!(drawn(cx, "2-name").is_none(), "no display name is drawn");
    let snapshot = cx.update(|_, cx| format!("{:?}", workspace.read(cx).snapshot(cx)));
    for id in ["@carol", "@rn0", "example.org"] {
        assert!(!snapshot.contains(id), "{id} in {snapshot}");
    }
}

/// How far a drawn box's width may stand from the text it holds: layout
/// rounds each edge of a box to a whole pixel. Baselines are not compared
/// with it: they are compared exactly, as device pixel rows.
const SNAP: f32 = 1.;

/// Where the last frame drew `what` of row `key` in timeline panel `panel`.
fn head_part(
    cx: &mut VisualTestContext,
    panel: u64,
    key: u64,
    what: &str,
) -> Option<Bounds<Pixels>> {
    let selector: &'static str = format!("row-{panel}-{key}-{what}").leak();
    cx.debug_bounds(selector)
}

/// The device pixel row the last frame painted the baseline of `what` in
/// row `key` on, as the test build records it from the laid-out line GPUI
/// paints (`head_line::probes`).
fn painted_row(panel: u64, key: u64, what: &str) -> f32 {
    super::super::head_line::probes::row(&format!("row-{panel}-{key}-{what}"))
        .unwrap_or_else(|| panic!("row {key}'s {what} is painted"))
}

/// D125, bug B82: the name, both halves of the user ID, the time and a
/// mark of a row's head have their baselines painted on one device pixel
/// row, for a named sender and one without a display name, at scale
/// factors 1, 1.25, 1.5 and 2, at four text sizes and in a wide panel and
/// a narrow one. Rows are whole device pixels and compared exactly: a text
/// one pixel off fails. The time stands at the head's right edge, after the
/// sender line (D703).
#[gpui::test]
fn a_row_head_paints_one_baseline_row_with_the_time_at_its_right_edge(cx: &mut TestAppContext) {
    let mut named = sent_by(1, Some("Carol"), "@carol:example.org");
    named.time = Some(1_766_000_000_000);
    named.edited = true;
    let mut alone = sent_by(2, None, "@rn0:example.org");
    alone.time = Some(1_766_000_000_000);
    let (_workspace, cx, panel) = shown(cx, vec![named, alone]);
    let texts: [(u64, &[&str]); 2] = [
        (1, &["name", "user-id-local", "user-id-server", "time"]),
        (2, &["user-id-local", "user-id-server", "time"]),
    ];
    for scale in [1., 1.25, 1.5, 2.] {
        for rem in [16., 13., 18.5, 22.] {
            for width in [1600., 640.] {
                cx.simulate_scale_factor_change(scale);
                cx.update(|window, _| window.set_rem_size(px(rem)));
                cx.simulate_resize(gpui::size(px(width), px(900.)));
                super::super::head_line::probes::clear();
                draw(cx);
                let case = format!("at scale {scale}, {rem} px a rem, {width} px wide");
                for (key, parts) in texts {
                    let rows: Vec<(&str, f32)> = parts
                        .iter()
                        .map(|what| (*what, painted_row(panel, key, what)))
                        .collect();
                    let (_, first) = rows[0];
                    for (what, row) in &rows {
                        assert!(
                            row.total_cmp(&first).is_eq(),
                            "{case}, row {key}'s {what} has its baseline on device row {row}, not {first}: {rows:?}"
                        );
                    }
                    let head = head_part(cx, panel, key, "head").expect("the head is drawn");
                    let time = head_part(cx, panel, key, "time").expect("the time is drawn");
                    let line =
                        head_part(cx, panel, key, "sender").expect("the sender line is drawn");
                    assert!(
                        (f32::from(head.right()) - f32::from(time.right())).abs() <= SNAP,
                        "{case}, row {key}'s time {time:?} ends the head {head:?}"
                    );
                    assert!(
                        time.left() > line.right(),
                        "{case}, row {key}'s time {time:?} stands after the sender line {line:?}"
                    );
                }
            }
        }
    }
    cx.simulate_scale_factor_change(2.);
    cx.update(|window, _| window.set_rem_size(px(16.)));
}

/// D135, D703: a row the SDK gives a red or a grey shield draws it at its
/// right edge, on its first line, a row another account decrypted draws that
/// account's, and a row without one draws none. The shields stand in one
/// column, that of a row without a head (D264) too.
#[gpui::test]
fn the_shields_stand_in_one_column(cx: &mut TestAppContext) {
    use kyubi_matrix::account::rows::{RowSource, Shield};
    let source = |shield| {
        Some(Arc::new(RowSource {
            original: Some(Arc::from(r#"{"type":"m.room.message"}"#)),
            latest_edit: None,
            encrypted: true,
            shield,
            shared: None,
            html: None,
            caption_html: None,
            addressed: None,
            image: None,
            file: None,
            utd: None,
            replaces: kyubi_matrix::account::edits::Replaces::Nothing,
            unsent: None,
            emoji: Arc::default(),
        }))
    };
    let mut red = sent_by(1, Some("Carol"), "@carol:example.org");
    red.time = Some(1_766_000_000_000);
    red.source = source(Shield::Red("unsigned device"));
    let mut grey = sent_by(2, Some("Dan"), "@dan:example.org");
    grey.time = Some(1_766_000_000_000);
    grey.source = source(Shield::Grey("authenticity not guaranteed"));
    let mut none = sent_by(3, Some("Erin"), "@erin:example.org");
    none.time = Some(1_766_000_000_000);
    none.source = source(Shield::None);
    // A row another account decrypted has no source of this account's
    // own: its shield is the decrypting account's view.
    let mut pooled = sent_by(4, Some("Fay"), "@fay:example.org");
    pooled.time = Some(1_766_000_000_000);
    pooled.pool = Some(kyubi_matrix::account::rows::RowPool::Shown {
        by: AcctId::new_random(),
        room: RoomKey(1),
        shield: Shield::Red("unsigned device"),
    });
    let mut follows = sent_by(5, Some("Fay"), "@fay:example.org");
    (follows.sender, follows.time) = (pooled.sender, pooled.time);
    follows.source = source(Shield::Red("unsigned device"));
    let (_workspace, cx, panel) = shown(cx, vec![red, grey, none, pooled, follows]);
    assert!(
        head_part(cx, panel, 5, "head").is_none(),
        "it goes on from 4"
    );
    let first = head_part(cx, panel, 1, "shield").expect("the shield is drawn");
    for key in [1, 2, 4, 5] {
        let shield = head_part(cx, panel, key, "shield").expect("the shield is drawn");
        let time = head_part(cx, panel, key, "time").expect("the time is drawn");
        assert!(
            shield.left() >= time.right(),
            "row {key}'s shield {shield:?} stands after its time {time:?}"
        );
        assert!(
            (f32::from(first.left()) - f32::from(shield.left())).abs() <= SNAP,
            "row {key}'s shield {shield:?} stands under the first {first:?}"
        );
        assert!(
            shield.top() < time.bottom() && time.top() < shield.bottom(),
            "row {key}'s shield {shield:?} is on its time's line {time:?}"
        );
    }
    assert!(
        head_part(cx, panel, 3, "shield").is_none(),
        "a row without a shield draws none"
    );
}

/// Bug B86: the user ID follows the display name at one gap, the same for
/// a name of 1, 2, 10 or 40 characters in a wide panel, and every name
/// starts at the same place. A name narrower than the name's least width
/// is not padded out to it.
#[gpui::test]
fn a_user_id_follows_its_name_at_one_gap_whatever_the_name_s_length(cx: &mut TestAppContext) {
    let long = "abcdefghij".repeat(4);
    let names = ["A", "Bo", "Carolinexy", long.as_str()];
    let rows: Vec<TimelineRow> = names
        .iter()
        .zip(1_u64..)
        .map(|(name, key)| {
            let mut row = sent_by(key, Some(name), &format!("@user{key}:example.org"));
            row.time = Some(1_766_000_000_000);
            row
        })
        .collect();
    let (_workspace, cx, panel) = shown(cx, rows);
    cx.simulate_resize(gpui::size(px(1600.), px(900.)));
    draw(cx);
    let mut gaps = Vec::new();
    let mut starts = Vec::new();
    for (name, key) in names.iter().zip(1_u64..) {
        let drawn = head_part(cx, panel, key, "name").expect("the name is drawn");
        let id = head_part(cx, panel, key, "user-id").expect("the user ID is drawn");
        let gap = f32::from(id.left()) - f32::from(drawn.right());
        assert!(
            (gap - 6.).abs() < 0.01,
            "a {}-character name is followed by its user ID {gap} px on, not 6: {drawn:?}, {id:?}",
            name.len()
        );
        // The test platform draws a character 0.6 of its size wide.
        let whole = f32::from(u16::try_from(name.len()).unwrap_or(u16::MAX)) * 0.6 * 13.;
        assert!(
            (f32::from(drawn.size.width) - whole).abs() <= SNAP,
            "a {}-character name is drawn {} px wide, its own width {whole}",
            name.len(),
            f32::from(drawn.size.width)
        );
        gaps.push(gap);
        starts.push(f32::from(drawn.left()));
    }
    assert!(
        gaps.iter().all(|gap| gap.total_cmp(&gaps[0]).is_eq()),
        "one gap for every name: {gaps:?}"
    );
    assert!(
        starts.iter().all(|at| at.total_cmp(&starts[0]).is_eq()),
        "every name starts at one place: {starts:?}"
    );
}

/// LT-23, LT-27, bug B84: a dock that yields to the centre's least width
/// draws no frame, and the centre takes its width. One text unit more than
/// the left dock and the centre's least width need, the dock is drawn; one
/// less, it is not, and a row's head starts where the dock stood.
#[gpui::test]
fn a_yielded_dock_leaves_its_width_to_the_centre(cx: &mut TestAppContext) {
    use kyubi_core::layout::{CENTRE_MIN_EM, Region};
    let (workspace, cx, panel) = shown(cx, vec![message_row(1, false)]);
    let left = cx.update(|_, cx| workspace.read(cx).layout.dock_size(Region::Left));
    let em = 16.;
    let units = u16::try_from(left + CENTRE_MIN_EM).expect("dock sizes are small");
    let room = f32::from(units) * em;
    cx.update(|window, _| window.set_rem_size(px(em)));
    cx.simulate_resize(gpui::size(px(room + em), px(900.)));
    draw(cx);
    assert!(
        cx.debug_bounds("region-left").is_some(),
        "with room for it, the left dock is drawn"
    );
    cx.simulate_resize(gpui::size(px(room - em), px(900.)));
    draw(cx);
    assert!(
        cx.debug_bounds("region-left").is_none(),
        "a yielded left dock draws no frame"
    );
    let head = head_part(cx, panel, 1, "head").expect("the head is drawn");
    let dock = f32::from(u16::try_from(left).expect("dock sizes are small")) * em;
    assert!(
        f32::from(head.left()) < dock,
        "the centre takes the yielded dock's width: the head starts at {head:?}"
    );
}

/// D125, bug B83, as a property over seeded draws of display names, user
/// IDs and window widths: a user ID is cut only where its row has no room
/// for it. The name's least width is 40 pixels, or its own width where
/// that is less (B86). Where the name and the whole ID fit the sender line,
/// neither is cut; where only the name's least width and the whole ID fit,
/// the name gives way and the ID is whole; otherwise the ID takes the line
/// less the name's least width and the gap, its localpart shortens and its
/// server part stays whole. The test platform draws every character 0.6 of its
/// size wide, so the widths of the whole texts are known.
#[gpui::test]
fn a_user_id_is_cut_only_where_its_row_has_no_room_for_it(cx: &mut TestAppContext) {
    const LETTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let mut state = 0x6B79_7562_6921_0125_u64;
    let mut draw_below = |n: usize| -> usize {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(state >> 33).unwrap_or(0) % n
    };
    let mut word = |least: usize, most: usize| -> String {
        let len = least + draw_below(most - least + 1);
        (0..len)
            .map(|_| char::from(LETTERS[draw_below(LETTERS.len())]))
            .collect()
    };
    let senders: Vec<(String, String, String)> = (0..12)
        .map(|_| (word(1, 24), word(1, 32), format!("{}.org", word(1, 20))))
        .collect();
    let rows: Vec<TimelineRow> = senders
        .iter()
        .zip(1_u64..)
        .map(|((name, local, host), key)| {
            let mut row = sent_by(key, Some(name), &format!("@{local}:{host}"));
            row.time = Some(1_766_000_000_000);
            row
        })
        .collect();
    let (_workspace, cx, panel) = shown(cx, rows);
    let wide = |chars: usize, size: f32| {
        // Each character is 0.6 of its size wide at 16 pixels a rem.
        f32::from(u16::try_from(chars).unwrap_or(u16::MAX)) * 0.6 * size
    };
    let mut cut_somewhere = false;
    let mut whole_somewhere = false;
    for width in [1800., 1300., 1000., 820., 700., 600., 480., 400.] {
        cx.simulate_resize(gpui::size(px(width), px(1600.)));
        draw(cx);
        for ((name, local, host), key) in senders.iter().zip(1_u64..) {
            let size = |cx: &mut VisualTestContext, what: &str| {
                let bounds = head_part(cx, panel, key, what)
                    .unwrap_or_else(|| panic!("row {key}'s {what} is drawn"));
                f32::from(bounds.size.width)
            };
            let line = size(cx, "sender");
            let (name_at, local_at, server_at) = (
                size(cx, "name"),
                size(cx, "user-id-local"),
                size(cx, "user-id-server"),
            );
            let name_whole = wide(name.len(), 13.);
            let least = name_whole.min(40.);
            let local_whole = wide(local.len() + 1, 10.);
            let server_whole = wide(host.len() + 1, 10.);
            let id_whole = local_whole + server_whole;
            // A row within a pixel of either edge is left out: rounding
            // decides it, not the order in which the parts give way.
            if [name_whole + 6. + id_whole, least + 6. + id_whole]
                .iter()
                .any(|edge| (edge - line).abs() < SNAP)
            {
                continue;
            }
            let case = format!(
                "at {width} px, row {key} ({} + {} + {}) in a line {line} wide: name {name_at}, localpart {local_at}, server {server_at}",
                name.len(),
                local.len(),
                host.len()
            );
            assert!(
                (server_at - server_whole).abs() <= SNAP,
                "the server part stays whole, {case}"
            );
            assert!(local_at <= local_whole + SNAP, "{case}");
            assert!(
                name_at >= least - SNAP,
                "the name keeps its least width, {case}"
            );
            if name_whole + 6. + id_whole <= line {
                assert!(
                    (local_at - local_whole).abs() <= SNAP && (name_at - name_whole).abs() <= SNAP,
                    "nothing is cut where it all fits, {case}"
                );
                whole_somewhere = true;
            } else if least + 6. + id_whole <= line {
                assert!(
                    (local_at - local_whole).abs() <= SNAP,
                    "the name gives way before the ID, {case}"
                );
            } else {
                assert!(
                    (local_at + server_at - (line - least - 6.).max(server_whole)).abs()
                        <= 2. * SNAP,
                    "the ID takes the line less the name's least width and the gap, {case}"
                );
                cut_somewhere = true;
            }
        }
    }
    assert!(
        whole_somewhere && cut_somewhere,
        "the draws hold rows that fit and rows that do not"
    );
}

/// D124: a sender's user ID with a Cyrillic `а` where a Latin `a` would be
/// is drawn with that character escaped, so its localpart is as wide as
/// `@mU+0430ra`, while an ASCII user ID is drawn as it is; neither the ID
/// nor its escape reaches the snapshot.
#[gpui::test]
fn a_look_alike_user_id_is_drawn_escaped_in_its_row(cx: &mut TestAppContext) {
    let look_alike = sent_by(1, Some("Mara"), "@m\u{430}ra:example.org");
    let ascii = sent_by(2, Some("Mara"), "@mara:example.org");
    let (workspace, cx, panel) = shown(cx, vec![look_alike, ascii]);
    cx.simulate_resize(gpui::size(px(1600.), px(900.)));
    draw(cx);
    let local = |cx: &mut VisualTestContext, key: u64| {
        let bounds = head_part(cx, panel, key, "user-id-local")
            .unwrap_or_else(|| panic!("row {key}'s localpart is drawn"));
        f32::from(bounds.size.width)
    };
    // Each character of a user ID beside a name is 6 pixels wide.
    let (escaped, plain) = (local(cx, 1), local(cx, 2));
    assert!(
        (escaped - 10. * 6.).abs() <= SNAP,
        "the look-alike's localpart is drawn as `@mU+0430ra`: {escaped}"
    );
    assert!(
        (plain - 5. * 6.).abs() <= SNAP,
        "the ASCII localpart is drawn as `@mara`: {plain}"
    );
    let snapshot = cx.update(|_, cx| format!("{:?}", workspace.read(cx).snapshot(cx)));
    for text in ["U+0430", "\u{430}", "example.org"] {
        assert!(!snapshot.contains(text), "{text} in {snapshot}");
    }
}

/// D123: the composer's hint draws each identifier it names in the
/// monospace face and nothing else: the room's address, the account's user
/// ID once it is known but not its label, and each person of a direct room
/// but not the words between them.
#[gpui::test]
fn the_composer_s_hint_draws_its_identifiers_in_monospace(cx: &mut TestAppContext) {
    let (workspace, cx, _panel) = shown(cx, vec![message_row(1, false)]);
    let mono = |cx: &mut VisualTestContext| {
        workspace.update(cx, |ws, _| {
            let model = ws.accounts.get_mut(0).expect("the account");
            let parts = Workspace::composer_hint_parts(
                super::super::timeline_view::ComposerPlace::Timeline,
                model,
                RoomKey(1),
            );
            parts
                .ids
                .iter()
                .filter_map(|r| parts.text.get(r.clone()))
                .map(ToOwned::to_owned)
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(mono(cx), ["#room:example.org"]);
    workspace.update(cx, |ws, _| {
        let model = ws.accounts.get_mut(0).expect("the account");
        model.user_id = Some("@ada:example.org".to_owned());
        let entry = model.rooms.get_mut(0).expect("room 1");
        entry.direct = true;
        entry.direct_with = vec!["@bob:example.org".to_owned(), "@eve:example.org".to_owned()];
    });
    assert_eq!(
        mono(cx),
        ["@ada:example.org", "@bob:example.org", "@eve:example.org"]
    );
}

/// D130: the composer's hint wraps between words only. At every width,
/// each identifier it names stands on one line, with its server part
/// whole and inside the hint; one that does not fit at the end of a line
/// starts the next, and its localpart is cut short only where the
/// identifier, with the space after it, fills a whole line.
#[gpui::test]
fn the_composer_s_hint_never_splits_an_identifier(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, vec![message_row(1, false)]);
    let own = "@averyverylonglocalpartindeed:example.net";
    let people = ["@bob:example.org", "@eve:example.org"];
    workspace.update(cx, |ws, cx| {
        let model = ws.accounts.get_mut(0).expect("the account");
        model.user_id = Some(own.to_owned());
        let entry = model.rooms.get_mut(0).expect("room 1");
        entry.direct = true;
        entry.direct_with = people.iter().map(|id| (*id).to_owned()).collect();
        cx.notify();
    });
    let hint = format!("kyubi.panel.timeline.{panel}.composer-hint");
    let bounds = |cx: &mut VisualTestContext, what: String| {
        let selector: &'static str = what.leak();
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"))
    };
    // Each character of the hint, 12 pixels high, is 7.2 pixels wide.
    let wide = |chars: usize| 7.2 * f32::from(u16::try_from(chars).unwrap_or(u16::MAX));
    let (mut wrapped, mut cut) = (false, false);
    for width in [1600., 900., 640., 480., 400., 320.] {
        cx.simulate_resize(gpui::size(px(width), px(900.)));
        draw(cx);
        let whole = bounds(cx, hint.clone());
        for (n, id) in std::iter::once(own).chain(people).enumerate() {
            let case = format!("ID {n} at {width} px");
            let (local_text, server_text) = id.split_at(id.find(':').unwrap_or(id.len()));
            let at = bounds(cx, format!("{hint}-id-{n}"));
            let local = bounds(cx, format!("{hint}-id-{n}-local"));
            let server = bounds(cx, format!("{hint}-id-{n}-server"));
            assert!(
                (f32::from(server.size.width) - wide(server_text.len())).abs() <= SNAP,
                "the server part is whole, {case}"
            );
            for part in [local, server] {
                assert!(
                    f32::from(part.top() - at.top()).abs() <= SNAP
                        && f32::from(part.size.height - at.size.height).abs() <= SNAP,
                    "both halves stand on the identifier's one line, {case}"
                );
            }
            assert!(
                at.right() <= whole.right() + px(SNAP) && at.left() >= whole.left() - px(SNAP),
                "the identifier lies inside the hint, {case}"
            );
            if f32::from(local.size.width) < wide(local_text.len()) - SNAP {
                // The word holds the identifier and the space after it.
                assert!(
                    f32::from(at.left() - whole.left()).abs() <= SNAP
                        && f32::from(whole.right() - at.right()) <= wide(1) + SNAP,
                    "a localpart is cut only where its identifier fills a line, {case}"
                );
                cut = true;
            }
            wrapped |= f32::from(at.top() - whole.top()) > SNAP;
        }
    }
    assert!(wrapped, "some width moves an identifier to the next line");
    assert!(cut, "some width is narrower than the longest identifier");
}

/// A platform whose monospace face is as wide as `code` says and whose other
/// faces are as `text` says, against the one the tests get, which has one
/// width for all. The app's own monospace face is the wider one.
struct TwoWidths {
    text: f32,
    code: f32,
}

impl TwoWidths {
    fn of(&self, id: gpui::FontId) -> f32 {
        if id == WIDE { self.code } else { self.text }
    }
}

/// A monospace face as wide as the tests' usual one, and narrower others.
const NARROW_TEXT: TwoWidths = TwoWidths {
    text: 0.75,
    code: 1.,
};

/// The number of the monospace face in [`TwoWidths`].
const WIDE: gpui::FontId = gpui::FontId(1);

impl gpui::PlatformTextSystem for TwoWidths {
    fn add_fonts(&self, _: Vec<std::borrow::Cow<'static, [u8]>>) -> anyhow::Result<()> {
        Ok(())
    }
    fn all_font_names(&self) -> Vec<String> {
        Vec::new()
    }
    fn font_id(&self, font: &gpui::Font) -> anyhow::Result<gpui::FontId> {
        Ok(if font.family == crate::assets::MONO {
            WIDE
        } else {
            gpui::FontId(2)
        })
    }
    fn font_metrics(&self, id: gpui::FontId) -> gpui::FontMetrics {
        gpui::NoopTextSystem.font_metrics(id)
    }
    fn typographic_bounds(
        &self,
        id: gpui::FontId,
        glyph: gpui::GlyphId,
    ) -> anyhow::Result<Bounds<f32>> {
        gpui::NoopTextSystem.typographic_bounds(id, glyph)
    }
    fn advance(&self, id: gpui::FontId, glyph: gpui::GlyphId) -> anyhow::Result<gpui::Size<f32>> {
        let mut advance = gpui::NoopTextSystem.advance(id, glyph)?;
        advance.width *= self.of(id);
        Ok(advance)
    }
    fn glyph_for_char(&self, id: gpui::FontId, c: char) -> Option<gpui::GlyphId> {
        gpui::NoopTextSystem.glyph_for_char(id, c)
    }
    fn glyph_raster_bounds(
        &self,
        params: &gpui::RenderGlyphParams,
    ) -> anyhow::Result<Bounds<gpui::DevicePixels>> {
        gpui::NoopTextSystem.glyph_raster_bounds(params)
    }
    fn rasterize_glyph(
        &self,
        params: &gpui::RenderGlyphParams,
        bounds: Bounds<gpui::DevicePixels>,
    ) -> anyhow::Result<(gpui::Size<gpui::DevicePixels>, Vec<u8>)> {
        gpui::NoopTextSystem.rasterize_glyph(params, bounds)
    }
    /// A line with any monospace text in it is as wide as if all of it were.
    fn layout_line(&self, text: &str, size: Pixels, runs: &[gpui::FontRun]) -> gpui::LineLayout {
        let mut line = gpui::NoopTextSystem.layout_line(text, size, runs);
        let code = runs.iter().any(|run| run.font_id == WIDE);
        line.width *= if code { self.code } else { self.text };
        line
    }
    fn recommended_rendering_mode(
        &self,
        id: gpui::FontId,
        size: Pixels,
    ) -> gpui::TextRenderingMode {
        gpui::NoopTextSystem.recommended_rendering_mode(id, size)
    }
}

/// B499: where the composer's hint cuts a localpart short, it says so with
/// an ellipsis that lies inside its box. GPUI looks for the place to cut in
/// the face around the text: in the narrower sans face the localpart seemed
/// to fit, and lost its last characters at the edge without a mark, so the
/// hint named an address nobody has.
#[gpui::test]
fn a_cut_address_in_the_composer_s_hint_says_so(cx: &mut TestAppContext) {
    let mut cx =
        TestAppContext::build_with_text_system(cx.dispatcher.clone(), None, Arc::new(NARROW_TEXT));
    let (workspace, cx, panel) = shown(&mut cx, vec![message_row(1, false)]);
    let own = "@averyverylonglocalpartindeed:example.net";
    let localpart = own.split_at(own.find(':').unwrap_or(own.len())).0;
    workspace.update(cx, |ws, cx| {
        ws.accounts.get_mut(0).expect("the account").user_id = Some(own.to_owned());
        cx.notify();
    });
    let hint = format!("kyubi.panel.timeline.{panel}.composer-hint");
    let selector: &'static str = format!("{hint}-id-0-local").leak();
    let (mut whole, mut cut) = (0, 0);
    for width in (300..1000).step_by(10) {
        super::super::head_line::probes::clear();
        cx.simulate_resize(gpui::size(
            px(f32::from(u16::try_from(width).unwrap_or(0))),
            px(900.),
        ));
        draw(cx);
        let room = f32::from(cx.debug_bounds(selector).expect("a localpart").size.width);
        let at = workspace.update(cx, |ws, _| {
            let model = ws.accounts.first().expect("the account");
            Workspace::composer_hint_parts(
                super::super::timeline_view::ComposerPlace::Timeline,
                model,
                RoomKey(1),
            )
            .user
            .start
        });
        let drawn = super::super::head_line::probes::text(&format!("{hint}-at-{at}"))
            .expect("the localpart is painted");
        let chars = f32::from(u16::try_from(drawn.chars().count()).unwrap_or(u16::MAX));
        assert!(
            7.2 * chars <= room + SNAP,
            "{drawn:?} lies inside its {room} px at {width} px"
        );
        if drawn == localpart {
            whole += 1;
        } else {
            assert!(drawn.ends_with('\u{2026}'), "{drawn:?} at {width} px");
            cut += 1;
        }
    }
    assert!(whole > 0 && cut > 0, "{whole} whole, {cut} cut");
}

/// B1772: a message without a head has its time between the message's left
/// edge and its text in every code font, and every message's text starts at
/// one place. A font at least as narrow as an avatar allows moves nothing.
#[gpui::test]
fn a_time_beside_a_message_keeps_its_place_in_a_wide_font(cx: &mut TestAppContext) {
    use super::super::timeline_view::{AVATAR_GAP, SENDER_AVATAR};
    for (code, moved) in [
        (0.8, false),
        (1., false),
        (1.25, false),
        (1.7, true),
        (3., true),
    ] {
        let widths = TwoWidths { text: 1., code };
        let mut cx =
            TestAppContext::build_with_text_system(cx.dispatcher.clone(), None, Arc::new(widths));
        let rows = [1, 2, 3].map(|key| {
            let mut row = sent_by(key, Some("Carol"), "@carol:example.org");
            row.time = Some(1_766_000_000_000);
            row.sender = Some(kyubi_matrix::account::rows::UserKey(1));
            row
        });
        let (_workspace, cx, panel) = shown(&mut cx, rows.into());
        for rem in [16., 20.] {
            cx.update(|window, _| window.set_rem_size(px(rem)));
            draw(cx);
            let scale = rem / 16.;
            let first = head_part(cx, panel, 1, "words").expect("the text").left();
            let avatar = head_part(cx, panel, 1, "avatar").expect("an avatar");
            let margin = f32::from(first - avatar.left()) / scale;
            let usual = SENDER_AVATAR + AVATAR_GAP;
            let case = format!("{code} at rem {rem}: {margin}, usually {usual}");
            assert_eq!(margin > usual + SNAP, moved, "{case}");
            assert!(margin >= usual - SNAP, "{case}");
            for key in [2, 3] {
                assert!(head_part(cx, panel, key, "avatar").is_none());
                let frame = frame_of(cx, panel, key);
                cx.simulate_mouse_move(frame.center(), None, Modifiers::default());
                draw(cx);
                let words = head_part(cx, panel, key, "words").expect("the text");
                let time = head_part(cx, panel, key, "time-words").expect("the time");
                assert!(
                    f32::from(words.left() - first).abs() <= SNAP,
                    "{case}: row {key}'s text starts at {words:?}"
                );
                assert!(
                    time.left() >= avatar.left() - px(SNAP)
                        && time.right() <= words.left() - px((AVATAR_GAP - SNAP) * scale),
                    "{case}: row {key}'s time {time:?} before {words:?}"
                );
                assert!(time.size.height <= px(24. * scale), "{case}: one line");
            }
        }
    }
}

/// D123: where identifiers stand in a drawn text, for the monospace face:
/// every place each stands, in order, and of two that overlap the one that
/// starts first, or the longer, so a longer look-alike is drawn whole. A
/// sender line's user ID parts at its first colon, so the server part
/// stays whole where the localpart gives way.
#[test]
fn identifiers_are_found_where_they_stand_in_a_text() {
    use super::super::id_words::id_halves;
    use super::super::navigator_view::id_ranges;
    assert_eq!(
        id_halves("@carol:example.org:8448"),
        ("@carol", ":example.org:8448")
    );
    assert_eq!(id_halves("@carol"), ("@carol", ""));
    let text = "as @a:x.org, not @a:x.org.evil";
    assert_eq!(
        id_ranges(text, &["@a:x.org", "@a:x.org.evil", ""]),
        [3..11, 17..30]
    );
    assert_eq!(
        id_ranges("Account 1", &[]),
        Vec::<std::ops::Range<usize>>::new()
    );
}

/// A sender's avatar spans the two lines every message has: its top is
/// the head's, and its bottom the first body line's, so a one-line
/// message's row is no taller than its avatar and its two lines. At two
/// text sizes the avatar and the lines grow together.
#[gpui::test]
fn a_sender_s_avatar_spans_the_head_and_the_first_body_line(cx: &mut TestAppContext) {
    let (_workspace, cx, panel) = shown(cx, vec![message_row(1, false)]);
    for rem in [16., 20.] {
        cx.update(|window, _| window.set_rem_size(px(rem)));
        draw(cx);
        let avatar = head_part(cx, panel, 1, "avatar").expect("the avatar is drawn");
        let head = head_part(cx, panel, 1, "head").expect("the head is drawn");
        let frame = frame_of(cx, panel, 1);
        let side = super::super::timeline_view::SENDER_AVATAR * rem / 16.;
        assert!(
            (f32::from(avatar.size.height) - side).abs() <= SNAP,
            "at rem {rem} the avatar is {:?} high, not {side}",
            avatar.size.height
        );
        assert!(
            (f32::from(avatar.top()) - f32::from(head.top())).abs() <= SNAP,
            "at rem {rem} the avatar's top {:?} is the head's {:?}",
            avatar.top(),
            head.top()
        );
        // The frame's padding is 6 design pixels above and below its content.
        let content_bottom = f32::from(frame.bottom()) - 6. * rem / 16.;
        assert!(
            (f32::from(avatar.bottom()) - content_bottom).abs() <= SNAP,
            "at rem {rem} the avatar ends at {:?}, the message's one line at {content_bottom}",
            avatar.bottom()
        );
    }
}

/// D133: every text a person wrote that a room's panel, its tab, the
/// status line and the navigator draw goes through the emoji module, so
/// its emoji take the face the setting names and not the one the system
/// falls back to (B94, B165). The name over a reply's quote was one that
/// did not. The test platform draws every face alike, so this reads which
/// texts the module was given.
#[gpui::test]
fn every_written_text_of_a_room_is_drawn_with_the_chosen_emoji(cx: &mut TestAppContext) {
    use crate::emoji::drawn;
    use kyubi_matrix::account::rows::{
        QuoteShown, QuoteText, Reaction, ReplyPreview, RowContent, SentAs,
    };
    const FLAG: &str = "\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}";
    let mut row = sent_by(1, Some("Sender \u{1f607}"), "@carol:example.org");
    row.content = RowContent::Message {
        body: "body \u{1f389}".to_owned(),
        sent_as: SentAs::Text,
    };
    row.reply = Some(Arc::new(ReplyPreview {
        shown: QuoteShown::Own,
        sender: Some(kyubi_matrix::account::rows::UserKey(77)),
        sender_name: "Replied \u{2728}".to_owned(),
        text: Some(QuoteText::Said("quoted \u{1f919}".to_owned())),
        ..ReplyPreview::default()
    }));
    row.reactions = vec![Reaction {
        key: FLAG.to_owned(),
        count: 1,
        own: false,
        people: Vec::new(),
        image: None,
    }];
    let (workspace, cx, _panel) = shown(cx, vec![row]);
    workspace.update(cx, |ws, cx| {
        let model = ws.accounts.get_mut(0).expect("the account");
        let mut entry = model.rooms.get(0).cloned().expect("the room");
        entry.name = "Room \u{1f3e0}".to_owned();
        model.rooms.set(0, entry);
        let details = RoomDetails {
            topic: Topic::plain("Topic \u{1f4cc}"),
            ..super::search::details()
        };
        let event = RoomInfoEvent::Read {
            room: RoomKey(1),
            details: Some(Box::new(details)),
        };
        ws.room_info_event(0, event, cx);
        ws.status = Some("Said \u{1f44d}".into());
        cx.notify();
    });
    cx.run_until_parked();
    let _before = drawn::take();
    draw(cx);
    let drawn = drawn::take();
    for text in [
        "Sender \u{1f607}",
        "body \u{1f389}",
        "Replied \u{2728}",
        "quoted \u{1f919}",
        FLAG,
        "Room \u{1f3e0}",
        "Topic \u{1f4cc}",
        "Said \u{1f44d}",
    ] {
        assert!(drawn.contains(text), "{text:?} is not among {drawn:?}");
    }
}

/// D264: a message that continues the same person's message above it has no
/// avatar and no head, and pointing at it, which shows its time and its
/// buttons, moves nothing. When another person's message comes to stand
/// between the two, it has them.
#[gpui::test]
fn successive_messages_of_one_person_have_one_head(cx: &mut TestAppContext) {
    let said = |key: u64, by: u64| {
        let mut row = message_row(key, false);
        row.sender = Some(kyubi_matrix::account::rows::UserKey(by));
        row.time = Some(1_766_000_000_000 + key * 1_000);
        row
    };
    let (workspace, cx, panel) = shown(cx, vec![said(1, 7), said(2, 7), said(3, 7)]);
    let part = |cx: &mut VisualTestContext, key: u64, what: &str| {
        let selector: &'static str = format!("row-{panel}-{key}-{what}").leak();
        cx.debug_bounds(selector)
    };
    for (key, head) in [(1, true), (2, false), (3, false)] {
        for what in ["avatar", "head"] {
            assert_eq!(part(cx, key, what).is_some(), head, "{what} of row {key}");
        }
    }
    let frames = |cx: &mut VisualTestContext| [1, 2, 3].map(|key| frame_of(cx, panel, key));
    let before = frames(cx);
    assert!(before[1].size.height < before[0].size.height);
    assert_eq!(before[0].bottom(), before[1].top(), "one block");
    move_to(cx, before[1].center());
    draw(cx);
    assert_eq!(frames(cx), before, "pointing at a row moves nothing");
    // B710: the pointed row's buttons are on the row, where the pointer
    // gets to them; those of the row the keys are on leave its words clear.
    let buttons: &'static str = format!("row-buttons-{panel}-2").leak();
    let pointed = cx.debug_bounds(buttons).expect("the pointed row's buttons");
    let middle = before[1].center().y;
    assert!(pointed.top() < middle && pointed.bottom() > middle, "on it");
    workspace.update(cx, |ws, cx| {
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(3));
        cx.notify();
    });
    cx.simulate_keystrokes("k");
    draw(cx);
    let keyed = cx
        .debug_bounds(buttons)
        .expect("the selected row's buttons");
    let words = before[1].top() + px(10.);
    assert!(keyed.bottom() < words, "clear of the message's words");

    feed(
        &workspace,
        cx,
        vec![VectorDiff::Insert {
            index: 1,
            value: said(4, 8),
        }],
    );
    draw(cx);
    for (key, head) in [(1, true), (4, true), (2, true), (3, false)] {
        assert_eq!(
            part(cx, key, "avatar").is_some(),
            head,
            "avatar of row {key}"
        );
    }
}

/// D265: a panel scrolled away from its newest message has a button back to
/// it, and none at the end. A click goes there and follows new messages
/// again.
#[gpui::test]
fn a_button_leads_back_to_the_newest_message(cx: &mut TestAppContext) {
    let rows = (1..=60).map(|key| message_row(key, false)).collect();
    let (workspace, cx, panel) = shown(cx, rows);
    let button: &'static str = format!("kyubi.panel.timeline.{panel}.newest").leak();
    assert_eq!(cx.debug_bounds(button), None, "at the newest message");
    workspace.update(cx, |ws, cx| {
        let list = ws.lists.list(panel).expect("the panel's list");
        list.pause_following_tail();
        list.scroll_to(ListOffset {
            item_ix: 3,
            offset_in_item: px(0.),
        });
        cx.notify();
    });
    draw(cx);
    // The first frame at the new place measures the rows; the next knows
    // where the list stands.
    workspace.update(cx, |_, cx| cx.notify());
    draw(cx);
    let at = cx.debug_bounds(button).expect("scrolled away").center();
    let writing = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            let ws = workspace.read(cx);
            ws.composers
                .get(&panel)
                .is_some_and(|c| gpui::Focusable::focus_handle(c.read(cx), cx).is_focused(window))
        })
    };
    cx.dispatch_action(crate::accounts::FocusComposer);
    cx.run_until_parked();
    assert!(writing(cx));
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
    workspace.update(cx, |_, cx| cx.notify());
    draw(cx);
    assert_eq!(cx.debug_bounds(button), None, "gone again");
    assert!(writing(cx), "the composer keeps the keys");
    assert!(workspace.update(cx, |ws, _| ws.lists.at_tail(panel)));
    assert!(frame_of(cx, panel, 60).size.height > px(0.));
}

/// With `alt` held the wheel goes five times as far through the messages,
/// and the next scroll without it as far as ever (D862).
#[gpui::test]
fn alt_and_the_wheel_scroll_faster(cx: &mut TestAppContext) {
    let rows = (1..=200).map(|k| message_row(k, false)).collect();
    let (workspace, cx, panel) = shown(cx, rows);
    // How far the end is, since rows above the view are only guessed at.
    let from_end = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let list = workspace.read(cx).lists.list(panel).cloned();
            let list = list.expect("the panel's list");
            let end = list.max_offset_for_scrollbar().y;
            f32::from(end + list.scroll_px_offset_for_scrollbar().y)
        })
    };
    let at = cx.update(|_, cx| {
        let list = workspace.read(cx).lists.list(panel).cloned();
        list.expect("the panel's list").viewport_bounds().center()
    });
    let mut scrolled = |modifiers: Modifiers| {
        let before = from_end(cx);
        cx.simulate_event(gpui::ScrollEvent {
            position: at,
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(40.))),
            modifiers,
            ..gpui::ScrollEvent::default()
        });
        draw(cx);
        from_end(cx) - before
    };
    let plain = Modifiers::default();
    let ways = [plain, Modifiers::alt(), plain].map(&mut scrolled);
    for (way, expected) in ways.into_iter().zip([40., 200., 40.]) {
        assert!((way - expected).abs() < 1., "{ways:?}");
    }
}

/// The built-in Floating Cards theme (D1008): each message lies on a card of
/// its own, in one colour and with round corners, as far from the next one
/// as the theme says, also where they come from one person; and a user who
/// says otherwise has none.
#[gpui::test]
fn messages_lie_on_cards_of_their_own(cx: &mut TestAppContext) {
    use super::super::stage_tests::Config;
    use crate::settings::SettingsGlobal;

    let theme = r#""appearance.colours.theme": "floating-cards""#;
    for (more, cards) in [
        ("", true),
        (r#", "appearance.shape.message_cards": false"#, false),
    ] {
        let config = Config::new(&[]);
        config.write("settings.jsonc", &format!("{{ {theme}{more} }}"));
        let settings = config.load();
        cx.update(|cx| cx.set_global(SettingsGlobal(settings)));
        let rows = (1..=3).map(|key| message_row(key, false)).collect();
        let (workspace, cx, panel) = shown(cx, rows);
        workspace.update_in(cx, Workspace::apply_appearance);
        draw(cx);
        let frames = [1, 2, 3].map(|key| frame_of(cx, panel, key));
        let gaps = [0, 1].map(|at| f32::from(frames[at + 1].top() - frames[at].bottom()));
        let (quads, _, scale) = crate::paint::redraw(cx);
        let ground = |frame: &Bounds<Pixels>| {
            let quads = quads.iter().filter(|q| q.bounds == frame.scale(scale));
            quads.map(|q| q.corner_radii.top_left.0).fold(0., f32::max)
        };
        let round = frames.iter().map(ground).fold(f32::MAX, f32::min);
        if cards {
            assert!(gaps.iter().all(|gap| (gap - 6.).abs() < 1.), "{gaps:?}");
            assert!((round / scale - 10.).abs() < 0.1, "{round}");
        } else {
            assert!(gaps.iter().all(|gap| *gap < 5.), "{gaps:?}");
            assert!(round < 0.1, "{round}");
        }
    }
}
