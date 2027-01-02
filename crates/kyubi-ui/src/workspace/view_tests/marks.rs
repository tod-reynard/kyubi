// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of what the window marks by what is on screen and by what was
//! used last ([D491, D493 to D495, D505](../../../../../docs/architecture.md#decision-records)):
//! a dock's button, the panels beside the focused one, the title bar's way
//! back and forward, the row the keys are on and a text field's outline; and
//! of what a tab says is unread (D505).

use gpui::{Entity, Focusable as _, Modifiers, TestAppContext, VisualTestContext, point, px, size};
use kyubi_core::layout::{Axis, OpenKind, PanelId, Region, Side, Visibility};
use kyubi_core::levels::{Level, LevelFrom, RoomLevel};
use kyubi_core::thread_rules::{RoomBadge, Subscription, UnreadCounts};
use kyubi_matrix::account::actor::AccountEvent;
use kyubi_matrix::account::actor::Tab as NavTab;
use kyubi_matrix::account::rows::{RoomEntry, RoomKey};
use kyubi_matrix::account::threads::{ThreadEvent, ThreadInfo, ThreadKey};
use kyubi_settings::groups::{DirectCounts, FocusMark};

use super::super::{Workspace, labels, node_name};
use super::click;
use super::navigator::{browsing, hearing};
use crate::actions;
use crate::snapshot::ModelSnap;

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
}

/// Whether the element `name` is in the frame.
fn drawn(cx: &mut VisualTestContext, name: String) -> bool {
    cx.debug_bounds(name.leak()).is_some()
}

/// Opens room `room` as `kind` says.
fn open(ws: &Entity<Workspace>, cx: &mut VisualTestContext, room: u64, kind: OpenKind) {
    ws.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(room), kind, window, cx);
    });
    draw(cx);
}

/// In a window of any width, each press of the left dock's button changes
/// whether the dock is on screen, and the button is lit exactly while it is:
/// in a small window too, where a dock without the focus gives way, and with
/// auto-hide, which no press ends (D491).
#[gpui::test]
fn a_dock_s_button_shows_and_hides_it_at_any_width(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    let mut gave_way = false;
    for auto_hide in [false, true] {
        if auto_hide {
            cx.dispatch_action(actions::ToggleDockAutoHide {
                side: actions::Side::Left,
            });
        }
        for width in [1600., 900., 600., 480., 400., 320.] {
            cx.simulate_resize(size(px(width), px(700.)));
            open(&workspace, cx, 1, OpenKind::Target);
            let stored = |ws: &Workspace| ws.layout.dock_visibility(Region::Left);
            let mut before = drawn(cx, "region-left".to_owned());
            gave_way |= !before && workspace.read_with(cx, |ws, _| stored(ws)) == Visibility::Shown;
            for press in 0..4 {
                click(cx, "bar.dock.left");
                draw(cx);
                let now = drawn(cx, "region-left".to_owned());
                assert_ne!(now, before, "press {press} at {width}, {auto_hide}");
                before = now;
                workspace.read_with(cx, |ws, _| {
                    assert_eq!(ws.dock_is_drawn(Region::Left), now, "lit at {width}");
                    assert_eq!(stored(ws) == Visibility::AutoHide, auto_hide);
                });
            }
        }
    }
    assert!(gave_way, "a window was too small for the dock");
}

/// `dim` lays a veil over the panels beside the focused one, and over every
/// one while the focus is in a dock, a lone one too; `off` draws nothing. A
/// high-contrast theme changes none of it (D493, D414).
#[gpui::test]
fn the_other_panels_are_dimmed(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    open(&workspace, cx, 1, OpenKind::Target);
    let beside = OpenKind::Beside(Axis::Horizontal, Side::After);
    open(&workspace, cx, 2, beside);
    let veils = |cx: &mut VisualTestContext, border: FocusMark, high: bool| {
        let (focus, groups) = workspace.update(cx, |ws, cx| {
            ws.focus_mark = border;
            ws.tokens.high_contrast = high;
            cx.notify();
            let centre = ws.layout.reading_order(Region::Centre);
            (ws.layout.focus(), centre)
        });
        draw(cx);
        let mut veiled = |id| drawn(cx, format!("group-{}-veil", node_name(id)));
        let veiled: Vec<_> = groups.iter().copied().filter(|id| veiled(*id)).collect();
        assert!(!veiled.contains(&focus), "never the focused one");
        let framed = workspace.read_with(cx, |ws, _| {
            ws.group_frame(focus, None) != gpui::transparent_black()
        });
        (veiled.len(), framed)
    };
    assert_eq!(veils(cx, FocusMark::Dim, false), (1, false));
    assert_eq!(veils(cx, FocusMark::Dim, true), (1, false));
    assert_eq!(veils(cx, FocusMark::Off, false), (0, false));
    assert_eq!(veils(cx, FocusMark::Off, true), (0, false));
    assert_eq!(veils(cx, FocusMark::Accent, false), (0, true));
    cx.dispatch_action(actions::FocusDock {
        side: actions::Side::Left,
    });
    draw(cx);
    assert_eq!(veils(cx, FocusMark::Dim, false), (2, false));
    assert_eq!(veils(cx, FocusMark::Off, false), (0, false));
}

/// The one panel of a centre that is not split is dimmed while the focus is
/// in a dock, and not once it has the focus.
#[gpui::test]
fn a_lone_panel_is_dimmed_from_a_dock(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    open(&workspace, cx, 1, OpenKind::Target);
    let group = workspace.update(cx, |ws, cx| {
        ws.focus_mark = FocusMark::Dim;
        cx.notify();
        ws.layout.focus()
    });
    let veil = format!("group-{}-veil", node_name(group));
    draw(cx);
    assert!(!drawn(cx, veil.clone()), "the focused one");
    cx.dispatch_action(actions::FocusDock {
        side: actions::Side::Left,
    });
    draw(cx);
    assert!(drawn(cx, veil), "the focus is in the navigator");
}

/// A press on a veiled panel reaches what is under the veil.
#[gpui::test]
fn a_dimmed_panel_takes_the_press(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    open(&workspace, cx, 1, OpenKind::Target);
    let first = workspace.read_with(cx, |ws, _| ws.layout.focus());
    let beside = OpenKind::Beside(Axis::Horizontal, Side::After);
    open(&workspace, cx, 2, beside);
    workspace.update(cx, |ws, cx| {
        ws.focus_mark = FocusMark::Dim;
        cx.notify();
    });
    draw(cx);
    let veil: &'static str = format!("group-{}-veil", node_name(first)).leak();
    let at = cx.debug_bounds(veil).expect("the first panel is dimmed");
    cx.simulate_click(at.center(), Modifiers::default());
    draw(cx);
    assert_eq!(
        workspace.read_with(cx, |ws, _| ws.layout.focus()),
        first,
        "the press focused it"
    );
    assert!(cx.debug_bounds(veil).is_none());
}

/// The row the keys are on has its wedge after a key, not after the mouse,
/// and not while the palette has the keys; a high-contrast theme outlines
/// the row instead, whatever was used last (D495).
#[gpui::test]
fn the_row_is_marked_while_keys_are_used(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    cx.dispatch_action(actions::OpenNavigator);
    draw(cx);
    let panel = workspace.read_with(cx, |ws, _| ws.layout.focused_panel().raw());
    let marks = |cx: &mut VisualTestContext| {
        // A room's row, and its row under a space of the tree.
        let keys: Vec<u64> = workspace.update(cx, |ws, _| {
            let key = |room| ws.timeline_context(0, RoomKey(room)).raw();
            (1..30).map(key).collect()
        });
        let under = |k: &u64| [10, 11, 20].map(|s: usize| format!("{k}.under.{}", keys[s - 1]));
        let mut places: Vec<_> = keys.iter().map(u64::to_string).collect();
        places.extend(keys.iter().flat_map(under));
        places.retain(|place| drawn(cx, format!("navigator-{panel}-keys-{place}")));
        places
    };
    cx.simulate_keystrokes("j");
    draw(cx);
    let first = marks(cx);
    assert_eq!(first.len(), 1, "one row is marked");
    cx.simulate_keystrokes("j");
    draw(cx);
    assert_eq!(marks(cx).len(), 1);
    assert_ne!(marks(cx), first, "the mark moves with the keys");
    cx.simulate_mouse_move(point(px(700.), px(400.)), None, Modifiers::default());
    draw(cx);
    assert!(marks(cx).is_empty(), "the mouse takes it away");
    cx.simulate_keystrokes("k");
    draw(cx);
    assert_eq!(marks(cx), first, "the next key brings it back");
    cx.dispatch_action(actions::palette::Open);
    cx.simulate_keystrokes("a");
    draw(cx);
    assert!(marks(cx).is_empty(), "the palette has the keys");
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert_eq!(marks(cx), first);
    workspace.update(cx, |ws, cx| {
        ws.tokens.high_contrast = true;
        cx.notify();
    });
    draw(cx);
    assert!(marks(cx).is_empty(), "the outline is enough");
}

/// A text field has its outline where a key put the focus there, and not
/// where the mouse did, whatever is typed then (D495).
#[gpui::test]
fn a_field_is_outlined_when_a_key_led_there(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    open(&workspace, cx, 1, OpenKind::Target);
    let outlined = |cx: &mut VisualTestContext| {
        draw(cx);
        let (ring, border) =
            workspace.read_with(cx, |ws, _| (ws.tokens.focus_ring, ws.tokens.border));
        let now = cx.update(|_, cx| gpui_component::Theme::global(cx).colors.ring);
        assert!(now == ring || now == border);
        now == ring
    };
    let field = workspace.read_with(cx, |ws, _| {
        let panel = ws.layout.focused_panel().raw();
        ws.composers
            .get(&panel)
            .cloned()
            .expect("a room's composer")
    });
    let blur = |cx: &mut VisualTestContext| {
        cx.update(gpui::Window::blur);
        draw(cx);
    };
    let focus = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| field.read(cx).focus_handle(cx).focus(window, cx));
    };
    blur(cx);
    cx.simulate_mouse_move(point(px(700.), px(300.)), None, Modifiers::default());
    focus(cx);
    assert!(!outlined(cx), "the mouse was used last");
    cx.simulate_keystrokes("a b");
    assert!(!outlined(cx), "typing does not bring the outline");
    blur(cx);
    cx.simulate_keystrokes("f20");
    focus(cx);
    assert!(outlined(cx), "a key was used last");
    cx.simulate_mouse_move(point(px(710.), px(300.)), None, Modifiers::default());
    assert!(outlined(cx), "the mouse passing by does not take it away");
}

/// The title bar's way back and forward is grey exactly where a jump would
/// go nowhere (D494).
#[gpui::test]
fn a_jump_that_leads_nowhere_is_grey(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    open(&workspace, cx, 1, OpenKind::Target);
    open(&workspace, cx, 2, OpenKind::Target);
    let leads = |cx: &mut VisualTestContext| {
        workspace.read_with(cx, |ws, _| [true, false].map(|b| ws.layout.can_jump(b)))
    };
    assert_eq!(leads(cx), [true, false]);
    click(cx, "bar.back");
    draw(cx);
    assert!(leads(cx)[1], "forward leads back to where it was");
    for _ in 0..20 {
        click(cx, "bar.back");
    }
    assert!(!leads(cx)[0], "the first place has nothing behind it");
    let status = workspace.read_with(cx, |ws, _| ws.status.clone());
    assert_eq!(
        status.as_deref(),
        Some("Refused: there is no panel that way to go to")
    );
}

/// Where a group's tabs are of two accounts, each room's tab has the
/// account's avatar on the lower right corner of the room's, and the shown
/// one the room's colour over its first half and the account's over the
/// second. Where they are of one, the account is on neither (D496).
#[gpui::test]
fn a_tab_says_whose_the_room_is_where_accounts_mix(cx: &mut TestAppContext) {
    let (first, _) = hearing();
    let (second, _) = hearing();
    let (workspace, cx) = super::workspace_of(cx, vec![first, second]);
    workspace.update(cx, |ws, _| {
        for (model, id) in ws
            .accounts
            .iter_mut()
            .zip(["@ada:one.example", "@bea:two.example"])
        {
            model.user_id = Some(id.to_owned());
        }
    });
    let open = |cx: &mut VisualTestContext, account: usize, room: u64| {
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_room(account, RoomKey(room), OpenKind::Target, window, cx);
            // One opened from another stands beside it: into its group.
            let (group, first) = (
                ws.layout.focus(),
                ws.layout.reading_order(Region::Centre)[0],
            );
            if group != first {
                ws.edit(window, cx, |l| l.join_group(group, first, 1));
            }
        });
        draw(cx);
        workspace.read_with(cx, |ws, _| ws.layout.focused_panel().raw())
    };
    let one = open(cx, 0, 1);
    let two = open(cx, 0, 2);
    for (tab, shown) in [(one, false), (two, true)] {
        assert!(drawn(cx, format!("tab-{tab}-room")), "tab {tab}");
        assert_eq!(drawn(cx, format!("tab-{tab}-rule")), shown);
        assert!(!drawn(cx, format!("tab-{tab}-account")));
        assert!(!drawn(cx, format!("tab-{tab}-account-rule")));
    }
    let three = open(cx, 1, 1);
    let mut at = |name: String| cx.debug_bounds(name.leak()).expect("it is drawn");
    for tab in [one, two, three] {
        let (room, badge) = (
            at(format!("tab-{tab}-room")),
            at(format!("tab-{tab}-account")),
        );
        assert!(room.contains(&badge.origin), "it is on the room's");
        assert!(badge.right() > room.right() && badge.bottom() > room.bottom());
        assert!(badge.size.width < room.size.width);
    }
    let (rule, whose) = (
        at(format!("tab-{three}-rule")),
        at(format!("tab-{three}-account-rule")),
    );
    assert_eq!(rule.right(), whose.left(), "the room's half is first");
    assert!((rule.size.width - whose.size.width).abs() < px(1.));
}

/// Gives room `room` of the first account `messages` unread ones, `mentions`
/// of them for the user, and the level `level`.
fn unread(
    ws: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    room: u64,
    (messages, mentions): (u64, u64),
    level: Level,
) {
    ws.update(cx, |ws, cx| {
        let model = ws.accounts.get_mut(0).expect("the account");
        model.rooms = model
            .rooms
            .iter()
            .cloned()
            .map(|mut entry| {
                if entry.room == RoomKey(room) {
                    entry.messages = messages;
                    entry.highlights = mentions;
                }
                entry
            })
            .collect();
        let from = LevelFrom::Room;
        model
            .levels
            .insert(RoomKey(room), RoomLevel { level, from });
        cx.notify();
    });
    draw(cx);
}

/// Puts the focused group's tabs into the first group of the centre: a room
/// opened from another stands beside it.
fn join_first(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    ws.update_in(cx, |ws, window, cx| {
        let (group, first) = (
            ws.layout.focus(),
            ws.layout.reading_order(Region::Centre)[0],
        );
        if group != first {
            ws.edit(window, cx, |l| l.join_group(group, first, 1));
        }
    });
    draw(cx);
}

/// What the tab of `panel` shows, as (dot, number), and what its snapshot
/// says of it.
fn on_tab(
    ws: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    panel: u64,
) -> ((bool, bool), (bool, u64)) {
    let shown = (
        drawn(cx, format!("tab-{panel}-unread")),
        drawn(cx, format!("tab-{panel}-count")),
    );
    let marks = ws.read_with(cx, |ws, _| {
        let panels = ws.layout.panels();
        let panel = panels.into_iter().find(|p| p.raw() == panel);
        ws.panel_marks(panel.expect("the panel"))
    });
    (shown, (marks.unread, marks.count))
}

/// A room's tab has the dot or the number of its row in the room list, by
/// the room's level, whether it is the shown tab or not; what else is open
/// about the room has neither (D505).
#[gpui::test]
fn a_tab_says_what_is_unread_in_its_room(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    let focused = |cx: &mut VisualTestContext| {
        workspace.read_with(cx, |ws, _| ws.layout.focused_panel().raw())
    };
    open(&workspace, cx, 1, OpenKind::Target);
    let one = focused(cx);
    cx.dispatch_action(crate::workspace::room_info_actions::Open);
    draw(cx);
    let about = focused(cx);
    open(&workspace, cx, 2, OpenKind::Target);
    let two = focused(cx);
    assert!(one != two && about != one && about != two);
    let none = ((false, false), (false, 0));
    let dot = ((true, false), (true, 0));
    for (counts, level, wanted) in [
        ((0, 0), Level::Mentions, none),
        ((3, 0), Level::Mentions, dot),
        ((3, 0), Level::All, ((false, true), (true, 3))),
        ((3, 0), Level::Quiet, none),
        ((3, 2), Level::Quiet, ((false, true), (true, 2))),
        ((3, 2), Level::All, ((false, true), (true, 3))),
        ((3, 2), Level::Mute, none),
    ] {
        for (room, tab, other) in [(1, one, two), (2, two, one)] {
            unread(&workspace, cx, room, counts, level);
            assert_eq!(on_tab(&workspace, cx, tab), wanted, "{counts:?}");
            assert_eq!(on_tab(&workspace, cx, other), none, "the other room");
            assert_eq!(on_tab(&workspace, cx, about), none, "about the room");
            unread(&workspace, cx, room, (0, 0), level);
        }
    }
}

/// Pings of everyone count on a room's tab, a thread's and a row of the room
/// list only where they are mentions (NL-11); the room keeps its dot.
#[gpui::test]
fn pings_of_everyone_count_as_the_setting_says(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    open(&workspace, cx, 1, OpenKind::Target);
    let (room, thread) = (RoomKey(1), ThreadKey(7));
    let (tab, in_thread) = workspace.update_in(cx, |ws, window, cx| {
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, room, thread, window, cx);
        (from.raw(), ws.layout.focused_panel().raw())
    });
    join_first(&workspace, cx);
    unread(&workspace, cx, 1, (5, 3), Level::Mentions);
    let tell = |cx: &mut VisualTestContext, pings: u64, ordinary: bool| {
        workspace.update(cx, |ws, cx| {
            let entries = &mut ws.accounts[0].rooms;
            let at = entries.iter().position(|e| e.room == room).expect("listed");
            let mut entry = entries[at].clone();
            entry.everyone = pings;
            entries.set(at, entry);
            let info = ThreadInfo {
                subscription: Subscription::Subscribed,
                participated: true,
                mentioned: true,
                counts: kyubi_matrix::account::threads::Counts {
                    unread: UnreadCounts {
                        messages: 5,
                        notifications: 5,
                        mentions: 3,
                    },
                    everyone: pings,
                },
            };
            let root = None;
            let told = ThreadEvent::Info {
                room,
                thread,
                root,
                info,
            };
            ws.threads.apply(0, told);
            let rooms = ordinary.then_some(room).into_iter().collect();
            ws.account_event(0, AccountEvent::RoomMentions(rooms), cx);
        });
        draw(cx);
    };
    let number = |n| ((false, true), (true, n));
    let dot = ((true, false), (true, 0));
    for (pings, ordinary, wanted) in [
        (2, false, number(3)),
        (2, true, number(1)),
        (3, true, dot),
        (3, false, number(3)),
    ] {
        tell(cx, pings, ordinary);
        assert_eq!(on_tab(&workspace, cx, tab), wanted, "{pings} {ordinary}");
        assert_eq!(on_tab(&workspace, cx, in_thread), wanted, "the thread");
        let row = workspace.read_with(cx, |ws, _| {
            let model = &ws.accounts[0];
            let entry = model.rooms.iter().find(|e| e.room == room);
            labels::entry_badge(model, entry.expect("listed"), ws.direct_counts).mentions
        });
        assert_eq!(row, wanted.1.1, "the room list");
    }
}

/// The tab of a thread has what is unread in the thread, not in its room,
/// where the thread counts for the user; and nothing in a muted room (D505).
#[gpui::test]
fn a_thread_s_tab_has_the_marks_of_the_thread(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    open(&workspace, cx, 1, OpenKind::Target);
    let (room, thread) = (RoomKey(1), ThreadKey(7));
    let tab = workspace.update_in(cx, |ws, window, cx| {
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, room, thread, window, cx);
        ws.layout.focused_panel().raw()
    });
    join_first(&workspace, cx);
    let none = ((false, false), (false, 0));
    for (participated, mentions, level, wanted) in [
        (true, 0, Level::Mentions, ((true, false), (true, 0))),
        (false, 0, Level::Mentions, none),
        (false, 1, Level::Mentions, ((false, true), (true, 1))),
        (true, 1, Level::Mute, none),
    ] {
        unread(&workspace, cx, 1, (5, 4), level);
        workspace.update(cx, |ws, cx| {
            let info = ThreadInfo {
                subscription: Subscription::Unavailable,
                participated,
                mentioned: mentions > 0,
                counts: kyubi_matrix::account::threads::Counts {
                    unread: UnreadCounts {
                        messages: 2,
                        notifications: 2,
                        mentions,
                    },
                    everyone: 0,
                },
            };
            let root = None;
            ws.threads.apply(
                0,
                ThreadEvent::Info {
                    room,
                    thread,
                    root,
                    info,
                },
            );
            cx.notify();
        });
        draw(cx);
        assert_eq!(on_tab(&workspace, cx, tab), wanted, "{mentions} {level:?}");
    }
}

/// A collapsed group, which names one of its tabs at most, has the number of
/// all of them together, a room with two tabs counted once (D505).
#[gpui::test]
fn a_collapsed_group_adds_up_its_tabs(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    open(&workspace, cx, 1, OpenKind::Target);
    open(&workspace, cx, 2, OpenKind::Target);
    join_first(&workspace, cx);
    let (group, shown, panels) = workspace.read_with(cx, |ws, _| {
        let group = ws.layout.focus();
        let panels = ws.layout.panels();
        let in_it = panels
            .into_iter()
            .filter(|p| ws.layout.group_of(*p) == Some(group));
        (
            group,
            ws.layout.focused_panel().raw(),
            in_it.collect::<Vec<_>>(),
        )
    });
    // The group beside it has the focus, and keeps the centre expanded.
    cx.dispatch_action(actions::SplitDown);
    draw(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.edit(window, cx, |l| l.collapse(group));
    });
    unread(&workspace, cx, 1, (3, 2), Level::Mentions);
    assert!(drawn(cx, format!("strip-{shown}-count")));
    unread(&workspace, cx, 2, (3, 1), Level::Mentions);
    let sum = |cx: &mut VisualTestContext, panels: &[PanelId]| {
        workspace.read_with(cx, |ws, _| ws.group_marks(panels).mentions)
    };
    assert_eq!(sum(cx, &panels), 3);
    let twice: Vec<PanelId> = panels.iter().chain(&panels).copied().collect();
    assert_eq!(sum(cx, &twice), 3, "each room once");
    unread(&workspace, cx, 1, (3, 0), Level::Mentions);
    unread(&workspace, cx, 2, (0, 0), Level::Mentions);
    assert!(drawn(cx, format!("strip-{shown}-unread")));
    assert!(!drawn(cx, format!("strip-{shown}-count")));
}

/// A collapsed group that holds a room and a thread of it counts the
/// thread's unread replies once: the room's number has them (D1240).
#[gpui::test]
fn a_collapsed_group_counts_a_thread_with_its_room(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    open(&workspace, cx, 1, OpenKind::Target);
    let (room, thread) = (RoomKey(1), ThreadKey(7));
    let (of_room, of_thread) = workspace.update_in(cx, |ws, window, cx| {
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, room, thread, window, cx);
        (from, ws.layout.focused_panel())
    });
    unread(&workspace, cx, 1, (2, 1), Level::Mentions);
    let counts = kyubi_matrix::account::threads::Counts {
        unread: UnreadCounts {
            messages: 1,
            notifications: 1,
            mentions: 1,
        },
        everyone: 0,
    };
    let info = ThreadInfo {
        subscription: Subscription::Unavailable,
        participated: true,
        mentioned: true,
        counts,
    };
    workspace.update(cx, |ws, cx| {
        let root = None;
        let event = ThreadEvent::Info {
            room,
            thread,
            root,
            info,
        };
        ws.threads.apply(0, event);
        cx.notify();
    });
    draw(cx);
    let sum = |panels: &[PanelId]| {
        let marks = workspace.read_with(cx, |ws, _| ws.group_marks(panels));
        (marks.unread, marks.count)
    };
    assert_eq!(sum(&[of_thread]), (true, 1), "by itself");
    assert_eq!(sum(&[of_room]), (true, 1));
    assert_eq!(sum(&[of_room, of_thread]), (true, 1), "not two");
}

/// The account rail has the number of what notifies in the account, a dot
/// where only other messages are unread, and nothing for a room that is muted
/// (D1241). Its name and the snapshot say the same.
#[gpui::test]
fn the_account_rail_has_a_number_or_a_dot(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    let panel = workspace.read_with(cx, |ws, _| ws.layout.focused_panel());
    for (mentions, level, number, dot) in [
        (0, Level::Mentions, 0, true),
        (2, Level::Mentions, 2, false),
        (2, Level::All, 5, false),
        (0, Level::Quiet, 0, false),
        (2, Level::Mute, 0, false),
    ] {
        unread(&workspace, cx, 1, (5, mentions), level);
        unread(&workspace, cx, 2, (0, 0), level);
        let said = format!("{mentions} {level:?}");
        let part = |what: &str| format!("rail-{}-1-{what}", panel.raw());
        assert_eq!(drawn(cx, part("count")), number > 0, "{said}");
        assert_eq!(drawn(cx, part("unread")), dot, "{said}");
        let snap = cx.update(|_, cx| workspace.read(cx).panel_model(panel, cx));
        let Some(ModelSnap::Navigator { rail, .. }) = snap else {
            panic!("no navigator");
        };
        let unread = dot || number > 0;
        assert_eq!((rail[0].count, rail[0].unread), (number, unread), "{said}");
    }
}

/// The number of a direct chat has a mention's look wherever it is counted: on
/// its row, its tab, the rail's tab of direct chats and the account. Not where
/// the user wants it as other rooms', where the chat is muted, or for a room
/// that is none (D1245). The numbers stay, and so does what is said of them.
#[gpui::test]
fn a_direct_chat_s_number_looks_like_a_mention(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    open(&workspace, cx, 1, OpenKind::Target);
    let tab = workspace.read_with(cx, |ws, _| ws.layout.focused_panel());
    for (direct, counts, level, count, called) in [
        (true, DirectCounts::Mention, Level::All, 3, true),
        (true, DirectCounts::Same, Level::All, 3, false),
        (false, DirectCounts::Mention, Level::All, 3, false),
        (true, DirectCounts::Mention, Level::Mentions, 0, false),
        (true, DirectCounts::Mention, Level::Mute, 0, false),
    ] {
        workspace.update(cx, |ws, cx| {
            ws.direct_counts = counts;
            let model = ws.accounts.get_mut(0).expect("the account");
            let marked = |mut entry: RoomEntry| {
                entry.direct = direct && entry.room == RoomKey(1);
                entry
            };
            model.rooms = model.rooms.iter().cloned().map(marked).collect();
            cx.notify();
        });
        unread(&workspace, cx, 1, (3, 0), level);
        unread(&workspace, cx, 2, (0, 0), level);
        workspace.read_with(cx, |ws, _| {
            let said = format!("{direct} {counts:?} {level:?}");
            let model = &ws.accounts[0];
            let entry = model.rooms.iter().find(|e| e.room == RoomKey(1));
            let row = labels::entry_badge(model, entry.expect("listed"), ws.direct_counts);
            let own = ws.panel_marks(tab);
            let group = ws.group_marks(&[tab]);
            for (place, marks) in [("row", row), ("tab", own), ("group", group)] {
                let got = (marks.count, marks.mentions, marks.called);
                assert_eq!(got, (count, 0, called), "{place}: {said}");
            }
            assert_eq!(ws.account_looks_called(0), called, "account: {said}");
            assert_eq!(ws.account_count(0), count, "account: {said}");
            if direct {
                let marked = ws.marked_rooms(0);
                let chats = ws.pinned_mark(0, &marked, NavTab::Direct);
                assert_eq!((chats.count, chats.called), (count, called), "rail: {said}");
            }
        });
    }
}

/// The account rail marks an account with an open tab only where the user
/// wants it, and then on the other side than what is unread (D1246). Its name
/// says it either way.
#[gpui::test]
fn the_rail_marks_open_accounts_where_asked_for(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    let panel = workspace.read_with(cx, |ws, _| ws.layout.focused_panel());
    unread(&workspace, cx, 1, (5, 0), Level::Mentions);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(2), OpenKind::Target, window, cx);
    });
    draw(cx);
    let part = |what: &str| -> &'static str { format!("rail-{}-1-{what}", panel.raw()).leak() };
    for wanted in [false, true] {
        workspace.update(cx, |ws, cx| {
            for model in &mut ws.accounts {
                model.navigator.open_account_dot = wanted;
            }
            cx.notify();
        });
        draw(cx);
        let open = cx.debug_bounds(part("presence"));
        assert_eq!(open.is_some(), wanted);
        let unread = cx
            .debug_bounds(part("unread"))
            .expect("something is unread");
        if let Some(open) = open {
            assert!(open.right() < unread.left(), "{open:?} {unread:?}");
        }
    }
}

/// A screen reader hears the marks after the tab's name, in the words of the
/// room list.
#[test]
fn a_tab_s_label_ends_with_its_marks() {
    let label = |unread, mentions| {
        let marks = RoomBadge {
            unread,
            count: mentions,
            mentions,
            called: mentions > 0,
        };
        Workspace::with_marks("general - bot".to_owned(), marks)
    };
    assert_eq!(label(false, 0), "general - bot");
    assert_eq!(label(true, 0), "general - bot, unread");
    assert_eq!(label(true, 1), "general - bot, 1 mention");
    assert_eq!(label(true, 4), "general - bot, 4 mentions");
}
