// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Slow work that somebody else carries out and tells of, among the tasks
//! ([D1366](../../../../../docs/architecture.md#decision-records)): an
//! account that is removed, Kyubi's own Tor that starts, the keys that the
//! setting up of recovery saves or a recovery key brings back, and the check
//! of an account's older photos.
//! Only the last can be cancelled.
//!
//! Each is one step. It is listed once it is slow, and a failure is said
//! where the work was asked for, which is also where it is tried again.

use gpui::Context;
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::tasks::{Item, Kind, Phase};
use kyubi_matrix::account::file_facts::{OlderPhotos, OlderPhotosAsk};
use kyubi_matrix::account::tor_service::TorStatus;

use super::super::Workspace;
use super::{About, Task, What};

/// Work that is only watched.
pub(in crate::workspace) struct Watched {
    /// What it is.
    of: Own,
    /// How it stands, in words.
    stands: String,
    /// How much of it is done, from 0 to 1, where that is known.
    pub(super) share: Option<f32>,
}

/// What kind of work is watched.
#[derive(Clone, PartialEq, Eq)]
pub(in crate::workspace) enum Own {
    /// The account of this name is removed from this computer.
    Removal(String),
    /// Kyubi's own Tor starts.
    Tor,
    /// The account sets up recovery, which saves its room keys.
    Recovery,
    /// The account fetches the room keys a recovery key opens.
    Keys,
    /// The account checks its older photos (D584).
    Photos,
}

impl Watched {
    /// What it is for what the core decides: what nobody can stop is like
    /// the images of a room, and the check, which fetches too, like a file.
    pub(super) const fn kind(&self) -> Kind {
        match self.of {
            Own::Removal(_) | Own::Tor | Own::Recovery | Own::Keys => Kind::Images,
            Own::Photos => Kind::Save,
        }
    }

    /// Its name in a snapshot.
    pub(super) const fn name(&self) -> &'static str {
        match self.of {
            Own::Removal(_) => "removal",
            Own::Tor => "tor",
            Own::Recovery => "recovery",
            Own::Keys => "keys",
            Own::Photos => "photos",
        }
    }

    /// What it does, for its line.
    pub(super) fn title(&self) -> String {
        match &self.of {
            Own::Removal(name) => format!("Remove the account {name}"),
            Own::Tor => "Start Tor".to_owned(),
            Own::Recovery => "Set up recovery".to_owned(),
            Own::Keys => "Fetch the keys of your messages".to_owned(),
            Own::Photos => "Check your older photos".to_owned(),
        }
    }

    /// How it stands, while it goes on.
    pub(super) fn stands(&self) -> Option<String> {
        Some(self.stands.clone()).filter(|stands| !stands.is_empty())
    }
}

/// The share `part` is of `all`.
fn share_of(part: usize, all: usize) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "a bar of 72 pixels")]
    let share = part as f32 / all.max(1) as f32;
    share.min(1.)
}

impl Workspace {
    /// Lists work of account `account`, or of none where it outlives it. The
    /// number it answers names the task.
    pub(in crate::workspace) fn watch_work(
        &mut self,
        account: Option<usize>,
        of: Own,
        stands: &str,
        cx: &mut Context<'_, Self>,
    ) -> u64 {
        let what = What::Watched(Watched {
            of,
            stands: stands.to_owned(),
            share: None,
        });
        self.begin_task(account, what, vec![About::Unnamed], None, cx)
    }

    /// Task `id` stands so now.
    pub(in crate::workspace) fn watched_stands(
        &mut self,
        id: u64,
        words: &str,
        share: Option<f32>,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(task) = self.tasks.task_mut(id)
            && let What::Watched(watched) = &mut task.what
        {
            words.clone_into(&mut watched.stands);
            watched.share = share;
            self.tasks_moved(cx);
        }
    }

    /// Task `id` is over: done, or not for the reason given.
    pub(in crate::workspace) fn watched_ended(
        &mut self,
        id: u64,
        ended: Result<(), String>,
        cx: &mut Context<'_, Self>,
    ) {
        let cancelled = self
            .tasks
            .task(id)
            .is_some_and(|task| task.phase() == Phase::Ending);
        let (item, why) = match ended {
            Ok(()) if cancelled => (Item::NotSent, None),
            Ok(()) => (Item::Done, None),
            Err(why) => (Item::Failed, Some(why)),
        };
        self.task_heard(id, 0, item, why, cx);
    }

    /// The task of `of` that goes on, for account `account`.
    fn watched(&self, account: Option<usize>, of: &Own) -> Option<u64> {
        let goes_on = |task: &&Task| {
            task.over.is_none()
                && task.account == account
                && matches!(&task.what, What::Watched(watched) if watched.of == *of)
        };
        self.tasks.list.iter().find(goes_on).map(|task| task.id)
    }

    /// Kyubi's own Tor changed. Its start is listed while an account of this
    /// window needs it: another profile's use of it is none of its business
    /// (D134).
    pub(in crate::workspace) fn tor_moved(&mut self, cx: &mut Context<'_, Self>) {
        let of_it = |a: &crate::accounts::AccountModel| {
            !a.removed && matches!(a.policy, NetworkPolicy::Tor)
        };
        let status = self
            .tor_status(cx)
            .filter(|_| self.accounts.iter().any(of_it));
        let task = self.watched(None, &Own::Tor);
        match status {
            Some(TorStatus::Waiting { percent, blocked }) => {
                let id = task.unwrap_or_else(|| self.watch_work(None, Own::Tor, "", cx));
                let percent = percent.unwrap_or(0).min(100);
                let words = if blocked {
                    format!("Seems to be blocked on this network ({percent}%)")
                } else {
                    format!("{percent}%")
                };
                let share = share_of(usize::from(percent), 100);
                self.watched_stands(id, &words, Some(share), cx);
            }
            Some(TorStatus::Ready { .. }) => {
                if let Some(id) = task {
                    self.watched_ended(id, Ok(()), cx);
                }
            }
            Some(TorStatus::GaveUp { .. }) => {
                if let Some(id) = task {
                    self.watched_ended(id, Err("Tor did not start".to_owned()), cx);
                }
            }
            // Nobody needs it any more.
            None => self.unwatch(None, &Own::Tor, cx),
        }
    }

    /// Takes the task of `of` off the list: nobody will say how it ended.
    fn unwatch(&mut self, account: Option<usize>, of: &Own, cx: &mut Context<'_, Self>) {
        if let Some(id) = self.watched(account, of) {
            self.tasks.list.retain(|listed| listed.id != id);
            self.tasks_moved(cx);
        }
    }

    /// The user cancelled task `id`, which is over when its account says so.
    pub(super) fn end_watched(&self, id: u64) {
        let Some(task) = self.tasks.task(id) else {
            return;
        };
        if let (
            What::Watched(Watched {
                of: Own::Photos, ..
            }),
            Some(account),
        ) = (&task.what, task.account)
        {
            let _gone = self.ask_photos(account, OlderPhotosAsk::Stop);
        }
    }

    /// A check of `account`'s older photos was asked for.
    pub(in crate::workspace) fn photos_begin(
        &mut self,
        account: usize,
        cx: &mut Context<'_, Self>,
    ) {
        if self.watched(Some(account), &Own::Photos).is_none() {
            let _task = self.watch_work(Some(account), Own::Photos, "", cx);
        }
    }

    /// The check of `account`'s older photos is stopped from elsewhere.
    pub(in crate::workspace) fn photos_stop(&mut self, account: usize, cx: &mut Context<'_, Self>) {
        if let Some(id) = self.watched(Some(account), &Own::Photos) {
            self.end_task(id, cx);
        }
    }

    /// The check of `account`'s older photos stands so now.
    pub(in crate::workspace) fn photos_moved(
        &mut self,
        account: usize,
        older: OlderPhotos,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(id) = self.watched(Some(account), &Own::Photos) else {
            return;
        };
        if older.running {
            let words = match older.left {
                0 => String::new(),
                left => format!("{left} left to download"),
            };
            self.watched_stands(id, &words, None, cx);
        } else {
            self.watched_ended(id, Ok(()), cx);
        }
    }

    /// The actor of `account` ended, and a check of its older photos with
    /// it.
    pub(in crate::workspace) fn photos_gone(&mut self, account: usize, cx: &mut Context<'_, Self>) {
        self.unwatch(Some(account), &Own::Photos, cx);
    }

    /// Account `account` has saved `saved` of its `all` room keys, while it
    /// sets up recovery.
    pub(in crate::workspace) fn keys_saved(
        &mut self,
        account: usize,
        (saved, all): (usize, usize),
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(id) = self.watched(Some(account), &Own::Recovery) {
            let words = format!("{saved} of {all} room keys saved");
            self.watched_stands(id, &words, Some(share_of(saved, all)), cx);
        }
    }
}
