// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of smooth scrolling (`wheel.rs`, `slide.rs`; D1040, D1041):
//! that a glide goes as far as the scroll it stands for, what passes as it
//! came, what ends a glide, that it keeps its place while older messages
//! load, and that a jump to a message ends where it ended without the
//! slide. Every other view test asks for less motion. A test has no frames
//! of its own, so [`Room::frame`] makes them.

use std::sync::Arc;
use std::time::Duration;

use eyeball_im::VectorDiff;
use gpui::{
    Entity, ListState, Modifiers, MouseButton, Pixels, Point, ScrollDelta, ScrollEvent,
    TestAppContext, VisualTestContext, point, px,
};
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::AcctId;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{Options, Settings};

use super::super::Workspace;
use super::rich::Quiet;
use super::{feed, message_row, workspace};

/// A room of 200 messages at its end, in a window that shows motion.
struct Room<'a> {
    workspace: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    panel: u64,
}

fn room(cx: &mut TestAppContext) -> Room<'_> {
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
    let values = (1001..=1200).map(|k| message_row(k, false)).collect();
    feed(&workspace, cx, vec![VectorDiff::Reset { values }]);
    let mut room = Room {
        workspace,
        cx,
        panel,
    };
    room.draw();
    room.less_motion(false);
    room
}

/// Frames 16 ms apart until none is asked for. Says how many there were,
/// and fails where they do not end in time.
pub(super) fn frames(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> usize {
    for made in 0..12 {
        if !workspace.read_with(cx, |ws, _| ws.wheel.waits()) {
            return made;
        }
        cx.executor().advance_clock(Duration::from_millis(16));
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
    panic!("frames are asked for after 192 ms");
}

impl Room<'_> {
    fn draw(&mut self) {
        self.cx.update(|window, cx| window.draw(cx).clear(cx));
        self.cx.run_until_parked();
    }

    fn less_motion(&mut self, less: bool) {
        self.cx
            .update(|_, cx| crate::os_window::pretend_less_motion(less, cx));
        self.cx.run_until_parked();
    }

    /// The next frame, `ms` later. Says whether a glide had asked for it.
    fn frame(&mut self, ms: u64) -> bool {
        let asked = self.workspace.read_with(self.cx, |ws, _| ws.wheel.waits());
        self.cx.executor().advance_clock(Duration::from_millis(ms));
        self.cx.update(gpui::Window::simulate_next_frame);
        self.draw();
        asked
    }

    fn list(&mut self) -> ListState {
        let panel = self.panel;
        let list = self
            .workspace
            .read_with(self.cx, |ws, _| ws.lists.list(panel).cloned());
        list.expect("the panel's list")
    }

    /// How far below the view the end is, in pixels. The rows below were
    /// all drawn, so this is exact; those above are only guessed at.
    fn below(&mut self) -> f32 {
        let list = self.list();
        let end = list.max_offset_for_scrollbar().y;
        f32::from(end + list.scroll_px_offset_for_scrollbar().y).max(0.)
    }

    fn view(&mut self) -> f32 {
        self.list().viewport_bounds().size.height.into()
    }

    fn middle(&mut self) -> Point<Pixels> {
        self.list().viewport_bounds().center()
    }

    /// A scroll with the pointer over the messages; up is more than 0.
    fn scroll(&mut self, delta: ScrollDelta) {
        let position = self.middle();
        self.cx.simulate_event(ScrollEvent {
            position,
            delta,
            ..ScrollEvent::default()
        });
        self.draw();
    }

    fn notch(&mut self, lines: f32) {
        self.scroll(ScrollDelta::Lines(point(0., lines)));
    }

    /// Scrolls up by about `views` views, by pixels, so that all rows on
    /// the way are drawn.
    fn far_up(&mut self, views: usize) {
        let part = self.view() / 2.;
        for _ in 0..2 * views {
            self.scroll(ScrollDelta::Pixels(point(px(0.), px(part))));
        }
    }

    /// Frames until nobody asks for one. Gives where the end was after
    /// each, and fails where they do not end in time.
    fn until_still(&mut self) -> Vec<f32> {
        let mut seen = Vec::new();
        for _ in 0..12 {
            if !self.frame(16) {
                return seen;
            }
            let below = self.below();
            seen.push(below);
        }
        panic!("frames are asked for after 192 ms: {seen:?}");
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.draw();
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

fn rising(seen: &[f32]) -> bool {
    seen.windows(2).all(|pair| pair[0] < pair[1])
}

/// How far a notch of three lines goes without a glide.
fn jumped(room: &mut Room<'_>) -> f32 {
    room.less_motion(true);
    let before = room.below();
    room.notch(3.);
    assert!(!room.frame(16), "less motion asks for no frame");
    let way = room.below() - before;
    assert!(way > 30., "{way}");
    room.less_motion(false);
    way
}

#[gpui::test]
fn a_notch_glides_as_far_as_it_jumped(cx: &mut TestAppContext) {
    let mut room = room(cx);
    let way = jumped(&mut room);
    let start = room.below();
    room.notch(3.);
    assert!(near(room.below(), start), "nothing before the next frame");
    let seen = room.until_still();
    assert!(seen.len() >= 8, "{seen:?}");
    assert!(rising(&seen), "{seen:?}");
    assert!(near(seen[seen.len() - 1] - start, way), "{seen:?} {way}");
    assert!(seen[3] - start > way / 2., "fastest at its start: {seen:?}");
    // One late frame scrolls all of it.
    room.notch(-3.);
    room.frame(1000);
    assert!(near(room.below(), start));
    assert!(!room.frame(16));
}

#[gpui::test]
fn notches_add_up_and_turning_back_answers_at_once(cx: &mut TestAppContext) {
    let mut room = room(cx);
    let way = jumped(&mut room);
    let start = room.below();
    for _ in 0..4 {
        room.notch(3.);
        room.frame(16);
    }
    room.until_still();
    let up = room.below();
    assert!(near(up - start, 4. * way), "{start} {up} {way}");

    room.notch(3.);
    room.notch(3.);
    room.frame(16);
    let turned = room.below();
    room.notch(-3.);
    room.frame(16);
    assert!(room.below() < turned, "down at once");
    room.until_still();
    assert!(near(turned - room.below(), way), "what was left is dropped");
}

/// A touchpad's pixels, turns shorter than a line, and everything where the
/// system asks for less motion (`jumped`) scroll as they come.
#[gpui::test]
fn what_is_smooth_already_passes(cx: &mut TestAppContext) {
    let mut room = room(cx);
    let start = room.below();
    room.scroll(ScrollDelta::Pixels(point(px(0.), px(90.))));
    assert!(near(room.below() - start, 90.));
    assert!(!room.frame(16));
    let before = room.below();
    room.notch(0.4);
    assert!(room.below() > before + 1.);
    assert!(!room.frame(16));
}

/// Settings of the application's file with `text` in it, in a directory of
/// this test's own, `name`.
fn settings(name: &str, text: &str) -> Settings {
    let dir = std::env::temp_dir().join(format!("kyubi-smooth-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("the config directory");
    std::fs::write(dir.join("settings.jsonc"), text).expect("the user file");
    let settings = Settings::load(Options {
        config: dir.clone(),
        machine_policy: Some(dir.join("machine")),
        env: kyubi_core::network::EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Jsonc,
    })
    .expect("the settings load")
    .with_memory_accounts();
    let _clean = std::fs::remove_dir_all(&dir);
    settings
}

impl Room<'_> {
    fn set(&mut self, name: &str, text: &str) {
        let settings = settings(name, text);
        self.cx
            .update(|_, cx| cx.set_global(crate::settings::SettingsGlobal(settings)));
        self.workspace
            .update_in(self.cx, Workspace::apply_appearance);
        self.draw();
    }
}

#[gpui::test]
fn the_setting_turns_it_off(cx: &mut TestAppContext) {
    let mut room = room(cx);
    let way = jumped(&mut room);
    room.set("off", "{ \"controls.mouse.smooth_scrolling\": false }");
    let before = room.below();
    room.notch(3.);
    assert!(near(room.below() - before, way), "at once");
    assert!(!room.frame(16));
    room.far_up(2);
    room.keys("escape shift-g");
    assert!(near(room.below(), 0.));
    assert!(!room.frame(16));
}

/// Three lines of the wheel are 100 pixels, as in a browser, and as many
/// more as the zoom and `controls.mouse.wheel_speed` say (D1310).
#[gpui::test]
fn a_notch_goes_as_far_as_in_a_browser(cx: &mut TestAppContext) {
    let mut room = room(cx);
    let way = jumped(&mut room);
    assert!(near(way, 100.), "{way}");
    for (which, (text, far)) in [
        ("{ \"appearance.size.zoom\": 150 }", 150.),
        ("{ \"controls.mouse.wheel_speed\": 50 }", 50.),
        (
            "{ \"appearance.size.zoom\": 200, \"controls.mouse.wheel_speed\": 150 }",
            300.,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        room.set(&format!("far-{which}"), text);
        let way = jumped(&mut room);
        assert!(near(way, far), "{text}: {way}");
        // The parts of a glide together are as long.
        let start = room.below();
        room.notch(3.);
        room.until_still();
        let way = room.below() - start;
        assert!(near(way, far), "{text}, gliding: {way}");
    }
}

/// Windows says "one screen at a time" with the largest number there is in
/// place of a number of lines (B1190).
#[gpui::test]
fn one_screen_at_a_time_is_most_of_the_panel(cx: &mut TestAppContext) {
    // As GPUI multiplies it.
    #[expect(clippy::cast_precision_loss, reason = "GPUI does the same")]
    let screen = u32::MAX as f32;
    let mut room = room(cx);
    for zoom in [100, 200] {
        room.set(
            &format!("screen-{zoom}"),
            &format!("{{ \"appearance.size.zoom\": {zoom} }}"),
        );
        let panel = room.workspace.read_with(room.cx, |ws, _| {
            let panel = ws.layout.focused_panel();
            ws.hints.panel_bounds(panel).expect("the panel is drawn")
        });
        let page = f32::from(panel.size.height) * 0.75;
        // Where all rows on the way were drawn, so that heights are true.
        room.less_motion(true);
        room.far_up(3);
        for (less, turn) in [(true, 1.), (false, 1.), (true, 0.5)] {
            room.less_motion(less);
            let before = room.below();
            room.notch(-screen * turn);
            room.until_still();
            let way = before - room.below();
            assert!(
                (way - page * turn).abs() < 2.,
                "{zoom} {less}: {way} {page}"
            );
            assert!(way <= room.view(), "no row is skipped");
            room.notch(screen * turn);
            room.until_still();
            assert!(near(room.below(), before), "and back");
        }
    }
}

/// A key, a press and a pointer that leaves the panel end a glide where it
/// is, and nothing else scrolls by what was left.
#[gpui::test]
fn a_key_a_press_and_leaving_end_a_glide(cx: &mut TestAppContext) {
    let mut room = room(cx);
    room.far_up(1);
    // To the messages, where `j` selects one that is on screen.
    room.keys("escape j");
    let ends: [fn(&mut Room<'_>); 3] = [
        |room| room.keys("j"),
        |room| {
            let at = room.middle();
            let none = Modifiers::default();
            room.cx.simulate_mouse_down(at, MouseButton::Middle, none);
            room.cx.simulate_mouse_up(at, MouseButton::Middle, none);
        },
        |room| {
            let none = Modifiers::default();
            let out = point(px(1.), px(1.));
            room.cx.simulate_mouse_move(out, None::<MouseButton>, none);
        },
    ];
    for (which, end) in ends.into_iter().enumerate() {
        room.notch(3.);
        room.frame(32);
        let there = room.below();
        end(&mut room);
        room.frame(16);
        let now = room.below();
        assert!(near(now, there), "end {which}: {there} {now}");
        assert!(!room.frame(16), "end {which}");
        let now = room.below();
        assert!(near(now, there), "end {which}: {there} {now}");
    }
}

/// Older messages that load during a glide move nothing that is on screen
/// and do not change how far it goes.
#[gpui::test]
fn older_messages_keep_the_place_of_a_glide(cx: &mut TestAppContext) {
    let mut room = room(cx);
    let way = jumped(&mut room);
    room.far_up(1);
    let start = room.below();
    room.notch(3.);
    room.frame(16);
    let before = room.below();
    // As a page arrives, newest first.
    let fronts = (901..=1000)
        .rev()
        .map(|k| VectorDiff::PushFront {
            value: message_row(k, false),
        })
        .collect();
    feed(&room.workspace, room.cx, fronts);
    room.draw();
    assert!(near(room.below(), before), "the rows stay");
    room.until_still();
    assert!(near(room.below() - start, way));
}

/// Goes to the end, up by about `views` views, and to the end again if
/// `back`, and then jumps by `keys`, with or without the slide. Gives where
/// the end was after the key and after each frame.
fn jump(room: &mut Room<'_>, (views, back): (usize, bool), keys: &str, less: bool) -> Vec<f32> {
    room.less_motion(true);
    room.keys("escape shift-g");
    room.far_up(views);
    if back {
        room.keys("shift-g");
    }
    room.less_motion(less);
    // Not right after another jump.
    room.frame(1000);
    room.keys(keys);
    let mut seen = vec![room.below()];
    seen.extend(room.until_still());
    seen
}

fn last(seen: &[f32]) -> f32 {
    *seen.last().expect("the key was seen")
}

/// Of a long way to the newest message a screenful is shown, and a list
/// that slid there follows what comes, as before.
#[gpui::test]
fn the_newest_message_is_slid_to_and_followed(cx: &mut TestAppContext) {
    let mut room = room(cx);
    let view = room.view();
    for views in [1, 4] {
        let seen = jump(&mut room, (views, false), "shift-g", false);
        assert!(near(seen[0], view), "{views}: {seen:?} {view}");
        assert!(seen.windows(2).all(|p| p[0] >= p[1]), "{seen:?}");
        assert!(near(last(&seen), 0.), "{seen:?}");
        assert!(room.list().is_following_tail());
    }
    let new = VectorDiff::PushBack {
        value: message_row(1201, false),
    };
    feed(&room.workspace, room.cx, vec![new]);
    room.draw();
    assert!(near(room.below(), 0.));
}

/// The slide ends exactly where the jump alone goes, down and up.
#[gpui::test]
fn a_slide_ends_where_the_jump_does(cx: &mut TestAppContext) {
    let mut room = room(cx);
    for (from, keys) in [
        ((3, false), "pagedown"),
        ((3, true), "pageup"),
        ((3, true), "pageup pageup"),
        ((3, true), "g g"),
    ] {
        let plain = jump(&mut room, from, keys, true);
        assert_eq!(plain.len(), 1, "less motion slides nothing: {plain:?}");
        let seen = jump(&mut room, from, keys, false);
        assert!(
            near(last(&seen), last(&plain)),
            "{keys}: {seen:?} {plain:?}"
        );
        // The top was never drawn, and the second of two keys at once is
        // not animated.
        let slides = !keys.contains(' ');
        assert_eq!(seen.len() > 5, slides, "{keys}: {seen:?}");
    }
}

/// A key that repeats is as fast as before: its step ends the slide under
/// way, and is not animated.
#[gpui::test]
fn a_held_key_does_not_wait_for_the_slide(cx: &mut TestAppContext) {
    let mut room = room(cx);
    let one = last(&jump(&mut room, (4, true), "pageup", true));
    room.keys("pageup");
    let two = room.below();
    assert!(two > one + 100., "{one} {two}");

    jump(&mut room, (4, true), "", true);
    room.less_motion(false);
    room.keys("pageup");
    room.frame(16);
    assert!(room.below() < one - 1., "on its way");
    room.keys("pageup");
    assert!(near(room.below(), two), "{} {two}", room.below());
    // The frame the slide had asked for.
    room.frame(16);
    assert!(near(room.below(), two), "{} {two}", room.below());
    assert!(!room.frame(16));
}

/// Down to a message that is not the newest.
#[gpui::test]
fn a_slide_down_ends_where_the_jump_does(cx: &mut TestAppContext) {
    let mut room = room(cx);
    let mut ends = Vec::new();
    for less in [true, false] {
        jump(&mut room, (6, true), "pageup pageup pageup", true);
        room.less_motion(less);
        let mut slid = 0;
        for _ in 0..2 {
            room.frame(1000);
            room.keys("pagedown");
            slid = room.until_still().len();
        }
        assert_eq!(slid > 5, !less, "{slid}");
        ends.push(room.below());
    }
    assert!(ends[0] > 1. && near(ends[0], ends[1]), "{ends:?}");
}

/// The wheel during a slide starts from where it leads.
#[gpui::test]
fn the_wheel_ends_a_slide(cx: &mut TestAppContext) {
    let mut room = room(cx);
    let way = jumped(&mut room);
    room.far_up(2);
    room.frame(1000);
    room.keys("escape shift-g");
    room.frame(16);
    assert!(room.below() > 1.);
    room.notch(3.);
    room.until_still();
    assert!(near(room.below(), way), "{} {way}", room.below());
}

/// Wherever the pointer is over the messages, the wheel scrolls them: on a
/// message's buttons, on what lies over the messages and at the edge that
/// resizes the panel too (B1672).
///
/// Not a `gpui::test`, which CI repeats under 50 seeds: it draws some
/// hundreds of frames, and no order of tasks changes what it sees.
#[test]
fn nothing_over_the_messages_holds_the_wheel() {
    let mut app = TestAppContext::single();
    let mut room = room(&mut app);
    room.less_motion(true);
    room.far_up(2);
    let panel = room.panel;
    let view = room.list().viewport_bounds();
    let none = Modifiers::default();
    let scrolls = |room: &mut Room<'_>, at: Point<Pixels>, what: &str| {
        room.cx.simulate_mouse_move(at, None::<MouseButton>, none);
        room.draw();
        for lines in [-3., 3.] {
            let before = room.below();
            room.cx.simulate_event(ScrollEvent {
                position: at,
                delta: ScrollDelta::Lines(point(0., lines)),
                ..ScrollEvent::default()
            });
            room.draw();
            let way = room.below() - before;
            assert!(near(way.abs(), 100.), "{what} at {at:?}: {way}");
        }
    };
    for across in 0..=6_u8 {
        for down in 0..=6_u8 {
            let part = |whole: Pixels, n: u8| whole * (0.002 + 0.166 * f32::from(n));
            let at =
                view.origin + point(part(view.size.width, across), part(view.size.height, down));
            scrolls(&mut room, at, "the grid");
        }
    }
    // The buttons of each message that is pointed at.
    let mut on_buttons = 0;
    for down in 1..10_u8 {
        let at = view.origin
            + point(
                view.size.width * 0.5,
                view.size.height * (0.1 * f32::from(down)),
            );
        room.cx.simulate_mouse_move(at, None::<MouseButton>, none);
        room.draw();
        for row in 1001..=1200 {
            let name: &'static str = format!("row-buttons-{panel}-{row}").leak();
            let Some(buttons) = room.cx.debug_bounds(name) else {
                continue;
            };
            if view.contains(&buttons.center()) {
                on_buttons += 1;
                scrolls(&mut room, buttons.center(), name);
            }
        }
    }
    assert!(on_buttons >= 5, "{on_buttons}");
    // What lies over the messages while they are scrolled up.
    let over = room.cx.update(|window, cx| {
        crate::a11y::Pressables::drawn(window, cx)
            .into_iter()
            .find(|drawn| drawn.id.ends_with(".newest"))
            .map(|drawn| drawn.bounds.center())
    });
    scrolls(&mut room, over.expect("the button to the newest"), "newest");
}
