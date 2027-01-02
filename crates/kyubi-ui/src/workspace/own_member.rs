// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `/myroomnick` and `/myroomavatar`
//! ([D469](../../../../docs/architecture.md#decision-records)): the name and
//! the picture the user has in one room, which everyone in it sees. What is
//! sent, and that a picture goes out clean, is decided by
//! `kyubi_matrix::account::own_member`; this file asks for the file and says
//! what came of it. The command stays in its composer until it is done.

use std::sync::Arc;

use gpui::{AppContext as _, Context, PathPromptOptions, Window};
use kyubi_feature_api::command_line::Parsed;
use kyubi_matrix::account::actor::{AccountHandle, Command};
use kyubi_matrix::account::mentions::DraftText;
use kyubi_matrix::account::moderation::ModerationCommand;
use kyubi_matrix::account::own_member::{OwnChange, OwnChanged};
use kyubi_matrix::account::rows::RoomKey;

use super::Workspace;
use super::command_table::CLEAR;
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::tasks::job::unlisted;
use super::typed_in::TypedIn;

/// The largest file that is read for a picture, in bytes.
const LARGEST: u64 = 64 * 1024 * 1024;

/// The file at `path`, if it is one of a picture's size.
pub(super) fn read(path: &std::path::Path) -> Option<Vec<u8>> {
    let size = std::fs::metadata(path).ok()?.len();
    (size <= LARGEST)
        .then(|| std::fs::read(path).ok())
        .flatten()
}

/// What a change is made with: where the command was typed, and whose it is.
struct OwnAsk {
    name: String,
    typed: TypedIn,
    handle: Arc<dyn AccountHandle>,
    room: RoomKey,
}

impl Workspace {
    /// Runs `/myroomnick`, called `name`, typed as `body` in the focused
    /// panel.
    pub(super) fn own_name(
        &mut self,
        name: &str,
        at: (usize, RoomKey),
        given: &Parsed,
        body: &DraftText,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let text = given.rest.text.trim();
        let wrong = match (text.is_empty(), given.has(CLEAR)) {
            (true, false) => Some("it has no name; --clear goes back to your account's own"),
            (false, true) => Some("--clear takes no name"),
            _ if text.contains('\n') => Some("a name has one line"),
            _ => None,
        };
        if let Some(wrong) = wrong {
            return self.refuse(format!("Refused: /{name}: {wrong}"), cx);
        }
        let change = if given.has(CLEAR) {
            OwnChange::AccountName
        } else {
            OwnChange::Name(text.to_owned())
        };
        if let Some(ask) = self.own_ask(name, at, body, window, cx) {
            self.change_own(ask, change, window, cx);
        }
    }

    /// Runs `/myroomavatar`, called `name`: asks for the file first.
    pub(super) fn own_picture(
        &mut self,
        name: &str,
        at: (usize, RoomKey),
        given: &Parsed,
        body: &DraftText,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ask) = self.own_ask(name, at, body, window, cx) else {
            return;
        };
        if given.has(CLEAR) {
            return self.change_own(ask, OwnChange::AccountPicture, window, cx);
        }
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let picture = match chosen.await {
                Ok(Ok(Some(paths))) => {
                    let Some(path) = paths.into_iter().next() else {
                        return;
                    };
                    let bytes = cx.background_spawn(async move { read(&path) }).await;
                    bytes.ok_or("the file could not be read, or is too large")
                }
                // Closed without a choice.
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(_no_dialog)) => Err("the system's file dialog did not open"),
            };
            let _asked = this.in_place(cx, |this, window, cx| match picture {
                Ok(bytes) => this.change_own(ask, OwnChange::Picture(bytes), window, cx),
                Err(why) => this.say(StatusLine::failed(format!("/{}: {why}", ask.name)), cx),
            });
        })
        .detach();
    }

    /// What a change needs, unless the panel waits for something else.
    fn own_ask(
        &mut self,
        name: &str,
        (account, room): (usize, RoomKey),
        body: &DraftText,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<OwnAsk> {
        let typed = self.typed_in(body, window, cx)?;
        let handle = self.accounts.get(account).filter(|model| !model.removed);
        let Some(handle) = handle.map(|model| Arc::clone(&model.handle)) else {
            self.refuse("Refused: the account is not connected", cx);
            return None;
        };
        Some(OwnAsk {
            name: name.to_owned(),
            typed,
            handle,
            room,
        })
    }

    /// Has the account make `change`, and says what came of it.
    fn change_own(
        &mut self,
        ask: OwnAsk,
        change: OwnChange,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let OwnAsk {
            name,
            typed,
            handle,
            room,
        } = ask;
        let (waits, done, same) = match &change {
            OwnChange::Name(_) => (
                "Changing your name in this room…",
                "Everyone in this room now sees your new name",
                "That is your name in this room already",
            ),
            OwnChange::AccountName => (
                "Changing your name in this room…",
                "This room shows your account's name again",
                "This room shows your account's name already",
            ),
            OwnChange::Picture(_) => (
                "Uploading your picture…",
                "Everyone in this room now sees your new picture",
                "That is your picture in this room already",
            ),
            OwnChange::AccountPicture => (
                "Changing your picture in this room…",
                "This room shows your account's picture again",
                "This room shows your account's picture already",
            ),
        };
        let (answer, came) = tokio::sync::oneshot::channel();
        // Nothing stops it: it is one request, or an upload and one.
        let (stopper, stop) = unlisted();
        let asked = handle.command(Command::Moderation(ModerationCommand::Own {
            room,
            change,
            stop,
            done: answer,
        }));
        if asked.is_err() {
            return self.refuse("Refused: the account is not connected", cx);
        }
        self.say(waits, cx);
        cx.spawn_in(window, async move |this, cx| {
            let came = came.await;
            drop(stopper);
            let _said = this.in_place(cx, |this, window, cx| {
                let line: StatusLine = match came {
                    Ok(Ok(changed)) => {
                        this.take_command(typed, window, cx);
                        match changed {
                            OwnChanged::Done => done.into(),
                            OwnChanged::Same => same.into(),
                        }
                    }
                    Ok(Err(why)) => StatusLine::failed(format!("/{name}: {why}")),
                    Err(_gone) => StatusLine::failed("The account is not connected"),
                };
                this.say(line, cx);
            });
        })
        .detach();
    }
}
