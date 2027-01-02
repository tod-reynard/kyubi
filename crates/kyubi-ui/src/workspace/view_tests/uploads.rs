// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of uploads among the tasks (`tasks/uploads.rs`, D1365), with a
//! fake account that says how they stand when the test has it do so. How the
//! account follows its send queue is `kyubi-matrix`'s to test.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command};
use kyubi_matrix::account::rows::{RoomKey, SendFailure};
use kyubi_matrix::account::uploads::{UploadNow, UploadStands};
use kyubi_matrix::storage::AcctId;

use super::super::Workspace;
use super::super::tasks::{About, What};
use super::{click, workspace_of};

/// An account that notes which uploads it is to take back.
struct Uploading {
    acct: AcctId,
    cancelled: Arc<Mutex<Vec<u64>>>,
}

fn lock(cancelled: &Mutex<Vec<u64>>) -> MutexGuard<'_, Vec<u64>> {
    cancelled.lock().expect("nobody panicked")
}

impl AccountHandle for Uploading {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::CancelUpload { id } = command {
            lock(&self.cancelled).push(id);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

struct Shown<'a> {
    workspace: Entity<Workspace>,
    cancelled: Arc<Mutex<Vec<u64>>>,
    cx: &'a mut VisualTestContext,
}

impl<'a> Shown<'a> {
    fn new(cx: &'a mut TestAppContext) -> Self {
        let cancelled = Arc::default();
        let account = Uploading {
            acct: AcctId::new_random(),
            cancelled: Arc::clone(&cancelled),
        };
        let (workspace, cx) = workspace_of(cx, vec![Arc::new(account)]);
        Self {
            workspace,
            cancelled,
            cx,
        }
    }

    /// The account says how upload `id` of 12 MB stands.
    fn says(&mut self, id: u64, sent: u64, stands: UploadStands) {
        let now = UploadNow {
            id,
            room: RoomKey(1),
            name: "video.mp4".to_owned(),
            sent,
            bytes: 12_000_000,
            stands,
        };
        self.workspace.update(self.cx, |ws, cx| {
            ws.account_event(0, AccountEvent::Upload(now), cx);
        });
        self.cx.run_until_parked();
    }

    fn wait(&mut self, seconds: u64) {
        self.cx
            .executor()
            .advance_clock(Duration::from_secs(seconds));
        self.cx.run_until_parked();
    }

    /// The listed tasks: kind and state, and the words of their lines.
    fn listed(&mut self) -> Vec<String> {
        self.workspace.read_with(self.cx, |ws, _| {
            let tasks = ws.tasks_snap().tasks.into_iter();
            tasks
                .map(|snap| {
                    let task = ws.tasks.task(snap.id).expect("it is listed");
                    let (title, words) = (ws.task_title(task), ws.task_words(task));
                    format!("{} {}: {title}: {words}", snap.kind, snap.state)
                })
                .collect()
        })
    }

    fn first(&mut self) -> (u64, Vec<&'static str>) {
        self.workspace.read_with(self.cx, |ws, _| {
            let task = ws.tasks_snap().tasks.remove(0);
            (task.id, task.offers)
        })
    }
}

/// An upload comes on the list once it is slow, says how much of it is sent,
/// and leaves soon after it is done.
#[gpui::test]
fn an_upload_says_how_far_it_is(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    w.says(7, 0, UploadStands::Going);
    assert_eq!(w.listed(), [""; 0], "not at once");
    w.wait(6);
    let line = |words: &str| {
        [format!(
            "upload running: Upload video.mp4 to general: {words}"
        )]
    };
    assert_eq!(w.listed(), line("Waiting to be sent, 12.0 MB"));
    assert_eq!(w.first().1, ["cancel"], "it can't be paused alone");
    w.says(7, 3_100_000, UploadStands::Going);
    assert_eq!(w.listed(), line("3.1 MB of 12.0 MB sent"));
    w.says(7, 3_100_000, UploadStands::Waits);
    assert_eq!(w.listed(), line("Waits for the connection"));
    w.says(7, 12_000_000, UploadStands::Done);
    assert_eq!(
        w.listed(),
        ["upload done: Upload video.mp4 to general: Done"]
    );
    w.wait(2);
    assert_eq!(w.listed(), [""; 0], "it leaves by itself");
}

/// A cancel reaches the account, and the task ends once the account says it
/// did.
#[gpui::test]
fn an_upload_is_cancelled_from_its_row(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    w.says(7, 1, UploadStands::Going);
    w.wait(6);
    w.cx.simulate_keystrokes("secondary-shift-b");
    w.cx.run_until_parked();
    let (id, _) = w.first();
    click(w.cx, &format!(".task.{id}.cancel"));
    assert_eq!(*lock(&w.cancelled), [7]);
    assert!(w.listed()[0].starts_with("upload cancelling:"));
    w.says(7, 1, UploadStands::Cancelled);
    let listed = w.listed();
    assert!(listed[0].starts_with("upload cancelled:"), "{listed:?}");
    // Of one whose end was missed nothing is said.
    w.says(8, 1, UploadStands::Going);
    w.wait(6);
    assert!(w.listed()[0].starts_with("upload running:"));
    w.says(8, 1, UploadStands::Gone);
    assert!(w.listed().iter().all(|line| !line.contains("running")));
}

/// One the homeserver refuses ends as not done and says why. Sent again from
/// its room it is a new task, and one that was refused before is not listed.
#[gpui::test]
fn a_refused_upload_says_why(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    w.says(6, 0, UploadStands::Refused(SendFailure::Other));
    w.wait(6);
    assert_eq!(w.listed(), [""; 0]);
    w.says(7, 1, UploadStands::Going);
    w.wait(6);
    w.says(7, 1, UploadStands::Refused(SendFailure::Other));
    let why = "Not sent: the server or the connection refused it";
    assert_eq!(
        w.listed(),
        [format!("upload missed: Upload video.mp4 to general: {why}")]
    );
    w.says(7, 1, UploadStands::Going);
    w.wait(6);
    assert!(w.listed()[0].starts_with("upload running:"));
}

/// What an account uploads leaves the list with its actor: the queue keeps
/// it.
#[gpui::test]
fn an_upload_leaves_with_its_account(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    w.says(7, 1, UploadStands::Going);
    w.wait(6);
    assert_eq!(w.listed().len(), 1);
    w.workspace.update(w.cx, |ws, cx| ws.actor_gone(0, cx));
    assert_eq!(w.listed(), [""; 0]);
}

/// A file that goes to several rooms has one task, that of the message.
#[gpui::test]
fn a_file_to_several_rooms_is_one_task(cx: &mut TestAppContext) {
    let mut w = Shown::new(cx);
    w.workspace.update(w.cx, |ws, cx| {
        let sent = |room| About::Sent {
            account: 0,
            room: RoomKey(room),
            name: "a room".to_owned(),
        };
        let what = What::Broadcast { file: true };
        ws.begin_task(None, what, vec![sent(1), sent(2)], None, cx);
    });
    w.says(7, 1, UploadStands::Going);
    w.wait(6);
    assert_eq!(w.listed().len(), 1);
    assert!(w.listed()[0].starts_with("broadcast running:"));
}
