// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The workspace's side of the settings editor (`settings_editor`, D150):
//! each editor panel's state, its actions, its body and its view model.

use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, IntoElement as _, ParentElement as _, Role,
    Styled as _, Window, div,
};
use gpui_base::input::{InputAccessibility, InputEvent, InputState};
use kyubi_core::layout::{AcctRef, ContextKey, PanelAccounts, PanelFacts, PanelId, PanelRole};
use kyubi_settings::schema::FileFormat;

use super::key_tip::Words;
use super::{PanelKind, SettingsOf, Workspace};
use crate::accounts::Text;
use crate::settings::{RoomReports, SettingsGlobal};
use crate::settings_editor::{
    self, Asked, EditorAction, EditorState, EditorView, Mode, ModuleNotes, Subject,
};
use crate::snapshot::{ModelSnap, SettingRowSnap};
use crate::theme::scaled;
use crate::views::ViewKind;

/// What the search field says while it is empty.
const SEARCH: &str = "Search settings";

impl Workspace {
    /// What a settings editor of `of` is for, or why it shows nothing.
    pub(super) fn subject(&self, of: SettingsOf, cx: &App) -> Result<Subject, &'static str> {
        const STOPPED: &str = "This editor's account has stopped";
        let account = |a: usize| self.accounts.get(a).ok_or(STOPPED);
        match of {
            SettingsOf::Window => Ok(Subject::Window {
                profile: self.window_profile().to_owned(),
            }),
            SettingsOf::Account(a) => account(a).map(|model| Subject::Account {
                acct: model.acct.to_string(),
                profile: model.profile.clone(),
            }),
            SettingsOf::Room(a, room) => {
                let acct = account(a)?.acct.to_string();
                cx.try_global::<RoomReports>()
                    .and_then(|reports| reports.get(&acct, room))
                    .map(Subject::Room)
                    .ok_or("Reading the settings used here")
            }
        }
    }

    /// What the settings editor of `of` is to the core, its context interned
    /// on first use.
    pub(super) fn settings_facts(&mut self, of: SettingsOf) -> Option<PanelFacts> {
        let Some(account) = of.account() else {
            return Some(ViewKind::Settings.facts());
        };
        let account = AcctRef::new(u32::try_from(account + 1).ok()?);
        // A room's editor restored from the session may be a second key.
        let existing = self.pick_key(
            self.settings_contexts
                .iter()
                .filter(|(_, v)| **v == of)
                .map(|(k, _)| *k),
        );
        let key = existing.unwrap_or_else(|| {
            let key = self.next_context;
            self.next_context += 1;
            self.settings_contexts.insert(key, of);
            key
        });
        Some(PanelFacts {
            context: ContextKey::new(key),
            role: PanelRole::Other,
            accounts: PanelAccounts::One(account),
            per_room: matches!(of, SettingsOf::Room(..)),
        })
    }

    /// Opens the settings editor for the focused panel's context (D11): its
    /// account for a timeline, room info or an account's or a room's editor,
    /// the browsed account for the navigator, and the window otherwise.
    pub(super) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let of = match self.panel_kind(self.layout.focused_panel()) {
            PanelKind::Timeline(a, _) | PanelKind::RoomInfo(a, _) | PanelKind::Person(a, _) => {
                SettingsOf::Account(a)
            }
            PanelKind::Settings(of) => of.account().map_or(of, SettingsOf::Account),
            PanelKind::View(ViewKind::Navigator) if self.nav.account < self.accounts.len() => {
                SettingsOf::Account(self.nav.account)
            }
            _ => SettingsOf::Window,
        };
        self.open_editor(of, window, cx);
    }

    /// Opens the settings editor of `of` as the navigator's preview (D205).
    /// One already open for it is focused (LT-16).
    pub(super) fn open_editor(
        &mut self,
        of: SettingsOf,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(facts) = self.settings_facts(of) else {
            return;
        };
        self.open_in_preview(facts, window, cx);
        // The editor's state exists from its opening, not from its first
        // frame: a minimized window may not draw before the next action.
        self.reconcile_composers(window, cx);
    }

    /// Makes the state of settings editor `panel` of `of`, and asks for what
    /// a room's editor shows.
    pub(super) fn make_editor(
        &mut self,
        panel: u64,
        of: SettingsOf,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // A report that came after its editor closed is an old one by now.
        self.drop_reports(cx);
        let subject = self.subject(of, cx).ok();
        if subject.is_none() && !matches!(of, SettingsOf::Room(..)) {
            return;
        }
        let mut field = |role, label: &'static str, id: &str, empty: &'static str| {
            let id = format!("kyubi.panel.settings.{panel}.{id}");
            cx.new(|cx| {
                let mut state = InputState::new(window, cx).placeholder(empty);
                state.set_accessibility(
                    InputAccessibility::new(Some(role))
                        .with_label(Some(label.into()))
                        .with_accessibility_id(Some(id.into())),
                );
                state
            })
        };
        let input: Entity<InputState> = field(Role::TextInput, "New value", "value", "");
        let search = field(Role::SearchInput, SEARCH, "search", SEARCH);
        let searching = cx.subscribe_in(
            &search,
            window,
            move |this: &mut Self, _, event: &InputEvent, _, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                if let Some(editor) = this.editors.get_mut(&panel) {
                    editor.searched();
                }
                this.data_revision += 1;
                cx.notify();
            },
        );
        self.editors.insert(
            panel,
            EditorState::new(subject.as_ref(), input, search, searching),
        );
        self.report_room(panel, of, cx);
    }

    /// Whether settings editor `panel` has the list of a setting's values
    /// open, which `enter` and `escape` then act on.
    pub(super) fn choosing_setting(&self, panel: u64) -> bool {
        self.editors.get(&panel).is_some_and(EditorState::choosing)
    }

    /// Carries out one settings editor action on the focused editor, and
    /// redraws. Does nothing when the focused panel is not one.
    pub(super) fn editor_action(
        &mut self,
        action: EditorAction,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel();
        let PanelKind::Settings(of) = self.panel_kind(panel) else {
            return;
        };
        let Ok(subject) = self.subject(of, cx) else {
            return;
        };
        let Some(state) = self.editors.get_mut(&panel.raw()) else {
            return;
        };
        let outcome = settings_editor::act(state, &subject, action, window, cx);
        if outcome.wrote {
            self.settings_written(window, cx);
        }
        if let (Some(asked), SettingsOf::Room(account, room)) = (outcome.ask, of) {
            self.change_room(panel.raw(), account, room, asked, window, cx);
        }
        if !outcome.in_field {
            self.sync_focus(window, cx);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// What a settings editor says about the feature modules: an account's
    /// editor marks the settings of a module whose gate is closed for the
    /// account, by its account-level resolution.
    fn editor_notes(&self, account: Option<usize>, cx: &App) -> ModuleNotes {
        ModuleNotes::installed(cx, &|id| {
            account.is_some_and(|a| self.features.account_active(a, id) == Some(false))
        })
    }

    /// What settings editor `panel` lists now, or why it lists nothing.
    fn editor_view(
        &self,
        panel: u64,
        of: SettingsOf,
        cx: &App,
    ) -> Result<(&EditorState, EditorView), String> {
        let settings = cx
            .try_global::<SettingsGlobal>()
            .ok_or("No settings store in this window")?;
        let state = self.editors.get(&panel);
        let subject = self.subject(of, cx).map_err(|why| {
            // What went wrong, where the rows would stand.
            let failed = state.and_then(|s| s.message.as_ref()).filter(|m| m.error);
            failed.map_or_else(|| why.to_owned(), |m| m.text.clone())
        })?;
        let state = state.ok_or("This editor's account has stopped")?;
        let notes = self.editor_notes(of.account(), cx);
        settings_editor::view(
            &settings.0,
            &subject,
            state.target,
            &state.query(cx),
            &notes,
        )
        .map(|view| (state, view))
        .map_err(|e| e.to_string())
    }

    /// A settings editor panel: the store's rows for its context, or why
    /// there are none.
    pub(super) fn render_settings(&self, panel: PanelId, of: SettingsOf, cx: &App) -> AnyElement {
        let t = &self.tokens;
        let p = panel.raw();
        let name =
            Text::new(
                |reader| match (of, of.account().and_then(|a| self.accounts.get(a))) {
                    (_, None) => "this window".to_owned(),
                    (SettingsOf::Room(_, room), Some(a)) => {
                        format!("{}, as {}", a.room_name(room), a.name(reader))
                    }
                    (_, Some(a)) => a.name(reader).to_owned(),
                },
            );
        let body = match self.editor_view(p, of, cx) {
            Ok((state, view)) => {
                let reset = Box::new(settings_editor::Reset);
                let asked = Asked {
                    search_key: self.frame_keys.settings_search(p),
                    searching: self.frame_keys.settings_searching(p),
                    reset_tip: Rc::new(self.key_tip(Words::say("Reset"), Some(p), reset)),
                    open_file: self.edited_file(p, of, cx).map(|_| {
                        self.text_button(
                            p,
                            format!("kyubi.panel.settings.{p}.open_file"),
                            "Edit as text",
                            false,
                            Box::new(settings_editor::OpenFile),
                        )
                    }),
                };
                settings_editor::render(view, state, p, &name, asked, t, cx)
            }
            Err(text) => div()
                .p(scaled(16.))
                .text_color(t.text_muted)
                .child(text)
                .into_any_element(),
        };
        let Some(question) = self.render_room_reset(p) else {
            return body;
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .child(question)
            .child(div().flex_1().min_h_0().child(body))
            .into_any_element()
    }

    /// A settings editor's view model (D25). An editor that lists nothing
    /// says why in its message.
    pub(super) fn settings_model(&self, panel: u64, of: SettingsOf, cx: &App) -> Option<ModelSnap> {
        self.editors.get(&panel)?;
        let account = of.account();
        let room = match of {
            SettingsOf::Room(a, room) => self.interned_context(a, room),
            _ => None,
        };
        let resetting = self.asks_room_reset(panel);
        let (state, view) = match self.editor_view(panel, of, cx) {
            Ok(both) => both,
            Err(text) => {
                return Some(ModelSnap::Settings {
                    account: account.map(|a| a + 1),
                    room,
                    resetting,
                    targets: Vec::new(),
                    format: "jsonc",
                    notice: None,
                    editing: false,
                    draft_chars: 0,
                    choosing: None,
                    search: String::new(),
                    total: 0,
                    message: Some((text, true)),
                    rows: Vec::new(),
                });
            }
        };
        let place = view.place(state.selected);
        let choosing = match state.mode {
            Mode::Choices(at) => place
                .and_then(|i| view.rows.get(i))
                .and_then(|row| row.choice(at)),
            _ => None,
        };
        let targets: Vec<(String, bool)> = view
            .targets
            .iter()
            .map(|t| (t.name.clone(), t.selected))
            .collect();
        let target = |i: usize| targets.get(i).map(|(name, _)| name.clone());
        let rows = view
            .rows
            .into_iter()
            .enumerate()
            .map(|(i, r)| SettingRowSnap {
                key: r.key,
                title: r.title,
                section: r.section,
                widget: r.facts.shape.name(),
                value: r.value,
                origin: r.origin,
                here: r.here,
                set_in: r.set_in.and_then(target),
                refusal: r.refusal,
                overridden_by: r.overridden_by,
                limited_by: r.limited_by,
                managed_by: r.managed_by,
                also_set_in: r.also_set_in,
                selected: Some(i) == place,
                experimental: r.experimental,
                next_start: r.next_start || r.next_launch,
                inactive_here: r.inactive_here,
            })
            .collect();
        Some(ModelSnap::Settings {
            account: account.map(|a| a + 1),
            room,
            resetting,
            format: match view.format {
                FileFormat::Jsonc => "jsonc",
                FileFormat::Toml => "toml",
                FileFormat::Yaml => "yaml",
            },
            notice: view.notice.map(str::to_owned),
            editing: state.editing(),
            draft_chars: state.input.read(cx).value().chars().count(),
            choosing,
            search: state.query(cx),
            total: view.order.len(),
            message: state.message.clone().map(|m| (m.text, m.error)),
            rows,
            targets,
        })
    }
}
