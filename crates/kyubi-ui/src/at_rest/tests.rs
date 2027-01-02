// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What locks a window and what starts kyubi again (D634, D636), with a
//! restart that only notes what for.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::lock::LockCause;
use kyubi_core::storage::SecretStore;

use super::{Again, KeysGlobal, Touched, actions};
use crate::stage::Stage;
use crate::workspace::stage_tests::{Config, staged};

type Asked = Rc<RefCell<Vec<Again>>>;

/// A stage whose keys are in `store`, with `settings` as the settings file.
fn kept_in<'a>(
    store: SecretStore,
    settings: &str,
    starts: bool,
    cx: &'a mut TestAppContext,
) -> (Entity<Stage>, Asked, &'a mut VisualTestContext) {
    let asked = Asked::default();
    let note = Rc::clone(&asked);
    cx.update(|cx| {
        cx.set_global(KeysGlobal {
            store,
            restart: Rc::new(move |again, _| {
                note.borrow_mut().push(again);
                if starts {
                    Ok(())
                } else {
                    Err(std::io::Error::other("no process"))
                }
            }),
        });
    });
    let config = Config::new(&[]);
    config.write("settings.jsonc", settings);
    let (stage, cx) = staged(cx, &config, None);
    (stage, asked, cx)
}

fn quitting(stage: &Entity<Stage>, cx: &mut VisualTestContext) -> bool {
    stage.read_with(cx, |stage, _| stage.is_quitting())
}

/// The action locks by starting kyubi again, once.
#[gpui::test]
fn the_action_locks(cx: &mut TestAppContext) {
    let (stage, asked, cx) = kept_in(SecretStore::Passphrase, "{}", true, cx);
    cx.dispatch_action(crate::actions::Lock);
    cx.dispatch_action(crate::actions::Lock);
    assert!(quitting(&stage, cx));
    assert_eq!(*asked.borrow(), [Again::Locked]);
}

/// Without a passphrase a lock would only look like one.
#[gpui::test]
fn without_a_passphrase_nothing_locks(cx: &mut TestAppContext) {
    let settings = r#"{"privacy.at_rest.auto_lock_minutes": 1}"#;
    let (stage, asked, cx) = kept_in(SecretStore::OsKeyring, settings, true, cx);
    cx.dispatch_action(crate::actions::Lock);
    let slept = stage.update_in(cx, |stage, window, cx| {
        stage.lock_for(LockCause::Sleeping, window, cx)
    });
    assert!(!slept);
    assert!(!quitting(&stage, cx));
    cx.dispatch_action(actions::Change);
    assert!(!quitting(&stage, cx), "there is none to change");
    assert!(asked.borrow().is_empty());
    cx.dispatch_action(actions::Set);
    assert!(quitting(&stage, cx));
    assert_eq!(*asked.borrow(), [Again::Set]);
}

/// A lock ends kyubi even where no other can be started; a move of the keys
/// then does not.
#[gpui::test]
fn a_lock_needs_no_successor(cx: &mut TestAppContext) {
    let (stage, asked, cx) = kept_in(SecretStore::Passphrase, "{}", false, cx);
    cx.dispatch_action(actions::UseKeyring);
    assert!(!quitting(&stage, cx));
    let locked = stage.update_in(cx, |stage, window, cx| {
        assert!(!stage.lock_for(LockCause::ScreenLocked, window, cx), "off");
        stage.lock_for(LockCause::Sleeping, window, cx)
    });
    assert!(locked && quitting(&stage, cx));
    assert_eq!(*asked.borrow(), [Again::UseKeyring, Again::LockedItself]);
}

/// Nobody touched the window for as long as `privacy.at_rest.auto_lock_minutes`
/// says: kyubi locks itself, and a key pressed in the meantime begins the
/// time anew.
#[gpui::test]
fn it_locks_when_nobody_is_there(cx: &mut TestAppContext) {
    let settings = r#"{"privacy.at_rest.auto_lock_minutes": 1}"#;
    let (stage, asked, cx) = kept_in(SecretStore::Passphrase, settings, true, cx);
    // The test's timers go by a clock of their own, the stage's by the
    // machine's, which is told to have gone on.
    let pass = |secs: u64, cx: &mut VisualTestContext| {
        stage.update(cx, |stage, _| {
            stage.idle.touched.0.set(Some(Touched {
                at: Instant::now(),
                clock: SystemTime::now() - Duration::from_secs(secs),
            }));
        });
        cx.executor().advance_clock(Duration::from_secs(61));
        cx.run_until_parked();
    };
    pass(50, cx);
    assert!(!quitting(&stage, cx), "not yet");
    pass(50, cx);
    cx.simulate_keystrokes("a");
    cx.executor().advance_clock(Duration::from_secs(61));
    cx.run_until_parked();
    assert!(!quitting(&stage, cx), "a key began it anew");
    pass(61, cx);
    assert!(quitting(&stage, cx));
    assert_eq!(*asked.borrow(), [Again::LockedItself]);
}

/// Zero minutes, the default, never locks by itself.
#[gpui::test]
fn it_waits_for_ever_unless_told(cx: &mut TestAppContext) {
    let (stage, asked, cx) = kept_in(SecretStore::Passphrase, "{}", true, cx);
    stage.update(cx, |stage, _| {
        stage.idle.touched.0.set(Some(Touched {
            at: Instant::now(),
            clock: SystemTime::UNIX_EPOCH,
        }));
    });
    cx.executor().advance_clock(Duration::from_hours(24));
    cx.run_until_parked();
    assert!(!quitting(&stage, cx) && asked.borrow().is_empty());
}
