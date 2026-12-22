// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The workspace's side of the settings editor (`settings_editor`, D150):
//! each editor panel's state, its actions, its body and its view model.

use std::rc::Rc;

use gpui::{
    AnyElement, AppContext as _, Context, Entity, IntoElement as _, ParentElement as _, Role,
    Styled as _, Window, div,
};
use gpui_base::input::{InputAccessibility, InputEvent, InputState};
use kyubi_core::layout::PanelId;
use kyubi_settings::schema::FileFormat;

use super::key_tip::Words;
use super::{PanelKind, Workspace};
use crate::accounts::Text;
use crate::settings::SettingsGlobal;
use crate::settings_editor::{
    self, Asked, EditorAction, EditorState, EditorView, Mode, ModuleNotes,
};
use crate::snapshot::{ModelSnap, SettingRowSnap};
use crate::theme::scaled;

/// What the search field says while it is empty.
const SEARCH: &str = "Search settings";

impl Workspace {
    /// Makes the state of settings editor `panel` of `account`, or of the
    /// window, unless the account has stopped.
    pub(super) fn make_editor(
        &mut self,
        panel: u64,
        account: Option<usize>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(subject) = self.subject(account) else {
            return;
        };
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
        self.editors
            .insert(panel, EditorState::new(&subject, input, search, searching));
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
        let PanelKind::Settings(account) = self.panel_kind(panel) else {
            return;
        };
        let Some(subject) = self.subject(account) else {
            return;
        };
        let Some(state) = self.editors.get_mut(&panel.raw()) else {
            return;
        };
        let outcome = settings_editor::act(state, &subject, action, window, cx);
        if outcome.wrote {
            self.refresh_markers(cx);
            self.notifications_settings_changed(cx);
            self.refresh_features(cx);
            self.apply_appearance(window, cx);
            self.apply_capture(window, cx);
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
    fn editor_notes(&self, account: Option<usize>, cx: &gpui::App) -> ModuleNotes {
        ModuleNotes::installed(cx, &|id| {
            account.is_some_and(|a| self.features.account_active(a, id) == Some(false))
        })
    }

    /// What settings editor `panel` lists now, or why it lists nothing.
    fn editor_view(
        &self,
        panel: u64,
        account: Option<usize>,
        cx: &gpui::App,
    ) -> Result<(&EditorState, EditorView), String> {
        let settings = cx
            .try_global::<SettingsGlobal>()
            .ok_or("No settings store in this window")?;
        let (Some(subject), Some(state)) = (self.subject(account), self.editors.get(&panel)) else {
            return Err("This editor's account has stopped".to_owned());
        };
        let notes = self.editor_notes(account, cx);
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
    pub(super) fn render_settings(
        &self,
        panel: PanelId,
        account: Option<usize>,
        cx: &gpui::App,
    ) -> AnyElement {
        let t = &self.tokens;
        let p = panel.raw();
        let name = Text::new(|reader| {
            account
                .and_then(|a| self.accounts.get(a))
                .map_or_else(|| "this window".to_owned(), |a| a.name(reader).to_owned())
        });
        match self.editor_view(p, account, cx) {
            Ok((state, view)) => {
                let reset = Box::new(settings_editor::Reset);
                let asked = Asked {
                    search_key: self.frame_keys.settings_search(p),
                    searching: self.frame_keys.settings_searching(p),
                    reset_tip: Rc::new(self.key_tip(Words::say("Reset"), Some(p), reset)),
                };
                settings_editor::render(view, state, p, &name, asked, t, cx)
            }
            Err(text) => div()
                .p(scaled(16.))
                .text_color(t.text_muted)
                .child(text)
                .into_any_element(),
        }
    }

    /// A settings editor's view model (D25). An editor that lists nothing
    /// says why in its message.
    pub(super) fn settings_model(
        &self,
        panel: u64,
        account: Option<usize>,
        cx: &gpui::App,
    ) -> Option<ModelSnap> {
        self.editors.get(&panel)?;
        let (state, view) = match self.editor_view(panel, account, cx) {
            Ok(both) => both,
            Err(text) => {
                return Some(ModelSnap::Settings {
                    account: account.map(|a| a + 1),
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
