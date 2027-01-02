// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The workspace's side of sealed settings in the user's text editor (D622):
//! `settings_editor::OpenFile` on an account's tab, or on the settings of a
//! room or a space, opens their text, and a bar in that settings editor says
//! what became of the last save until `settings_editor::FinishText`. The
//! sessions themselves are `crate::text_edit`'s.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
};
use kyubi_core::sealed_settings::EditWish;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::room_settings::{RoomSettingsError, TypedText};
use kyubi_matrix::storage::AcctId;
use zeroize::Zeroizing;

use super::status::StatusLine;
use super::{PanelKind, SettingsOf, Workspace};
use crate::sealed_files::SealedRead;
use crate::settings_editor::{self, Tab};
use crate::text_edit::{self, NotTaken, Said, TakeText, Whose};
use crate::text_editor::{self, Opened};
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled};

/// The most notes on a text shown at once.
const NOTES: usize = 5;

/// Said where there is no text to be done with.
const NOT_DELETED: &str = "Done, but a program keeps the text file open. Kyubi deletes it once it \
                           is closed";
const NOT_OPEN: &str = "Refused: these settings are not open in a text editor";

impl Workspace {
    /// Whose sealed settings the settings editor `panel` of `of` shows.
    pub(super) fn sealed_text(&self, panel: u64, of: SettingsOf) -> Option<Whose> {
        let acct = |a: usize| Some(self.accounts.get(a)?.acct.to_string());
        match of {
            SettingsOf::Window => match self.shown_tab(of, self.editors.get(&panel)?.tab)? {
                Tab::Account(a) => Some(Whose::Account(acct(a)?)),
                _ => None,
            },
            SettingsOf::Room(a, room) => Some(Whose::Room(acct(a)?, room)),
        }
    }

    /// Whose sealed settings the focused settings editor shows, and in which
    /// it is.
    pub(super) fn focused_text(&self) -> Option<(Whose, SettingsOf)> {
        let panel = self.layout.focused_panel();
        let PanelKind::Settings(of) = self.panel_kind(panel) else {
            return None;
        };
        Some((self.sealed_text(panel.raw(), of)?, of))
    }

    /// Whether what settings editor `panel` of `of` shows is open in a text
    /// editor.
    pub(super) fn text_is_open(&self, panel: u64, of: SettingsOf, cx: &App) -> bool {
        self.sealed_text(panel, of)
            .is_some_and(|whose| text_edit::said(&whose, cx).is_some())
    }

    /// Whether settings editor `panel` of `of` offers its settings as text. The
    /// bar of a text that is open has a button of its own for it.
    pub(super) fn can_edit_text(&self, panel: u64, of: SettingsOf, cx: &App) -> bool {
        match self.sealed_text(panel, of) {
            Some(whose) => text_edit::said(&whose, cx).is_none(),
            None => self.edited_file(panel, of, cx).is_some(),
        }
    }

    /// Has the account of `of` take a text as a room's settings, and answers
    /// once the window has the report of them, whose text is the next one's
    /// base.
    fn taker(&self, of: SettingsOf, cx: &Context<'_, Self>) -> Option<TakeText> {
        let SettingsOf::Room(account, room) = of else {
            return None;
        };
        let model = self.accounts.get(account)?;
        let acct = model.acct;
        // For when the window goes with the text open.
        let first = Arc::clone(&model.handle);
        let ws = cx.weak_entity();
        Some(Rc::new(move |typed, base: Option<String>, cx: &mut App| {
            let (ws, first) = (ws.clone(), Arc::clone(&first));
            cx.spawn(async move |cx| {
                // An account that paused or took another route meanwhile has
                // a new handle.
                let now = ws.read_with(cx, |ws, _| {
                    let model = ws.accounts.iter().find(|a| a.acct == acct && !a.removed);
                    model.map(|model| Arc::clone(&model.handle))
                });
                let handle = now.ok().flatten().unwrap_or(first);
                let gone = |_| NotTaken::Because("the account has stopped".to_owned());
                let (done, taken) = tokio::sync::oneshot::channel();
                let typed = TypedText {
                    typed: Zeroizing::new(typed),
                    base: base.map(Zeroizing::new),
                };
                let _stopped = handle.command(Command::TypeRoomSettings { room, typed, done });
                // Asked for at once: the report is to have no later change,
                // which the file would not have either.
                let (done, reported) = tokio::sync::oneshot::channel();
                let _stopped = handle.command(Command::ReportRoomSettings { room, done });
                taken.await.map_err(gone)?.map_err(|e| match e {
                    RoomSettingsError::Changed => NotTaken::Changed,
                    e => NotTaken::Because(e.to_string()),
                })?;
                // Taken all the same if the report fails.
                let _reported = reported.await;
                Ok(Vec::new())
            })
        }))
    }

    /// Opens the text of `whose` settings in the user's text editor, again if
    /// it is open already.
    pub(super) fn open_sealed_text(
        &mut self,
        whose: Whose,
        of: SettingsOf,
        cx: &mut Context<'_, Self>,
    ) {
        let file = match text_edit::begin(&whose, self.taker(of, cx), cx) {
            Ok(file) => file,
            Err(e) => {
                self.status = Some(StatusLine::failed(format!("Not opened: {e}")));
                cx.notify();
                return;
            }
        };
        if !self.edited_texts.contains(&whose) {
            self.edited_texts.push(whose.clone());
        }
        let opening = text_editor::open(&file, cx);
        cx.spawn(async move |this, cx| {
            let said = match opening.await {
                Ok(Opened::Editor) => "Opened in your text editor".into(),
                Ok(Opened::Folder) => {
                    StatusLine::failed("No program opens this kind of file. Its folder is open")
                }
                Err(e) => {
                    cx.update(|cx| text_edit::end(&whose, EditWish::GiveUp, cx))
                        .await;
                    StatusLine::failed(format!("Not opened: {e}"))
                }
            };
            // The window may be gone by now.
            let _said = this.update(cx, |this, cx| {
                this.status = Some(said);
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
        self.data_revision += 1;
        cx.notify();
    }

    /// `settings_editor::FinishText` and `settings_editor::DiscardText`: the
    /// user is done with the text of the focused settings editor, or gives up
    /// what is wrong in it.
    pub(super) fn end_text(&mut self, wish: EditWish, cx: &mut Context<'_, Self>) {
        let open = self
            .focused_text()
            .map(|(whose, _)| whose)
            .filter(|whose| text_edit::said(whose, cx).is_some());
        let Some(whose) = open else {
            self.refuse(NOT_OPEN, cx);
            return;
        };
        let ending = text_edit::end(&whose, wish, cx);
        cx.spawn(async move |this, cx| {
            ending.await;
            // The window may be gone by now.
            let _said = this.update(cx, |this, cx| {
                if text_edit::said(&whose, cx).is_none() {
                    this.edited_texts.retain(|open| *open != whose);
                    this.status = Some(if text_edit::undeleted(cx) {
                        StatusLine::failed(NOT_DELETED)
                    } else {
                        "Done: the text file is deleted".into()
                    });
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// Ends the texts whose settings editor closed, or whose account left.
    pub(super) fn keep_texts(&mut self, cx: &mut Context<'_, Self>) {
        if self.edited_texts.is_empty() {
            return;
        }
        let editors: Vec<SettingsOf> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|panel| match self.panel_kind(panel) {
                PanelKind::Settings(of) => Some(of),
                _ => None,
            })
            .collect();
        let accounts = self.settings_accounts();
        let position = |acct: &str| {
            let mut live = accounts.iter().copied();
            live.find(|a| {
                let model = self.accounts.get(*a);
                model.is_some_and(|model| model.acct.to_string() == acct)
            })
        };
        let shown = |whose: &Whose| match whose {
            Whose::Account(acct) => {
                position(acct).is_some() && editors.contains(&SettingsOf::Window)
            }
            Whose::Room(acct, room) => {
                position(acct).is_some_and(|a| editors.contains(&SettingsOf::Room(a, *room)))
            }
        };
        let (kept, closed): (Vec<_>, Vec<_>) = self.edited_texts.iter().cloned().partition(shown);
        self.edited_texts = kept;
        for whose in closed {
            text_edit::end(&whose, EditWish::GiveUp, cx).detach();
        }
    }

    /// Whether a room of the account `acct` has its settings open as text.
    /// Only the account can take what is saved there.
    pub(super) fn has_room_text(&self, acct: AcctId) -> bool {
        let acct = acct.to_string();
        let of_it = |whose: &Whose| matches!(whose, Whose::Room(owner, _) if *owner == acct);
        self.edited_texts.iter().any(of_it)
    }

    /// Ends every text this workspace opened, as it goes.
    pub(super) fn end_texts(&mut self, cx: &mut App) {
        for whose in std::mem::take(&mut self.edited_texts) {
            text_edit::end(&whose, EditWish::GiveUp, cx).detach();
        }
    }

    /// Sealed settings were changed elsewhere, or as a text: what the window
    /// takes from them is read again, and the actors look at their rooms'.
    pub(super) fn sealed_read(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let now = cx.try_global::<SealedRead>().copied().unwrap_or_default();
        let before = std::mem::replace(&mut self.sealed_seen, now);
        if now.accounts != before.accounts {
            if self.shown {
                self.read_settings_again(window, cx);
            } else {
                self.settings_written_elsewhere(cx);
            }
        }
        if now.rooms != before.rooms {
            for a in self.live_accounts() {
                if let Some(model) = self.accounts.get(a) {
                    // One that has stopped reads them at its next start.
                    let _stopped = model.handle.command(Command::ReloadRoomSettings);
                }
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// What the text open for settings editor `panel` of `of` has to say.
    pub(super) fn text_said<'a>(
        &self,
        panel: u64,
        of: SettingsOf,
        cx: &'a App,
    ) -> Option<&'a Said> {
        text_edit::said(&self.sealed_text(panel, of)?, cx)
    }

    /// The bar of settings editor `p` while its settings are open as text.
    pub(super) fn render_text_edit(&self, p: u64, of: SettingsOf, cx: &App) -> Option<AnyElement> {
        let said = self.text_said(p, of, cx)?;
        let t = &self.tokens;
        let id = format!("kyubi.panel.settings.{p}.text");
        let more = said.notes.len().saturating_sub(NOTES);
        let notes = said.notes.iter().take(NOTES).cloned();
        let notes = notes.chain((more > 0).then(|| format!("And {more} more")));
        let notes: Vec<String> = notes.collect();
        let label = std::iter::once(&said.text)
            .chain(&notes)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n");
        let button = |word: &str, label, strong, action| {
            self.text_button(p, format!("{id}.{word}"), label, strong, action)
        };
        let done = button(
            "done",
            "Done",
            !said.refused,
            Box::new(settings_editor::FinishText),
        );
        let again = button(
            "again",
            "Open again",
            false,
            Box::new(settings_editor::OpenFile),
        );
        let discard = said.refused.then(|| {
            button(
                "discard",
                "Discard last save",
                false,
                Box::new(settings_editor::DiscardText),
            )
        });
        Some(
            div()
                .id(SharedString::from(id.clone()))
                .role(if said.refused {
                    Role::Alert
                } else {
                    Role::Status
                })
                .aria_label(label)
                .accessibility_id(id.clone())
                .flex_none()
                .m(scaled(11.))
                .px(scaled(11.))
                .py(scaled(8.))
                .rounded(RADIUS_CONTROL)
                .border(OUTLINE)
                .border_color(if said.refused { t.danger } else { t.border })
                .bg(t.overlay)
                .flex()
                .flex_col()
                .gap(scaled(8.))
                .child(said.text.clone())
                .children(notes.into_iter().map(|note| {
                    div()
                        .text_size(scaled(12.))
                        .text_color(t.text_muted)
                        // It quotes what the user typed.
                        .child(crate::emoji::text(note))
                }))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(scaled(8.))
                        .child(done)
                        .child(again)
                        .children(discard),
                )
                .into_any_element(),
        )
    }
}
