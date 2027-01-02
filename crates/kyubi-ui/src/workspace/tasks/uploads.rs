// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The files an account uploads, among the tasks
//! ([D1365](../../../../../docs/architecture.md#decision-records)).
//!
//! A file waits in its room's send queue, which the account follows
//! (`kyubi_matrix::account::uploads`) and says how much of it is sent. Each
//! is one task, over once the homeserver has the file. It can't be paused,
//! since the messages behind it would wait too, and it isn't kept over a
//! restart: the queue keeps it, and the account tells of it again.

use gpui::Context;
use kyubi_core::tasks::Item;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::uploads::{UploadNow, UploadStands};

use super::super::Workspace;
use super::super::previews::in_words;
use super::{About, Task, TasksUi, What};

/// How an upload that goes on stands, in words.
pub(super) fn sent_words(now: &UploadNow) -> String {
    match (now.stands, now.bytes) {
        (UploadStands::Waits, _) => "Waits for the connection".to_owned(),
        (_, 0) => "Waiting to be sent".to_owned(),
        (_, bytes) if now.sent == 0 => format!("Waiting to be sent, {}", in_words(bytes)),
        (_, bytes) => format!(
            "{} of {} sent",
            in_words(now.sent.min(bytes)),
            in_words(bytes)
        ),
    }
}

/// How much of it is sent, from 0 to 1.
pub(super) fn sent_share(now: &UploadNow) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "a bar of 72 pixels")]
    let share = now.sent as f32 / now.bytes.max(1) as f32;
    share.min(1.)
}

impl TasksUi {
    /// The task of upload `id`, while it goes on.
    fn upload(&mut self, id: u64) -> Option<&mut Task> {
        self.list.iter_mut().find(|task| {
            task.over.is_none() && matches!(&task.what, What::Upload(now) if now.id == id)
        })
    }

    /// Whether a message to several rooms, which has a task of its own,
    /// takes a file to `room` of account `account` now.
    fn sends_a_file_to(&self, account: usize, room: RoomKey) -> bool {
        self.list.iter().any(|task| {
            task.over.is_none()
                && matches!(task.what, What::Broadcast { file: true })
                && task.steps.iter().any(|step| {
                    matches!(
                        step.about,
                        About::Sent { account: of, room: to, .. } if (of, to) == (account, room)
                    )
                })
        })
    }

    /// The actor of account `account` has ended, or the account is removed:
    /// what it uploads leaves the list. Whether anything did.
    pub(super) fn uploads_gone(&mut self, account: usize) -> bool {
        let before = self.list.len();
        self.list.retain(|task| {
            task.account != Some(account)
                || task.over.is_some()
                || !matches!(task.what, What::Upload(_))
        });
        self.list.len() != before
    }
}

impl Workspace {
    /// Account `account` says how one of its uploads stands.
    pub(in crate::workspace) fn upload_heard(
        &mut self,
        account: usize,
        now: UploadNow,
        cx: &mut Context<'_, Self>,
    ) {
        let (id, stands) = (now.id, now.stands);
        let told = self.tasks.upload(id).map(|task| {
            task.what = What::Upload(now.clone());
            task.id
        });
        let goes_on = matches!(stands, UploadStands::Going | UploadStands::Waits);
        let Some(task) = told.or_else(|| {
            // What was refused before is the room's to say, where the user
            // decides about it.
            let listed = goes_on && !self.tasks.sends_a_file_to(account, now.room);
            let what = What::Upload(now);
            listed.then(|| self.begin_task(Some(account), what, vec![About::Unnamed], None, cx))
        }) else {
            return;
        };
        // While it goes on it stays a step that waits: one that is out could
        // not end as never sent (BT-1), and a file that was taken back was
        // not.
        let (item, why) = match stands {
            UploadStands::Going | UploadStands::Waits => return self.tasks_moved(cx),
            UploadStands::Done => (Item::Done, None),
            // Nobody knows how it ended, so nothing is said of it.
            UploadStands::Gone => {
                self.tasks.list.retain(|listed| listed.id != task);
                return self.tasks_moved(cx);
            }
            UploadStands::Refused(why) => (Item::Failed, Some(format!("Not sent: {}", why.text()))),
            UploadStands::Cancelled => {
                // Also where the user took it back in its room.
                if let Some(task) = self.tasks.task_mut(task) {
                    let _taken = task.work.end();
                }
                (Item::NotSent, None)
            }
        };
        self.task_heard(task, 0, item, why, cx);
    }

    /// The user cancelled task `id`, which uploads a file. It is over when
    /// the account says so.
    pub(super) fn end_upload(&self, id: u64) {
        let Some(task) = self.tasks.task(id) else {
            return;
        };
        if let (What::Upload(now), Some(account)) = (&task.what, task.account)
            && let Some(model) = self.accounts.get(account)
        {
            let _gone = model.handle.command(Command::CancelUpload { id: now.id });
        }
    }
}
