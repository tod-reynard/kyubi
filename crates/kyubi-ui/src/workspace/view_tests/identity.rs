// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of identity colours ([D116, D117](../../../../../docs/architecture.md#decision-records)):
//! each element that names an account, a room or a space takes its colour
//! where its own switch is on and keeps the theme's where it is off, the
//! defaults, the focused panel's border, round avatars drawn without a
//! ring, and the rails' chosen account and space marked without one
//! (D127). An account's elements follow its user ID whichever of its facts
//! comes first, and are neutral before it is known (bug B87); none takes a
//! colour from the account's place in the list, and with its switch off
//! each is neutral (D140).
//!
//! What GPUI's test scene holds is quads, so the elements drawn as a tile,
//! a bar or a ring are checked in the frame. A name is text, whose colour
//! the scene does not hold: those elements are checked through the switch
//! the drawing code asks ([`Workspace::identity`]) and the snapshot.

use gpui::{Hsla, TestAppContext, VisualTestContext};
use kyubi_core::layout::{Axis, OpenKind, PanelId, Side};
use kyubi_core::quiet::Mute;
use kyubi_matrix::account::actor::{AccountEvent, AccountState};
use kyubi_matrix::account::avatars::{Face, Profile, seed as id_seed};
use kyubi_matrix::account::quiet::Mutes;
use kyubi_matrix::account::rows::{RoomEntry, RoomKey, SpaceTab};
use kyubi_settings::groups::{FocusMark, IdentityColours};

use super::super::id_draw;
use super::super::identity::{self, Element, FRAME_WEIGHT, quiet_frame};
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
pub(super) fn same(a: Hsla, b: Hsla) -> bool {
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
                    ..Face::default()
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
    workspace.update(cx, |ws, _| {
        ws.accounts[0].navigator.open_account_dot = true;
    });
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
/// off is a plain raised tile with a hairline edge, an account's too (D127,
/// D499).
#[gpui::test]
fn each_switch_colours_its_element_alone(cx: &mut TestAppContext) {
    let (workspace, cx) = opened(cx);
    let nav = navigator(&workspace, cx);
    let (one, two) = (timeline(&workspace, cx, 1), timeline(&workspace, cx, 2));
    assert!(one != 0 && two != 0, "both rooms are open");
    let (room_ctx, sub_ctx, hashed, raised, edge) = workspace.update(cx, |ws, _| {
        let room_ctx = ws.timeline_context(0, RoomKey(1)).raw();
        let sub_ctx = ws.timeline_context(0, RoomKey(11)).raw();
        let hashed = [id_seed(USER), SPACE, SUBSPACE, ROOM, OTHER_ROOM, SENDER]
            .map(|seed| ws.tokens.hashed(seed));
        let t = &ws.tokens;
        (room_ctx, sub_ctx, hashed, t.surface_raised, t.divider)
    });
    let [account, space, subspace, room, other_room, sender] = hashed;
    let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let cases: Vec<(Element, &'static str, Hsla)> = vec![
        (
            Element::Avatars,
            leak(format!("rail-{nav}-1-avatar")),
            account,
        ),
        (
            Element::AccountRailOpenPanel,
            leak(format!("rail-{nav}-1-presence")),
            account,
        ),
        (
            Element::AccountRailIndicator,
            leak(format!("rail-{nav}-1-indicator")),
            account,
        ),
        (
            Element::Avatars,
            leak(format!("navigator-{nav}-space-0")),
            space,
        ),
        (
            Element::SpaceRailIndicator,
            leak(format!("navtab-{nav}-10-indicator")),
            space,
        ),
        (
            Element::Avatars,
            leak(format!("navigator-{nav}-head-avatar")),
            space,
        ),
        (
            Element::Avatars,
            leak(format!("navigator-{nav}-avatar-{sub_ctx}")),
            subspace,
        ),
        (
            Element::Avatars,
            leak(format!("navigator-{nav}-avatar-{room_ctx}")),
            room,
        ),
        (
            Element::RoomListIndicator,
            leak(format!("navigator-{nav}-edge-{room_ctx}")),
            room,
        ),
        (Element::Avatars, leak(format!("tab-{one}-room")), room),
        (
            Element::Avatars,
            leak(format!("tab-{two}-room")),
            other_room,
        ),
        (Element::TabIndicator, leak(format!("tab-{one}-rule")), room),
        (
            Element::Avatars,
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
            Element::Avatars,
            leak(format!("composer-{one}-avatar")),
            account,
        ),
        (
            Element::Avatars,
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
        if element == Element::Avatars {
            assert!(
                off.iter().any(|c| same(*c, raised)),
                "{key} off: {selector} is a plain tile, {off:?}"
            );
            let edges = bordered_over(cx, selector);
            assert!(
                edges.iter().any(|c| same(*c, edge)),
                "{key} off: {selector} has an edge, {edges:?}"
            );
        }
    }
}

/// Every coloured bar at the edge of something round has its corners and
/// paints no pixel outside of it, whatever the size of the corners and the
/// width of the lines (B1325).
#[gpui::test]
fn coloured_bars_stay_inside_round_corners(cx: &mut TestAppContext) {
    use super::super::stage_tests::Config;
    use crate::paint::{lies_on, redraw};
    use crate::settings::SettingsGlobal;

    let (workspace, cx) = opened(cx);
    let nav = navigator(&workspace, cx);
    let one = timeline(&workspace, cx, 1);
    let ctx = workspace.update(cx, |ws, _| ws.timeline_context(0, RoomKey(1)).raw());
    let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let bars = [
        leak(format!("composer-{one}-accent")),
        leak(format!("navigator-{nav}-edge-{ctx}")),
        leak(format!("timeline-header-{one}-accent")),
    ];
    // With both rooms open the tabs lie at the panel's upper corners, and
    // with one alone its header does.
    for alone in [false, true] {
        if alone {
            let two = timeline(&workspace, cx, 2);
            workspace.update_in(cx, |ws, window, cx| {
                ws.close_panel(two, window, cx);
            });
        }
        for (corners, lines, gaps) in [(0, 1_u8, 0), (5, 1, 8), (10, 3, 8), (32, 1, 20), (32, 4, 0)]
        {
            let config = Config::new(&[]);
            let shape = format!(
                r#"{{ "appearance.shape.corners": {corners}, "appearance.shape.lines": {lines},
                    "appearance.shape.gaps": {gaps}, "appearance.shape.panel_corners": 24 }}"#
            );
            config.write("settings.jsonc", &shape);
            let settings = config.load();
            cx.update(|_, cx| cx.set_global(SettingsGlobal(settings)));
            workspace.update_in(cx, Workspace::apply_appearance);
            draw(cx);
            let places = bars.map(|bar| (bar, cx.debug_bounds(bar).expect("it is drawn")));
            let (quads, _, scale) = redraw(cx);
            for (bar, place) in places {
                let place = place.scale(scale);
                let near = |a: gpui::ScaledPixels, b: gpui::ScaledPixels| (a.0 - b.0).abs() < 0.6;
                // What it lies in has an outline around the bar, or goes on
                // below it, as a header's panel does.
                let line = f32::from(lines) * scale + 0.6;
                let same_edge = |q: &&gpui::Quad| {
                    (-0.6..line).contains(&(place.left() - q.bounds.left()).0)
                        && (-0.6..line).contains(&(place.top() - q.bounds.top()).0)
                        && q.bounds.bottom().0 > place.bottom().0 - 0.6
                };
                let (sheets, mut holders): (Vec<&gpui::Quad>, Vec<&gpui::Quad>) = quads
                    .iter()
                    .filter(same_edge)
                    .partition(|q| near(q.bounds.size.width, place.size.width));
                assert!(!holders.is_empty(), "{bar} is the edge of something");
                // The nearest of all that is around it.
                let nearest = holders.iter().map(|q| q.bounds.left().0).fold(0., f32::max);
                holders.retain(|q| near(q.bounds.left(), gpui::ScaledPixels(nearest)));
                // GPUI draws a large quad in parts, each with a mask of its own.
                let on = |parts: &[&gpui::Quad], at| {
                    let mut parts = parts.iter();
                    parts.any(|part| lies_on(part, at) != (false, false))
                };
                let mut seen = 0;
                for x in 0..16_u8 {
                    let mut y = place.top().0 + 0.25;
                    while y < place.bottom().0 {
                        let x = place.left().0 + f32::from(x) / 2. + 0.25;
                        let at = gpui::point(gpui::ScaledPixels(x), gpui::ScaledPixels(y));
                        if on(&sheets, at) {
                            seen += 1;
                            let on_line =
                                |q: &&gpui::Quad| q.border_color.a > 0. && lies_on(q, at).1;
                            let held = on(&holders, at) && !holders.iter().any(on_line);
                            assert!(held, "{bar} at {x}, {y} with {shape}");
                        }
                        y += 0.5;
                    }
                }
                assert!(seen > 20, "{bar} can be seen with {shape}");
            }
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
    assert_eq!(FocusMark::default(), FocusMark::Room);

    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    let snap = cx.update(|_, cx| workspace.read(cx).snapshot(cx));
    assert_eq!(snap.identity_colours.len(), Element::ALL.len() - 2);
    assert!(!snap.identity_colours.contains(&"composer_user_id"));
    assert_eq!(snap.focus_mark, "room");
    workspace.update(cx, |ws, _| {
        ws.identity_colours = identity::switches(false);
        ws.focus_mark = FocusMark::Neutral;
    });
    let snap = cx.update(|_, cx| workspace.read(cx).snapshot(cx));
    assert_eq!(snap.identity_colours, Vec::<&str>::new());
    assert_eq!(snap.focus_mark, "neutral");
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
            Element::ChangeNames,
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

/// D706: a tooltip draws the person it names in their colour where names
/// have one, and in the text's otherwise.
#[gpui::test]
fn a_tooltip_draws_whom_it_names_in_their_colour(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    workspace.update(cx, |ws, _| {
        let id = "@mara:example.org";
        let whole = std::ops::Range {
            start: 0,
            end: id.len(),
        };
        let tip = id_draw::tip_text(id, &[whole]);
        ws.identity_colours = identity::only(Element::TimelineNames, true);
        let colour = ws.tokens.hashed(id_seed(id));
        assert_eq!(ws.people_colours(&tip), [(0..id.len(), colour.into())]);
        ws.identity_colours = identity::only(Element::TimelineNames, false);
        assert_eq!(ws.people_colours(&tip), []);
    });
}

/// D707: a link has the colour of whom or what it names: a person's or a
/// room's by its ID, also for a message there, and a room's by its main
/// address. An address two rooms claim, or none, has its own.
#[gpui::test]
fn a_link_has_the_colour_of_what_it_names(cx: &mut TestAppContext) {
    let (handle, _) = hearing();
    let (workspace, cx) = browsing(cx, handle);
    seed(&workspace, cx);
    workspace.update(cx, |ws, _| {
        let own = id_seed;
        let link = |ws: &Workspace, id: &str| {
            let id = id.replace('#', "%23");
            ws.link_seed(Some(0), &format!("https://matrix.to/#/{id}"))
        };
        let (user, room) = ("@mara:example.org", "!den:example.org");
        assert_eq!(link(ws, user), Some(own(user)));
        assert_eq!(link(ws, room), Some(own(room)));
        assert_eq!(link(ws, "!den:example.org/$event"), Some(own(room)));
        let den = "#den:example.org";
        assert_eq!(link(ws, den), Some(own(den)), "not known");
        den.clone_into(&mut ws.accounts[0].rooms[0].address);
        let known = ws.accounts[0].rooms[0].face.seed;
        assert_ne!(known, own(den));
        assert_eq!(link(ws, den), Some(known));
        den.clone_into(&mut ws.accounts[0].rooms[1].address);
        assert_ne!(ws.accounts[0].rooms[1].face.seed, known);
        assert_eq!(link(ws, den), Some(own(den)), "claimed by two");
        assert_eq!(ws.link_seed(Some(0), "https://example.org"), None);
    });
}

/// With the centre split, the focused group's frame is the colour of the
/// room its active panel shows, by default; the accent or the text as
/// `interface.panels.focus_mark` says; the accent where the panel shows no
/// room; and nothing for a group not focused (D117). Each is mixed into
/// the theme's ordinary border (D141).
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
        ws.focus_mark = FocusMark::Room;
        let quiet = |colour| quiet_frame(&t, colour);
        assert_eq!(
            ws.group_frame(focus, Some(panel)),
            quiet(t.hashed(OTHER_ROOM))
        );
        assert_eq!(
            ws.group_frame(focus, None),
            quiet(t.accent),
            "no room shown"
        );
        ws.focus_mark = FocusMark::Accent;
        assert_eq!(ws.group_frame(focus, Some(panel)), quiet(t.accent));
        ws.focus_mark = FocusMark::Neutral;
        assert_eq!(ws.group_frame(focus, Some(panel)), quiet(t.text));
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

/// How round what is painted exactly over the element `selector` names is:
/// 1 for a circle and 0 for a square.
fn roundness(cx: &mut VisualTestContext, selector: &'static str) -> f32 {
    let bounds = cx.debug_bounds(selector);
    assert!(bounds.is_some(), "{selector} is drawn");
    let (quads, _, scale) = crate::paint::redraw(cx);
    let want = bounds.unwrap_or_default().scale(scale);
    let over = quads.iter().filter(|q| q.bounds == want);
    let radius = over.map(|q| q.corner_radii.top_left.0).fold(0., f32::max);
    radius / (want.size.width.0 / 2.)
}

/// A direct chat with one person is as round as people are, in the room
/// list, on its tab and in its header, and any other room has the corners of
/// a room (D1380). Where people are not round, both have those.
#[gpui::test]
fn a_direct_chat_has_the_outline_of_a_person(cx: &mut TestAppContext) {
    let (workspace, cx) = opened(cx);
    let nav = navigator(&workspace, cx);
    let (one, two) = (timeline(&workspace, cx, 1), timeline(&workspace, cx, 2));
    let places = workspace.update(cx, |ws, cx| {
        if let Some(model) = ws.accounts.get_mut(0) {
            let direct = |mut e: RoomEntry| {
                e.face.person = e.room == RoomKey(1);
                e
            };
            model.rooms = model.rooms.iter().cloned().map(direct).collect();
            model.tab_rooms = model.tab_rooms.iter().cloned().map(direct).collect();
        }
        cx.notify();
        let mut row = |room| {
            let of = ws.timeline_context(0, RoomKey(room)).raw();
            format!("navigator-{nav}-avatar-{of}")
        };
        [
            (true, row(1)),
            (true, format!("tab-{one}-room")),
            (true, format!("timeline-header-{one}-avatar")),
            (true, format!("row-{one}-1-avatar")),
            (false, row(11)),
            (false, format!("tab-{two}-room")),
            (false, format!("navigator-{nav}-head-avatar")),
        ]
        .map(|(person, place)| -> (bool, &'static str) { (person, place.leak()) })
    });
    draw(cx);
    for (person, place) in places {
        let round = roundness(cx, place);
        assert_eq!(round > 0.99, person, "{place}: {round}");
        assert!(round > 0.1, "{place} has corners of some kind: {round}");
    }
    crate::theme::shape::set(&kyubi_settings::groups::AppearanceShape {
        round_people: false,
        ..Default::default()
    });
    draw(cx);
    for (_, place) in places {
        let round = roundness(cx, place);
        assert!((0.1..0.9).contains(&round), "{place}: {round}");
    }
    crate::theme::shape::set(&kyubi_settings::groups::AppearanceShape::default());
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
    /// Its marker, read again from the settings with a tag.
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
                                    ..Face::default()
                                },
                            });
                        }
                        Some(Fact::Marker) => {
                            model.marker.tag = Some("W".to_owned());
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
/// in the theme's muted grey with `space_rail_unread` off. Where a room
/// mentions the account there is a number in the highlight colour instead,
/// whatever the switch says (D501).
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
    assert_eq!(cx.debug_bounds(dot), None, "the number stands alone");
    let count: &'static str = format!("navtab-{nav}-10-count").leak();
    let mention = painted_over(cx, count);
    assert!(
        mention.iter().any(|c| same(*c, highlight)) && !mention.iter().any(|c| same(*c, space)),
        "a number keeps the highlight colour: {mention:?}"
    );
}

/// D1146: a count without a mention has the colour of the dot in its place,
/// on a space of the rail and on a room's row: the space's or the room's, the
/// muted grey with their switches off, and the mentions' colour where the
/// setting says so.
#[gpui::test]
fn a_count_without_a_mention_has_the_dot_s_colour(cx: &mut TestAppContext) {
    use kyubi_core::levels::{Level, LevelFrom, RoomLevel};
    use kyubi_settings::groups::UnreadCounts;
    let (workspace, cx) = opened(cx);
    let nav = navigator(&workspace, cx);
    let (room, [space, own, muted, highlight]) = workspace.update(cx, |ws, _| {
        let level = Level::All;
        let from = LevelFrom::Room;
        let model = ws.accounts.get_mut(0).expect("the account");
        model.levels.insert(RoomKey(1), RoomLevel { level, from });
        let room = ws.timeline_context(0, RoomKey(1)).raw();
        let t = &ws.tokens;
        let hues = [
            t.hashed(SPACE),
            t.hashed(ROOM),
            t.text_muted,
            t.highlight_badge,
        ];
        (room, hues)
    });
    let rail: &'static str = format!("navtab-{nav}-10-count").leak();
    let row: &'static str = format!("navigator-{nav}-count-{room}").leak();
    unread(&workspace, cx, 0);
    // The rows are drawn from the tab's own list.
    workspace.update(cx, |ws, _| {
        let model = ws.accounts.get_mut(0).expect("the account");
        let counted = |e: &RoomEntry| {
            let same = model.rooms.iter().find(|held| held.room == e.room);
            same.unwrap_or(e).clone()
        };
        model.tab_rooms = model.tab_rooms.iter().map(counted).collect();
    });
    let expect = |cx: &mut VisualTestContext, colours: bool, counts, wanted: [_; 2]| {
        workspace.update(cx, |ws, cx| {
            ws.identity_colours = identity::switches(colours);
            ws.unread_counts = counts;
            cx.notify();
        });
        draw(cx);
        for (selector, colour) in [(rail, wanted[0]), (row, wanted[1])] {
            let got = painted_over(cx, selector);
            assert!(got.iter().any(|c| same(*c, colour)), "{selector}: {got:?}");
        }
    };
    expect(cx, true, UnreadCounts::Dot, [space, own]);
    expect(cx, false, UnreadCounts::Dot, [muted, muted]);
    expect(cx, true, UnreadCounts::Mention, [highlight, highlight]);
}

/// The focused group's frame in a split centre is one pixel wide, scaled
/// with the display, and solid (D141, superseding D128's dashes), in the
/// colour D117 gives it mixed 40% into the theme's ordinary border: each
/// channel is 0.6 of the border's and 0.4 of the room's, so the frame is
/// opaque and nearer the border than the room colour.
#[gpui::test]
fn the_focused_frame_is_one_quiet_solid_pixel(cx: &mut TestAppContext) {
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
    let (group, frame, room, border) = workspace.update(cx, |ws, _| {
        let focus = ws.layout.focus();
        let panel = ws.layout.focused_panel();
        (
            super::super::node_name(focus),
            ws.group_frame(focus, Some(panel)),
            ws.tokens.hashed(OTHER_ROOM),
            ws.tokens.border,
        )
    });
    let (mixed, hue, base) = (frame.to_rgb(), room.to_rgb(), border.to_rgb());
    let channels = [
        (mixed.r, hue.r, base.r),
        (mixed.g, hue.g, base.g),
        (mixed.b, hue.b, base.b),
    ];
    for (got, of_room, of_border) in channels {
        let want = of_border * (1. - FRAME_WEIGHT) + of_room * FRAME_WEIGHT;
        assert!(
            (got - want).abs() < 2. / 255.,
            "the frame is the room's colour 40% into the border: {got} against {want}"
        );
    }
    assert!(
        (mixed.a - 1.).abs() < 1e-3,
        "the frame is opaque: {}",
        mixed.a
    );
    assert!(
        !same(frame, room),
        "the frame is not the room's full colour"
    );
    let selector: &'static str = format!("group-{group}").leak();
    let bounds = cx.debug_bounds(selector);
    assert!(bounds.is_some(), "{selector} is drawn");
    // GPUI draws a plain solid border (square corners, opaque colour) as
    // four quads of the border's colour over the whole bounds, each
    // clipped by its content mask to one edge's strip; a dashed one stayed
    // a single quad with border widths. The frame is matched by its
    // channels, within a step of eight bits, since it went through GPUI's
    // RGB blend.
    let close = |painted: Hsla| {
        let painted = painted.to_rgb();
        [
            (painted.r, mixed.r),
            (painted.g, mixed.g),
            (painted.b, mixed.b),
            (painted.a, mixed.a),
        ]
        .iter()
        .all(|(x, y)| (x - y).abs() < 1. / 255.)
    };
    let (scale, strips, seen) = cx.update(|window, _| {
        let scale = window.scale_factor();
        let want = bounds.map(|b| b.scale(scale));
        let near = |a: gpui::ScaledPixels, b: gpui::ScaledPixels| (a.0 - b.0).abs() < 0.5;
        let there: Vec<_> = window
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
            .collect();
        let seen: Vec<String> = there
            .iter()
            .map(|q| {
                format!(
                    "{:?} {:?} {:?}",
                    q.background.as_solid().map(Hsla::to_rgb),
                    q.border_color.to_rgb(),
                    q.border_style
                )
            })
            .collect();
        let strips: Vec<_> = there
            .into_iter()
            .filter(|q| q.background.as_solid().is_some_and(close))
            .map(|q| (q.content_mask.bounds, q.border_style))
            .collect();
        (scale, strips, seen)
    });
    assert_eq!(
        strips.len(),
        4,
        "the focused group is framed on four edges in {:?}; quads there: {seen:?}",
        frame.to_rgb()
    );
    for (mask, style) in strips {
        assert_eq!(style, gpui::BorderStyle::Solid, "the frame is solid");
        let thin = mask.size.width.0.min(mask.size.height.0);
        assert!(
            (thin - scale).abs() < 1e-3,
            "the frame is one pixel at scale {scale}: a strip {thin} thick"
        );
    }
}

/// Three accounts' user IDs.
const IDS: [&str; 3] = ["@ada:example.org", "@bea:example.org", "@cyd:example.org"];

/// Every element drawn in an account's colour (D116, D140).
const ACCOUNT_ELEMENTS: [Element; 6] = [
    Element::Avatars,
    Element::AccountRailOpenPanel,
    Element::AccountRailIndicator,
    Element::TabAccountIndicator,
    Element::ComposerAccent,
    Element::AccountMarker,
];

/// Every place such an element is drawn in: its selector without the
/// numbers of panels and accounts.
const ACCOUNT_PLACES: [&str; 12] = [
    "rail---avatar",
    "rail---presence",
    "rail---indicator",
    "status--avatar",
    "marker--swatch",
    "account---avatar",
    "verification--avatar",
    "composer--accent",
    "composer--avatar",
    "tab--account",
    "tab--account-rule",
    "onscreen---avatar",
];

/// Every element of an account drawn in `workspace` now: its selector, the
/// account's place and the element.
fn account_elements(
    workspace: &gpui::Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Vec<(&'static str, usize, Element)> {
    let nav = navigator(workspace, cx);
    let (panels, accounts) = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panels: Vec<(u64, PanelKind, Option<usize>)> = ws
            .layout
            .panels()
            .into_iter()
            .map(|p: PanelId| (p.raw(), ws.panel_kind(p), ws.panel_account(p)))
            .collect();
        (panels, ws.accounts.len())
    });
    let mut wanted: Vec<(String, usize, Element)> = Vec::new();
    for i in 0..accounts {
        let n = i + 1;
        wanted.push((format!("rail-{nav}-{n}-avatar"), i, Element::Avatars));
        wanted.push((
            format!("rail-{nav}-{n}-presence"),
            i,
            Element::AccountRailOpenPanel,
        ));
        wanted.push((
            format!("rail-{nav}-{n}-indicator"),
            i,
            Element::AccountRailIndicator,
        ));
        wanted.push((format!("status-{i}-avatar"), i, Element::Avatars));
        wanted.push((format!("marker-{i}-swatch"), i, Element::AccountMarker));
    }
    for (p, kind, account) in panels {
        if kind == PanelKind::View(ViewKind::AccountManager) {
            for i in 0..accounts {
                wanted.push((format!("account-{p}-{i}-avatar"), i, Element::Avatars));
            }
        }
        let Some(i) = account else {
            continue;
        };
        if matches!(kind, PanelKind::Verification(_)) {
            wanted.push((format!("verification-{p}-avatar"), i, Element::Avatars));
        }
        wanted.push((format!("composer-{p}-accent"), i, Element::ComposerAccent));
        wanted.push((format!("composer-{p}-avatar"), i, Element::Avatars));
        wanted.push((format!("tab-{p}-account"), i, Element::Avatars));
        wanted.push((
            format!("tab-{p}-account-rule"),
            i,
            Element::TabAccountIndicator,
        ));
        wanted.push((format!("onscreen-{nav}-{p}-avatar"), i, Element::Avatars));
    }
    let mut drawn = Vec::new();
    for (selector, i, element) in wanted {
        let selector: &'static str = selector.leak();
        if cx.debug_bounds(selector).is_some() {
            drawn.push((selector, i, element));
        }
    }
    drawn
}

/// Gives account `i` the user ID `IDS[ids[i]]`, known from its stored
/// session, and no profile.
fn give_ids(workspace: &gpui::Entity<Workspace>, cx: &mut VisualTestContext, ids: [usize; 3]) {
    workspace.update(cx, |ws, cx| {
        for (model, id) in ws.accounts.iter_mut().zip(ids) {
            model.user_id = Some(IDS[id].to_owned());
            model.own_profile = None;
        }
        cx.notify();
    });
    draw(cx);
}

/// Checks every account element drawn now against the switches: in the
/// colour of the user ID its account has (`ids`) where its switch is on,
/// and neutral, in no account's colour, where it is off: an avatar a plain
/// raised tile, a mark the muted grey. Adds each place it saw to `seen`.
fn check_account_elements(
    workspace: &gpui::Entity<Workspace>,
    cx: &mut VisualTestContext,
    ids: [usize; 3],
    at: &str,
    seen: &mut Vec<String>,
) {
    let (switches, colours, raised, muted) = workspace.update(cx, |ws, _| {
        let t = &ws.tokens;
        (
            ws.identity_colours.clone(),
            IDS.map(|id| t.hashed(id_seed(id))),
            t.surface_raised,
            t.text_muted,
        )
    });
    for (selector, i, element) in account_elements(workspace, cx) {
        let mut got = painted_over(cx, selector);
        // A hollow presence dot, while the account's panels are all behind
        // other tabs, has its colour on its edge.
        if element == Element::AccountRailOpenPanel {
            let edge: &'static str = format!("{selector}-edge").leak();
            got.extend(painted_over(cx, edge));
        }
        let key = element.key();
        if element.on(&switches) {
            let want = colours[ids[i]];
            assert!(
                got.iter().any(|c| same(*c, want)),
                "{at}: {key} on, {selector} is in account {i}'s ID's colour, {got:?}"
            );
        } else {
            let want = if element == Element::Avatars {
                raised
            } else {
                muted
            };
            assert!(
                got.iter().any(|c| same(*c, want))
                    && !got.iter().any(|c| colours.iter().any(|o| same(*c, *o))),
                "{at}: {key} off, {selector} is neutral, {got:?}"
            );
        }
        let place: String = selector.chars().filter(|c| !c.is_ascii_digit()).collect();
        if !seen.contains(&place) {
            seen.push(place);
        }
    }
}

/// The checks of [`check_account_elements`] in every order of the IDs
/// with every switch on and every switch off, and with each switch alone
/// on and alone off.
fn check_all(
    workspace: &gpui::Entity<Workspace>,
    cx: &mut VisualTestContext,
    phase: &str,
    seen: &mut Vec<String>,
) {
    for ids in shuffles() {
        for on in [true, false] {
            workspace.update(cx, |ws, cx| {
                ws.identity_colours = identity::switches(on);
                cx.notify();
            });
            give_ids(workspace, cx, ids);
            let at = format!("{phase}, IDs {ids:?}, every switch {on}");
            check_account_elements(workspace, cx, ids, &at, seen);
        }
    }
    for element in ACCOUNT_ELEMENTS {
        for on in [true, false] {
            workspace.update(cx, |ws, cx| {
                ws.identity_colours = identity::only(element, on);
                cx.notify();
            });
            give_ids(workspace, cx, [2, 0, 1]);
            let at = format!("{phase}, {} alone {on}", element.key());
            check_account_elements(workspace, cx, [2, 0, 1], &at, seen);
        }
    }
}

/// Every order of three accounts' user IDs.
fn shuffles() -> [[usize; 3]; 6] {
    [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ]
}

/// D140's general check: no element takes a colour from an account's place
/// in the list. Three accounts, their rooms open in two groups (one of
/// them holding two accounts' tabs), the navigator, a new-tab panel, the
/// account manager and a verification panel are drawn with the accounts'
/// user IDs shuffled over their places in every order; each element of an
/// account is in the colour of the ID its account has, whatever its
/// place, with every switch on, and neutral with every switch off. Each
/// switch alone colours its own element, and off leaves it neutral.
#[gpui::test]
fn no_account_takes_a_colour_from_its_place(cx: &mut TestAppContext) {
    let handles = (0..3).map(|_| hearing().0).collect();
    let (workspace, cx) = super::workspace_of(cx, handles);
    workspace.update_in(cx, |ws, window, cx| {
        for model in &mut ws.accounts {
            model.navigator.open_account_dot = true;
        }
        ws.open_view(ViewKind::Navigator, window, cx);
    });
    draw(cx);
    let mut seen = Vec::new();

    // Each account's room 1: the first two as tabs of one group, the
    // third beside them. Each opens from the navigator: a room opened from
    // a timeline alone in the centre lands in a new group to its right.
    for (account, open) in [
        (0, OpenKind::Target),
        (1, OpenKind::Target),
        (2, OpenKind::Beside(Axis::Horizontal, Side::After)),
    ] {
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_view(ViewKind::Navigator, window, cx);
            ws.open_room(account, RoomKey(1), open, window, cx);
        });
        draw(cx);
    }
    check_all(&workspace, cx, "rooms", &mut seen);

    // A new-tab panel, which lists each account's rooms with its marker.
    cx.dispatch_action(crate::actions::NewTab);
    draw(cx);
    check_all(&workspace, cx, "a new tab", &mut seen);

    // The account manager, then account 1's verification panel.
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_view(ViewKind::AccountManager, window, cx);
    });
    draw(cx);
    check_all(&workspace, cx, "the account manager", &mut seen);
    workspace.update_in(cx, |ws, window, cx| {
        let open = super::super::verification::actions::Open { account: Some(1) };
        ws.open_verification(&open, window, cx);
    });
    draw(cx);
    check_all(&workspace, cx, "verification", &mut seen);

    let missed: Vec<&str> = ACCOUNT_PLACES
        .into_iter()
        .filter(|place| !seen.iter().any(|s| s == place))
        .collect();
    assert!(
        missed.is_empty(),
        "every account element was drawn: {missed:?} were not"
    );
}

/// The marks at the end of the navigator's rows stand in one column (D451):
/// a room's dot, its count of one digit and the open lock have their
/// middles on one line from row to row, whatever the row's depth, and in
/// their own row's middle. In a row with both, the lock stands before the
/// other, on one line too, and a muted room's bell (D340) before both. The
/// two kinds of row have the column at one place.
#[gpui::test]
fn the_marks_at_the_end_of_the_rows_line_up(cx: &mut TestAppContext) {
    let (workspace, cx) = opened(cx);
    let nav = navigator(&workspace, cx);
    let marks = |cx: &mut VisualTestContext, name: &str| {
        let place = workspace.update(cx, |ws, _| {
            let rows = ws.nav_rows();
            let row = rows.iter().find(|r| r.name == name).expect("a row");
            let key = |room| ws.interned_context(0, room).expect("a drawn row");
            match row.parent {
                None => key(row.room).to_string(),
                Some(s) => format!("{}.under.{}", key(row.room), key(s)),
            }
        });
        let middle = |cx: &mut VisualTestContext, what: &str| {
            let selector: &'static str = format!("navigator-{nav}-{what}-{place}").leak();
            cx.debug_bounds(selector).map(|b| b.center())
        };
        let avatar = middle(cx, "avatar").expect("the row is drawn");
        ["level", "unencrypted", "unread", "count"].map(|what| {
            middle(cx, what).map(|at| {
                let off = f32::from(at.y - avatar.y).abs();
                assert!(
                    off <= 0.5,
                    "{name}: {what} is {off} px off the row's middle"
                );
                f32::from(at.x)
            })
        })
    };
    workspace.update(cx, |ws, cx| {
        let rows = ws.nav_rows();
        let kernel = rows.iter().find(|r| r.name == "kernel").expect("a row");
        let mutes = Mutes {
            account: None,
            rooms: vec![(kernel.room, Mute::Always)],
        };
        ws.account_event(0, AccountEvent::Mutes(mutes), cx);
        if let Some(model) = ws.accounts.get_mut(0) {
            let set = |mut e: RoomEntry| {
                let (encrypted, messages, highlights) = match e.name.as_str() {
                    "general" => (false, 0, 0),
                    "reviews" => (true, 1, 0),
                    "sketches" => (false, 1, 0),
                    "kernel" => (false, 2, 2),
                    _ => (true, 0, 0),
                };
                e.encrypted = encrypted;
                e.messages = messages;
                e.highlights = highlights;
                e
            };
            model.rooms = model.rooms.iter().cloned().map(set).collect();
            model.tab_rooms = model.tab_rooms.iter().cloned().map(set).collect();
        }
        cx.notify();
    });
    let mut columns = Vec::new();
    for _ in 0..2 {
        draw(cx);
        let general = marks(cx, "general");
        let [None, Some(column), None, None] = general else {
            panic!("only a lock: {general:?}");
        };
        let near = |at: f32| (at - column).abs() <= 0.5;
        let reviews = marks(cx, "reviews");
        assert!(
            matches!(reviews, [None, None, Some(dot), None] if near(dot)),
            "a dot in the lock's column at {column}: {reviews:?}"
        );
        let sketches = marks(cx, "sketches");
        let [None, Some(before), Some(dot), None] = sketches else {
            panic!("a lock and a dot: {sketches:?}");
        };
        assert!(near(dot) && before < column - 10., "{sketches:?}");
        let kernel = marks(cx, "kernel");
        assert!(
            matches!(kernel, [Some(bell), Some(lock), None, Some(count)]
                if near(count)
                    && (lock - before).abs() <= 0.5
                    && ((lock - bell) - (count - lock)).abs() <= 0.5),
            "a bell, then a lock and a count as with a dot: {kernel:?}"
        );
        columns.push(column);
        workspace.update(cx, |ws, cx| {
            if let Some(model) = ws.accounts.get_mut(0) {
                model.navigator.rows = kyubi_settings::groups::RoomRows::Preview;
            }
            cx.notify();
        });
    }
    assert!((columns[0] - columns[1]).abs() <= 0.5, "{columns:?}");
}

/// The dot of an unread room is in the room's colour, and a folded
/// subspace's in the subspace's; with `room_list_unread` off both are the
/// theme's muted grey. Mentions have a number in the highlight colour
/// instead, on the folded subspace too (D451, D501).
#[gpui::test]
fn a_room_s_unread_dot_takes_its_colour(cx: &mut TestAppContext) {
    let (workspace, cx) = opened(cx);
    let nav = navigator(&workspace, cx);
    let (room, sub, hues) = workspace.update(cx, |ws, _| {
        let room = ws.timeline_context(0, RoomKey(1)).raw();
        let sub = ws.timeline_context(0, RoomKey(11)).raw();
        let t = &ws.tokens;
        (
            room,
            sub,
            [
                t.hashed(ROOM),
                t.hashed(SUBSPACE),
                t.text_muted,
                t.highlight_badge,
            ],
        )
    });
    let [own, subspace, muted, highlight] = hues;
    let room: &'static str = format!("navigator-{nav}-unread-{room}").leak();
    let sub: &'static str = format!("navigator-{nav}-unread-{sub}").leak();
    let unread = |cx: &mut VisualTestContext, mentions: u64| {
        workspace.update(cx, |ws, cx| {
            if let Some(model) = ws.accounts.get_mut(0) {
                let set = |mut e: RoomEntry| {
                    if !e.space {
                        e.messages = 1;
                        e.notifications = 0;
                        e.highlights = mentions;
                    }
                    e
                };
                model.rooms = model.rooms.iter().cloned().map(set).collect();
                model.tab_rooms = model.tab_rooms.iter().cloned().map(set).collect();
            }
            cx.notify();
        });
        draw(cx);
    };
    workspace.update(cx, |ws, _| ws.navigator.fold_too(0, &[RoomKey(11)]));
    let switch = |cx: &mut VisualTestContext, on: bool| {
        workspace.update(cx, |ws, cx| {
            ws.identity_colours = identity::only(Element::RoomListUnread, on);
            cx.notify();
        });
        draw(cx);
    };
    unread(cx, 0);
    for (selector, colour) in [(room, own), (sub, subspace)] {
        switch(cx, true);
        let on = painted_over(cx, selector);
        assert!(on.iter().any(|c| same(*c, colour)), "{selector}: {on:?}");
        switch(cx, false);
        let off = painted_over(cx, selector);
        assert!(
            off.iter().any(|c| same(*c, muted)) && !off.iter().any(|c| same(*c, colour)),
            "{selector} off: {off:?}"
        );
    }
    switch(cx, true);
    unread(cx, 1);
    // A room that mentions the account has a number, and so has the folded
    // subspace it is in.
    assert_eq!((cx.debug_bounds(room), cx.debug_bounds(sub)), (None, None));
    let sub: &'static str = sub.replace("-unread-", "-count-").leak();
    let mention = painted_over(cx, sub);
    assert!(
        mention.iter().any(|c| same(*c, highlight)) && !mention.iter().any(|c| same(*c, subspace)),
        "{mention:?}"
    );
}
