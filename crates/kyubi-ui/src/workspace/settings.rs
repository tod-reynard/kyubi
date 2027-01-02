// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The workspace's side of the settings editor (`settings_editor`, D150,
//! D660):
//! each editor panel's state, its actions, its body and its view model.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, Focusable as _, IntoElement as _,
    ParentElement as _, Role, Styled as _, Window, div,
};
use gpui_base::input::{InputAccessibility, InputEvent, InputState};
use kyubi_core::app_link::{LinkInput, setting_link};
use kyubi_core::layout::{AcctRef, ContextKey, PanelAccounts, PanelFacts, PanelId, PanelRole};
use kyubi_core::navigator::Step;
use kyubi_settings::schema::FileFormat;

use super::key_tip::Words;
use super::link_settings::BROWSERS;
use super::navigator_view::id_text;
use super::session::in_window;
use super::status::StatusLine;
use super::{Arranged, LinkBrowsers, PanelKind, SettingsOf, Workspace, move_in};
use crate::accounts::Text;
use crate::clipboard;
use crate::settings::{RoomReports, SettingsGlobal};
use crate::settings_editor::{
    self, Asked, EditorAction, EditorState, EditorView, Mode, ModuleNotes, SetTarget, Subject, Tab,
    TabView, TargetArg,
};
use crate::snapshot::{ModelSnap, SettingRowSnap, TextEditSnap};
use crate::theme::scaled;
use crate::views::ViewKind;
use kyubi_settings::groups::LinkBrowser;

/// What the search field says while it is empty.
const SEARCH: &str = "Search settings";

/// The action on one account's settings (D25).
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument struct holds a number"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Open the settings on the tab of an account.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = account)]
    pub struct OpenSettings {
        /// The account, by its position on the rail from 1. Without it, the
        /// focused panel's account, or the only one.
        #[serde(default)]
        pub account: Option<usize>,
    }
}

/// Said in place of the settings where the account whose tab was shown has
/// left the window.
const TAB_GONE: &str = "That account is leaving this profile, or has left it. Choose another tab";

/// Said of a link to a setting that this version lacks. It does not repeat
/// the key, which is the sender's text.
const NO_SETTING: &str = "Refused: this version of Kyubi has no such setting";

/// Said where the copy button is pressed, or its key, right after a link
/// opened the settings, as by the second click of a double click.
const JUST_OPENED: &str = "Refused: a link just opened this setting. Press again to copy";

/// Said of a link that would open the settings over a question.
const QUESTION_WAITS: &str = "Refused: a question waits for an answer";

/// Said where a scope is asked for that the editor has no tab for.
const NO_TAB: &str = "This editor has no such tab";

/// Said where the tab of an account is asked for, but not of which.
const WHICH: &str = "Say which account, by its position on the rail";

/// The browsers as the row of `general.links.browsers` lists them.
fn arranged(view: &EditorView, cx: &App) -> Vec<Arranged> {
    let row = view.rows.iter().find(|row| row.key == BROWSERS);
    let list = row.and_then(|row| serde_json::from_value(row.current.clone()).ok());
    let list: Vec<LinkBrowser> = list.unwrap_or_default();
    cx.try_global::<LinkBrowsers>().map_or_else(
        || LinkBrowsers::default().arranged(&list),
        |browsers| browsers.arranged(&list),
    )
}

impl Workspace {
    /// The accounts with a tab: those signed in, but for one whose removal
    /// has closed its panels, since a change to it would be lost, or would
    /// make its deleted settings file again.
    pub(super) fn settings_accounts(&self) -> Vec<usize> {
        let mut accounts = self.live_accounts();
        accounts.retain(|a| !self.removal.leaving.contains(a));
        accounts
    }

    /// The scope tabs of a settings editor of `of`: all profiles, the
    /// window's profile and each account of it, in the rail's order; or the
    /// room or the space alone.
    fn tabs(&self, of: SettingsOf) -> Vec<Tab> {
        match of {
            SettingsOf::Window => [Tab::Application, Tab::Profile]
                .into_iter()
                .chain(self.settings_accounts().into_iter().map(Tab::Account))
                .collect(),
            SettingsOf::Room(..) => vec![Tab::Itself],
        }
    }

    /// The tab shown where `tab` was chosen: that one, or none once its
    /// account has left the window. The editor then lists nothing until
    /// another tab is chosen, so that keys pressed for the account are not
    /// taken for the profile.
    pub(super) fn shown_tab(&self, of: SettingsOf, tab: Tab) -> Option<Tab> {
        tab.place(&self.tabs(of)).map(|_| tab)
    }

    /// What tab `tab` of a settings editor of `of` is for, or why it shows
    /// nothing.
    pub(super) fn subject(
        &self,
        of: SettingsOf,
        tab: Tab,
        cx: &App,
    ) -> Result<Subject, &'static str> {
        const STOPPED: &str = "This editor's account has stopped";
        let account = |a: usize| self.accounts.get(a).ok_or(STOPPED);
        let accounts = || {
            let live = self.settings_accounts().into_iter();
            live.filter_map(|a| Some((a + 1, self.accounts.get(a)?.acct.to_string())))
                .collect()
        };
        match (of, tab) {
            (SettingsOf::Window, Tab::Account(a)) => account(a).map(|model| Subject::Account {
                acct: model.acct.to_string(),
                profile: model.profile.clone(),
                accounts: accounts(),
            }),
            (SettingsOf::Window, _) => Ok(Subject::Window {
                profile: self.window_profile().to_owned(),
                accounts: accounts(),
            }),
            (SettingsOf::Room(a, room), _) => {
                let acct = account(a)?.acct.to_string();
                cx.try_global::<RoomReports>()
                    .and_then(|reports| reports.get(&acct, room))
                    .map(Subject::Room)
                    .ok_or("Reading the settings used here")
            }
        }
    }

    /// What the settings editor of `of` is to the core, a room's context
    /// interned on first use.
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
            per_room: true,
        })
    }

    /// `workspace::OpenSettings`: opens the window's settings (D660), on the
    /// tab they show if they are open, and else on the profile's.
    pub(super) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.open_editor(SettingsOf::Window, window, cx);
        let panel = self.layout.focused_panel().raw();
        let gone = |e: &EditorState| self.shown_tab(SettingsOf::Window, e.tab).is_none();
        if self.editors.get(&panel).is_some_and(gone)
            && let Some(editor) = self.editors.get_mut(&panel)
        {
            editor.show(Tab::Profile);
            self.data_revision += 1;
        }
    }

    /// Opens the window's settings on a tab that accounts share: the one
    /// they were left on, or the profile's. Says whether it did.
    pub(super) fn open_shared_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        self.open_settings(window, cx);
        let panel = self.layout.focused_panel().raw();
        let Some(editor) = self.editors.get_mut(&panel) else {
            return false;
        };
        if matches!(editor.tab, Tab::Account(_)) {
            editor.show(Tab::Profile);
            self.data_revision += 1;
            cx.notify();
        }
        true
    }

    /// `account::OpenSettings`: opens the window's settings on the tab of
    /// the account named, from 1, or else of the focused panel's account (in
    /// the account manager, the selected one), or else of the only one. Says
    /// whether it did.
    pub(super) fn open_account_settings(
        &mut self,
        account: Option<usize>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let from = self.layout.focused_panel();
        let live = self.settings_accounts();
        let account = match account {
            Some(n) => n.checked_sub(1),
            None => self
                .panel_account(from)
                .or_else(|| self.manager_selection(from.raw()))
                .or(match live.as_slice() {
                    [only] => Some(*only),
                    _ => None,
                }),
        };
        let Some(account) = account else {
            self.refuse(
                "Refused: select an account first, or open a panel of one",
                cx,
            );
            return false;
        };
        if !live.contains(&account) {
            self.refuse("Refused: no such account", cx);
            return false;
        }
        self.open_editor(SettingsOf::Window, window, cx);
        let panel = self.layout.focused_panel();
        if self.panel_kind(panel) != PanelKind::Settings(SettingsOf::Window) {
            return false;
        }
        let Some(editor) = self.editors.get_mut(&panel.raw()) else {
            return false;
        };
        if editor.tab != Tab::Account(account) {
            editor.show(Tab::Account(account));
        }
        self.sync_focus(window, cx);
        self.data_revision += 1;
        cx.notify();
        true
    }

    /// Opens the window's settings at the setting `key` names, for a link to
    /// it (D710). Every tab lists every setting, so the one they show stays.
    /// It only shows the setting: nothing here can change one, and the
    /// editor holds back what may have been meant for something else
    /// (`EditorState::admits`). A question in the panel that the settings
    /// would take the place of stays (D205).
    pub(super) fn show_setting(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let known = cx
            .try_global::<SettingsGlobal>()
            .is_some_and(|settings| settings_editor::called(&settings.0, key).is_some());
        if !known {
            self.refuse(NO_SETTING, cx);
            return;
        }
        let panels = self.layout.panels().into_iter();
        let mut at_stake = panels.filter(|p| self.layout.is_preview(*p));
        if at_stake.any(|p| self.question_waits(p.raw()) || self.asks_room_reset(p.raw())) {
            self.refuse(QUESTION_WAITS, cx);
            return;
        }
        self.open_settings(window, cx);
        if self.panel_kind(self.layout.focused_panel()) != PanelKind::Settings(SettingsOf::Window) {
            return;
        }
        self.status = None;
        self.editor_action(EditorAction::Show(key.to_owned()), window, cx);
    }

    /// `settings_editor::CopyLink`: copies a link to the selected setting
    /// (D710). It holds the setting's key alone, which is the same for
    /// everybody.
    pub(super) fn copy_setting_link(&mut self, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let PanelKind::Settings(of) = self.panel_kind(panel) else {
            return;
        };
        if let Some(editor) = self.editors.get_mut(&panel.raw())
            && !editor.admits(LinkInput::Click, cx)
        {
            self.refuse(JUST_OPENED, cx);
            return;
        }
        let link = match self.editor_view(panel.raw(), of, cx) {
            Ok((state, Some(_), view)) => view
                .place(state.selected)
                .and_then(|i| view.rows.get(i))
                .and_then(|row| setting_link(row.key)),
            _ => None,
        };
        self.status = Some(match link {
            Some(link) => StatusLine::copied("Link", clipboard::copy(&link, None, cx)),
            None => "Refused: select a setting first".into(),
        });
        cx.notify();
    }

    /// `settings_editor::NextTarget` and `PrevTarget`: shows the next tab of
    /// the focused editor, or the one before.
    pub(super) fn step_scope(
        &mut self,
        step: Step,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.change_scope(LinkInput::Choose, window, cx, |tabs, now| {
            let Some(now) = now else {
                return Ok(Tab::Profile);
            };
            let to = move_in(now.place(tabs), tabs.len(), step);
            Ok(to.and_then(|i| tabs.get(i)).copied().unwrap_or(now))
        });
    }

    /// `settings_editor::SetTarget`: shows the tab of a scope.
    pub(super) fn set_scope(
        &mut self,
        asked: &SetTarget,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let live = self.settings_accounts();
        let tab = match (asked.scope, asked.account, live.as_slice()) {
            (TargetArg::Application, ..) => Ok(Tab::Application),
            (TargetArg::Profile, ..) => Ok(Tab::Profile),
            (TargetArg::Account, Some(n), _) => n.checked_sub(1).map(Tab::Account).ok_or(NO_TAB),
            (TargetArg::Account, None, [only]) => Ok(Tab::Account(*only)),
            (TargetArg::Account, None, _) => Err(WHICH),
        };
        self.change_scope(LinkInput::Click, window, cx, |tabs, _| {
            tab.and_then(|tab| tab.place(tabs).map(|_| tab).ok_or(NO_TAB))
        });
    }

    /// Shows in the focused editor the tab `to` answers for its tabs and the
    /// one shown, or says why not. `input` is what asked for it, to the
    /// guard of a setting that a link opened.
    fn change_scope(
        &mut self,
        input: LinkInput,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        to: impl FnOnce(&[Tab], Option<Tab>) -> Result<Tab, &'static str>,
    ) {
        let panel = self.layout.focused_panel();
        let PanelKind::Settings(of) = self.panel_kind(panel) else {
            return;
        };
        let Some(tab) = self.editors.get(&panel.raw()).map(|e| e.tab) else {
            return;
        };
        let now = self.shown_tab(of, tab);
        let to = to(&self.tabs(of), now);
        if let Some(editor) = self.editors.get_mut(&panel.raw()) {
            match to {
                Ok(tab) => {
                    if editor.admits(input, cx) {
                        editor.show(tab);
                    }
                }
                Err(why) => editor.fail(None, why),
            }
        }
        self.sync_focus(window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// An account left the window, or is about to: an editor that shows its
    /// tab closes what was open there and lists nothing. Where the keys were
    /// in one of its fields, the panel gets them, whose keys then do nothing
    /// but choose another tab.
    pub(super) fn settle_tabs(&mut self, cx: &mut Context<'_, Self>) {
        for panel in self.layout.panels() {
            let PanelKind::Settings(of) = self.panel_kind(panel) else {
                continue;
            };
            let Some(tab) = self.editors.get(&panel.raw()).map(|e| e.tab) else {
                continue;
            };
            if self.shown_tab(of, tab).is_some() {
                continue;
            }
            let Some(editor) = self.editors.get_mut(&panel.raw()) else {
                continue;
            };
            editor.show(tab);
            let fields = [&editor.input, &editor.search].map(|f| f.read(cx).focus_handle(cx));
            let window = self.window;
            cx.spawn(async move |this, cx| {
                let _gone = in_window(&this, window, cx, |ws, window, cx| {
                    if fields.iter().any(|field| field.is_focused(window)) {
                        ws.sync_focus(window, cx);
                    }
                });
            })
            .detach();
        }
        self.keep_texts(cx);
        self.data_revision += 1;
        cx.notify();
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
        self.look_for_browsers(false, cx);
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
        crate::theme::fonts::know_installed(cx);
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
        let finding = cx.subscribe(&input, move |this: &mut Self, input, event, cx| {
            if !matches!(event, InputEvent::Change) {
                return;
            }
            let text = input.read(cx).value().to_string();
            if let Some(editor) = this.editors.get_mut(&panel) {
                editor.seek(&text);
            }
            this.data_revision += 1;
            cx.notify();
        });
        self.editors.insert(
            panel,
            EditorState::new(
                match of {
                    SettingsOf::Window => Tab::Profile,
                    SettingsOf::Room(..) => Tab::Itself,
                },
                cx.background_executor().now(),
                input,
                search,
                [searching, finding],
                Rc::clone(&self.settings_folds),
            ),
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
        let Some(tab) = self.editors.get(&panel.raw()).map(|e| e.tab) else {
            return;
        };
        if self.shown_tab(of, tab).is_none() {
            // A press may have put the keys in the search field.
            self.sync_focus(window, cx);
            return;
        }
        let Ok(subject) = self.subject(of, tab, cx) else {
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
    pub(super) fn editor_notes(&self, account: Option<usize>, cx: &App) -> ModuleNotes {
        let mut notes = ModuleNotes::installed(cx, &|id| {
            account.is_some_and(|a| self.features.account_active(a, id) == Some(false))
        });
        let instead = self.tokens.made.instead();
        notes
            .said
            .extend(instead.map(|said| (crate::theme::EFFECT, said)));
        notes
    }

    /// What settings editor `panel` lists now, or why it lists nothing.
    fn editor_view(
        &self,
        panel: u64,
        of: SettingsOf,
        cx: &App,
    ) -> Result<(&EditorState, Option<Tab>, EditorView), String> {
        let settings = cx
            .try_global::<SettingsGlobal>()
            .ok_or("No settings store in this window")?;
        let state = self.editors.get(&panel);
        let shown = self.shown_tab(of, state.map_or(Tab::Profile, |s| s.tab));
        let tab = shown.unwrap_or_default();
        let subject = self.subject(of, tab, cx).map_err(|why| {
            // What went wrong, where the rows would stand.
            let failed = state.and_then(|s| s.message.as_ref()).filter(|m| m.error);
            failed.map_or_else(|| why.to_owned(), |m| m.text.clone())
        })?;
        let state = state.ok_or("This editor's account has stopped")?;
        let account = match tab {
            Tab::Account(account) => Some(account),
            _ => of.account(),
        };
        let notes = self.editor_notes(account, cx);
        settings_editor::view(
            &settings.0,
            &subject,
            tab.target(&subject),
            &state.query(cx),
            &notes,
        )
        .map(|mut view| {
            if shown.is_none() {
                view.rows.clear();
                view.order.clear();
            }
            (state, shown, view)
        })
        .map_err(|e| e.to_string())
    }

    /// What each account of the profile is called in an editor's rows.
    fn account_names(&self) -> Vec<(String, Text)> {
        let live = self.settings_accounts().into_iter();
        live.filter_map(|a| {
            let model = self.accounts.get(a)?;
            let name = Text::new(|reader| model.name(reader).to_owned());
            Some((settings_editor::account_name(a + 1), name))
        })
        .collect()
    }

    /// The scope tabs of an editor of `of`, each with its name in the
    /// snapshot.
    fn tab_names(&self, of: SettingsOf, cx: &App) -> Vec<(Tab, String)> {
        let tabs = self.tabs(of).into_iter();
        tabs.filter_map(|tab| Some((tab, tab.name(&self.subject(of, tab, cx).ok()?))))
            .collect()
    }

    /// The scope tabs of an editor of `of` that shows `shown`. An account's
    /// has its avatar and its user ID, as its other panels' titles do, so
    /// that two accounts of one display name are told apart.
    pub(super) fn tab_views(&self, of: SettingsOf, shown: Option<Tab>, cx: &App) -> Vec<TabView> {
        let view = |tab: Tab| {
            let subject = self.subject(of, tab, cx).ok()?;
            let model = match tab {
                Tab::Account(a) => self.accounts.get(a).map(|model| (a, model)),
                _ => None,
            };
            let label = if let Some((_, model)) = model {
                Text::new(|reader| model.name(reader).to_owned())
            } else {
                let targets = subject.targets();
                let target = targets.get(tab.target(&subject))?;
                settings_editor::target_label(target).into()
            };
            let account = model.map(|(a, model)| {
                let avatar = self.account_face(a, 16.);
                let ids = model.drawn_id();
                (
                    avatar.into_any_element(),
                    id_text(label.drawn.clone(), ids.as_slice()),
                )
            });
            Some(TabView {
                tab,
                name: tab.name(&subject),
                label,
                selected: Some(tab) == shown,
                account,
            })
        };
        self.tabs(of).into_iter().filter_map(view).collect()
    }

    /// A settings editor panel: the store's rows for its context, or why
    /// there are none.
    pub(super) fn render_settings(&self, panel: PanelId, of: SettingsOf, cx: &App) -> AnyElement {
        let t = &self.tokens;
        let p = panel.raw();
        let heading = Text::new(|reader| match of {
            SettingsOf::Room(a, room) => self.accounts.get(a).map_or_else(
                || "Settings".to_owned(),
                |a| {
                    let (room, name) = (a.room_name(room), a.name(reader));
                    format!("Settings for {room}, as {name}")
                },
            ),
            SettingsOf::Window => "Settings".to_owned(),
        });
        let body = match self.editor_view(p, of, cx) {
            Ok((state, tab, view)) => {
                let reset = Box::new(settings_editor::Reset);
                let link = Box::new(settings_editor::CopyLink);
                let asked = Asked {
                    clear: Cell::new(self.clear_button(
                        p,
                        format!("kyubi.panel.settings.{p}.search.clear"),
                        "Clear the search",
                        &state.search,
                        Box::new(settings_editor::ClearSearch),
                        cx,
                    )),
                    show_all: (!state.search.read(cx).value().is_empty()).then(|| {
                        self.text_button(
                            p,
                            format!("kyubi.panel.settings.{p}.show_all"),
                            "Clear the search",
                            false,
                            Box::new(settings_editor::ClearSearch),
                        )
                    }),
                    search_key: self.frame_keys.settings_search(p),
                    searching: self.frame_keys.settings_searching(p),
                    reset_tip: Rc::new(self.key_tip(Words::say("Reset"), Some(p), reset)),
                    open_file: self.can_edit_text(p, of, cx).then(|| {
                        self.text_button(
                            p,
                            format!("kyubi.panel.settings.{p}.open_file"),
                            "Edit as text",
                            false,
                            Box::new(settings_editor::OpenFile),
                        )
                    }),
                    link_tip: Rc::new(self.key_tip(Words::say("Copy link"), Some(p), link)),
                    tabs: self.tab_views(of, tab, cx),
                    gone: tab.is_none().then_some(TAB_GONE),
                    names: self.account_names(),
                    browsers: arranged(&view, cx),
                };
                settings_editor::render(view, state, p, &heading, asked, t, cx)
            }
            Err(text) => div()
                .p(scaled(16.))
                .text_color(t.text_muted)
                .child(text)
                .into_any_element(),
        };
        let question = self.render_room_reset(p);
        let text = self.render_text_edit(p, of, cx);
        let lost = self.render_lost(p, of, cx);
        if question.is_none() && text.is_none() && lost.is_empty() {
            return body;
        }
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .children(lost)
            .children(question)
            .children(text)
            .child(div().flex_1().min_h_0().child(body))
            .into_any_element()
    }

    /// A settings editor's view model (D25). An editor that lists nothing
    /// says why in its message.
    pub(super) fn settings_model(&self, panel: u64, of: SettingsOf, cx: &App) -> Option<ModelSnap> {
        let shown = self.shown_tab(of, self.editors.get(&panel)?.tab);
        let account = match shown {
            Some(Tab::Account(account)) => Some(account),
            _ => of.account(),
        };
        let room = match of {
            SettingsOf::Room(a, room) => self.interned_context(a, room),
            SettingsOf::Window => None,
        };
        let resetting = self.asks_room_reset(panel);
        let (state, tab, view) = match self.editor_view(panel, of, cx) {
            Ok(all) => all,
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
                    text_edit: None,
                    folded: Vec::new(),
                    rows: Vec::new(),
                });
            }
        };
        let place = view.place(state.selected);
        let choosing = match state.mode {
            Mode::Choices(at) => place
                .and_then(|i| view.rows.get(i))
                .and_then(|row| row.choice(state.sought(), at)),
            _ => None,
        };
        let targets = self
            .tab_names(of, cx)
            .into_iter()
            .map(|(t, name)| (name, Some(t) == tab))
            .collect();
        let scopes = view.targets;
        let target = |i: usize| scopes.get(i).cloned();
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
            message: match tab {
                Some(_) => state.message.clone().map(|m| (m.text, m.error)),
                None => Some((TAB_GONE.to_owned(), true)),
            },
            text_edit: self.text_said(panel, of, cx).map(|said| TextEditSnap {
                refused: said.refused,
                text: said.text.clone(),
                notes: said.notes.len(),
            }),
            folded: state.folded(),
            rows,
            targets,
        })
    }
}
