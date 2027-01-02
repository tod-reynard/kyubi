// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The form of a verification panel that saves the account's message keys to
//! a file, or takes some from one, under a passphrase (D1421).
//!
//! To save, the passphrase is typed twice, and then the system asks where the
//! file goes. To take keys from a file, the system asks for it first. What was
//! typed is in no snapshot, goes to the account's actor alone, and is dropped
//! with the form.

use std::path::PathBuf;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Entity, Focusable as _, PathPromptOptions, Role, SharedString, Window, div,
};
use gpui_base::input::{InputAccessibility, InputState};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::crypto::secret_key;
use kyubi_matrix::account::key_export::{
    KeyFileCommand, KeyFileError, Loaded, loaded_reply, saved_reply,
};
use kyubi_matrix::account::rows::RoomKey;

use super::view::part;
use super::{VERIFICATION_VIEW, actions};
use crate::theme::scaled;
use crate::workspace::Workspace;
use crate::workspace::status::StatusLine;

/// The name a file of keys is offered under. It says nothing of the account.
const FILE_NAME: &str = "message-keys.txt";

const NO_DIALOG: &str = "The system's file dialog did not open";

const GONE: &str = "Refused: the account is not connected";

/// What the form does once it is sent.
#[derive(Clone, PartialEq, Eq)]
enum Act {
    /// Saves the keys, those of one room alone if one is named.
    Export(Option<RoomKey>),
    /// Takes the keys of this file.
    Import(PathBuf),
}

/// The open form.
pub(super) struct KeyFile {
    act: Act,
    passphrase: Entity<InputState>,
    /// The same again, for a file that is written.
    again: Option<Entity<InputState>>,
}

impl KeyFile {
    /// What the form does, for the snapshot.
    pub(super) const fn name(&self) -> &'static str {
        match self.act {
            Act::Export(None) => "export",
            Act::Export(Some(_)) => "export_room",
            Act::Import(_) => "import",
        }
    }
}

impl Workspace {
    /// `verification::ExportKeys`.
    pub(in crate::workspace) fn export_keys(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.ask_passphrase(Act::Export(None), window, cx);
    }

    /// `account_removal::ExportKeysFirst` and `room_info::ExportKeys`: opens
    /// account `account`'s verification panel with the form in it.
    pub(in crate::workspace) fn export_keys_of(
        &mut self,
        account: usize,
        room: Option<RoomKey>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.open_verification_of(account, window, cx);
        if self.focused_verification() == Some(account) {
            self.ask_passphrase(Act::Export(room), window, cx);
        }
    }

    /// `verification::ImportKeys`: asks for the file, and then for what opens
    /// it.
    pub(in crate::workspace) fn import_keys(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(account) = self.acting_verification(cx) else {
            return;
        };
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let chosen = chosen.await;
            let _closed = this.update_in(cx, |this, window, cx| {
                let file = match chosen {
                    Ok(Ok(Some(paths))) => paths.into_iter().next(),
                    Ok(Ok(None)) => None,
                    Ok(Err(_)) | Err(_) => {
                        this.status = Some(StatusLine::failed(NO_DIALOG));
                        cx.notify();
                        return;
                    }
                };
                // The panel may have made way while the dialog was open.
                if let Some(file) = file
                    && this.focused_verification() == Some(account)
                {
                    this.ask_passphrase(Act::Import(file), window, cx);
                }
            });
        })
        .detach();
    }

    /// Opens the form in the focused verification panel.
    fn ask_passphrase(&mut self, act: Act, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(account) = self.acting_verification(cx) else {
            return;
        };
        let panel = self.layout.focused_panel().raw();
        let passphrase = field(panel, "passphrase", "Passphrase", window, cx);
        let again = matches!(act, Act::Export(_)).then(|| {
            field(
                panel,
                "passphrase_again",
                "The same passphrase again",
                window,
                cx,
            )
        });
        let handle = passphrase.read(cx).focus_handle(cx);
        let state = self.verification.accounts.entry(account).or_default();
        state.trouble = None;
        state.key_file = Some(KeyFile {
            act,
            passphrase,
            again,
        });
        window.focus(&handle, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// `verification::CancelKeyFile`: closes the form.
    pub(in crate::workspace) fn cancel_key_file(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(account) = self.focused_verification() {
            self.close_key_file(account, window, cx);
        }
    }

    fn close_key_file(&mut self, account: usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        let state = self.verification.accounts.get_mut(&account);
        if let Some(form) = state.and_then(|s| s.key_file.take()) {
            for field in std::iter::once(form.passphrase).chain(form.again) {
                field.update(cx, |field, cx| field.set_value("", window, cx));
            }
        }
        let handle = self.handle_for(self.layout.focused_panel(), cx);
        window.focus(&handle, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// `verification::SubmitKeyFile`: goes to the second field from the first,
    /// and sends the form from the last one.
    pub(in crate::workspace) fn submit_key_file(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(account) = self.focused_verification() else {
            return;
        };
        let form = self.verification.accounts.get(&account);
        let Some(form) = form.and_then(|s| s.key_file.as_ref()) else {
            self.status = Some("Refused: no file of keys is asked about".into());
            cx.notify();
            return;
        };
        let typed = form.passphrase.read(cx).value();
        if typed.is_empty() {
            self.status = Some("Refused: type a passphrase first".into());
            cx.notify();
            return;
        }
        if let Some(again) = &form.again {
            let second = again.read(cx).value();
            if second != typed {
                // `enter` in the first field goes on to the second.
                if second.is_empty() {
                    let handle = again.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                } else {
                    self.status = Some("Refused: the two passphrases are not the same".into());
                }
                cx.notify();
                return;
            }
        }
        let act = form.act.clone();
        let passphrase = secret_key(typed.to_string());
        self.close_key_file(account, window, cx);
        match act {
            Act::Import(path) => {
                let (done, answer) = loaded_reply();
                let command = KeyFileCommand::Load {
                    passphrase,
                    path,
                    done,
                };
                if !self.send_key_file(account, command, cx) {
                    return;
                }
                cx.spawn(async move |this, cx| {
                    let loaded = answer.await.map(|l| l.map(loaded_words));
                    let _closed =
                        this.update(cx, |this, cx| this.key_file_done(account, loaded, cx));
                })
                .detach();
            }
            Act::Export(room) => {
                let asked = cx.prompt_for_new_path(&self.save_folder(cx), Some(FILE_NAME));
                cx.spawn(async move |this, cx| {
                    let path = match asked.await {
                        Ok(Ok(Some(path))) => path,
                        Ok(Ok(None)) => return,
                        Ok(Err(_)) | Err(_) => {
                            let _closed = this.update(cx, |this, cx| {
                                this.status = Some(StatusLine::failed(NO_DIALOG));
                                cx.notify();
                            });
                            return;
                        }
                    };
                    let (done, answer) = saved_reply();
                    let command = KeyFileCommand::Save {
                        room,
                        passphrase,
                        path,
                        done,
                    };
                    let sent = this.update(cx, |this, cx| this.send_key_file(account, command, cx));
                    if sent.is_ok_and(|sent| sent) {
                        let saved = answer.await.map(|s| s.map(saved_words));
                        let _closed =
                            this.update(cx, |this, cx| this.key_file_done(account, saved, cx));
                    }
                })
                .detach();
            }
        }
    }

    /// Hands `command` to account `account`'s actor, and says whether it went.
    fn send_key_file(
        &mut self,
        account: usize,
        command: KeyFileCommand,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        // An account that was removed while a dialog was open has none.
        let model = self.accounts.get(account).filter(|m| !m.removed);
        let sent = model.is_some_and(|m| m.handle.command(Command::KeyFile(command)).is_ok());
        if sent {
            self.verification.sent(account);
        } else {
            self.status = Some(GONE.into());
        }
        self.data_revision += 1;
        cx.notify();
        sent
    }

    fn key_file_done<E>(
        &mut self,
        account: usize,
        outcome: Result<Result<String, KeyFileError>, E>,
        cx: &mut Context<'_, Self>,
    ) {
        self.verification.pending = self.verification.pending.saturating_sub(1);
        match outcome {
            Ok(Ok(words)) => self.notice = Some(words.into()),
            Ok(Err(why)) => self.command_failed(account, &format!("Not done: {why}")),
            Err(_gone) => self.status = Some(GONE.into()),
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The buttons that ask for a file of keys, or the form once one did.
    pub(super) fn render_key_file(
        &self,
        p: u64,
        account: usize,
        form: Option<&KeyFile>,
    ) -> AnyElement {
        let t = &self.tokens;
        let Some(form) = form else {
            return div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(scaled(8.))
                .child(self.text_button(
                    p,
                    part(p, "export_keys"),
                    "Export message keys",
                    false,
                    Box::new(actions::ExportKeys),
                ))
                .child(self.text_button(
                    p,
                    part(p, "import_keys"),
                    "Import message keys",
                    false,
                    Box::new(actions::ImportKeys),
                ))
                .into_any_element();
        };
        let (title, note, submit) = match form.act {
            Act::Export(room) => (
                match (room, self.accounts.get(account)) {
                    (Some(room), Some(model)) => {
                        format!("Export the message keys of {}", model.room_name(room)).into()
                    }
                    _ => SharedString::from("Export message keys"),
                },
                "The file opens every message these keys are for. Whoever has it can try \
                 passphrases for as long as they like, so choose a long one. Nothing can open \
                 the file without it.",
                "Choose where to save it",
            ),
            Act::Import(_) => (
                "Import message keys".into(),
                "Take only a file that this account exported, here or in another app. Keys of \
                 another account of yours would be kept and backed up with this one's.",
                "Import",
            ),
        };
        let fields = std::iter::once(("Passphrase", &form.passphrase))
            .chain(
                form.again
                    .as_ref()
                    .map(|f| ("The same passphrase again", f)),
            )
            .map(|(label, input)| self.add_field(label, "KeyFileEntry", input));
        div()
            .id(SharedString::from(format!("verification-{p}-key-file")))
            .role(Role::Dialog)
            .aria_label(title.clone())
            .accessibility_id(part(p, "key_file"))
            .flex()
            .flex_col()
            .gap(scaled(8.))
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(title))
            .child(
                div()
                    .id(SharedString::from(format!(
                        "verification-{p}-key-file-note"
                    )))
                    .role(Role::Note)
                    .aria_label(note)
                    .accessibility_id(part(p, "key_file_note"))
                    .text_color(t.text_muted)
                    .child(note),
            )
            .children(fields)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(scaled(8.))
                    .child(self.text_button(
                        p,
                        part(p, "submit_key_file"),
                        submit,
                        true,
                        Box::new(actions::SubmitKeyFile),
                    ))
                    .child(self.text_button(
                        p,
                        part(p, "cancel_key_file"),
                        "Cancel",
                        false,
                        Box::new(actions::CancelKeyFile),
                    )),
            )
            .into_any_element()
    }

    /// The fields of account `account`'s open form, for a test to type in.
    #[cfg(test)]
    pub(in crate::workspace) fn key_file_fields(
        &self,
        account: usize,
    ) -> Option<Vec<Entity<InputState>>> {
        let form = self
            .verification
            .accounts
            .get(&account)?
            .key_file
            .as_ref()?;
        Some(
            std::iter::once(form.passphrase.clone())
                .chain(form.again.clone())
                .collect(),
        )
    }
}

/// A masked field of panel `panel`'s form.
fn field(
    panel: u64,
    name: &str,
    label: &'static str,
    window: &mut Window,
    cx: &mut Context<'_, Workspace>,
) -> Entity<InputState> {
    let id = format!("kyubi.panel.{VERIFICATION_VIEW}.{panel}.{name}");
    cx.new(|cx| {
        let mut state = InputState::new(window, cx).masked(true);
        state.set_accessibility(
            InputAccessibility::new(Some(Role::TextInput))
                .with_label(Some(label.into()))
                .with_accessibility_id(Some(id.into()))
                .with_value_exposed(false),
        );
        state
    })
}

fn keys(count: usize) -> String {
    match count {
        1 => "1 key".to_owned(),
        count => format!("{count} keys"),
    }
}

fn saved_words(count: usize) -> String {
    format!("Saved {} to the file", keys(count))
}

fn loaded_words(loaded: Loaded) -> String {
    match loaded {
        Loaded { all: 0, .. } => "The file holds no keys".to_owned(),
        Loaded { new: 0, all } => {
            format!("The account already had all of the file's {}", keys(all))
        }
        Loaded { new, all } => format!("Took {new} of {} from the file", keys(all)),
    }
}
