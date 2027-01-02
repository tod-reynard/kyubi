// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The acts on several messages that take a request each, as background
//! tasks (D680, D1011): reactions, reports and saved files.
//!
//! Which messages an act takes is `several_messages.rs`'s, and what a
//! reaction does to each the core's `react_all` (TC-15). The account sends
//! the reactions and reports one after the other
//! (`kyubi_matrix::account::message_acts`). Files are fetched here, one
//! after the other, once the user has chosen the folder they all go to, and
//! none of them replaces a file that is there.

use std::path::Path;
use std::pin::{Pin, pin};
use std::sync::Arc;
use std::task::Poll;

use gpui::{Context, PathPromptOptions, Window};
use kyubi_core::tasks::Item;
use kyubi_core::ticks::{React, Reactable, react_all};
use kyubi_matrix::account::actor::{Command, SendError, send_reply};
use kyubi_matrix::account::downloads::{FileKey, NotSaved};
use kyubi_matrix::account::message_acts::{MessagesAct, MessagesCommand};
use kyubi_matrix::account::moderation::{Failure, Stop, stopper};
use kyubi_matrix::account::reactions::plain;
use kyubi_matrix::account::rows::{RoomKey, RowKey, TimelineRow};
use kyubi_matrix::account::send_as::{SendAs, Target};
use kyubi_matrix::storage::AcctId;
use tokio::sync::{mpsc, oneshot};

use super::command_line::sentence;
use super::media::file_of;
use super::messages_at::MessagesAt;
use super::row_actions::Act;
use super::send_as::PendingSend;
use super::several_messages::messages;
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::tasks::{About, Task, What, failed_item, with_ways};
use super::{Workspace, labels};

/// A reaction to several messages that is on its way or waits for an answer.
#[derive(Clone, Debug)]
pub(super) struct ReactAll {
    /// The messages' rows.
    pub rows: Vec<RowKey>,
    /// Whether it is sent, and not taken back.
    pub adds: bool,
}

impl ReactAll {
    /// The send of the reaction `key`, for which `pooled` says whether the
    /// user confirmed acting on pooled rows. None without rows.
    fn send(self, key: String, pooled: bool, target: Target) -> Option<PendingSend> {
        Some(PendingSend::React {
            row: *self.rows.first()?,
            key,
            pooled,
            several: Some(self),
            target,
        })
    }
}

/// What a task does to each of several messages.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum OnMessages {
    /// It reacts to them, or takes the account's reaction back.
    React { key: String, adds: bool },
    /// It reports them for this reason.
    Report { reason: String },
    /// It saves their files.
    Save,
}

impl OnMessages {
    pub(super) const fn is_report(&self) -> bool {
        matches!(self, Self::Report { .. })
    }

    /// What it does to `n` messages, as a task's line names it.
    pub(super) fn title(&self, n: usize) -> String {
        match self {
            Self::React { key, adds: true } => {
                format!("React with {} to {}", shown(key), messages(n))
            }
            Self::React { key, adds: false } => {
                format!("Take {} back from {}", shown(key), messages(n))
            }
            Self::Report { .. } => format!("Report {}", messages(n)),
            Self::Save if n == 1 => "Save 1 file".to_owned(),
            Self::Save => format!("Save {n} files"),
        }
    }
}

/// A reaction's key as a line names it: the address of a picture says
/// nothing, and a long text would push the rest out.
fn shown(key: &str) -> String {
    const LONGEST: usize = 24;
    if key.starts_with("mxc://") {
        "a custom emoji".to_owned()
    } else if key.chars().count() > LONGEST {
        let start: String = key.chars().take(LONGEST).collect();
        format!("{start}…")
    } else {
        key.to_owned()
    }
}

/// A message that a step of a task is about.
#[derive(Clone)]
pub(super) struct OneMessage {
    pub(super) room: RoomKey,
    pub(super) row: RowKey,
    /// Who sent it, or its file's name; none for a sender without one.
    name: Option<String>,
    /// The sender's ID where they have no name.
    pub(super) id: Option<String>,
    /// When it was sent, to tell it from the others; none for a file.
    time: Option<String>,
    /// Its file, for one that is saved.
    file: Option<FileKey>,
}

impl OneMessage {
    /// Message `row` of `room`, as an act that saves files or another names
    /// it.
    fn of(room: RoomKey, row: &TimelineRow, saves: bool) -> Self {
        let file = file_of(row).filter(|_| saves);
        let by_id = file.is_none() && row.named_by_id();
        let name = match &file {
            Some(file) => Some(file.name.to_string()),
            None => (!by_id).then(|| row.sender_name.clone()),
        };
        let time = row.time.and_then(labels::moment);
        Self {
            room,
            row: row.key,
            name,
            id: by_id.then(|| row.sender_name.clone()),
            time: time.filter(|_| file.is_none()),
            file: file.map(|file| file.file),
        }
    }

    fn timed(&self, name: &str) -> String {
        match &self.time {
            Some(time) => format!("{name}, {time}"),
            None => name.to_owned(),
        }
    }

    /// What a screen reader is told of it, which is told no ID.
    pub(super) fn said(&self) -> String {
        self.timed(self.name.as_deref().unwrap_or("Someone without a name"))
    }

    /// The name that is drawn; none where the ID says it alone.
    pub(super) fn drawn(&self) -> Option<String> {
        match &self.name {
            Some(name) => Some(self.timed(name)),
            None => self.time.clone(),
        }
    }
}

/// How an act on several messages begins.
#[derive(Default)]
pub(super) struct Begun {
    /// Whether the user confirmed acting on messages the key pool decrypted.
    pub(super) pooled: bool,
    /// The panel a send comes from, whose question it is which account
    /// sends, and whether the user has answered it.
    pub(super) sent_from: Option<(u64, bool)>,
    /// The task whose rest this is, which is listed again if nothing begins.
    pub(super) again: Option<Task>,
}

/// `name` for the `nth` file of that name in a folder, from 1, before what
/// tells its kind.
fn numbered(name: &str, nth: usize) -> String {
    if nth <= 1 {
        return name.to_owned();
    }
    match name.rsplit_once('.') {
        Some((stem, kind)) if !stem.is_empty() => format!("{stem} ({nth}).{kind}"),
        _ => format!("{name} ({nth})"),
    }
}

/// How often another name is tried for a file whose name is taken.
const NAMES: usize = 1000;

impl Workspace {
    /// The messages among `rows` that the reaction `key` is sent to, or
    /// taken back from, and whether it is sent.
    fn reaction_to(key: &str, rows: &[TimelineRow]) -> (Vec<TimelineRow>, bool) {
        let chosen: Vec<Reactable> = rows
            .iter()
            .map(|row| {
                let there = super::several_messages::is_there(row);
                Reactable {
                    may_add: there,
                    may_take_back: there,
                    own: row
                        .reactions
                        .iter()
                        .any(|r| r.own && plain(&r.key) == plain(key)),
                }
            })
            .collect();
        let acts = react_all(&chosen);
        let adds = acts.contains(&React::Add);
        let taken = rows.iter().zip(&acts);
        let taken = taken.filter(|(_, act)| **act != React::Leave);
        (taken.map(|(row, _)| row.clone()).collect(), adds)
    }

    /// Whether reacting with `key` to `rows` takes it back from them.
    pub(super) fn takes_back(key: &str, rows: &[TimelineRow]) -> bool {
        let (rows, adds) = Self::reaction_to(key, rows);
        !rows.is_empty() && !adds
    }

    /// Reacts with `key` to the messages `rows` of `at` that lack it, or
    /// takes it back from all where none does. Asks first where the key pool
    /// decrypted one of them.
    pub(super) fn react_to_several(
        &mut self,
        at: MessagesAt,
        key: String,
        rows: &[TimelineRow],
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (rows, _) = Self::reaction_to(&key, rows);
        if rows.is_empty() {
            return self.refuse("Refused: none of the selected messages has been sent", cx);
        }
        self.act_on_several(at, &Act::React(key), &rows, window, cx);
    }

    /// Sends the reaction `key` for `rows` of `at`, or takes it back, once
    /// no question is left but that of the account.
    pub(super) fn send_reactions(
        &mut self,
        at: MessagesAt,
        key: &str,
        rows: &[RowKey],
        pooled: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (account, room) = (at.account, at.room);
        let rows = self.rows_named((account, room), rows);
        // The user may have reacted by hand while a question was open.
        let (rows, adds) = Self::reaction_to(key, &rows);
        if rows.is_empty() {
            return self.refuse("Refused: the selected messages are not here any more", cx);
        }
        let Some(acct) = self.accounts.get(account).map(|model| model.acct) else {
            return;
        };
        let rows = rows.iter().map(|row| row.key).collect();
        let all = ReactAll { rows, adds };
        let pending = all.send(key.to_owned(), pooled, Target { acct, room });
        if let Some(pending) = pending {
            self.dispatch_send(at.panel.raw(), account, room, pending, false, window, cx);
        }
    }

    /// The loaded messages of `room` or of its threads that `keys` name, in
    /// the room's order.
    pub(super) fn rows_named(
        &self,
        (account, room): (usize, RoomKey),
        keys: &[RowKey],
    ) -> Vec<TimelineRow> {
        let model = self.accounts.get(account);
        let own = model.and_then(|model| model.timelines.get(&room));
        let all = own.into_iter().chain(self.threads.rows_in(account, room));
        all.flatten()
            .filter(|row| keys.contains(&row.key))
            .cloned()
            .collect()
    }

    /// Whether the account at `account` is still `acct`, and here.
    fn still_here(&self, account: usize, acct: AcctId) -> bool {
        let model = self.accounts.get(account);
        model.is_some_and(|model| !model.removed && model.acct == acct)
    }

    /// Has the account do `act` to `rows` of `room`, as a background task.
    pub(super) fn begin_on_messages(
        &mut self,
        (account, room): (usize, RoomKey),
        act: OnMessages,
        rows: &[RowKey],
        begun: Begun,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let rows = self.rows_named((account, room), rows);
        let listed = rows.iter().map(|row| OneMessage::of(room, row, false));
        self.begin_on_listed((account, room), act, listed.collect(), begun, window, cx);
    }

    fn begin_on_listed(
        &mut self,
        (account, room): (usize, RoomKey),
        act: OnMessages,
        listed: Vec<OneMessage>,
        begun: Begun,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Begun {
            pooled,
            sent_from,
            again,
        } = begun;
        let Some(model) = self.accounts.get(account).filter(|model| !model.removed) else {
            return self.refuse("Refused: the account is not connected", cx);
        };
        let acct = model.acct;
        let confirmed = sent_from.is_some_and(|(_, confirmed)| confirmed);
        let asked = match &act {
            OnMessages::React { key, adds } => MessagesAct::React {
                key: key.clone(),
                adds: *adds,
                send_as: SendAs {
                    acct: model.acct,
                    confirmed_for: confirmed.then_some(model.acct),
                },
                target: Target {
                    acct: model.acct,
                    room,
                },
            },
            OnMessages::Report { reason } => MessagesAct::Report {
                reason: reason.clone(),
            },
            // Files are fetched one by one (`save_files`).
            OnMessages::Save => return,
        };
        let (mut stopper, stop) = stopper();
        let mut ways = stopper.ways();
        let (answers, mut come) = mpsc::unbounded_channel();
        let (done, begun) = send_reply();
        let command = Command::Messages(MessagesCommand {
            room,
            rows: listed.iter().map(|one| one.row).collect(),
            act: asked,
            confirmed: pooled,
            stop,
            answers,
            done,
        });
        if model.handle.command(command).is_err() {
            if let Some(again) = again {
                self.put_task_back(again, cx);
            }
            return self.refuse("Refused: the account is not connected", cx);
        }
        let pending = match (&act, sent_from) {
            (OnMessages::React { key, adds }, Some((panel, _))) => {
                let number = self.next_send();
                let ui = self.timeline_ui.entry(panel).or_default();
                ui.sends.push(number);
                let all = ReactAll {
                    rows: listed.iter().map(|one| one.row).collect(),
                    adds: *adds,
                };
                all.send(key.clone(), pooled, Target { acct, room })
                    .map(|send| (number, send))
            }
            _ => None,
        };
        cx.spawn_in(window, async move |this, cx| {
            let outcome = begun.await.unwrap_or(Err(SendError::Gone));
            let task = this.in_place(cx, |this, window, cx| {
                let begins = outcome.is_ok();
                match (pending, outcome) {
                    (Some((number, pending)), outcome) => {
                        this.sent(number, (account, room), pending, outcome, window, cx);
                    }
                    (None, Err(why)) => {
                        let title = act.title(listed.len());
                        this.status = Some(StatusLine::failed(format!("{title}: {why}")));
                        cx.notify();
                    }
                    (None, Ok(())) => {}
                }
                // It was removed, or went to another profile, meanwhile:
                // nothing of it is listed here any more.
                if !this.still_here(account, acct) {
                    stopper.stop();
                    return None;
                }
                if let Some(again) = again.filter(|_| !begins) {
                    this.put_task_back(again, cx);
                }
                let steps = listed.into_iter().map(About::OneMessage).collect();
                let what = What::OnMessages { room, act, pooled };
                begins.then(|| this.begin_task(Some(account), what, steps, Some(stopper), cx))
            });
            let Ok(Some(task)) = task else {
                return;
            };
            loop {
                let next = match &mut ways {
                    Some(ways) => {
                        with_ways(ways, come.recv(), |new| {
                            let _gone = this.update(cx, |this, cx| this.task_ways(task, &new, cx));
                        })
                        .await
                    }
                    None => come.recv().await,
                };
                let Some((at, answer)) = next else {
                    break;
                };
                let _gone = this.update(cx, |this, cx| {
                    let (item, why) = match answer {
                        Ok(()) => (Item::Done, None),
                        Err(Failure::Stopped) => (Item::NotSent, None),
                        Err(why) => (failed_item(why), Some(sentence(&why.to_string()))),
                    };
                    this.task_heard(task, at, item, why, cx);
                });
            }
            let _gone = this.update(cx, |this, cx| this.task_gone(task, cx));
        })
        .detach();
    }

    /// Asks where the files of `rows` go, and saves them all there.
    pub(super) fn save_files(
        &mut self,
        (account, room): (usize, RoomKey),
        rows: &[TimelineRow],
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let files = rows.iter().map(|row| OneMessage::of(room, row, true));
        let files: Vec<OneMessage> = files.filter(|one| one.file.is_some()).collect();
        self.save_listed((account, room), files, None, window, cx);
    }

    /// Saves `files`, the ones that task `before` left where there is one.
    fn save_listed(
        &mut self,
        (account, room): (usize, RoomKey),
        files: Vec<OneMessage>,
        before: Option<u64>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // The actor that has the account now, and no later one: an account
        // that stops ends the command (D682).
        let model = self.accounts.get(account).filter(|model| !model.removed);
        let Some((acct, handle)) = model.map(|model| (model.acct, Arc::clone(&model.handle)))
        else {
            return self.refuse("Refused: the account is not connected", cx);
        };
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Save here".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let folder = match chosen.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Ok(None)) => return,
                Ok(Err(_)) | Err(_) => None,
            };
            let Some(folder) = folder else {
                let _gone = this.update(cx, |this, cx| {
                    const NO_DIALOG: &str =
                        "No file was saved: the folder dialog could not be opened";
                    this.say(StatusLine::failed(NO_DIALOG), cx);
                });
                return;
            };
            let (stopper, mut stop) = stopper();
            let begun = this.update(cx, |this, cx| {
                // The dialog may have been open for long.
                if !this.still_here(account, acct) {
                    this.refuse("Refused: the account is not connected", cx);
                    return None;
                }
                this.media.saves_to(folder.clone());
                if let Some(before) = before {
                    this.drop_task(before, cx);
                }
                let what = What::OnMessages {
                    room,
                    act: OnMessages::Save,
                    pooled: false,
                };
                let steps = files.iter().cloned().map(About::OneMessage).collect();
                Some(this.begin_task(Some(account), what, steps, Some(stopper), cx))
            });
            let Ok(Some(task)) = begun else {
                return;
            };
            for (at, one) in files.iter().enumerate() {
                let outcome = if stop.may_go().await {
                    let Some(file) = one.file else {
                        continue;
                    };
                    let (done, answer) = oneshot::channel();
                    let fetch = Command::FetchFile { file, room, done };
                    if handle.command(fetch).is_err() {
                        break;
                    }
                    save_one(&this, answer, &mut stop, &folder, cx).await
                } else {
                    Err(None)
                };
                let _gone = this.update(cx, |this, cx| match outcome {
                    Ok(()) => this.task_heard(task, at, Item::Done, None, cx),
                    Err(None) => this.task_heard(task, at, Item::NotSent, None, cx),
                    Err(why) => this.task_heard(task, at, Item::Failed, why, cx),
                });
            }
            let _gone = this.update(cx, |this, cx| this.task_gone(task, cx));
        })
        .detach();
    }

    /// Has `act` done to the messages `left` that task `id` did not do.
    pub(super) fn messages_again(
        &mut self,
        id: u64,
        (account, room): (usize, RoomKey),
        (act, pooled): (OnMessages, bool),
        left: Vec<OneMessage>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if act == OnMessages::Save {
            return self.save_listed((account, room), left, Some(id), window, cx);
        }
        if act.is_report() && self.reporting_is_off(account) {
            return self.refuse("Refused: this account cannot report now", cx);
        }
        // Those that are not loaded any more stay in the list, as not done.
        let rows: Vec<RowKey> = left.iter().map(|one| one.row).collect();
        if self.rows_named((account, room), &rows).is_empty() {
            return self.refuse("Refused: open the room these messages are in first", cx);
        }
        // A room that asks which account sends asks in the panel that shows
        // them.
        let panels = self.message_panels(account, room);
        let shows = |at: &&MessagesAt| rows.iter().any(|row| self.row_of(**at, *row).is_some());
        let panel = panels.iter().find(shows).map(|at| at.panel.raw());
        let begun = Begun {
            pooled,
            sent_from: panel.map(|panel| (panel, false)),
            again: self.set_task_aside(id, cx),
        };
        self.begin_on_listed((account, room), act, left, begun, window, cx);
    }
}

/// Waits for one file and writes it into `folder`, under a name no file has
/// there. Why it is not there, or nothing for one the user gave up.
async fn save_one(
    this: &gpui::WeakEntity<Workspace>,
    answer: oneshot::Receiver<
        Result<
            kyubi_matrix::account::downloads::ReceivedFile,
            kyubi_matrix::account::downloads::NotFetched,
        >,
    >,
    stop: &mut Stop,
    folder: &Path,
    cx: &mut gpui::AsyncWindowContext,
) -> Result<(), Option<String>> {
    let fetched = {
        let mut answer = answer;
        let mut ended = pin!(stop.ended());
        std::future::poll_fn(|cx| {
            if ended.as_mut().poll(cx).is_ready() {
                return Poll::Ready(None);
            }
            Pin::new(&mut answer).poll(cx).map(Some)
        })
        .await
    };
    // Dropping the answer has given the file up.
    let file = match fetched.ok_or(None)? {
        Ok(Ok(file)) => file,
        Ok(Err(why)) => return Err(Some(sentence(&why.to_string()))),
        Err(_stopped) => return Err(Some("The account is not connected".to_owned())),
    };
    let folder = folder.to_path_buf();
    let writing = this.update(cx, |this, cx| {
        let writes = this.media.writes.clone();
        cx.background_executor().spawn(async move {
            for nth in 1..=NAMES {
                let target = folder.join(numbered(file.name(), nth));
                match file.save(&target, false, &writes) {
                    Err(NotSaved::Exists) => {}
                    written => return written,
                }
            }
            Err(NotSaved::Exists)
        })
    });
    match writing {
        Ok(writing) => match writing.await {
            Ok(_mark) => Ok(()),
            Err(why) => Err(Some(sentence(&why.to_string()))),
        },
        Err(_gone) => Err(None),
    }
}

#[cfg(test)]
mod tests {
    use super::{OnMessages, numbered, shown};

    #[test]
    fn a_name_that_is_taken_gets_a_number() {
        for (name, nth, wanted) in [
            ("photo.jpg", 1, "photo.jpg"),
            ("photo.jpg", 2, "photo (2).jpg"),
            ("notes", 3, "notes (3)"),
            (".hidden", 2, ".hidden (2)"),
            ("a.tar.gz", 2, "a.tar (2).gz"),
        ] {
            assert_eq!(numbered(name, nth), wanted);
        }
    }

    #[test]
    fn a_line_names_no_address() {
        assert_eq!(shown("mxc://hs.test/abc"), "a custom emoji");
        assert_eq!(shown(&"x".repeat(30)), format!("{}…", "x".repeat(24)));
        let react = |adds| OnMessages::React {
            key: "🎉".to_owned(),
            adds,
        };
        assert_eq!(react(true).title(3), "React with 🎉 to 3 messages");
        assert_eq!(react(false).title(1), "Take 🎉 back from 1 message");
        assert_eq!(OnMessages::Save.title(2), "Save 2 files");
    }
}
