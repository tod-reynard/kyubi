// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of an account's sealed settings in the user's text editor
//! (D622): a save applies and keeps its comments, a mistake is said and
//! changes nothing, a change made in the app reaches the file, and every way
//! out deletes the file. A room's are tested in `room_settings_tests`.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::lock::LockCause;
use kyubi_core::storage::SecretStore;
use kyubi_settings::accounts::{AccountVault as _, Held, MemoryVault, SealedText};
use kyubi_settings::rooms::RoomsText;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::write::Target;

use super::Workspace;
use super::context_menu_tests::{click, drawn};
use super::drag_tests::{press, run};
use super::settings_tabs_tests::{shown, sign_in, to_account};
use super::stage_tests::{Config, show, staged};
use crate::at_rest::{Again, KeysGlobal};
use crate::live_files::FilesRead;
use crate::settings::SettingsGlobal;
use crate::settings_editor::{DiscardText, FinishText, OpenFile, Set, SetTarget, TargetArg};
use crate::stage::Stage;
use crate::text_editor::{OpenError, Opened, StandIn};
use crate::{actions, sealed_files, text_edit};

const TYPING: &str = "privacy.activity.typing_notices";

type Files = Rc<RefCell<Vec<PathBuf>>>;

/// Has the system answer so for each file, which are kept.
pub(super) fn stand_in(cx: &mut VisualTestContext, answer: Result<Opened, OpenError>) -> Files {
    let files = Files::default();
    let asked = Rc::clone(&files);
    cx.update(|_, cx| {
        cx.set_global(StandIn(Box::new(move |path| {
            asked.borrow_mut().push(path.to_owned());
            answer
        })));
    });
    files
}

/// Lets every look at a file settle.
pub(super) fn settle(cx: &mut VisualTestContext) {
    for _ in 0..4 {
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.run_until_parked();
    }
}

/// Tells of a changed file, as the watch does, and waits for what follows.
pub(super) fn saved(cx: &mut VisualTestContext) {
    cx.update(|_, cx| text_edit::look_everywhere(cx));
    settle(cx);
}

struct Open<'a> {
    stage: Entity<Stage>,
    ws: Entity<Workspace>,
    acct: String,
    files: Files,
    config: Config,
    cx: &'a mut VisualTestContext,
}

/// A window whose settings editor shows the tab of its one account.
fn window(cx: &mut TestAppContext) -> Open<'_> {
    let config = Config::new(&[("work", "")]);
    let (stage, cx) = staged(cx, &config, None);
    let cache = config.path().join("cache");
    cx.update(|_, cx| text_edit::install_unwatched(&cache, cx));
    let ws = show(&stage, cx, "work");
    let acct = sign_in(&ws, "work", "@one:example.org", cx);
    let files = stand_in(cx, Ok(Opened::Editor));
    run(cx, actions::OpenSettings);
    run(cx, to_account(Some(1)));
    Open {
        stage,
        ws,
        acct,
        files,
        config,
        cx,
    }
}

impl Open<'_> {
    /// Opens the text and answers its file.
    fn open(&mut self) -> PathBuf {
        run(self.cx, OpenFile);
        self.files.borrow().last().cloned().expect("a file")
    }

    /// What the bar says, with whether it is a refusal, and its notes.
    fn bar(&mut self) -> Option<(bool, String, Vec<String>)> {
        self.cx.update(|_, cx| {
            let said = text_edit::said(&text_edit::Whose::Account(self.acct.clone()), cx)?;
            Some((said.refused, said.text.clone(), said.notes.clone()))
        })
    }

    fn here(&mut self) -> Option<String> {
        shown(&self.ws, self.cx).here(TYPING).map(str::to_owned)
    }

    /// The account's text as the store has it.
    fn stored(&mut self) -> String {
        let target = Target::Account(self.acct.clone());
        self.cx.update(|_, cx| {
            let draft = cx.global::<SettingsGlobal>().0.draft(&target);
            draft.expect("a text").text
        })
    }

    fn save(&mut self, file: &std::path::Path, text: &str) {
        std::fs::write(file, text).expect("saved");
        saved(self.cx);
    }

    fn no_text_left(&self) {
        let left = std::fs::read_dir(self.config.path().join("cache").join("edit"));
        let left: Vec<_> = left.expect("the folder").filter_map(Result::ok).collect();
        assert_eq!(left.len(), 1, "only the gate is left: {left:?}");
    }
}

/// The button gives the text out, each save applies with its comments, and
/// "Done" deletes the file. Neither the file nor its name says whose it is.
#[gpui::test]
fn each_save_applies_until_the_user_is_done(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let at = drawn(w.cx, "kyubi.panel.settings.", ".open_file");
    click(w.cx, at);
    let file = w.files.borrow().last().cloned().expect("a file");
    let text = std::fs::read_to_string(&file).expect("the text");
    for private in [&w.acct, "example.org"] {
        assert!(!text.contains(private) && !file.to_string_lossy().contains(private));
    }
    let (refused, said, _) = w.bar().expect("the bar");
    assert!(!refused && said.starts_with("Open in your text editor"));

    w.save(
        &file,
        "{\n  // mine\n  \"privacy.activity.typing_notices\": false /* so */\n}\n",
    );
    assert_eq!(w.here().as_deref(), Some("false"));
    assert!(
        w.bar()
            .expect("the bar")
            .1
            .starts_with("Your last save applies")
    );
    let stored = w.stored();
    assert!(stored.contains("// mine") && stored.contains("/* so */"));
    let kept = std::fs::read_to_string(&file).expect("the file");
    assert!(
        kept.starts_with("{\n  // mine"),
        "a save is not written over"
    );

    // Asked for again, the same file is opened.
    let at = drawn(w.cx, "kyubi.panel.settings.", ".text.again");
    click(w.cx, at);
    assert_eq!(w.files.borrow().last(), Some(&file));
    let at = drawn(w.cx, "kyubi.panel.settings.", ".text.done");
    click(w.cx, at);
    settle(w.cx);
    assert_eq!(w.bar(), None);
    assert!(!file.exists());
    w.no_text_left();
    assert_eq!(w.here().as_deref(), Some("false"));
}

/// A mistake is said by its line, changes nothing and keeps the file open;
/// it can be mended or given up. All of it by the keyboard.
#[gpui::test]
fn a_mistake_changes_nothing(cx: &mut TestAppContext) {
    let mut w = window(cx);
    press(w.cx, "o");
    let file = w.files.borrow().last().cloned().expect("a file");
    w.save(&file, "{\n  \"privacy.activity.typing_notices\": 7\n}\n");
    let (refused, said, notes) = w.bar().expect("the bar");
    assert!(refused && said.contains("mistakes"), "{said}");
    assert!(notes[0].starts_with("Line 2: "), "{notes:?}");
    assert_eq!(w.here(), None);

    press(w.cx, "shift-o");
    settle(w.cx);
    assert!(file.exists(), "nothing typed is lost unasked");
    // And the wish is not kept for later: the next save goes on.
    w.save(&file, "{ \"privacy.activity.typing_notices\": false }");
    assert_eq!(w.here().as_deref(), Some("false"));
    assert!(file.exists());

    w.save(&file, "{ \"privacy.activity.typing_notices\": ");
    assert!(w.bar().expect("the bar").0);
    press(w.cx, "shift-d");
    settle(w.cx);
    assert!(!file.exists());
    w.no_text_left();
    assert_eq!(w.here().as_deref(), Some("false"));

    // Without a text there is nothing to be done with.
    run(w.cx, FinishText);
    run(w.cx, DiscardText);
    assert_eq!(w.bar(), None);
}

/// A file that a save is still writing is not taken for an empty one.
#[gpui::test]
fn a_save_under_way_is_waited_for(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let file = w.open();
    w.save(&file, "{ \"privacy.activity.typing_notices\": false }");
    std::fs::write(&file, "").expect("cut short");
    w.cx.update(|_, cx| text_edit::look_everywhere(cx));
    w.cx.executor().advance_clock(Duration::from_millis(60));
    w.cx.run_until_parked();
    std::fs::write(
        &file,
        "{ /* 2 */ \"privacy.activity.typing_notices\": false }",
    )
    .expect("whole");
    settle(w.cx);
    assert_eq!(w.here().as_deref(), Some("false"));
    assert!(w.stored().contains("/* 2 */"));
}

/// A change made in the app goes to the file while that has no save of its
/// own; a save that comes first wins, and that is said.
#[gpui::test]
fn the_app_and_the_file_follow_each_other(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let file = w.open();
    let set = |w: &mut Open<'_>, value: &str| {
        let (key, value) = (TYPING.to_owned(), value.to_owned());
        run(w.cx, Set { key, value });
    };
    w.save(&file, "{\n  // mine\n}\n");
    set(&mut w, "false");
    settle(w.cx);
    let text = std::fs::read_to_string(&file).expect("the file");
    assert!(
        text.contains("// mine") && text.contains("\"privacy.activity.typing_notices\": false")
    );
    assert!(w.bar().expect("the bar").1.contains("written to the file"));

    std::fs::write(&file, "{ /* first */ }").expect("saved");
    set(&mut w, "true");
    settle(w.cx);
    assert_eq!(w.here(), None);
    assert!(w.stored().contains("/* first */"));
    assert!(w.bar().expect("the bar").1.contains("replaced a change"));
    let text = std::fs::read_to_string(&file).expect("the file");
    assert_eq!(text, "{ /* first */ }");

    // A file that is gone is no wish to lose the settings. Asked for, it is
    // written again.
    std::fs::remove_file(&file).expect("removed");
    saved(w.cx);
    assert!(w.stored().contains("/* first */"));
    assert_eq!(w.open(), file);
    let text = std::fs::read_to_string(&file).expect("the file");
    assert!(text.contains("/* first */"));
}

/// Closing the settings takes the last save and deletes the file, and so
/// does quitting. A mistake in it is dropped then.
#[gpui::test]
fn every_way_out_deletes_the_file(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let file = w.open();
    std::fs::write(&file, "{ \"privacy.activity.typing_notices\": false }").expect("saved");
    run(w.cx, actions::Close);
    settle(w.cx);
    assert!(!file.exists());
    w.no_text_left();

    run(w.cx, actions::OpenSettings);
    run(w.cx, to_account(Some(1)));
    assert_eq!(w.here().as_deref(), Some("false"));
    let file = w.open();
    std::fs::write(&file, "{ \"privacy.activity.typing_notices\": ").expect("saved");
    // Another tab of the same editor keeps the text open.
    let (scope, account) = (TargetArg::Application, None);
    run(w.cx, SetTarget { scope, account });
    settle(w.cx);
    assert!(file.exists());
    let stage = w.stage.clone();
    w.cx.update(|window, cx| stage.update(cx, |stage, cx| stage.quit(window, cx)));
    settle(w.cx);
    assert!(!file.exists());
    w.no_text_left();
}

/// The window's close button waits for the last save, with one profile and
/// with several, and the window goes once it is taken.
#[gpui::test]
fn the_close_button_takes_the_last_save(cx: &mut TestAppContext) {
    for profiles in [1, 2] {
        let mut w = window(cx);
        if profiles == 2 {
            let _other = show(&w.stage, w.cx, "home");
            let _back = show(&w.stage, w.cx, "work");
        }
        let file = w.open();
        std::fs::write(&file, "{ /* last */ }").expect("saved");
        assert!(!w.cx.simulate_close(), "not before the save is taken");
        settle(w.cx);
        assert!(!file.exists());
        w.no_text_left();
        let (config, acct) = (w.config, w.acct);
        let left = cx.windows();
        assert!(left.is_empty(), "{profiles}: {left:?}");
        let target = Target::Account(acct);
        let stored = cx.update(|cx| cx.global::<SettingsGlobal>().0.draft(&target));
        assert!(stored.expect("a text").text.contains("/* last */"));
        drop(config);
    }
}

/// A lock ends the text before the process goes, with its last save taken
/// (D622, D636).
#[gpui::test]
fn a_lock_takes_the_last_save(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let file = w.open();
    std::fs::write(&file, "{ /* last */ }").expect("saved");
    let again = Rc::new(Cell::new(None));
    let restart = Rc::clone(&again);
    let stage = w.stage.clone();
    let locks = w.cx.update(|window, cx| {
        cx.set_global(KeysGlobal {
            store: SecretStore::Passphrase,
            restart: Rc::new(move |why, _| {
                restart.set(Some(why));
                Ok(())
            }),
        });
        stage.update(cx, |stage, cx| stage.lock_for(LockCause::Asked, window, cx))
    });
    assert!(locks);
    assert_eq!(again.get(), Some(Again::Locked));
    settle(w.cx);
    assert!(!file.exists());
    w.no_text_left();
    let target = Target::Account(w.acct.clone());
    let stored =
        w.cx.update(|_, cx| cx.global::<SettingsGlobal>().0.draft(&target));
    assert!(stored.expect("a text").text.contains("/* last */"));
}

/// "Edit as text" just after "Done" goes on with the file.
#[gpui::test]
fn a_text_asked_for_while_it_ends_goes_on(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let file = w.open();
    run(w.cx, FinishText);
    assert_eq!(w.open(), file);
    settle(w.cx);
    assert!(file.exists());
    w.save(&file, "{ \"privacy.activity.typing_notices\": false }");
    assert_eq!(w.here().as_deref(), Some("false"));
}

/// Once the cache was emptied, a text lies in a new directory with a lock.
#[gpui::test]
fn an_emptied_cache_is_no_end(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let first = w.open();
    let cache = w.config.path().join("cache");
    std::fs::remove_dir_all(cache.join("edit")).expect("emptied");
    let file = w.open();
    assert_ne!(file.parent(), first.parent());
    kyubi_settings::edit_dir::clean(&cache).expect("cleaned");
    assert!(file.exists(), "its lock keeps it");
    w.save(&file, "{ \"privacy.activity.typing_notices\": false }");
    assert_eq!(w.here().as_deref(), Some("false"));
}

/// Where no program opens the file, it does not stay.
#[gpui::test]
fn a_text_nobody_opens_is_deleted(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let files = stand_in(w.cx, Err(OpenError));
    run(w.cx, OpenFile);
    settle(w.cx);
    assert!(!files.borrow()[0].exists());
    assert_eq!(w.bar(), None);
    w.no_text_left();
}

/// What `kyubi config edit` sealed is noticed, in the settings and in a text
/// that is open; the account is asked to look at its rooms' settings.
#[gpui::test]
fn a_change_from_the_terminal_is_noticed(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let vault = Arc::new(MemoryVault::default());
    w.cx.update(|_, cx| {
        let settings = &mut cx.global_mut::<SettingsGlobal>().0;
        settings
            .open_accounts(Arc::clone(&vault) as _)
            .expect("opened");
    });
    let file = w.open();
    let theirs = SealedText::new(
        FileFormat::Jsonc,
        "{ \"privacy.activity.typing_notices\": false }",
    );
    vault.put(&w.acct, Held::Text(theirs));
    assert_eq!(w.here(), None);
    let seen = w.ws.read_with(w.cx, |ws, _| ws.sealed_seen);
    w.cx.update(|_, cx| sealed_files::look_again(true, true, cx));
    settle(w.cx);
    assert_eq!(w.here().as_deref(), Some("false"));
    let now = w.ws.read_with(w.cx, |ws, _| ws.sealed_seen);
    assert_eq!(
        (now.accounts, now.rooms),
        (seen.accounts + 1, seen.rooms + 1)
    );
    let text = std::fs::read_to_string(&file).expect("the file");
    assert!(
        text.contains("\"privacy.activity.typing_notices\": false"),
        "{text}"
    );
    assert!(w.cx.update(|_, cx| cx.try_global::<FilesRead>().is_none()));

    // A save that comes before the app has noticed says what it replaced.
    let text = "{ \"security.encryption.backup_download\": \"once-and-per-message\" }";
    vault.put(
        &w.acct,
        Held::Text(SealedText::new(FileFormat::Jsonc, text)),
    );
    w.save(&file, "{ /* ours */ }");
    assert!(w.stored().contains("/* ours */"));
    assert!(w.bar().expect("the bar").1.contains("replaced a change"));

    // What waits for the account's next start is said.
    vault.put(
        &w.acct,
        Held::Text(SealedText::new(FileFormat::Jsonc, text)),
    );
    w.cx.update(|_, cx| sealed_files::look_again(true, false, cx));
    let told = w.cx.update(|_, cx| cx.try_global::<FilesRead>().cloned());
    let told = told.expect("told");
    assert!(
        !told.wrong
            && told
                .text
                .contains("security.encryption.backup_download takes effect")
    );
    let now = w.ws.read_with(w.cx, |ws, _| ws.sealed_seen);

    // One that finds nothing new says nothing.
    w.cx.update(|_, cx| sealed_files::look_again(true, false, cx));
    let after = w.ws.read_with(w.cx, |ws, _| ws.sealed_seen);
    assert_eq!(after.accounts, now.accounts);
}

/// A setting that the account reads at its start alone is said to wait.
#[gpui::test]
fn what_waits_for_the_next_start_is_said(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let file = w.open();
    w.save(
        &file,
        "{ \"security.encryption.backup_download\": \"once-and-per-message\" }",
    );
    let (refused, said, notes) = w.bar().expect("the bar");
    assert!(!refused, "{said} {notes:?}");
    let wait = "security.encryption.backup_download takes effect at the account's next start";
    assert_eq!(notes, [wait]);
}

/// Settings that could not be read are said in their editor, with a button
/// that starts again without them.
#[gpui::test]
fn lost_settings_have_a_button(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let vault = Arc::new(MemoryVault::default());
    let unread = |w: &mut Open<'_>| {
        vault.put(&w.acct, Held::Unread);
        w.cx.update(|_, cx| sealed_files::look_again(true, false, cx));
        settle(w.cx);
    };
    w.cx.update(|_, cx| {
        let settings = &mut cx.global_mut::<SettingsGlobal>().0;
        settings
            .open_accounts(Arc::clone(&vault) as _)
            .expect("opened");
    });
    let there = |w: &mut Open<'_>, what: &str| {
        w.cx.update(|window, cx| {
            let all = crate::a11y::Pressables::drawn(window, cx);
            all.iter().any(|d| d.id.ends_with(what))
        })
    };
    assert!(!there(&mut w, ".lost.own.discard"));
    unread(&mut w);
    let at = drawn(w.cx, "kyubi.panel.settings.", ".lost.own.discard");
    click(w.cx, at);
    settle(w.cx);
    assert!(!there(&mut w, ".lost.own.discard"));
    assert!(vault.read(&w.acct) == Held::Missing);

    w.cx.update(|_, cx| {
        let settings = &mut cx.global_mut::<SettingsGlobal>().0;
        settings.set_rooms(&w.acct, RoomsText::Unread)
    })
    .expect("taken");
    settle(w.cx);
    let at = drawn(w.cx, "kyubi.panel.settings.", ".lost.rooms.discard");
    click(w.cx, at);
    settle(w.cx);
    let status = w.ws.read_with(w.cx, |ws, _| {
        ws.status.as_ref().map(|s| s.text().to_string())
    });
    let status = status.expect("an answer");
    assert!(status.contains("room settings"), "{status}");
}
