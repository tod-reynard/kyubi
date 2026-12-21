// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of identity colours ([D116, D117](../../../../../docs/architecture.md#decision-records)):
//! each element that names an account, a room or a space takes its colour
//! where its own switch is on and keeps the theme's where it is off, the
//! defaults, the focused panel's border, round avatars drawn without a
//! ring, and the rails' chosen account and space marked without one
//! (D127). An account's elements follow its user ID whichever of its facts
//! comes first, and are neutral before it is known (bug B87).
//!
//! What GPUI's test scene holds is quads, so the elements drawn as a tile,
//! a bar or a ring are checked in the frame. A name is text, whose colour
//! the scene does not hold: those elements are checked through the switch
//! the drawing code asks ([`Workspace::identity`]) and the snapshot.

use gpui::{Hsla, TestAppContext, VisualTestContext};
use kyubi_core::layout::{Axis, OpenKind, Side};
use kyubi_matrix::account::actor::AccountState;
use kyubi_matrix::account::avatars::{Face, Profile, seed as id_seed};
use kyubi_matrix::account::rows::{RoomEntry, RoomKey, SpaceTab};
use kyubi_settings::groups::{FocusBorder, IdentityColours};

use super::super::identity::{self, Element, NEUTRAL_FRAME};
use super::super::{PanelKind, Workspace};
use super::message_row;
use super::navigator::{browsing, hearing, painted_over};
use crate::views::ViewKind;

/// The account's user ID, whose seed is its colour's.
const USER: &str = "@ada:example.org";
/// The other seeds, whole degrees far apart on the wheel: the space's, the
/// subspace's, room 1's, room 2's and a sender's.
const SPACE: u64 = 240;
const SUBSPACE: u64 = 120;
const ROOM: u64 = 0;
const OTHER_ROOM: u64 = 180;
const SENDER: u64 = 300;

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
}

/// Whether two colours are one, whatever the opacity they are drawn at.
fn same(a: Hsla, b: Hsla) -> bool {
    (a.h - b.h).abs() < 1e-4 && (a.s - b.s).abs() < 1e-4 && (a.l - b.l).abs() < 1e-4
}

/// The border colours painted exactly over the element `selector` names,
/// of quads that have a border.
fn bordered_over(cx: &mut VisualTestContext, selector: &'static str) -> Vec<Hsla> {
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
            .filter(|q| q.border_widths.left.0 > 0.)
            .map(|q| q.border_color)
            .collect()
    })
}

/// The widths of the borders painted exactly over the element `selector`
/// names.
fn borders_over(cx: &mut VisualTestContext, selector: &'static str) -> Vec<f32> {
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
            .flat_map(|q| {
                let w = q.border_widths;
                [w.top.0, w.right.0, w.bottom.0, w.left.0]
            })
            .collect()
    })
}

/// Gives the browsed account, its rooms, its space and a sender their
/// seeds, and its own profile.
fn seed(workspace: &gpui::Entity<Workspace>, cx: &mut VisualTestContext) {
    let seeded = |room: u64| match room {
        1 => Some(ROOM),
        2 => Some(OTHER_ROOM),
        10 => Some(SPACE),
        11 => Some(SUBSPACE),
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
            model.own_profile = Some(Profile {
                display_name: Some("Ada".to_owned()),
                user_id: USER.to_owned(),
                face: Face {
                    avatar: None,
                    seed: id_seed(USER),
                },
            });
            let mut row = message_row(1, false);
            row.face.seed = SENDER;
            model
                .timelines
                .insert(RoomKey(1), std::iter::once(row).collect());
        }
        cx.notify();
    });
    cx.run_until_parked();
}

/// The navigator's panel.
fn navigator(workspace: &gpui::Entity<Workspace>, cx: &mut VisualTestContext) -> u64 {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.layout
            .panels()
            .into_iter()
            .find(|p| ws.panel_kind(*p) == PanelKind::View(ViewKind::Navigator))
            .map_or(0, |p| p.raw())
    })
}

/// The panel that shows room `room` of account 0's timeline.
fn timeline(workspace: &gpui::Entity<Workspace>, cx: &mut VisualTestContext, room: u64) -> u64 {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.layout
            .panels()
            .into_iter()
            .find(|p| ws.panel_kind(*p) == PanelKind::Timeline(0, RoomKey(room)))
            .map_or(0, |p| p.raw())
    })
}

/// A browsing workspace whose centre group has rooms 2 and 1 as tabs, room
/// 1 active and shown, each opened from the navigator.
fn opened(cx: &mut TestAppContext) -> (gpui::Entity<Workspace>, &mut VisualTestContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    seed(&workspace, cx);
    for room in [2, 1] {
        cx.dispatch_action(crate::actions::OpenNavigator);
        cx.run_until_parked();
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_room(0, RoomKey(room), OpenKind::Target, window, cx);
        });
        draw(cx);
    }
    (workspace, cx)
}

/// Each element drawn as a tile, a bar or a dot takes its identity colour
/// with its own switch on, every other off, and keeps the theme's with
/// every switch on but its own (D116). A fallback avatar whose switch is
/// off is a plain raised tile, an account's too (D127).
#[gpui::test]
fn each_switch_colours_its_element_alone(cx: &mut TestAppContext) {
    let (workspace, cx) = opened(cx);
    let nav = navigator(&workspace, cx);
    let (one, two) = (timeline(&workspace, cx, 1), timeline(&workspace, cx, 2));
    assert!(one != 0 && two != 0, "both rooms are open");
    let (room_ctx, sub_ctx, hashed, raised) = workspace.update(cx, |ws, _| {
        let room_ctx = ws.timeline_context(0, RoomKey(1)).raw();
        let sub_ctx = ws.timeline_context(0, RoomKey(11)).raw();
        let hashed = [id_seed(USER), SPACE, SUBSPACE, ROOM, OTHER_ROOM, SENDER]
            .map(|seed| ws.tokens.hashed(seed));
        (room_ctx, sub_ctx, hashed, ws.tokens.surface_raised)
    });
    let [account, space, subspace, room, other_room, sender] = hashed;
    let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let cases: Vec<(Element, &'static str, Hsla)> = vec![
        (
            Element::AccountRailAvatar,
            leak(format!("rail-{nav}-1-avatar")),
            account,
        ),
        (
            Element::AccountRailPresence,
            leak(format!("rail-{nav}-1-presence")),
            account,
        ),
        (
            Element::AccountRailIndicator,
            leak(format!("rail-{nav}-1-indicator")),
            account,
        ),
        (
            Element::SpaceRailAvatar,
            leak(format!("navigator-{nav}-space-0")),
            space,
        ),
        (
            Element::SpaceRailIndicator,
            leak(format!("navtab-{nav}-10-indicator")),
            space,
        ),
        (
            Element::RoomListSpaceAvatar,
            leak(format!("navigator-{nav}-head-avatar")),
            space,
        ),
        (
            Element::RoomListSubspaceAvatar,
            leak(format!("navigator-{nav}-avatar-{sub_ctx}")),
            subspace,
        ),
        (
            Element::RoomListAvatar,
            leak(format!("navigator-{nav}-avatar-{room_ctx}")),
            room,
        ),
        (
            Element::RoomListIndicator,
            leak(format!("navigator-{nav}-edge-{room_ctx}")),
            room,
        ),
        (Element::TabAvatar, leak(format!("tab-{one}-room")), room),
        (
            Element::TabAvatar,
            leak(format!("tab-{two}-room")),
            other_room,
        ),
        (Element::TabIndicator, leak(format!("tab-{one}-rule")), room),
        (
            Element::TitleBarAvatar,
            leak(format!("timeline-header-{one}-avatar")),
            room,
        ),
        (
            Element::TitleBarAccent,
            leak(format!("timeline-header-{one}-accent")),
            room,
        ),
        (
            Element::ComposerAccent,
            leak(format!("composer-{one}-accent")),
            account,
        ),
        (
            Element::ComposerAvatar,
            leak(format!("composer-{one}-avatar")),
            account,
        ),
        (
            Element::TimelineAvatars,
            leak(format!("row-{one}-1-avatar")),
            sender,
        ),
    ];
    for (element, selector, want) in cases {
        let key = element.key();
        workspace.update(cx, |ws, cx| {
            ws.identity_colours = identity::only(element, true);
            cx.notify();
        });
        draw(cx);
        let on = painted_over(cx, selector);
        assert!(
            on.iter().any(|c| same(*c, want)),
            "{key} on: {selector} is in its colour, {on:?}"
        );
        workspace.update(cx, |ws, cx| {
            ws.identity_colours = identity::only(element, false);
            cx.notify();
        });
        draw(cx);
        let off = painted_over(cx, selector);
        assert!(
            !off.iter().any(|c| same(*c, want)),
            "{key} off: {selector} keeps the theme's colour, {off:?}"
        );
        if key.ends_with("_avatar") {
            assert!(
                off.iter().any(|c| same(*c, raised)),
                "{key} off: {selector} is a plain tile, {off:?}"
            );
        }
    }
}

/// `only` sets one switch and every other the other way, and an element's
/// switch is the setting its key names: the drawing code and the snapshot
/// read the same one.
#[test]
fn each_element_has_a_switch_of_its_own() {
    for element in Element::ALL {
        for on in [true, false] {
            let switches = identity::only(element, on);
            for other in Element::ALL {
                assert_eq!(
                    other.on(&switches),
                    (other == element) == on,
                    "{} with {} {on}",
                    other.key(),
                    element.key()
                );
            }
        }
    }
    let mut keys: Vec<&str> = Element::ALL.iter().map(|e| e.key()).collect();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), Element::ALL.len(), "each key is one element's");
}

/// The defaults are D116's: every element on but the composer's user ID
/// and room alias, which keep the hint's grey; the snapshot lists the
/// elements on and the focused panel's border, `room` by default (D117).
#[gpui::test]
fn the_defaults_are_d116_s_and_the_snapshot_says_them(cx: &mut TestAppContext) {
    let defaults = IdentityColours::default();
    let off: Vec<&str> = Element::ALL
        .into_iter()
        .filter(|e| !e.on(&defaults))
        .map(Element::key)
        .collect();
    assert_eq!(off, ["composer_user_id", "composer_room_alias"]);
    assert_eq!(FocusBorder::default(), FocusBorder::Room);

    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    let snap = cx.update(|_, cx| workspace.read(cx).snapshot(cx));
    assert_eq!(snap.identity_colours.len(), Element::ALL.len() - 2);
    assert!(!snap.identity_colours.contains(&"composer_user_id"));
    assert_eq!(snap.focus_border, "room");
    workspace.update(cx, |ws, _| {
        ws.identity_colours = identity::switches(false);
        ws.focus_border = FocusBorder::Neutral;
    });
    let snap = cx.update(|_, cx| workspace.read(cx).snapshot(cx));
    assert_eq!(snap.identity_colours, Vec::<&str>::new());
    assert_eq!(snap.focus_border, "neutral");
}

/// The elements drawn as text (names, the composer's hint, @-mentions)
/// take the colour of their seed through their switch, and none with it
/// off, so they keep the theme's.
#[gpui::test]
fn a_name_takes_its_colour_through_its_switch(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    workspace.update(cx, |ws, _| {
        for element in [
            Element::RoomListSpaceName,
            Element::RoomListSubspaceName,
            Element::RoomListName,
            Element::TabName,
            Element::TitleBarName,
            Element::ComposerUserId,
            Element::ComposerRoomAlias,
            Element::TimelineNames,
            Element::TimelineMentions,
        ] {
            ws.identity_colours = identity::only(element, true);
            assert_eq!(
                ws.identity(element, SENDER),
                Some(ws.tokens.hashed(SENDER)),
                "{}",
                element.key()
            );
            ws.identity_colours = identity::only(element, false);
            assert_eq!(ws.identity(element, SENDER), None, "{}", element.key());
        }
    });
}

/// With the centre split, the focused group's frame is the colour of the
/// room its active panel shows, by default; the accent or a neutral grey
/// as `appearance.focus_border` says; the accent where the panel shows no
/// room; and nothing for a group not focused (D117).
#[gpui::test]
fn the_focused_frame_takes_its_room_s_colour(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    seed(&workspace, cx);
    cx.dispatch_action(crate::actions::OpenNavigator);
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    draw(cx);
    workspace.update_in(cx, |ws, window, cx| {
        let beside = OpenKind::Beside(Axis::Horizontal, Side::After);
        ws.open_room(0, RoomKey(2), beside, window, cx);
    });
    draw(cx);
    workspace.update(cx, |ws, _| {
        let focus = ws.layout.focus();
        let panel = ws.layout.focused_panel();
        assert_eq!(ws.panel_kind(panel), PanelKind::Timeline(0, RoomKey(2)));
        let t = ws.tokens.clone();
        ws.focus_border = FocusBorder::Room;
        assert_eq!(ws.group_frame(focus, Some(panel)), t.hashed(OTHER_ROOM));
        assert_eq!(ws.group_frame(focus, None), t.accent, "no room shown");
        ws.focus_border = FocusBorder::Accent;
        assert_eq!(ws.group_frame(focus, Some(panel)), t.accent);
        ws.focus_border = FocusBorder::Neutral;
        assert_eq!(
            ws.group_frame(focus, Some(panel)),
            t.text.opacity(NEUTRAL_FRAME)
        );
        let other = ws
            .layout
            .reading_order(kyubi_core::layout::Region::Centre)
            .into_iter()
            .find(|g| *g != focus);
        assert!(other.is_some(), "the centre is split");
        if let Some(other) = other {
            assert_eq!(
                ws.group_frame(other, None),
                gpui::transparent_black(),
                "a group not focused has no frame"
            );
        }
    });
}

/// A person's avatar is round and carries no ring or border (D117).
#[gpui::test]
fn a_round_avatar_has_no_ring(cx: &mut TestAppContext) {
    let (workspace, cx) = opened(cx);
    let one = timeline(&workspace, cx, 1);
    let selector: &'static str = format!("row-{one}-1-avatar").leak();
    let widths = borders_over(cx, selector);
    assert!(
        widths.iter().all(|w| *w <= 0.),
        "{selector} has no border: {widths:?}"
    );
}

/// The account rail's chosen account and the space rail's chosen space
/// have no ring, and are marked by their selection indicators in their
/// colours (D127). An account that is not syncing keeps its dashed edge in
/// the theme's border colour, never in its identity colour.
#[gpui::test]
fn the_rails_mark_their_choice_without_a_ring(cx: &mut TestAppContext) {
    let (workspace, cx) = opened(cx);
    let nav = navigator(&workspace, cx);
    let (account, space, border) = workspace.update(cx, |ws, _| {
        let t = &ws.tokens;
        (t.hashed(id_seed(USER)), t.hashed(SPACE), t.border)
    });
    let chip: &'static str = format!("rail-{nav}-1").leak();
    let indicator: &'static str = format!("rail-{nav}-1-indicator").leak();
    let tile: &'static str = format!("navtab-{nav}-10-tile").leak();
    let bar: &'static str = format!("navtab-{nav}-10-indicator").leak();
    draw(cx);
    let widths = borders_over(cx, chip);
    assert!(
        widths.iter().all(|w| *w <= 0.),
        "the chosen account has no ring: {widths:?}"
    );
    let marked = painted_over(cx, indicator);
    assert!(
        marked.iter().any(|c| same(*c, account)),
        "the chosen account's indicator is in its colour: {marked:?}"
    );
    let widths = borders_over(cx, tile);
    assert!(
        widths.iter().all(|w| *w <= 0.),
        "the chosen space has no ring: {widths:?}"
    );
    let marked = painted_over(cx, bar);
    assert!(
        marked.iter().any(|c| same(*c, space)),
        "the chosen space's indicator is in its colour: {marked:?}"
    );

    workspace.update(cx, |ws, cx| {
        if let Some(model) = ws.accounts.get_mut(0) {
            model.state = AccountState::Paused;
        }
        cx.notify();
    });
    draw(cx);
    let edges = bordered_over(cx, chip);
    assert!(
        !edges.is_empty() && edges.iter().all(|c| same(*c, border)),
        "a paused account's edge is the theme's border: {edges:?}"
    );
    assert!(
        !edges.iter().any(|c| same(*c, account)),
        "the edge is in no identity colour: {edges:?}"
    );
}

/// One of the facts an account's window learns about it at startup, each
/// arriving on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fact {
    /// Its user ID, read with its keys from the stored session.
    KeysRead,
    /// Its own profile, which names its user ID too.
    Profile,
    /// Its marker, read again from the settings with a new colour.
    Marker,
}

/// Every order of the facts.
fn orders() -> Vec<[Fact; 3]> {
    use Fact::{KeysRead, Marker, Profile};
    vec![
        [KeysRead, Profile, Marker],
        [KeysRead, Marker, Profile],
        [Profile, KeysRead, Marker],
        [Profile, Marker, KeysRead],
        [Marker, KeysRead, Profile],
        [Marker, Profile, KeysRead],
    ]
}

/// Bug B87's general check: an account's facts arrive in every order, and
/// after each one every element coloured from the account (the rail's
/// avatar, indicator and presence dot, the composer's accent bar and
/// avatar) is in its user ID's colour once either fact naming the ID is
/// in, and neutral before: a plain tile for an avatar, the muted grey for
/// a mark. No element takes a colour it later leaves.
#[gpui::test]
fn account_colours_follow_the_user_id_in_any_order(cx: &mut TestAppContext) {
    let (workspace, cx) = opened(cx);
    let nav = navigator(&workspace, cx);
    let one = timeline(&workspace, cx, 1);
    let (own, raised, muted, marker) = workspace.update(cx, |ws, _| {
        let t = &ws.tokens;
        let marker = ws.accounts.first().map(|m| m.marker.clone());
        (
            t.hashed(id_seed(USER)),
            t.surface_raised,
            t.text_muted,
            marker.unwrap_or_default(),
        )
    });
    let tiles: [&'static str; 2] = [
        format!("rail-{nav}-1-avatar").leak(),
        format!("composer-{one}-avatar").leak(),
    ];
    let marks: [&'static str; 3] = [
        format!("rail-{nav}-1-indicator").leak(),
        format!("rail-{nav}-1-presence").leak(),
        format!("composer-{one}-accent").leak(),
    ];
    for order in orders() {
        workspace.update(cx, |ws, cx| {
            if let Some(model) = ws.accounts.get_mut(0) {
                model.user_id = None;
                model.own_profile = None;
                model.marker = marker.clone();
            }
            cx.notify();
        });
        draw(cx);
        let mut known = false;
        for (step, fact) in std::iter::once(None)
            .chain(order.iter().copied().map(Some))
            .enumerate()
        {
            workspace.update(cx, |ws, cx| {
                if let Some(model) = ws.accounts.get_mut(0) {
                    match fact {
                        None => {}
                        Some(Fact::KeysRead) => model.user_id = Some(USER.to_owned()),
                        Some(Fact::Profile) => {
                            model.own_profile = Some(Profile {
                                display_name: None,
                                user_id: USER.to_owned(),
                                face: Face {
                                    avatar: None,
                                    seed: id_seed(USER),
                                },
                            });
                        }
                        Some(Fact::Marker) => {
                            model.marker.colour = (marker.colour + 3) % 8;
                        }
                    }
                }
                cx.notify();
            });
            draw(cx);
            known |= matches!(fact, Some(Fact::KeysRead | Fact::Profile));
            let at = format!("{order:?} after {step} facts");
            for selector in tiles {
                let want = if known { own } else { raised };
                let got = painted_over(cx, selector);
                assert!(
                    got.iter().any(|c| same(*c, want)),
                    "{at}: {selector} is {}, {got:?}",
                    if known {
                        "in the ID's colour"
                    } else {
                        "a plain tile"
                    }
                );
            }
            for selector in marks {
                let want = if known { own } else { muted };
                let got = painted_over(cx, selector);
                assert!(
                    got.iter().any(|c| same(*c, want)),
                    "{at}: {selector} is {}, {got:?}",
                    if known {
                        "in the ID's colour"
                    } else {
                        "neutral"
                    }
                );
            }
        }
    }
}

/// Sets room 1's unread counts, and its mentions, in account 0's list.
fn unread(workspace: &gpui::Entity<Workspace>, cx: &mut VisualTestContext, mentions: u64) {
    workspace.update(cx, |ws, cx| {
        if let Some(model) = ws.accounts.get_mut(0) {
            model.rooms = model
                .rooms
                .iter()
                .cloned()
                .map(|mut e| {
                    if e.room == RoomKey(1) {
                        e.messages = 2;
                        e.notifications = 2;
                        e.highlights = mentions;
                    }
                    e
                })
                .collect();
        }
        cx.notify();
    });
    draw(cx);
}

/// A space whose room is unread has its dot in the space's colour, and
/// in the theme's muted grey with `space_rail_unread` off. A mention's dot
/// keeps the highlight colour and is larger than a space's own, so the two
/// differ by size whatever the space's hue (D128).
#[gpui::test]
fn a_space_s_unread_dot_takes_its_colour(cx: &mut TestAppContext) {
    let (workspace, cx) = opened(cx);
    let nav = navigator(&workspace, cx);
    let dot: &'static str = format!("navtab-{nav}-10-unread").leak();
    let (space, muted, highlight) = workspace.update(cx, |ws, _| {
        let t = &ws.tokens;
        (t.hashed(SPACE), t.text_muted, t.highlight_badge)
    });
    unread(&workspace, cx, 0);
    let on = painted_over(cx, dot);
    assert!(
        on.iter().any(|c| same(*c, space)),
        "the dot is in its space's colour: {on:?}"
    );
    let plain = cx.debug_bounds(dot).map(|b| b.size.width);

    workspace.update(cx, |ws, cx| {
        ws.identity_colours = identity::only(Element::SpaceRailUnread, false);
        cx.notify();
    });
    draw(cx);
    let off = painted_over(cx, dot);
    assert!(
        off.iter().any(|c| same(*c, muted)) && !off.iter().any(|c| same(*c, space)),
        "off, the dot is the muted grey: {off:?}"
    );

    workspace.update(cx, |ws, cx| {
        ws.identity_colours = identity::switches(true);
        cx.notify();
    });
    unread(&workspace, cx, 1);
    let mention = painted_over(cx, dot);
    assert!(
        mention.iter().any(|c| same(*c, highlight)) && !mention.iter().any(|c| same(*c, space)),
        "a mention's dot keeps the highlight colour: {mention:?}"
    );
    let larger = cx.debug_bounds(dot).map(|b| b.size.width);
    assert!(
        matches!((plain, larger), (Some(a), Some(b)) if b > a),
        "a mention's dot is larger: {plain:?} and {larger:?}"
    );
}

/// The focused group's frame in a split centre is one pixel wide, scaled
/// with the display, and dashed, in the colour D117 gives it (D128).
#[gpui::test]
fn the_focused_frame_is_one_dashed_pixel(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    seed(&workspace, cx);
    cx.dispatch_action(crate::actions::OpenNavigator);
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    draw(cx);
    workspace.update_in(cx, |ws, window, cx| {
        let beside = OpenKind::Beside(Axis::Horizontal, Side::After);
        ws.open_room(0, RoomKey(2), beside, window, cx);
    });
    draw(cx);
    let (group, frame, room) = workspace.update(cx, |ws, _| {
        let focus = ws.layout.focus();
        let panel = ws.layout.focused_panel();
        (
            super::super::node_name(focus),
            ws.group_frame(focus, Some(panel)),
            ws.tokens.hashed(OTHER_ROOM),
        )
    });
    assert!(same(frame, room), "the frame is the shown room's colour");
    let selector: &'static str = format!("group-{group}").leak();
    let bounds = cx.debug_bounds(selector);
    assert!(bounds.is_some(), "{selector} is drawn");
    let framed = cx.update(|window, _| {
        let scale = window.scale_factor();
        let want = bounds.map(|b| b.scale(scale));
        let near = |a: gpui::ScaledPixels, b: gpui::ScaledPixels| (a.0 - b.0).abs() < 0.5;
        let quads: Vec<_> = window
            .painted_quads()
            .into_iter()
            .filter(|q| {
                want.is_some_and(|w| {
                    near(q.bounds.origin.x, w.origin.x)
                        && near(q.bounds.origin.y, w.origin.y)
                        && near(q.bounds.size.width, w.size.width)
                        && near(q.bounds.size.height, w.size.height)
                })
            })
            .filter(|q| q.border_widths.left.0 > 0. && same(q.border_color, frame))
            .collect();
        (scale, quads)
    });
    let (scale, quads) = framed;
    assert!(!quads.is_empty(), "the focused group is framed");
    for q in quads {
        assert_eq!(
            q.border_style,
            gpui::BorderStyle::Dashed,
            "the frame is dashed"
        );
        let w = q.border_widths;
        for width in [w.top.0, w.right.0, w.bottom.0, w.left.0] {
            assert!(
                (width - scale).abs() < 1e-3,
                "the frame is one pixel at scale {scale}: {width}"
            );
        }
    }
}
