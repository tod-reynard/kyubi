// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The whole window drawn to picture files in each bundled theme, to look at.
//! Not a check: it writes files, and a person judges them.
//!
//! `KYUBI_PICTURES=<folder> cargo test -p kyubi-ui --lib -- --ignored
//! theme_picture_tests`, with a Vulkan driver (on Debian and Ubuntu
//! `mesa-vulkan-drivers` draws on the processor). `KYUBI_THEMES`, such as
//! `fluent,macos`, names the themes to draw, where not all are wanted.

use std::sync::Arc;

use gpui::{AppContext as _, HeadlessAppContext, WindowHandle, px, size};
use kyubi_matrix::account::avatars::Face;
use kyubi_matrix::account::rows::{RoomEntry, RoomKey, RowContent, SentAs, TimelineRow};

use super::Workspace;
use super::drag_tests::entry;
use super::preset_tests::account_one;
use super::tab_row_tests::set;
use super::view_tests::message_row;
use crate::actions;

/// The rooms: a name, messages that are unread, and those that name the user.
const ROOMS: [(&str, u64, u64); 9] = [
    ("Town Square", 0, 0),
    ("Ferry Times", 0, 0),
    ("Woodworking", 12, 0),
    ("Seed Swap", 3, 1),
    ("Night Radio", 0, 0),
    ("Track Plans", 0, 0),
    ("Book Circle", 41, 2),
    ("Lost and Found", 0, 0),
    ("Recipes", 0, 0),
];

/// The messages of a room: who wrote them, and what.
const SAID: [(&str, &str); 9] = [
    (
        "Alder",
        "The morning ferry leaves ten minutes later from Monday on.",
    ),
    ("Briar", "Is that only on weekdays?"),
    ("Alder", "Every day until the pier is mended."),
    (
        "Hazel",
        "I put the new timetable up at the library, and a copy on the board by the market. \
         Somebody should tell the school, whose first bus waits for that boat.",
    ),
    ("Juniper", "I can do that this afternoon."),
    ("Hazel", "Thank you!"),
    ("Rowan", "Does the evening one still wait for the train?"),
    ("Alder", "Up to five minutes, as before."),
    (
        "Briar",
        "Then I'll be on it. Save me a seat at the back, please.",
    ),
];

/// No picture, and a colour that goes by the name.
fn face(name: &str) -> Face {
    Face {
        seed: name.bytes().map(u64::from).sum(),
        ..Face::default()
    }
}

fn row(key: u64, (name, body): (&str, &str)) -> TimelineRow {
    TimelineRow {
        sender_name: name.to_owned(),
        // 2026-03-02, 09:00 UTC, and three minutes more for each.
        time: Some(1_772_442_000_000 + key * 180_000),
        content: RowContent::Message {
            body: body.to_owned(),
            sent_as: SentAs::Text,
        },
        mention: key == 7,
        face: face(name),
        ..message_row(key, false)
    }
}

/// Draws each theme, light and dark, with one room and with two beside each
/// other.
#[test]
#[ignore = "draws pictures to look at, and checks nothing"]
fn every_theme() {
    let Ok(folder) = std::env::var("KYUBI_PICTURES") else {
        return;
    };
    let only = std::env::var("KYUBI_THEMES").ok();
    for theme in crate::theme::library::bundled().listed() {
        let id = theme.id.as_str();
        let wanted = |only: &String| only.split(',').any(|one| one == id);
        if only.as_ref().is_some_and(|only| !wanted(only)) {
            continue;
        }
        for mode in ["light", "dark"] {
            for split in [false, true] {
                let rooms = if split { "two" } else { "one" };
                let file = format!("{folder}/{id}-{mode}-{rooms}.png");
                draw(&file, id, mode, split);
            }
        }
    }
}

fn draw(file: &str, theme: &str, mode: &str, split: bool) {
    let platform = crate::platform::with_emoji_faces(gpui_platform::current_platform(true));
    let mut cx = HeadlessAppContext::with_platform(
        platform.text_system(),
        Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::assets::add_fonts(cx);
        crate::keymap::keep_libraries(cx);
        crate::keymap::bind_preset(cx, kyubi_settings::groups::KeymapPreset::Kyubi);
        cx.set_reduce_motion(true);
        set(
            cx,
            &format!(r#"{{ "appearance.colours.theme": "{theme}", "appearance.colours.mode": "{mode}" }}"#),
        );
    });
    let window = cx
        .open_window(size(px(1180.), px(740.)), |window, cx| {
            cx.new(|cx| Workspace::new(window, cx))
        })
        .expect("a window opens");
    let listed = (1_u64..).zip(ROOMS).map(|(key, room)| RoomEntry {
        name: room.0.to_owned(),
        messages: room.1,
        notifications: room.1,
        highlights: room.2,
        face: face(room.0),
        ..entry(key, false)
    });
    let listed: Vec<RoomEntry> = listed.collect();
    update(&mut cx, window, |ws, window, cx| {
        let mut account = account_one();
        account.rooms = listed.iter().cloned().collect();
        account.tab_rooms = listed.into_iter().collect();
        ws.accounts.push(account);
        window.dispatch_action(Box::new(actions::OpenNavigator), cx);
    });
    keys(&mut cx, window, &["enter"]);
    if split {
        update(&mut cx, window, |_, window, cx| {
            window.dispatch_action(Box::new(actions::OpenNavigator), cx);
        });
        keys(&mut cx, window, &["j", "shift-enter"]);
    }
    update(&mut cx, window, |ws, _, cx| {
        for room in [RoomKey(1), RoomKey(2)] {
            let rows = (1_u64..).zip(SAID).map(|(key, said)| row(key, said));
            let reset = eyeball_im::VectorDiff::Reset {
                values: rows.collect(),
            };
            let account = ws.accounts.first_mut().expect("one account");
            let batch = account.apply_timeline(room, vec![reset], &[]);
            ws.timeline_batch(0, room, &batch, cx);
        }
    });
    let picture = cx.capture_screenshot(window.into());
    let mut bytes = std::io::Cursor::new(Vec::new());
    picture
        .expect("the window is drawn")
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("a picture in memory");
    std::fs::write(file, bytes.into_inner()).expect("the picture is written");
}

/// Runs `act` on the workspace and draws a few frames.
fn update(
    cx: &mut HeadlessAppContext,
    window: WindowHandle<Workspace>,
    act: impl FnOnce(&mut Workspace, &mut gpui::Window, &mut gpui::Context<'_, Workspace>),
) {
    cx.update(|cx| window.update(cx, act))
        .expect("the window is open");
    for _ in 0..4 {
        cx.run_until_parked();
        cx.update_window(window.into(), |_, window, cx| {
            window.refresh();
            window.simulate_next_frame(cx);
        })
        .expect("the window is open");
    }
}

fn keys(cx: &mut HeadlessAppContext, window: WindowHandle<Workspace>, keys: &[&'static str]) {
    for key in keys {
        let key = gpui::Keystroke::parse(key).expect("a key");
        update(cx, window, move |_, window, cx| {
            window.defer(cx, move |window, cx| {
                let _taken = window.dispatch_keystroke(key, cx);
            });
        });
    }
}
