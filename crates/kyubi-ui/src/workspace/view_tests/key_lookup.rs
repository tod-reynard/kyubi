// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `timeline::LookForKey` (`key_lookup.rs`, D773): which messages it is
//! offered for, what it asks the account, and what it says of each answer.
//! The expected behaviour comes from the record's words.

use std::sync::{Arc, Mutex, PoisonError};

use eyeball_im::VectorDiff;
use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::actor::{AccountHandle, AccountState, ActorGone, Command, ShownIn};
use kyubi_matrix::account::edits::Replaces;
use kyubi_matrix::account::rows::{
    RoomKey, RowContent, RowKey, RowSource, Shield, TimelineRow, Utd,
};
use kyubi_matrix::key_pool::KeyLookup;
use kyubi_matrix::storage::AcctId;
use tokio::sync::oneshot;

use super::super::Workspace;
use super::super::key_lookup::actions::LookForKey;
use super::{message_row, workspace_of};

/// What the account was asked for: the row, and the answer owed.
type Asked = Arc<Mutex<Vec<(RowKey, oneshot::Sender<KeyLookup>)>>>;

struct Holding {
    acct: AcctId,
    asked: Asked,
}

impl AccountHandle for Holding {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::LookForKey {
            room,
            shown_in,
            row,
            done,
        } = command
        {
            assert_eq!((room, shown_in), (RoomKey(1), ShownIn::Room));
            let mut all = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
            all.push((row, done));
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// Row `key`, which cannot be decrypted because of `utd`.
fn locked(key: u64, utd: Utd) -> TimelineRow {
    TimelineRow {
        content: RowContent::Undecryptable,
        source: Some(Arc::new(RowSource {
            original: None,
            latest_edit: None,
            encrypted: true,
            shield: Shield::None,
            html: None,
            caption_html: None,
            addressed: None,
            image: None,
            file: None,
            utd: Some(utd),
            replaces: Replaces::Nothing,
            unsent: None,
            emoji: Arc::default(),
            shared: None,
        })),
        ..message_row(key, false)
    }
}

/// A room with a message, one whose key is missing and one refused for its
/// sender's device.
struct Window<'a> {
    workspace: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    asked: Asked,
}

const READABLE: u64 = 1;
const KEYLESS: u64 = 2;
const REFUSED: u64 = 3;

impl<'a> Window<'a> {
    fn new(cx: &'a mut TestAppContext) -> Self {
        let asked = Asked::default();
        let handle: Arc<dyn AccountHandle> = Arc::new(Holding {
            acct: AcctId::new_random(),
            asked: Arc::clone(&asked),
        });
        let (workspace, cx) = workspace_of(cx, vec![handle]);
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
            let rows = [
                message_row(READABLE, false),
                locked(KEYLESS, Utd::KeyMissing),
                locked(REFUSED, Utd::RefusedUnsignedDevice),
            ];
            let values = rows.into_iter().collect();
            let model = ws.accounts.get_mut(0).expect("the account");
            let batch = model.apply_timeline(RoomKey(1), vec![VectorDiff::Reset { values }], &[]);
            ws.timeline_batch(0, RoomKey(1), &batch, cx);
        });
        let mut w = Self {
            workspace,
            cx,
            asked,
        };
        w.draw();
        w
    }

    fn draw(&mut self) {
        self.cx.run_until_parked();
        self.cx.update(|window, cx| window.draw(cx).clear(cx));
        self.cx.run_until_parked();
    }

    /// Selects row `key`, and says whether the action is offered for it.
    fn offered(&mut self, key: u64) -> bool {
        let offered = self.workspace.update(self.cx, |ws, cx| {
            let panel = ws.layout.focused_panel();
            ws.select_message(panel, RowKey(key));
            cx.notify();
            ws.key_can_be_looked_for()
        });
        self.draw();
        offered
    }

    fn status(&mut self) -> String {
        let workspace = &self.workspace;
        self.cx.update(|_, cx| {
            let status = workspace.read(cx).status.as_ref();
            status.map_or_else(String::new, |status| status.text().to_string())
        })
    }

    fn taken(&self) -> Vec<(RowKey, oneshot::Sender<KeyLookup>)> {
        std::mem::take(&mut *self.asked.lock().expect("one test"))
    }
}

/// It is offered for a message that lacks its key alone, and asks nothing
/// for any other.
#[gpui::test]
fn only_a_message_that_lacks_its_key_is_asked_for(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    for (key, why) in [
        (READABLE, "Refused: this message is not waiting for a key"),
        (
            REFUSED,
            "Refused: a key would not make this message readable",
        ),
    ] {
        assert!(!w.offered(key));
        w.cx.dispatch_action(LookForKey::default());
        w.draw();
        assert_eq!(w.status(), why);
        assert!(w.taken().is_empty());
    }
    assert!(w.offered(KEYLESS));
    w.workspace.update(w.cx, |ws, _| {
        ws.accounts[0].state = AccountState::Stopped;
    });
    assert!(!w.offered(KEYLESS), "a stopped account asks nobody");
}

/// The key press asks the account once, and each answer is told in words.
#[gpui::test]
fn the_status_line_says_how_the_request_ended(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    assert!(w.offered(KEYLESS));
    for (answer, words) in [
        (KeyLookup::KeyCame, "The backup had a key."),
        (
            KeyLookup::ReadableAlready,
            "This account can read the message already",
        ),
        (KeyLookup::NotInBackup, "The backup has no key"),
        (KeyLookup::NoBackup, "This device can't use a key backup"),
        (KeyLookup::Failed, "The key backup could not be asked"),
        (KeyLookup::NoKeyHelps, "Refused: a key would not"),
        (KeyLookup::NoSuchRow, "Refused: no such message"),
    ] {
        w.cx.simulate_keystrokes("g shift-k");
        w.draw();
        assert!(w.status().starts_with("Looking for the key"));
        let mut asked = w.taken();
        let (row, done) = asked.pop().expect("the account is asked");
        assert!(asked.is_empty(), "once");
        assert_eq!(row, RowKey(KEYLESS));
        done.send(answer).expect("the window waits for it");
        w.draw();
        assert!(w.status().starts_with(words), "{}", w.status());
    }
    // An account that stops before it has answered.
    w.cx.simulate_keystrokes("g shift-k");
    w.draw();
    w.taken();
    w.draw();
    assert!(w.status().starts_with("The key backup could not be asked"));
}
