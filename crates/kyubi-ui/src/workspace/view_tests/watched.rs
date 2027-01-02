// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the slow work that is only watched, among the tasks
//! (`tasks/watched.rs`, D1366): Kyubi's own Tor that starts, the setting up
//! of recovery, and an account that is removed. And of what the user waits
//! for (`tasks/waits.rs`, D1367).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::egress::NetworkPolicy;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command};
use kyubi_matrix::account::crypto::{CryptoError, CryptoOutcome, RecoveryOutcome};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::tor_service::TorStatus;
use kyubi_matrix::account::waits::{WaitNow, WaitsFor};
use kyubi_matrix::storage::AcctId;
use tokio::sync::oneshot;

use super::super::Workspace;
use super::super::tasks::watched::Own;
use super::super::verification::actions;
use super::workspace_of;
use crate::accounts;

type Asked = Arc<Mutex<Option<oneshot::Sender<RecoveryOutcome>>>>;
type Used = Arc<Mutex<Option<oneshot::Sender<CryptoOutcome>>>>;

/// An account that sets up recovery, or uses a recovery key, once the test
/// says so.
struct Slow {
    acct: AcctId,
    asked: Asked,
    used: Used,
}

fn keep<T>(slot: &Mutex<Option<T>>, done: T) {
    *slot.lock().expect("nobody panicked") = Some(done);
}

impl AccountHandle for Slow {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        match command {
            Command::EnableRecovery { done } => {
                keep(&self.asked, done);
            }
            Command::Recover { done, .. } => {
                keep(&self.used, done);
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

struct Shown<'a> {
    workspace: Entity<Workspace>,
    asked: Asked,
    used: Used,
    cx: &'a mut VisualTestContext,
}

impl<'a> Shown<'a> {
    fn new(cx: &'a mut TestAppContext) -> Self {
        let (asked, used) = (Asked::default(), Used::default());
        let account = Slow {
            acct: AcctId::new_random(),
            asked: Arc::clone(&asked),
            used: Arc::clone(&used),
        };
        let (workspace, cx) = workspace_of(cx, vec![Arc::new(account)]);
        Self {
            workspace,
            asked,
            used,
            cx,
        }
    }

    /// The account says that the user waits for number `id`, or no longer.
    fn waits(&mut self, what: WaitsFor, (id, room): (u64, Option<u64>), over: bool) {
        let now = WaitNow {
            id,
            what,
            room: room.map(RoomKey),
            over,
        };
        self.workspace.update(self.cx, |ws, cx| {
            ws.account_event(0, AccountEvent::Waits(now), cx);
        });
        self.cx.run_until_parked();
    }

    fn wait(&mut self, seconds: u64) {
        let clock = self.cx.executor();
        clock.advance_clock(Duration::from_secs(seconds));
        self.cx.run_until_parked();
    }

    /// The application's Tor stands so now, which a window hears.
    fn tor(&mut self, status: Option<TorStatus>) {
        self.workspace.update(self.cx, |ws, cx| {
            ws.tor_for_tests = status;
            ws.tor_moved(cx);
        });
        self.cx.run_until_parked();
    }

    /// The listed tasks: kind and state, the words of their lines, and what
    /// they offer.
    fn listed(&mut self) -> Vec<String> {
        self.workspace.read_with(self.cx, |ws, _| {
            let tasks = ws.tasks_snap().tasks.into_iter();
            tasks
                .map(|snap| {
                    let task = ws.tasks.task(snap.id).expect("it is listed");
                    let (title, words) = (ws.task_title(task), ws.task_words(task));
                    let offers = snap.offers;
                    format!("{} {}: {title}: {words} {offers:?}", snap.kind, snap.state)
                })
                .collect()
        })
    }
}

const fn starting(percent: u8) -> TorStatus {
    TorStatus::Waiting {
        percent: Some(percent),
        blocked: false,
    }
}

/// Tor that starts is listed once it is slow, with how far it is and nothing
/// to press, and only where an account of the window uses it.
#[gpui::test]
fn tor_that_starts_is_listed(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    w.tor(Some(starting(10)));
    w.wait(6);
    assert_eq!(w.listed(), [""; 0], "no account of the window needs it");

    w.workspace.update(w.cx, |ws, _| {
        ws.accounts[0].policy = NetworkPolicy::Tor;
    });
    w.tor(Some(starting(10)));
    assert_eq!(w.listed(), [""; 0], "not at once");
    w.wait(6);
    w.tor(Some(starting(45)));
    assert_eq!(w.listed(), ["tor running: Start Tor: 45% []"]);
    w.tor(Some(TorStatus::Ready { port: 9 }));
    w.wait(3);
    assert_eq!(w.listed(), [""; 0], "gone soon after it is done");

    // It starts again by itself after the helper ended, and gives up.
    w.tor(Some(starting(5)));
    w.wait(6);
    assert!(w.listed()[0].starts_with("tor running:"));
    w.tor(Some(TorStatus::GaveUp {
        maybe_outdated: false,
    }));
    assert_eq!(w.listed(), ["tor missed: Start Tor: Tor did not start []"]);
}

/// The setting up of recovery says how many keys are saved, and why it
/// failed.
#[gpui::test]
fn recovery_says_how_many_keys_are_saved(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    w.workspace.update_in(w.cx, |ws, window, cx| {
        let open = actions::Open { account: Some(1) };
        ws.open_verification(&open, window, cx);
        ws.set_up_recovery(cx);
    });
    w.wait(6);
    assert_eq!(w.listed().len(), 1);
    w.workspace.update(w.cx, |ws, cx| {
        let (saved, all) = (200, 1000);
        ws.account_event(0, AccountEvent::KeysSaved { saved, all }, cx);
    });
    let words = "200 of 1000 room keys saved";
    let line = format!("recovery running: Set up recovery: {words} []");
    assert_eq!(w.listed(), [line]);
    let done = w.asked.lock().expect("nobody panicked").take();
    let _heard = done
        .expect("it was asked")
        .send(Err(CryptoError::NoSession));
    w.cx.run_until_parked();
    let listed = w.listed();
    assert!(listed[0].starts_with("recovery missed: Set up recovery: "));
    assert!(!listed[0].contains("saved"), "{listed:?}");
}

/// The keys that a recovery key opens are listed while they are fetched, once
/// that is slow, and nothing of them where it was not.
#[gpui::test]
fn the_keys_a_recovery_key_opens_are_listed(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    let recover = |w: &mut Shown<'_>| {
        w.workspace.update(w.cx, |ws, cx| {
            let (account, key) = (1, "made up".to_owned());
            ws.recover(&accounts::Recover { account, key }, cx);
        });
        let used = w.used.lock().expect("nobody panicked").take();
        used.expect("it was asked")
    };
    let used = recover(&mut w);
    w.wait(1);
    assert_eq!(w.listed(), [""; 0], "not at once");
    let _heard = used.send(Ok(()));
    w.wait(6);
    assert_eq!(w.listed(), [""; 0], "it was quick");

    let used = recover(&mut w);
    w.wait(6);
    let line = "keys running: Fetch the keys of your messages: Loading for";
    assert!(w.listed()[0].starts_with(line), "{:?}", w.listed());
    let _heard = used.send(Ok(()));
    w.wait(3);
    assert_eq!(w.listed(), [""; 0], "gone soon after it is done");

    // The field of the verification panel leads to the same.
    w.workspace.update_in(w.cx, |ws, window, cx| {
        let open = actions::Open { account: Some(1) };
        ws.open_verification(&open, window, cx);
        ws.enter_recovery_key(window, cx);
        ws.submit_recovery_key(window, cx);
    });
    w.wait(6);
    assert!(w.listed()[0].starts_with(line), "{:?}", w.listed());
    let used = w.used.lock().expect("nobody panicked").take();
    let _heard = used
        .expect("it was asked")
        .send(Err(CryptoError::NoSession));
    w.cx.run_until_parked();
    assert!(
        w.listed()[0].starts_with("keys missed: "),
        "{:?}",
        w.listed()
    );
}

/// The removal of an account is listed by the account's name, and stays when
/// the account is gone.
#[gpui::test]
fn a_removal_outlives_its_account(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    let id = w.workspace.update(w.cx, |ws, cx| {
        let of = Own::Removal("Work".to_owned());
        ws.watch_work(None, of, "Signing out", cx)
    });
    w.wait(6);
    let line = "removal running: Remove the account Work: Signing out []";
    assert_eq!(w.listed(), [line]);
    w.workspace.update(w.cx, |ws, cx| {
        ws.account_removed(0, cx);
        ws.watched_stands(id, "Deleting its messages", None, cx);
    });
    let line = "removal running: Remove the account Work: Deleting its messages []";
    assert_eq!(w.listed(), [line]);
    w.workspace
        .update(w.cx, |ws, cx| ws.watched_ended(id, Ok(()), cx));
    w.wait(3);
    assert_eq!(w.listed(), [""; 0]);
}

/// What the user waits for is listed once it is slow, all of one kind as one
/// task without buttons, and is gone as it ends.
#[gpui::test]
fn what_is_waited_for_is_listed_once_it_is_slow(cx: &mut TestAppContext) {
    let mut shown = Shown::new(cx);
    shown.waits(WaitsFor::Join, (0, None), false);
    shown.waits(WaitsFor::Join, (0, None), true);
    shown.wait(10);
    assert_eq!(shown.listed(), [""; 0], "it was quick");

    shown.waits(WaitsFor::Messages, (1, Some(1)), false);
    assert_eq!(shown.listed(), [""; 0], "not slow yet");
    shown.wait(6);
    let listed = shown.listed();
    let [one] = listed.as_slice() else {
        panic!("one is listed: {listed:?}");
    };
    assert!(
        one.starts_with("messages_on_screen running: Load messages of "),
        "{one}"
    );
    assert!(one.ends_with("[]"), "nobody can stop it: {one}");

    // A second room joins it, and a join is another task.
    shown.waits(WaitsFor::Messages, (2, Some(99)), false);
    shown.waits(WaitsFor::Join, (3, None), false);
    shown.wait(6);
    let listed = shown.listed().join("\n");
    assert!(listed.contains("Load messages of 2 rooms"), "{listed}");
    assert!(listed.contains("join running: Join a room"), "{listed}");
    shown.waits(WaitsFor::Messages, (1, Some(1)), true);
    shown.waits(WaitsFor::Join, (3, None), true);
    let listed = shown.listed();
    assert_eq!(listed.len(), 1, "{listed:?}");
    shown.waits(WaitsFor::Messages, (2, Some(99)), true);
    assert_eq!(shown.listed(), [""; 0]);

    // An account that stops waits for nothing.
    shown.waits(WaitsFor::Search, (4, Some(1)), false);
    shown.wait(6);
    assert_eq!(shown.listed().len(), 1);
    shown
        .workspace
        .update(shown.cx, |ws, cx| ws.actor_gone(0, cx));
    assert_eq!(shown.listed(), [""; 0]);
}
