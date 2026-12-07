// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The settings editor: a panel for one context (D11) that lists every
//! registered setting with its value there and where the value came from,
//! and edits one value at a time in a chosen scope file through
//! `Settings::write`
//! ([configuration.md, The settings UI](../../docs/configuration.md#the-settings-ui);
//! [ui-and-keyboard.md](../../docs/ui-and-keyboard.md#settingseditor)).
//!
//! What the editor shows is the store's and the core's answer: the value
//! and each layer's role come from `inspect` (SR-8), whether a scope may
//! hold a setting from the core's `permits`, and a write is the store's
//! write procedure, checked against `expected_after` (SR-20). [`view`]
//! converts those answers into rows, as plain data, for the panel and its
//! semantic snapshot alike.

#![expect(
    clippy::unsafe_derive_deserialize,
    reason = "the unsafe is in the impls gpui's Action derive generates; these argument structs hold a plain string and enum"
)]

use gpui::{
    Action, AnyElement, App, Entity, IntoElement as _, ParentElement as _, Role, SharedString,
    Styled as _, Window, div, prelude::*,
};
use gpui_base::input::{Input, InputState};
use kyubi_core::navigator::Step;
use kyubi_settings::edit::EditOp;
use kyubi_settings::schema::{FileFormat, Slot, SlotPermit};
use kyubi_settings::store::{
    Context, FileId, Origin, Place, Role as LayerRole, Settings, SettingsError,
};
use kyubi_settings::write::{Edit as SettingsEdit, Target};
use kyubi_settings::{Scope, SettingMeta};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

use crate::settings::SettingsGlobal;
use crate::theme::Tokens;
use crate::workspace::move_in;

gpui::actions!(
    settings_editor,
    [
        /// Select the next setting.
        SelectNext,
        /// Select the previous setting.
        SelectPrev,
        /// Edit in the next, narrower scope file of the editor's context.
        NextTarget,
        /// Edit in the previous, broader scope file of the editor's context.
        PrevTarget,
        /// Type a new value for the selected setting in the edited scope.
        Edit,
        /// Write the typed value into the edited scope's file.
        Apply,
        /// Stop typing without writing anything.
        Cancel,
        /// Remove the selected setting from the edited scope's file, so
        /// broader scopes show through.
        Reset,
    ]
);

/// Select a setting by its key.
#[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = settings_editor)]
pub struct Select {
    /// The setting's key, such as `composer.send_key`.
    pub key: String,
}

/// A scope file the editor can write, as an action argument.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TargetArg {
    /// The application file.
    Application,
    /// The profile's file: the window's, or the account's own (D37).
    Profile,
    /// The account's file, top level.
    Account,
}

/// Edit in one scope file of the editor's context.
#[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = settings_editor)]
pub struct SetTarget {
    /// Which scope.
    pub scope: TargetArg,
}

/// What a settings editor panel is for, kept for the panel's life.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Subject {
    /// A window of a profile: the values no account changes.
    Window {
        /// The window's profile.
        profile: String,
    },
    /// One account, account-wide, resolved with its own profile (D37).
    Account {
        /// The account's `acct-id`.
        acct: String,
        /// The profile it belongs to.
        profile: String,
    },
}

impl Subject {
    /// The scope files the editor can write for this context, broadest
    /// first. Space and room tables, condition blocks and the user's lock
    /// file wait (TODO.md).
    pub fn targets(&self) -> Vec<Target> {
        match self {
            Self::Window { profile } => vec![Target::Application, Target::Profile(profile.clone())],
            Self::Account { acct, profile } => vec![
                Target::Application,
                Target::Profile(profile.clone()),
                Target::Account(acct.clone()),
            ],
        }
    }

    /// The store's lookup context.
    pub fn context(&self) -> Context<'_> {
        match self {
            Self::Window { profile } => Context::Window { profile },
            Self::Account { acct, .. } => Context::Account {
                account: acct,
                place: Place::Account,
            },
        }
    }
}

/// A target's name in the panel, its snapshot and its accessibility IDs:
/// `application`, `profile:<name>` or `account`, never an `acct-id`.
pub fn target_name(target: &Target) -> String {
    match target {
        Target::Application => "application".to_owned(),
        Target::Profile(name) => format!("profile:{name}"),
        Target::Account(_) => "account".to_owned(),
        Target::Space { .. } => "space".to_owned(),
        Target::Room { .. } => "room".to_owned(),
        Target::UserPolicy => "policy".to_owned(),
    }
}

/// The argument's target among `targets`.
pub fn target_index(targets: &[Target], arg: TargetArg) -> Option<usize> {
    targets.iter().position(|t| {
        matches!(
            (arg, t),
            (TargetArg::Application, Target::Application)
                | (TargetArg::Profile, Target::Profile(_))
                | (TargetArg::Account, Target::Account(_))
        )
    })
}

/// The layer origin a target's file section is read as.
fn target_origin(target: &Target) -> Option<Origin> {
    match target {
        Target::Application => Some(Origin::Application),
        Target::Profile(name) => Some(Origin::Profile(name.clone())),
        Target::Account(acct) => Some(Origin::Account(acct.clone())),
        _ => None,
    }
}

/// One scope tab of the editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetView {
    /// Its name, as [`target_name`] gives it.
    pub name: String,
    /// Whether it is the edited scope.
    pub selected: bool,
}

/// One setting's row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowView {
    /// The key.
    pub key: &'static str,
    /// The title.
    pub title: &'static str,
    /// The effective value in the editor's context, as JSON.
    pub value: String,
    /// The default, as JSON.
    pub default: String,
    /// Where the value came from: the winning layer's origin, or `default`.
    pub origin: String,
    /// The edited scope's own value, as JSON, when it sets one (the
    /// "modified" bar).
    pub here: Option<String>,
    /// Why the edited scope may not hold the setting, as the core's reason
    /// code; `None` when it may.
    pub refusal: Option<&'static str>,
    /// Later layers that win over the edited scope's value ("Overridden
    /// by"), when it sets one.
    pub overridden_by: Vec<String>,
    /// Layers that made the value safer or clamped it ("Limited by").
    pub limited_by: Vec<String>,
    /// The policy layer that pins the value, when one does ("Managed").
    pub managed_by: Option<String>,
    /// Other file sections that set the key ("Also set in").
    pub also_set_in: Vec<String>,
    /// The title of the setting's group when a feature module contributes
    /// it, such as a module's `features.<id>` flag: the editor lists it
    /// under the module (features-and-mscs.md, Settings contributions).
    pub module: Option<&'static str>,
    /// The ID of that module, such as `polls`.
    pub module_id: Option<&'static str>,
    /// Whether the module's gate is closed for the context being edited:
    /// the editor marks its settings "inactive here" (features-and-mscs.md,
    /// Settings contributions). The caller sets it from the core's
    /// resolution; [`view`] leaves it unset.
    pub inactive_here: bool,
}

/// The editor's contents for one context and edited scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorView {
    /// The scope tabs.
    pub targets: Vec<TargetView>,
    /// The edited scope's file format: the file's own, or the one a new
    /// file gets.
    pub format: FileFormat,
    /// Shown while the edited file is YAML (D40).
    pub notice: Option<&'static str>,
    /// Every registered setting, by group order, then order in its group.
    pub rows: Vec<RowView>,
}

/// The YAML style notice (D40).
pub const YAML_NOTICE: &str = "This file is YAML: a value you change keeps its meaning and the \
     file keeps its comments, but the value may be re-indented or rewritten in block style.";

/// The scope a target writes.
fn target_scope(target: &Target) -> Scope {
    match target {
        Target::Application => Scope::Application,
        Target::Profile(_) => Scope::Profile,
        Target::Account(_) => Scope::Account,
        Target::Space { .. } => Scope::Space,
        Target::Room { .. } => Scope::Room,
        Target::UserPolicy => Scope::Policy,
    }
}

/// The file a target writes.
fn target_file(target: &Target) -> FileId {
    match target {
        Target::Application => FileId::Application,
        Target::Profile(name) => FileId::Profile(name.clone()),
        Target::Account(acct)
        | Target::Space { account: acct, .. }
        | Target::Room { account: acct, .. } => FileId::Account(acct.clone()),
        Target::UserPolicy => FileId::UserPolicy,
    }
}

/// A file section's name for "Also set in", without an identifier.
fn section_name(id: &FileId, section: &kyubi_settings::read::Section) -> String {
    let file = match id {
        FileId::Application => "application".to_owned(),
        FileId::Profile(name) => format!("profile:{name}"),
        FileId::Account(_) => match section.table {
            kyubi_settings::read::Table::Top => "account".to_owned(),
            kyubi_settings::read::Table::Room(_) => "room".to_owned(),
            kyubi_settings::read::Table::Space(_) => "space".to_owned(),
        },
        FileId::UserPolicy => "policy".to_owned(),
        FileId::MachinePolicy => "machine-policy".to_owned(),
    };
    match &section.condition {
        Some(names) => format!("[{}] in {file}", names.join("][")),
        None => file,
    }
}

/// A value as the editor shows it: JSON text.
pub fn shown(value: &Value) -> String {
    value.to_string()
}

/// A value as the value field starts out: a string without its quotes, so
/// typing over it reads back as the same string
/// ([`SettingMeta::value_from_text`]); anything else as JSON.
pub fn edit_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Every registered setting in the editor's order: groups by their
/// `order`, then each group's settings by theirs.
pub fn ordered(settings: &Settings) -> Vec<&'static SettingMeta> {
    let mut groups: Vec<_> = settings.registry().groups().collect();
    // Ties, such as the one-setting groups of module flags, go by prefix and
    // title, so the order modules link in changes nothing.
    groups.sort_by_key(|g| (g.order, g.prefix, g.title));
    groups
        .into_iter()
        .flat_map(|group| {
            let mut metas: Vec<&'static SettingMeta> = group.metas.iter().collect();
            metas.sort_by_key(|m| m.order);
            metas
        })
        .collect()
}

/// The editor's rows for `subject`, editing in its `target`th scope file.
///
/// # Errors
///
/// The store cannot build the context's layers, or a setting does not
/// resolve.
pub fn view(
    settings: &Settings,
    subject: &Subject,
    target: usize,
) -> Result<EditorView, SettingsError> {
    let targets = subject.targets();
    let edited = targets.get(target).or(targets.last());
    let stack = settings.stack(&subject.context())?;
    let format = edited
        .and_then(|t| settings.file(&target_file(t)))
        .and_then(|f| f.format)
        .unwrap_or_else(|| settings.new_file_format());
    let rows = ordered(settings)
        .into_iter()
        .map(|meta| row(settings, &stack, meta, edited))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(EditorView {
        targets: targets
            .iter()
            .map(|t| TargetView {
                name: target_name(t),
                selected: Some(t) == edited,
            })
            .collect(),
        format,
        notice: (format == FileFormat::Yaml).then_some(YAML_NOTICE),
        rows,
    })
}

fn row(
    settings: &Settings,
    stack: &kyubi_settings::store::ContextStack<'_>,
    meta: &'static SettingMeta,
    edited: Option<&Target>,
) -> Result<RowView, SettingsError> {
    let inspection = stack.inspect(meta.key)?;
    let group = settings
        .registry()
        .groups()
        .find(|g| g.metas.iter().any(|m| m.key == meta.key));
    let origin_of = edited.and_then(target_origin);
    let own = inspection
        .layers
        .iter()
        .position(|l| Some(&l.origin) == origin_of.as_ref() && l.conditions.is_empty());
    let winner = inspection
        .layers
        .iter()
        .find(|l| l.role == LayerRole::Winner);
    let names = |range: &[kyubi_settings::store::LayerReport], keep: &dyn Fn(LayerRole) -> bool| {
        range
            .iter()
            .filter(|l| keep(l.role))
            .map(|l| {
                if l.conditions.is_empty() {
                    l.origin.name()
                } else {
                    format!("[{}] in {}", l.conditions.join("]["), l.origin.name())
                }
            })
            .collect::<Vec<_>>()
    };
    let overridden_by = match own {
        Some(i) => names(inspection.layers.get(i + 1..).unwrap_or_default(), &|r| {
            r == LayerRole::Winner
        }),
        None => Vec::new(),
    };
    let limited_by = names(&inspection.layers, &|r| r.name() == "limited");
    let refusal = edited.and_then(|t| {
        let slot = Slot {
            scope: target_scope(t),
            condition_block: false,
        };
        match kyubi_settings::convert::file_permits(meta, slot) {
            SlotPermit::Never(reason) => Some(reason.code()),
            SlotPermit::Any | SlotPermit::EmptyOnly => None,
        }
    });
    let edited_section = edited.map(|t| (target_file(t), kyubi_settings::read::Section::top()));
    let also_set_in = settings
        .occurrences(meta.key)
        .into_iter()
        .filter(|(id, section)| {
            edited_section
                .as_ref()
                .is_none_or(|(file, top)| !(id == file && section == top))
        })
        .map(|(id, section)| section_name(&id, &section))
        .collect();
    Ok(RowView {
        key: meta.key,
        title: meta.title,
        value: shown(&inspection.value),
        default: shown(&inspection.default),
        origin: winner.map_or_else(|| "default".to_owned(), |l| l.origin.name()),
        here: own
            .and_then(|i| inspection.layers.get(i))
            .and_then(|l| l.value.as_ref())
            .map(shown),
        refusal,
        overridden_by,
        limited_by,
        managed_by: inspection
            .locked
            .then(|| winner.map_or_else(|| "policy".to_owned(), |l| l.origin.name())),
        also_set_in,
        module: group.and_then(|g| g.feature.map(|_| g.title)),
        module_id: group.and_then(|g| g.feature),
        inactive_here: false,
    })
}

/// What the editor last said: a write's outcome or why an action was
/// refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// Whether it reports a failure.
    pub error: bool,
    /// The text: the step that failed, never a value or an identifier.
    pub text: String,
}

/// A settings editor panel's own state, beside its context.
pub struct EditorState {
    /// The selected row.
    pub selection: usize,
    /// The edited scope, as an index into [`Subject::targets`].
    pub target: usize,
    /// Whether the value field is open.
    pub editing: bool,
    /// What the editor last said.
    pub message: Option<Message>,
    /// The value field.
    pub input: Entity<InputState>,
}

impl EditorState {
    /// A fresh editor of `subject`, editing in its narrowest scope file.
    pub fn new(subject: &Subject, input: Entity<InputState>) -> Self {
        Self {
            selection: 0,
            target: subject.targets().len().saturating_sub(1),
            editing: false,
            message: None,
            input,
        }
    }
}

/// Draws the editor: its scope tabs, the YAML notice, its last message, the
/// value field while editing, and a row per setting.
pub fn render(
    view: &EditorView,
    state: &EditorState,
    panel: u64,
    label: &str,
    t: &Tokens,
) -> AnyElement {
    let p = panel;
    let targets = view.targets.iter().map(|target| {
        let word = target.name.split(':').next().unwrap_or_default().to_owned();
        let scope = match word.as_str() {
            "application" => Some(TargetArg::Application),
            "profile" => Some(TargetArg::Profile),
            "account" => Some(TargetArg::Account),
            _ => None,
        };
        div()
            .id(SharedString::from(format!("settings-target-{p}-{word}")))
            .role(Role::Tab)
            .aria_label(target.name.clone())
            .aria_selected(target.selected)
            .accessibility_id(format!("kyubi.panel.settings.{p}.target.{word}"))
            .when_some(scope, |d, scope| {
                d.on_a11y_action(
                    gpui::AccessibleAction::Click,
                    crate::a11y::select_handler(Some(p), Box::new(SetTarget { scope })),
                )
            })
            .px_2()
            .when(target.selected, |d| d.bg(t.accent_bg).text_color(t.fg))
            .when(!target.selected, |d| d.text_color(t.muted))
            .child(target.name.clone())
    });
    let count = view.rows.len();
    let rows = view.rows.iter().enumerate().map(|(i, row)| {
        let selected = i == state.selection;
        let mut notes = Vec::new();
        if let Some(code) = row.refusal {
            notes.push(format!("cannot be set here ({code})"));
        }
        if let Some(policy) = &row.managed_by {
            notes.push(format!("managed by {policy}"));
        }
        if let Some(module) = row.module {
            notes.push(format!("from the {module} module"));
        }
        if row.inactive_here {
            notes.push("inactive here".to_owned());
        }
        if !row.overridden_by.is_empty() {
            notes.push(format!("overridden by {}", row.overridden_by.join(", ")));
        }
        if !row.limited_by.is_empty() {
            notes.push(format!("limited by {}", row.limited_by.join(", ")));
        }
        if !row.also_set_in.is_empty() {
            notes.push(format!("also set in {}", row.also_set_in.join(", ")));
        }
        let notes = notes.join("; ");
        div()
            .id(SharedString::from(format!("setting-{p}-{i}")))
            .role(Role::ListBoxOption)
            .aria_label(format!("{}, {}, from {}", row.title, row.value, row.origin))
            .aria_description(notes.clone())
            .aria_selected(selected)
            .aria_position_in_set(i + 1)
            .aria_size_of_set(count)
            .when(selected, StatefulInteractiveElement::aria_active_descendant)
            .accessibility_id(format!("kyubi.panel.settings.{p}.setting.{}", row.key))
            .on_a11y_action(
                gpui::AccessibleAction::Click,
                crate::a11y::select_handler(
                    Some(p),
                    Box::new(Select {
                        key: row.key.to_owned(),
                    }),
                ),
            )
            .flex()
            .flex_col()
            .px_1()
            .border_l_2()
            .border_color(if row.here.is_some() { t.accent } else { t.bg })
            .when(selected, |d| d.bg(t.accent_bg))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .child(div().text_color(t.muted).child(row.key))
                    .child(row.value.clone())
                    .child(
                        div()
                            .text_color(t.muted)
                            .child(format!("from {}", row.origin)),
                    ),
            )
            .when(!notes.is_empty(), |d| {
                d.child(div().text_xs().text_color(t.muted).child(notes))
            })
    });
    let field = state.editing.then(|| {
        let key = view.rows.get(state.selection).map_or("", |r| r.key);
        let scope = view
            .targets
            .iter()
            .find(|t| t.selected)
            .map_or_else(String::new, |t| t.name.clone());
        div()
            .id(SharedString::from(format!("settings-value-{p}")))
            .role(Role::Group)
            .aria_label(format!("New value of {key} in {scope}"))
            // The input inside carries `kyubi.panel.settings.<p>.value`.
            .border_1()
            .border_color(t.accent)
            .px_1()
            .child(Input::new(&state.input))
    });
    let notice = view.notice.map(|text| {
        div()
            .id(SharedString::from(format!("settings-notice-{p}")))
            .role(Role::Status)
            .aria_label(text)
            .accessibility_id(format!("kyubi.panel.settings.{p}.notice"))
            .text_color(t.muted)
            .child(text)
    });
    let message = state.message.as_ref().map(|m| {
        div()
            .id(SharedString::from(format!("settings-message-{p}")))
            .role(Role::Status)
            .aria_label(m.text.clone())
            .accessibility_id(format!("kyubi.panel.settings.{p}.message"))
            .text_color(if m.error { t.accent } else { t.muted })
            .child(m.text.clone())
    });
    div()
        .flex()
        .flex_col()
        .gap_1()
        .size_full()
        .child(
            div()
                .id(SharedString::from(format!("settings-heading-{p}")))
                .role(Role::Heading)
                .aria_label(format!("Settings for {label}"))
                .child(format!("Settings for {label}")),
        )
        .child(
            div()
                .id(SharedString::from(format!("settings-targets-{p}")))
                .role(Role::TabList)
                .aria_label("Edited scope")
                .flex()
                .flex_row()
                .gap_1()
                .border_b_1()
                .border_color(t.border)
                .children(targets),
        )
        .children(notice)
        .children(message)
        .children(field)
        .child(
            div()
                .id(SharedString::from(format!("settings-rows-{p}")))
                .role(Role::ListBox)
                .aria_label("Settings")
                .flex()
                .flex_col()
                .overflow_hidden()
                .children(rows),
        )
        .into_any_element()
}

/// One settings editor action, as the workspace hands it over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorAction {
    /// Move the row selection.
    Step(Step),
    /// Select the row of a key.
    Select(String),
    /// Move to another scope file.
    Target(Step),
    /// Edit in this scope file.
    SetTarget(TargetArg),
    /// Open the value field on the selected row.
    Edit,
    /// Write the value field's text.
    Apply,
    /// Close the value field.
    Cancel,
    /// Remove the selected setting from the edited scope's file.
    Reset,
}

/// A failure message.
fn error(text: impl Into<String>) -> Message {
    Message {
        error: true,
        text: text.into(),
    }
}

/// Carries out `action` on one editor. Selection and scope moves are the
/// core's (NV-1 to NV-5); a write is the store's write procedure, and its
/// refusal is shown as the `WriteError`'s own text, which names the step
/// and never the value. Returns whether a file was written.
pub fn act(
    state: &mut EditorState,
    subject: &Subject,
    action: EditorAction,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let Some(settings) = cx.try_global::<SettingsGlobal>().map(|g| &g.0) else {
        state.message = Some(error("No settings store in this window"));
        return false;
    };
    let keys: Vec<&'static str> = ordered(settings).iter().map(|m| m.key).collect();
    let targets = subject.targets();
    match action {
        // A move closes the value field, so the text typed for one setting
        // is never applied to another.
        EditorAction::Step(step) => {
            state.selection = move_in(Some(state.selection), keys.len(), step).unwrap_or(0);
            state.editing = false;
            false
        }
        EditorAction::Select(key) => {
            match keys.iter().position(|k| *k == key) {
                Some(i) => {
                    state.selection = move_in(
                        Some(state.selection),
                        keys.len(),
                        Step::To(u32::try_from(i).unwrap_or(u32::MAX)),
                    )
                    .unwrap_or(0);
                    state.editing = false;
                    state.message = None;
                }
                None => state.message = Some(error("No setting has this key")),
            }
            false
        }
        EditorAction::Target(step) => {
            state.target = move_in(Some(state.target), targets.len(), step).unwrap_or(0);
            state.editing = false;
            false
        }
        EditorAction::SetTarget(arg) => {
            match target_index(&targets, arg) {
                Some(i) => {
                    state.target = i;
                    state.editing = false;
                    state.message = None;
                }
                None => state.message = Some(error("This editor's context has no such scope")),
            }
            false
        }
        EditorAction::Edit => {
            let view = match view(settings, subject, state.target) {
                Ok(view) => view,
                Err(e) => {
                    state.message = Some(error(e.to_string()));
                    return false;
                }
            };
            let Some(row) = view.rows.get(state.selection) else {
                return false;
            };
            let scope = targets
                .get(state.target)
                .map_or_else(String::new, target_name);
            if let Some(policy) = &row.managed_by {
                state.message = Some(error(format!(
                    "{} is managed by {policy} and cannot be changed here",
                    row.key
                )));
                return false;
            }
            if row.refusal.is_some() {
                state.message = Some(error(format!(
                    "{} cannot be set in the {scope} file",
                    row.key
                )));
                return false;
            }
            let current: Value = serde_json::from_str(row.here.as_deref().unwrap_or(&row.value))
                .unwrap_or(Value::Null);
            let text = edit_text(&current);
            state.input.update(cx, |input, cx| {
                input.set_value(text, window, cx);
                input.select_all(window, cx);
                input.focus(window, cx);
            });
            state.editing = true;
            state.message = None;
            false
        }
        EditorAction::Apply => {
            if !state.editing {
                return false;
            }
            let (Some(key), Some(target)) = (
                keys.get(state.selection).copied(),
                targets.get(state.target).cloned(),
            ) else {
                return false;
            };
            let Some(meta) = settings.registry().get(key) else {
                return false;
            };
            let text = state.input.read(cx).value().to_string();
            let Ok(value) = meta.value_from_text(&text) else {
                state.message = Some(error(format!("The value does not fit {key}")));
                return false;
            };
            let done = format!("Saved {key} in the {} file", target_name(&target));
            let wrote = write(
                state,
                cx,
                &SettingsEdit {
                    target,
                    condition: None,
                    key: key.to_owned(),
                    op: EditOp::Set(value),
                },
                done,
            );
            if wrote {
                state.editing = false;
            }
            wrote
        }
        EditorAction::Cancel => {
            state.editing = false;
            state.message = None;
            false
        }
        EditorAction::Reset => {
            let (Some(key), Some(target)) = (
                keys.get(state.selection).copied(),
                targets.get(state.target).cloned(),
            ) else {
                return false;
            };
            let done = format!("Reset {key} in the {} file", target_name(&target));
            state.editing = false;
            write(
                state,
                cx,
                &SettingsEdit {
                    target,
                    condition: None,
                    key: key.to_owned(),
                    op: EditOp::Remove,
                },
                done,
            )
        }
    }
}

/// Writes one edit through the store and records the outcome.
fn write(state: &mut EditorState, cx: &mut App, edit: &SettingsEdit, done: String) -> bool {
    let result = cx.update_global::<SettingsGlobal, _>(|g, _| g.0.write(edit));
    match result {
        Ok(()) => {
            state.message = Some(Message {
                error: false,
                text: done,
            });
            true
        }
        Err(e) => {
            state.message = Some(error(e.to_string()));
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use kyubi_core::egress::NetworkPolicy;
    use kyubi_settings::store::{AccountInfo, Options};

    use super::*;

    const ACCT: &str = "acct-00000000-0000-4000-8000-000000000001";

    fn config(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kyubi-editor-{name}-{}", std::process::id()));
        let _clean = std::fs::remove_dir_all(&dir);
        for (path, text) in files {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("a dir");
            std::fs::write(path, text).expect("a file");
        }
        dir
    }

    fn load(dir: &std::path::Path) -> Settings {
        let mut settings = Settings::load(Options {
            config: dir.to_path_buf(),
            machine_policy: None,
            env: kyubi_core::network::EnvFindings {
                whonix_workstation_file: false,
                whonix_marker_file: false,
                tails_version_file: false,
                tor_socks_vars: false,
            },
            new_file_format: FileFormat::Jsonc,
        })
        .expect("the store loads");
        settings.set_account(
            ACCT,
            AccountInfo {
                profile: "default".to_owned(),
                network: NetworkPolicy::Direct,
            },
        );
        settings
    }

    fn account() -> Subject {
        Subject::Account {
            acct: ACCT.to_owned(),
            profile: "default".to_owned(),
        }
    }

    fn row<'a>(view: &'a EditorView, key: &str) -> &'a RowView {
        view.rows.iter().find(|r| r.key == key).expect("a row")
    }

    /// The rows follow the registry; each shows its value, its origin, the
    /// edited scope's own value and the scopes that override or pin it.
    #[test]
    fn rows_show_values_origins_and_indicators() {
        let dir = config(
            "rows",
            &[
                (
                    "settings.jsonc",
                    "{ \"composer.send_key\": \"ctrl-enter\", \"timeline.show_membership_events\": false }",
                ),
                (
                    "policy.jsonc",
                    "{ \"timeline.show_membership_events\": true }",
                ),
                (
                    &format!("accounts/{ACCT}/settings.jsonc"),
                    "{ \"accounts.marker_tag\": \"W\" }",
                ),
            ],
        );
        let mut settings = load(&dir);
        settings
            .set_command_line("composer.send_key", serde_json::json!("enter"))
            .expect("a command-line value");
        let subject = account();
        // The application file is the edited scope.
        let view = view(&settings, &subject, 0).expect("the view");
        assert_eq!(view.rows.len(), ordered(&settings).len());
        assert_eq!(
            view.targets
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            ["application", "profile:default", "account"]
        );
        assert!(view.targets[0].selected);
        assert_eq!(view.format, FileFormat::Jsonc);
        assert_eq!(view.notice, None);
        let send = row(&view, "composer.send_key");
        assert_eq!(send.value, "\"enter\"");
        assert_eq!(send.origin, "command-line");
        assert_eq!(send.here.as_deref(), Some("\"ctrl-enter\""));
        assert_eq!(send.overridden_by, ["command-line"]);
        let shown = row(&view, "timeline.show_membership_events");
        assert_eq!(shown.managed_by.as_deref(), Some("policy"));
        assert_eq!(shown.value, "true");
        let tag = row(&view, "accounts.marker_tag");
        assert_eq!(tag.value, "\"W\"");
        assert_eq!(tag.origin, "account");
        assert_eq!(tag.here, None);
        assert_eq!(tag.also_set_in, ["account"]);
        // The account file is the edited scope: log.filter may not be set
        // there, and the tag is its own value.
        let view = super::view(&settings, &subject, 2).expect("the view");
        assert_eq!(row(&view, "log.filter").refusal, Some("max-scope"));
        assert_eq!(
            row(&view, "accounts.marker_tag").here.as_deref(),
            Some("\"W\"")
        );
        assert_eq!(
            row(&view, "accounts.marker_tag").also_set_in,
            Vec::<String>::new()
        );
        let _removed = std::fs::remove_dir_all(&dir);
    }

    /// A YAML target shows D40's notice; a window context edits the
    /// application and profile files only.
    #[test]
    fn a_yaml_target_shows_the_style_notice() {
        let dir = config(
            "yaml",
            &[("settings.yaml", "composer:\n  send_key: enter\n")],
        );
        let settings = load(&dir);
        let window = Subject::Window {
            profile: "default".to_owned(),
        };
        let view = view(&settings, &window, 0).expect("the view");
        assert_eq!(view.format, FileFormat::Yaml);
        assert_eq!(view.notice, Some(YAML_NOTICE));
        assert_eq!(view.targets.len(), 2);
        let view = super::view(&settings, &window, 1).expect("the view");
        assert_eq!(view.notice, None, "a new profile file is JSONC");
        let _removed = std::fs::remove_dir_all(&dir);
    }

    /// A string starts out without its quotes, anything else as JSON, and
    /// both read back as the same value.
    #[test]
    fn the_value_field_reads_back_as_the_same_value() {
        let dir = config("text", &[]);
        let settings = load(&dir);
        for (key, value) in [
            ("log.filter", serde_json::json!("warn,kyubi=info")),
            ("timeline.show_membership_events", serde_json::json!(false)),
            (
                "composer.spellcheck.languages",
                serde_json::json!(["en-GB"]),
            ),
        ] {
            let meta = settings.registry().get(key).expect("registered");
            assert_eq!(meta.value_from_text(&edit_text(&value)), Ok(value));
        }
        let _removed = std::fs::remove_dir_all(&dir);
    }
}
