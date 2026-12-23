// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The passphrase window (D392) in a test window, over a real directory.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::storage::PassphraseStart;
use kyubi_matrix::storage::{AcctId, KEYS_FILE, PassphraseStore, Stretch, key_file_exists};

use super::{Unlock, actions};

/// A directory of its own, removed at the end.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("kyubi-unlock-{}", AcctId::new_random()));
        std::fs::create_dir_all(&dir).expect("a directory");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.0);
    }
}

struct Shown {
    view: Entity<Unlock>,
    opened: Rc<Cell<u32>>,
}

fn show<'a>(
    start: PassphraseStart,
    data: &Path,
    cx: &'a mut TestAppContext,
) -> (Shown, &'a mut VisualTestContext) {
    cx.update(|cx| {
        crate::init(
            cx,
            crate::notify::Delivery::Withheld,
            kyubi_settings::groups::Keymap::default(),
        );
    });
    // Stretching runs on a thread the test does not drive.
    cx.executor().allow_parking();
    let opened = Rc::new(Cell::new(0));
    let count = Rc::clone(&opened);
    let data = data.to_owned();
    let view = Rc::new(std::cell::RefCell::new(None));
    let slot = Rc::clone(&view);
    let (_root, cx) = cx.add_window_view(move |window, cx| {
        let view = gpui::AppContext::new(cx, |cx| {
            Unlock::new(
                start,
                data,
                Box::new(move |_store, _cx| count.set(count.get() + 1)),
                window,
                cx,
            )
        });
        *slot.borrow_mut() = Some(view.clone());
        gpui_component::Root::new(view, window, cx)
    });
    cx.run_until_parked();
    let view = view.borrow_mut().take().expect("the view");
    (Shown { view, opened }, cx)
}

/// Types into the window's fields, in order.
fn fill(shown: &Shown, texts: &[&str], cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        let fields = shown.view.read(cx).fields.clone();
        assert_eq!(fields.len(), texts.len());
        for (field, text) in fields.iter().zip(texts) {
            field.update(cx, |field, cx| {
                field.set_value((*text).to_owned(), window, cx);
            });
        }
    });
}

fn said(shown: &Shown, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| shown.view.read(cx).said.as_ref().map(ToString::to_string))
}

/// A new passphrase that is short, or not typed twice alike, makes nothing
/// and keeps what was typed; a good one makes the key file and goes on, by
/// `enter` alone.
#[gpui::test]
fn a_new_passphrase_is_typed_twice_and_makes_the_key_file(cx: &mut TestAppContext) {
    let dir = TempDir::new();
    let (shown, cx) = show(PassphraseStart::AskNew, dir.path(), cx);
    assert_eq!(cx.window_title().as_deref(), Some("Kyubi"));
    for (texts, expected) in [
        (["cranes7", "cranes7"], "too short"),
        (["seven paper cranes", "seven paper crane"], "not the same"),
    ] {
        fill(&shown, &texts, cx);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let said = said(&shown, cx).expect("the reason");
        assert!(said.contains(expected), "{said}");
        assert!(!key_file_exists(dir.path()).expect("a look"));
    }
    assert_eq!(shown.opened.get(), 0);

    fill(&shown, &["seven paper cranes", "seven paper cranes"], cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(said(&shown, cx), None);
    assert_eq!(shown.opened.get(), 1);
    let _store = PassphraseStore::open(dir.path(), "seven paper cranes").expect("it opens");
    // Nothing typed stays behind, and a second `enter` opens nothing more.
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(shown.opened.get(), 1);
    cx.update(|_, cx| {
        for field in &shown.view.read(cx).fields {
            assert!(field.read(cx).value().is_empty());
        }
    });
}

/// A wrong passphrase says so, empties the field and changes nothing; the
/// right one opens, by the button's action.
#[gpui::test]
fn a_wrong_passphrase_can_be_tried_again(cx: &mut TestAppContext) {
    let dir = TempDir::new();
    let quick = Stretch {
        m_kib: 16_384,
        passes: 1,
        lanes: 1,
    };
    drop(PassphraseStore::create_with(dir.path(), "seven paper cranes", quick).expect("made"));
    let before = std::fs::read(dir.path().join(KEYS_FILE)).expect("read");
    let (shown, cx) = show(PassphraseStart::AskExisting, dir.path(), cx);
    fill(&shown, &["eight paper cranes"], cx);
    cx.dispatch_action(actions::Submit);
    cx.run_until_parked();
    let why = said(&shown, cx).expect("the reason");
    assert!(why.contains("does not open"), "{why}");
    assert_eq!(shown.opened.get(), 0);
    fill(&shown, &["seven paper cranes"], cx);
    cx.dispatch_action(actions::Submit);
    cx.run_until_parked();
    assert_eq!(shown.opened.get(), 1);
    assert_eq!(
        std::fs::read(dir.path().join(KEYS_FILE)).expect("read"),
        before
    );
}

/// Where the core refuses, there is nothing to type and nothing is made.
#[gpui::test]
fn a_refused_start_asks_for_nothing(cx: &mut TestAppContext) {
    let dir = TempDir::new();
    let (shown, cx) = show(PassphraseStart::Refuse, dir.path(), cx);
    fill(&shown, &[], cx);
    cx.dispatch_action(actions::Submit);
    cx.run_until_parked();
    assert_eq!(shown.opened.get(), 0);
    assert!(!key_file_exists(dir.path()).expect("a look"));
    assert!(
        cx.update(|window, cx| window.is_action_available(&actions::Quit, cx)),
        "its key quits"
    );
    let ids: Vec<String> = cx.update(|window, cx| {
        crate::a11y::Pressables::drawn(window, cx)
            .iter()
            .map(|pressed| pressed.id.to_string())
            .collect()
    });
    assert_eq!(ids, ["kyubi.unlock.quit"]);
}
