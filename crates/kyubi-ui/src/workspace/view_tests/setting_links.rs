// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of links to a setting (`kyubi://settings/<key>`, D710): one in
//! a message shows the reader's own setting and does nothing else, whatever
//! key or click follows out of habit, and one that this version does not
//! know does nothing.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use eyeball_im::VectorDiff;
use gpui::{Entity, KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext};
use kyubi_core::egress::NetworkPolicy;
use kyubi_matrix::account::rows::{RoomKey, RowPool, Shield};
use kyubi_matrix::storage::AcctId;

use super::super::Workspace;
use super::super::link_opener::actions as link;
use super::super::rich_rows::actions::OpenLink;
use super::super::rich_rows::{HIDDEN_LINK, POOLED_LINK, in_kyubi};
use super::feed;
use super::links::{asked, linked_row, shown, status};
use crate::a11y::Pressables;
use crate::settings_editor::{
    CopyLink, Edit, OpenFile, Reset, Select, SelectSection, Set, SetTarget, TargetArg,
};
use crate::snapshot::ModelSnap;
use crate::text_editor::{Opened, StandIn};

/// The key of the setting selected in the focused panel, if that is the
/// settings.
pub(super) fn setting_shown(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Option<&'static str> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Settings { rows, .. }) => {
                Some(rows.iter().find(|r| r.selected).map_or("", |r| r.key))
            }
            _ => None,
        }
    })
}

/// D710: a link to a setting in a message opens the settings at it, on the
/// tab they show and whatever the account's policy, and asks nothing, opens
/// no browser and writes no file.
#[gpui::test]
fn a_link_to_a_setting_shows_it(cx: &mut TestAppContext) {
    let href = "kyubi://settings/privacy.activity.typing_notices";
    let (workspace, cx, _) = shown(cx, "app", Some((NetworkPolicy::Tor, false)), href);
    let files = std::env::temp_dir().join(format!("kyubi-links-app-{}", std::process::id()));
    let before = std::fs::read_to_string(files.join("settings.jsonc")).ok();
    cx.dispatch_action(OpenLink::default());
    cx.run_until_parked();
    assert_eq!(
        setting_shown(&workspace, cx),
        Some("privacy.activity.typing_notices")
    );
    assert_eq!(status(&workspace, cx), None);
    assert_eq!(cx.opened_url(), None);
    let after = std::fs::read_to_string(files.join("settings.jsonc")).ok();
    assert_eq!(before, after, "opening a link changes nothing");
}

/// D710: a link that names no setting of this version, or something this
/// version does not know, says so without the sender's words, and the room
/// stays where it was.
#[gpui::test]
fn a_link_to_nothing_known_does_nothing(cx: &mut TestAppContext) {
    for (name, href) in [
        ("lacking", "kyubi://settings/no.such_setting"),
        ("kind", "kyubi://rooms/garden"),
        ("value", "kyubi://settings/network.tor.required=false"),
    ] {
        let (workspace, cx, panel) = shown(cx, name, Some((NetworkPolicy::Direct, false)), href);
        cx.dispatch_action(OpenLink::default());
        cx.run_until_parked();
        let said = status(&workspace, cx).expect("the reason");
        assert!(said.starts_with("Refused: this version"), "{said}");
        for word in ["no.such_setting", "garden", "tor.required"] {
            assert!(!said.contains(word), "{said}");
        }
        let focused = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
        assert_eq!(focused, panel, "{name}");
        assert_eq!(asked(&workspace, cx), None, "{name}");
        assert_eq!(cx.opened_url(), None, "{name}");
    }
}

/// `link::OpenUri` opens a link to a setting from any panel, and ends a
/// search that hides the setting.
#[gpui::test]
fn a_link_given_as_text_shows_a_setting_past_a_search(cx: &mut TestAppContext) {
    let (workspace, cx, _) = shown(
        cx,
        "text",
        Some((NetworkPolicy::Direct, false)),
        "https://example.org/",
    );
    let open = |cx: &mut VisualTestContext, uri: &str| {
        cx.dispatch_action(link::OpenUri {
            uri: uri.to_owned(),
        });
        cx.run_until_parked();
    };
    open(cx, "kyubi://settings/writing.composer.send_key");
    assert_eq!(
        setting_shown(&workspace, cx),
        Some("writing.composer.send_key")
    );
    cx.dispatch_action(crate::settings_editor::FocusSearch);
    cx.simulate_input("typing");
    cx.run_until_parked();
    assert_ne!(
        setting_shown(&workspace, cx),
        Some("writing.composer.send_key")
    );
    open(cx, "KYUBI://settings/writing.composer.send_key");
    assert_eq!(
        setting_shown(&workspace, cx),
        Some("writing.composer.send_key")
    );
}

/// The setting the tests below open: a checkbox that keeps what a photo says
/// of its place from leaving.
const KEY: &str = "privacy.attachments.strip";

/// A workspace whose message has a link to [`KEY`], and where its settings
/// are.
fn with_link<'a>(
    cx: &'a mut TestAppContext,
    name: &str,
) -> (Entity<Workspace>, &'a mut VisualTestContext, PathBuf) {
    let policy = Some((NetworkPolicy::Direct, false));
    let (workspace, cx, _) = shown(cx, name, policy, &format!("kyubi://settings/{KEY}"));
    let files = std::env::temp_dir().join(format!("kyubi-links-{name}-{}", std::process::id()));
    (workspace, cx, files)
}

/// Every settings file under `files` that names [`KEY`].
fn naming(files: &std::path::Path) -> usize {
    let mut found = 0;
    for entry in std::fs::read_dir(files).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found += naming(&path);
        } else if path.file_stem().is_some_and(|stem| stem == "settings") {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            found += usize::from(text.contains(KEY));
        }
    }
    found
}

/// What the settings say of the opened setting.
fn message(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Settings { message, .. }) => message.map(|(text, _)| text),
            _ => None,
        }
    })
}

fn wait(cx: &mut VisualTestContext, milliseconds: u64) {
    cx.executor()
        .advance_clock(Duration::from_millis(milliseconds));
    cx.run_until_parked();
}

const HELD_BACK: &str = "A link opened this setting. Press again to change it";

/// The key that answers a web link's question changes nothing when the link
/// opened a setting, however late it comes, and says why; pressed again
/// after a second it changes the setting.
#[gpui::test]
fn a_key_pressed_out_of_habit_changes_nothing(cx: &mut TestAppContext) {
    for (name, key) in [("habit-enter", "enter"), ("habit-e", "e")] {
        for late in [0, 5_000] {
            let (workspace, cx, files) = with_link(cx, &format!("{name}-{late}"));
            cx.dispatch_action(OpenLink::default());
            cx.run_until_parked();
            wait(cx, late);
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
            assert_eq!(naming(&files), 0, "{name} {late}");
            assert_eq!(message(&workspace, cx).as_deref(), Some(HELD_BACK));
            wait(cx, 999);
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
            assert_eq!(naming(&files), 0, "{name} {late}: too soon");
            wait(cx, 1_000);
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
            assert_eq!(naming(&files), 1, "{name} {late}: pressed again");
        }
    }
}

/// Nor does the key that opens the settings' file, until it is pressed again.
#[gpui::test]
fn a_key_pressed_out_of_habit_opens_no_file(cx: &mut TestAppContext) {
    let (workspace, cx, _) = with_link(cx, "habit-file");
    let opened = Rc::new(Cell::new(0));
    let asked = Rc::clone(&opened);
    cx.update(|_, cx| {
        cx.set_global(StandIn(Box::new(move |_| {
            asked.set(asked.get() + 1);
            Ok(Opened::Folder)
        })));
    });
    cx.dispatch_action(OpenLink::default());
    cx.run_until_parked();
    cx.dispatch_action(OpenFile);
    cx.run_until_parked();
    assert_eq!(opened.get(), 0);
    assert_eq!(message(&workspace, cx).as_deref(), Some(HELD_BACK));
    wait(cx, 1_000);
    cx.dispatch_action(OpenFile);
    cx.run_until_parked();
    assert_eq!(opened.get(), 1, "pressed again");
}

/// A key held from the message on changes nothing and opens no file, however
/// slowly the system repeats it.
#[gpui::test]
fn a_held_key_changes_nothing(cx: &mut TestAppContext) {
    let (workspace, cx, files) = with_link(cx, "held");
    let up = |cx: &mut VisualTestContext, key: &'static str| {
        let keystroke = Keystroke::parse(key).expect("a key");
        cx.simulate_event(KeyUpEvent { keystroke });
        cx.run_until_parked();
    };
    up(cx, "a");
    cx.dispatch_action(OpenLink::default());
    cx.run_until_parked();
    for _ in 0..5 {
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        wait(cx, 2_000);
    }
    assert_eq!(naming(&files), 0);
    assert_eq!(setting_shown(&workspace, cx), Some(KEY));
    up(cx, "enter");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(naming(&files), 1, "pressed again");
}

/// Neither a second click, on the control that the first one brought under
/// the pointer, nor a reset changes the setting; a click a second later
/// does.
#[gpui::test]
fn a_second_click_changes_nothing(cx: &mut TestAppContext) {
    let (workspace, cx, files) = with_link(cx, "double");
    cx.dispatch_action(OpenLink::default());
    cx.run_until_parked();
    let press = |cx: &mut VisualTestContext| {
        let end = format!(".setting.{KEY}.value");
        let at = cx.update(|window, cx| {
            let drawn = Pressables::drawn(window, cx);
            let found = drawn.into_iter().find(|p| p.id.ends_with(&end));
            found.expect("the checkbox is drawn").bounds.center()
        });
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
    };
    press(cx);
    assert_eq!(naming(&files), 0);
    assert_eq!(message(&workspace, cx).as_deref(), Some(HELD_BACK));
    wait(cx, 1_000);
    press(cx);
    assert_eq!(naming(&files), 1);
    // A link opened over a setting that is set does not let a key reset it.
    let key = format!("kyubi://settings/{KEY}");
    cx.dispatch_action(link::OpenUri { uri: key });
    cx.run_until_parked();
    cx.dispatch_action(Reset);
    cx.run_until_parked();
    assert_eq!(naming(&files), 1);
}

/// The second click of a double click leaves the linked setting selected,
/// whatever it lands on: another setting, a section, a tab or a copy
/// button, which copies nothing. A second later each does what it says.
#[gpui::test]
fn a_second_click_leaves_the_setting_selected(cx: &mut TestAppContext) {
    const OTHER: &str = "privacy.attachments.unstrippable";
    let (workspace, cx, _) = with_link(cx, "double-row");
    let choose = |cx: &mut VisualTestContext| {
        cx.dispatch_action(Select {
            key: OTHER.to_owned(),
        });
        cx.run_until_parked();
    };
    cx.dispatch_action(OpenLink::default());
    cx.run_until_parked();
    choose(cx);
    assert_eq!(setting_shown(&workspace, cx), Some(KEY));
    assert_eq!(message(&workspace, cx), None, "it says nothing");
    let tab = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            ws.editors[&ws.layout.focused_panel().raw()].tab
        })
    };
    let before = tab(cx);
    cx.dispatch_action(SetTarget {
        scope: TargetArg::Application,
        account: None,
    });
    cx.dispatch_action(SelectSection {
        section: "appearance.colours".to_owned(),
    });
    cx.dispatch_action(CopyLink);
    cx.run_until_parked();
    assert!(tab(cx) == before, "the tab stays");
    assert_eq!(setting_shown(&workspace, cx), Some(KEY));
    assert!(cx.read_from_clipboard().is_none(), "nothing is copied");
    wait(cx, 1_000);
    choose(cx);
    assert_eq!(setting_shown(&workspace, cx), Some(OTHER));
    cx.dispatch_action(CopyLink);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied, Some(format!("kyubi://settings/{OTHER}")));
}

/// Somebody who chooses a setting for themselves after a second is held back
/// no more.
#[gpui::test]
fn a_setting_chosen_by_hand_changes_at_once(cx: &mut TestAppContext) {
    let (_workspace, cx, files) = with_link(cx, "chosen");
    cx.dispatch_action(OpenLink::default());
    cx.run_until_parked();
    wait(cx, 1_000);
    cx.dispatch_action(Select {
        key: KEY.to_owned(),
    });
    cx.dispatch_action(Edit);
    cx.run_until_parked();
    assert_eq!(naming(&files), 1);
}

/// What was typed for one setting is not applied to the one that a link
/// opens.
#[gpui::test]
fn a_typed_value_never_goes_to_the_linked_setting(cx: &mut TestAppContext) {
    let (workspace, cx, files) = with_link(cx, "typed");
    let other = "controls.keyboard.hint_alphabet";
    cx.dispatch_action(link::OpenUri {
        uri: format!("kyubi://settings/{other}"),
    });
    cx.run_until_parked();
    wait(cx, 1_000);
    cx.dispatch_action(Select {
        key: other.to_owned(),
    });
    cx.dispatch_action(Edit);
    cx.simulate_input("fox");
    cx.run_until_parked();
    cx.dispatch_action(link::OpenUri {
        uri: format!("kyubi://settings/{KEY}"),
    });
    cx.run_until_parked();
    for _ in 0..3 {
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    }
    assert_eq!(setting_shown(&workspace, cx), Some(KEY));
    assert_eq!(naming(&files), 0);
    // The editor still takes a value given by name.
    wait(cx, 1_000);
    cx.dispatch_action(Set {
        key: KEY.to_owned(),
        value: "false".to_owned(),
    });
    cx.run_until_parked();
    assert_eq!(naming(&files), 1);
}

/// A question in the room that the settings would take the place of stays,
/// and the link says why it did nothing.
#[gpui::test]
fn a_question_is_not_replaced(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(
        cx,
        "question",
        Some((NetworkPolicy::Direct, false)),
        &format!("kyubi://settings/{KEY}"),
    );
    // The room is one looked at, as a click in the navigator opens it.
    let asks = workspace.update_in(cx, |ws, window, cx| {
        ws.preview_room(0, RoomKey(2), true, window, cx);
        ws.layout.is_preview(ws.layout.focused_panel())
    });
    assert!(asks, "a preview");
    let preview = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_poll_dialog(preview, window, cx);
    });
    cx.run_until_parked();
    let waits =
        |cx: &mut VisualTestContext| cx.update(|_, cx| workspace.read(cx).question_waits(preview));
    assert!(waits(cx), "the poll's dialog is open");
    cx.dispatch_action(OpenLink {
        panel: Some(panel),
        row: Some(5),
        link: 0,
        ask: false,
    });
    cx.run_until_parked();
    assert!(waits(cx), "and stays");
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: a question waits for an answer")
    );
}

/// The guards of any other link hold for one to a setting: none opens from
/// a masked spoiler, nor from a message only another account could read.
#[gpui::test]
fn a_hidden_or_pooled_link_opens_nothing(cx: &mut TestAppContext) {
    let (workspace, cx, _) = with_link(cx, "hidden");
    let href = format!("<a href=\"kyubi://settings/{KEY}\">this</a>");
    let mut hidden = linked_row(5, "");
    if let Some(source) = hidden.source.as_mut().and_then(Arc::get_mut) {
        source.html = Some(Arc::from(format!(
            "see <span data-mx-spoiler>{href}</span>"
        )));
    }
    let mut pooled = linked_row(5, "");
    pooled.source = None;
    pooled.pooled_html = Some(Arc::from(format!("see {href}")));
    pooled.pool = Some(RowPool::Shown {
        by: AcctId::new_random(),
        room: RoomKey(1),
        shield: Shield::None,
    });
    for (row, why) in [(hidden, HIDDEN_LINK), (pooled, POOLED_LINK)] {
        feed(
            &workspace,
            cx,
            vec![VectorDiff::Reset {
                values: [row].into_iter().collect(),
            }],
        );
        cx.run_until_parked();
        cx.dispatch_action(OpenLink::default());
        cx.run_until_parked();
        assert_eq!(status(&workspace, cx).as_deref(), Some(why));
        assert_eq!(setting_shown(&workspace, cx), None);
    }
}

/// The tooltip names what opens by the reader's own Kyubi, never by the
/// sender's words, and leaves other links to theirs.
#[gpui::test]
fn the_tooltip_names_the_setting(cx: &mut TestAppContext) {
    let (_workspace, cx, _) = with_link(cx, "tooltip");
    let said = |cx: &mut VisualTestContext, href: &str| cx.update(|_, cx| in_kyubi(href, cx));
    let known = said(cx, &format!("kyubi://settings/{KEY}")).expect("a tooltip");
    assert!(known.starts_with("Open the setting"), "{known}");
    assert!(!known.contains(KEY), "{known}");
    for href in ["kyubi://settings/no.such_setting", "kyubi://rooms/garden"] {
        let unknown = said(cx, href).expect("a tooltip");
        assert!(unknown.contains("does not know"), "{unknown}");
        assert!(!unknown.contains("garden") && !unknown.contains("such_"));
    }
    assert_eq!(said(cx, "https://example.org/kyubi://settings/a"), None);
}
