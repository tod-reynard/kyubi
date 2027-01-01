// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The files a user edits as text, opened from the window: a settings file
//! ([configuration.md, Opening the files](../../../../docs/configuration.md#opening-the-files))
//! and the keymap file
//! ([ui-and-keyboard.md, User keymap files](../../../../docs/ui-and-keyboard.md#user-keymap-files)).
//!
//! Only the application's and a profile's settings are files. An account's, a
//! room's and a space's are sealed, and `text_edits` opens their text.

use std::path::{Path, PathBuf};

use gpui::{App, Context, Window};
use kyubi_core::app_link::LinkInput;
use kyubi_settings::store::FileId;
use kyubi_settings::write::WriteError;

use super::require_tor::TOR_DISCONNECTED;
use super::status::StatusLine;
use super::{PanelKind, SettingsOf, TOR_REQUIRED, UNREAD_SETTINGS, Workspace};
use crate::keymap::user::{self, UserKeymap};
use crate::live_files::FilesRead;
use crate::settings::SettingsGlobal;
use crate::settings_editor::file_of;
use crate::text_editor::{self, Opened};

/// The keymap file's actions.
pub mod actions {
    gpui::actions!(
        keymap,
        [
            /// Edit your keyboard shortcuts: open their file in your text
            /// editor, and make it first if there is none.
            OpenFile,
            /// Read your keyboard shortcuts file again.
            Reload,
        ]
    );
}

/// What a file that is not there is made for.
const NO_FILE: &str = "Refused: an account's and a room's settings are not a file to edit";

/// What is said where Kyubi runs without a folder for its settings.
const NO_FOLDER: &str = "Not opened: there is no folder for your settings";

/// How a message about the keymap file's problems begins
/// ([`UserKeymap::problems`]).
const KEYMAP_FILE: &str = "Your keyboard shortcuts file";

impl Workspace {
    /// The settings file the focused panel is about: the one its settings
    /// editor edits in, `None` when that is no file to open, and the
    /// window's profile's where no settings editor has the focus.
    fn settings_file(&self, cx: &App) -> Option<FileId> {
        let panel = self.layout.focused_panel();
        let PanelKind::Settings(of) = self.panel_kind(panel) else {
            return Some(FileId::Profile(self.window_profile().to_owned()));
        };
        self.edited_file(panel.raw(), of, cx)
    }

    /// The file that settings editor `panel` of `of` edits in, if it is one
    /// to open in a text editor.
    pub(super) fn edited_file(&self, panel: u64, of: SettingsOf, cx: &App) -> Option<FileId> {
        let tab = self.shown_tab(of, self.editors.get(&panel)?.tab)?;
        let subject = self.subject(of, tab, cx).ok()?;
        file_of(&subject, tab.target(&subject))
    }

    /// `settings_editor::OpenFile`.
    pub(super) fn open_settings_file(&mut self, cx: &mut Context<'_, Self>) {
        // The key that opened a link to a setting may be on its way (D710).
        let panel = self.layout.focused_panel().raw();
        if let Some(editor) = self.editors.get_mut(&panel)
            && !editor.admits(LinkInput::Click, cx)
        {
            editor.say_held_back();
            self.data_revision += 1;
            cx.notify();
            return;
        }
        if let Some((whose, of)) = self.focused_text() {
            self.open_sealed_text(whose, of, cx);
            return;
        }
        let Some(id) = self.settings_file(cx) else {
            self.refuse(NO_FILE, cx);
            return;
        };
        if !cx.has_global::<SettingsGlobal>() {
            self.say_no_folder(cx);
            return;
        }
        let made = cx.global_mut::<SettingsGlobal>().0.file_to_edit(&id);
        self.open_file(made, cx);
    }

    /// `keymap::OpenFile`.
    pub(super) fn open_keymap_file(&mut self, cx: &mut Context<'_, Self>) {
        let Some(config) = cx
            .try_global::<UserKeymap>()
            .and_then(|user| user.config().cloned())
        else {
            self.say_no_folder(cx);
            return;
        };
        let format = cx
            .try_global::<SettingsGlobal>()
            .map_or(kyubi_settings::schema::FileFormat::Toml, |settings| {
                settings.0.new_file_format()
            });
        let made = kyubi_settings::keymap::file_to_edit(&config, format);
        self.open_file(made, cx);
    }

    fn say_no_folder(&mut self, cx: &mut Context<'_, Self>) {
        self.status = Some(StatusLine::failed(NO_FOLDER));
        cx.notify();
    }

    /// Opens the file, or says why there is none.
    fn open_file(&mut self, file: Result<PathBuf, WriteError>, cx: &mut Context<'_, Self>) {
        match file {
            Ok(path) => Self::open_in_editor(&path, cx),
            Err(e) => {
                self.status = Some(StatusLine::failed(format!("Not opened: {e}")));
                cx.notify();
            }
        }
    }

    /// Opens a file in the user's text editor, and says what came of it. No
    /// message names the file: its path may hold the user's name.
    fn open_in_editor(path: &Path, cx: &mut Context<'_, Self>) {
        let opening = text_editor::open(path, cx);
        cx.spawn(async move |this, cx| {
            let said = match opening.await {
                Ok(Opened::Editor) => "Opened in your text editor".into(),
                Ok(Opened::Folder) => {
                    StatusLine::failed("No program opens this kind of file. Its folder is open")
                }
                Err(e) => StatusLine::failed(format!(
                    "Not opened: {e}. `kyubi config path` says where it is"
                )),
            };
            // The window may be gone by now.
            let _said = this.update(cx, |this, cx| {
                this.status = Some(said);
                cx.notify();
            });
        })
        .detach();
    }

    /// Says what is wrong with the keymap file as the window opens.
    pub(super) fn say_keymap_problems(&mut self, cx: &App) {
        let Some(problems) = cx.try_global::<UserKeymap>().and_then(UserKeymap::problems) else {
            return;
        };
        self.notice = Some(match self.notice.take() {
            None => StatusLine::failed(problems),
            Some(said) => StatusLine::failed(format!("{said} {problems}")),
        });
    }

    /// Says what a new read of the keymap file found.
    pub(super) fn keymap_read(&mut self, cx: &mut Context<'_, Self>) {
        let Some(keymap) = cx.try_global::<UserKeymap>() else {
            return;
        };
        let said = match (keymap.problems(), keymap.bound()) {
            (Some(problems), _) => StatusLine::failed(problems),
            (None, 0) => "Your keyboard shortcuts file adds no shortcut".into(),
            (None, 1) => "Your keyboard shortcuts file adds 1 shortcut".into(),
            (None, n) => format!("Your keyboard shortcuts file adds {n} shortcuts").into(),
        };
        // What the last read found is no longer so.
        if self
            .notice
            .as_ref()
            .is_some_and(|said| said.starts_with(KEYMAP_FILE))
        {
            self.notice = None;
        }
        self.status = Some(said);
        cx.notify();
    }

    /// The settings files hold something else than before, and the store has
    /// it (`crate::live_files`).
    pub(super) fn files_read(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.shown {
            self.read_settings_again(window, cx);
        } else {
            self.settings_written_elsewhere(cx);
        }
        let unread = cx
            .try_global::<SettingsGlobal>()
            .is_some_and(|settings| settings.0.unread_files().next().is_some());
        if !unread
            && self
                .notice
                .as_ref()
                .is_some_and(|said| said.starts_with(UNREAD_SETTINGS))
        {
            self.notice = None;
        }
        let Some(read) = cx.try_global::<FilesRead>() else {
            return;
        };
        // Why accounts were disconnected just now matters more than that a
        // file was read.
        let stopped = self
            .status
            .as_ref()
            .is_some_and(|said| [TOR_DISCONNECTED, TOR_REQUIRED].contains(&said.text().as_ref()));
        if read.wrong {
            let said = self.status.as_ref().filter(|_| stopped);
            self.status = Some(StatusLine::failed(match said {
                Some(why) => format!("{}. {}", why.text(), read.text),
                None => read.text.clone(),
            }));
        } else if !stopped {
            self.status = Some(read.text.clone().into());
        }
        cx.notify();
    }

    /// `keymap::Reload`.
    pub(super) fn reload_keymap(&mut self, cx: &mut Context<'_, Self>) {
        if cx
            .try_global::<UserKeymap>()
            .is_some_and(|user| user.config().is_some())
        {
            user::reload(cx);
        } else {
            self.status = Some("There is no keyboard shortcuts file to read".into());
            cx.notify();
        }
    }
}
