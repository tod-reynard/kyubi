// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The passphrase window (D392) in a test window, over a real directory.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::storage::PassphraseStart;
use kyubi_matrix::storage::key_move;
use kyubi_matrix::storage::{
    AcctId, KEYS_FILE, PassphraseStore, SecretName, SecretStore, StoreError, Stretch,
    key_file_exists,
};
use zeroize::Zeroizing;

use super::{Ask, Files, Form, Opened, Unlock, actions};

impl From<PassphraseStart> for Ask {
    fn from(start: PassphraseStart) -> Self {
        Self::Start(start)
    }
}

/// Quick to stretch.
const QUICK: Stretch = Stretch {
    m_kib: 16_384,
    passes: 1,
    lanes: 1,
};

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
    /// What the window ended with last.
    with: Rc<Cell<&'static str>>,
}

fn show<'a>(
    ask: impl Into<Ask>,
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
    let with = Rc::new(Cell::new(""));
    let ended = Rc::clone(&with);
    let ask = ask.into();
    let data = data.to_owned();
    let view = Rc::new(std::cell::RefCell::new(None));
    let slot = Rc::clone(&view);
    let (_root, cx) = cx.add_window_view(move |window, cx| {
        let view = gpui::AppContext::new(cx, |cx| {
            Unlock::new(
                ask,
                data,
                Box::new(move |unlocked, _cx| {
                    count.set(count.get() + 1);
                    ended.set(match unlocked {
                        Opened::File(_) => "file",
                        Opened::Keyring(_) => "keyring",
                        Opened::StartedOver => "started over",
                    });
                }),
                window,
                cx,
            )
        });
        *slot.borrow_mut() = Some(view.clone());
        gpui_component::Root::new(view, window, cx)
    });
    cx.run_until_parked();
    let view = view.borrow_mut().take().expect("the view");
    (Shown { view, opened, with }, cx)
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
    drop(PassphraseStore::create_with(dir.path(), "seven paper cranes", QUICK).expect("made"));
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

/// Where the keyring is gone and the key file from before the move there is
/// kept, its passphrase goes back to it, and nothing before that does: the
/// keys would be out of reach for whoever has forgotten it (B1050).
#[gpui::test]
fn a_kept_key_file_is_the_way_back_from_a_lost_keyring(cx: &mut TestAppContext) {
    let dir = TempDir::new();
    let passphrase = "seven paper cranes";
    let store = PassphraseStore::create_with(dir.path(), passphrase, QUICK).expect("made");
    key_move::to_keyring(&store, &Keyring::default(), dir.path()).expect("moved");
    drop(store);
    let (shown, cx) = show(PassphraseStart::Refuse, dir.path(), cx);
    assert_eq!(form(&shown, cx), Form::RefuseOrGoBack);
    press(actions::Submit, cx);
    assert_eq!(form(&shown, cx), Form::GoBack);
    press(actions::Back, cx);
    assert_eq!(form(&shown, cx), Form::RefuseOrGoBack);
    cx.simulate_keystrokes("enter enter");
    cx.run_until_parked();
    fill(&shown, &["another one"], cx);
    press(actions::Submit, cx);
    assert_eq!(form(&shown, cx), Form::GoBack);
    assert_eq!(shown.opened.get(), 0);
    assert!(
        !key_file_exists(dir.path()).expect("a look"),
        "the keyring still has the keys"
    );
    cx.executor().advance_clock(Duration::from_secs(60));
    cx.run_until_parked();
    fill(&shown, &[passphrase], cx);
    press(actions::Submit, cx);
    assert_eq!(shown.with.get(), "file");
}

/// The system's keyring, in memory.
#[derive(Default)]
struct Keyring(Mutex<Vec<(SecretName, Vec<u8>)>>);

impl SecretStore for Keyring {
    fn kind(&self) -> kyubi_core::storage::SecretStore {
        kyubi_core::storage::SecretStore::OsKeyring
    }

    fn get(&self, name: SecretName) -> Result<Option<Zeroizing<Vec<u8>>>, StoreError> {
        let kept = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let found = kept.iter().find(|(kept, _)| *kept == name);
        Ok(found.map(|(_, value)| Zeroizing::new(value.clone())))
    }

    fn set(&self, name: SecretName, value: &[u8]) -> Result<(), StoreError> {
        self.delete(name)?;
        let mut kept = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        kept.push((name, value.to_vec()));
        Ok(())
    }

    fn delete(&self, name: SecretName) -> Result<(), StoreError> {
        let mut kept = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        kept.retain(|(kept, _)| *kept != name);
        Ok(())
    }
}

fn press(action: impl gpui::Action, cx: &mut VisualTestContext) {
    cx.dispatch_action(action);
    cx.run_until_parked();
}

fn form(shown: &Shown, cx: &mut VisualTestContext) -> Form {
    cx.update(|_, cx| shown.view.read(cx).form)
}

/// Protecting asks for the new passphrase once more before it goes on, with
/// the key files chosen anew, and leaves the keyring as it is.
#[gpui::test]
fn the_keys_go_behind_a_passphrase_that_opened_them(cx: &mut TestAppContext) {
    let dir = TempDir::new();
    let file = dir.path().join("a-photo");
    std::fs::write(&file, "pixels").expect("written");
    let keyring = Arc::new(Keyring::default());
    let _set = keyring.set(SecretName::StateKey, &[7; 32]);
    let ask = Ask::Protect {
        keyring: Arc::clone(&keyring) as _,
        accounts: Vec::new(),
    };
    let (shown, cx) = show(ask, dir.path(), cx);
    let choose = |which: Files, cx: &mut VisualTestContext| {
        shown
            .view
            .update(cx, |view, _| view.files_of(which).push(file.clone()));
    };
    choose(Files::New, cx);
    fill(&shown, &["seven paper cranes", "seven paper cranes"], cx);
    press(actions::Submit, cx);
    assert_eq!(said(&shown, cx), None);
    assert_eq!(form(&shown, cx), Form::EnterAgain);
    assert_eq!(shown.opened.get(), 0);
    fill(&shown, &["seven paper cranes"], cx);
    press(actions::Submit, cx);
    let why = said(&shown, cx).expect("without the file it does not open");
    assert!(why.contains("key files"), "{why}");
    choose(Files::Now, cx);
    fill(&shown, &["seven paper cranes"], cx);
    press(actions::Submit, cx);
    assert_eq!(shown.with.get(), "file");
    assert_eq!(shown.opened.get(), 1);
    let kept = keyring.get(SecretName::StateKey).expect("read");
    assert!(kept.is_some(), "the start deletes it, not the window");
}

/// Going back leaves the keys in the keyring, and changes nothing on disk.
#[gpui::test]
fn a_move_can_be_called_off(cx: &mut TestAppContext) {
    let dir = TempDir::new();
    let ask = Ask::Protect {
        keyring: Arc::new(Keyring::default()),
        accounts: Vec::new(),
    };
    let (shown, cx) = show(ask, dir.path(), cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(shown.with.get(), "keyring");
    assert!(!key_file_exists(dir.path()).expect("a look"));
}

/// Changing takes the old passphrase and the new one twice; then only the new
/// one opens. Going back to the keyring takes the new one, and moves the keys.
#[gpui::test]
fn the_passphrase_changes_and_is_given_up(cx: &mut TestAppContext) {
    let dir = TempDir::new();
    drop(PassphraseStore::create_with(dir.path(), "seven paper cranes", QUICK).expect("made"));
    let (shown, cx) = show(Ask::Change, dir.path(), cx);
    let new = "a dozen paper boats";
    fill(&shown, &["eight paper cranes", new, new], cx);
    press(actions::Submit, cx);
    assert!(said(&shown, cx).is_some(), "the old one was wrong");
    fill(&shown, &["seven paper cranes", new, new], cx);
    press(actions::Submit, cx);
    assert_eq!(shown.with.get(), "file");
    let _closed = PassphraseStore::open(dir.path(), "seven paper cranes").expect_err("changed");

    let keyring = Arc::new(Keyring::default());
    let ask = Ask::ToKeyring {
        keyring: Arc::clone(&keyring) as _,
    };
    let (shown, cx) = show(ask, dir.path(), cx);
    fill(&shown, &[new], cx);
    press(actions::Submit, cx);
    assert_eq!(shown.with.get(), "keyring");
    assert!(!key_file_exists(dir.path()).expect("a look"));
    let moved = keyring.get(SecretName::StateKey).expect("read");
    assert_eq!(moved.map(|key| key.len()), Some(32));
}

/// From the fourth wrong try in a row on, the next one has to wait (ST-26).
#[gpui::test]
fn wrong_tries_wait(cx: &mut TestAppContext) {
    let dir = TempDir::new();
    drop(PassphraseStore::create_with(dir.path(), "seven paper cranes", QUICK).expect("made"));
    let (shown, cx) = show(PassphraseStart::AskExisting, dir.path(), cx);
    for _ in 0..4 {
        fill(&shown, &["eight paper cranes"], cx);
        press(actions::Submit, cx);
    }
    let why = said(&shown, cx).expect("the reason");
    assert!(why.contains("Wait a second"), "{why}");
    fill(&shown, &["seven paper cranes"], cx);
    press(actions::Submit, cx);
    assert_eq!(shown.opened.get(), 0, "too soon");
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    press(actions::Submit, cx);
    assert_eq!(shown.opened.get(), 1);
}

/// Starting over asks first, can be called off, and then puts the key file
/// into a folder that it names.
#[gpui::test]
fn a_lost_passphrase_puts_the_accounts_aside(cx: &mut TestAppContext) {
    let dir = TempDir::new();
    drop(PassphraseStore::create_with(dir.path(), "seven paper cranes", QUICK).expect("made"));
    let (shown, cx) = show(PassphraseStart::AskExisting, dir.path(), cx);
    press(actions::StartOver, cx);
    assert_eq!(form(&shown, cx), Form::Over);
    assert_eq!(said(&shown, cx), None);
    press(actions::Back, cx);
    // While the keyring may still have the keys, there is another way.
    std::fs::write(dir.path().join("keyring-copies"), b"").expect("still owed");
    press(actions::StartOver, cx);
    assert!(said(&shown, cx).is_some_and(|text| text.contains("keys.enc")));
    press(actions::Back, cx);
    assert_eq!(form(&shown, cx), Form::Enter);
    assert!(key_file_exists(dir.path()).expect("a look"));
    press(actions::StartOver, cx);
    // A form without a field takes enter for its main button.
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(form(&shown, cx), Form::PutAside);
    assert!(!key_file_exists(dir.path()).expect("a look"));
    let text = said(&shown, cx).expect("the folder's name");
    let aside = std::fs::read_dir(dir.path())
        .expect("listed")
        .filter_map(Result::ok)
        .find(|entry| text.contains(&entry.file_name().display().to_string()))
        .expect("the folder it names");
    let _store = PassphraseStore::open(&aside.path(), "seven paper cranes").expect("still opens");
    assert_eq!(shown.opened.get(), 0);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(shown.with.get(), "started over");
}
