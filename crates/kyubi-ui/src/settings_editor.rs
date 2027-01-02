// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The settings editor: one panel for the window (D660) that lists every
//! registered setting with its value and where the value came from, and
//! edits one value at a time through `Settings::write` in the file of the
//! scope whose tab is shown: all profiles, the window's profile, or one of
//! the profile's accounts ([`Tab`])
//! ([configuration.md, The settings UI](../../docs/configuration.md#the-settings-ui);
//! [ui-and-keyboard.md](../../docs/ui-and-keyboard.md#settingseditor)).
//!
//! What the editor shows is the store's and the core's answer: the value
//! and each layer's role come from `inspect` (SR-8), whether a scope may
//! hold a setting from the core's `permits`, the scope a change goes to and
//! the settings a search lists from `kyubi_core::settings_search` (SE-1 to
//! SE-8, D150), and a write is the store's write procedure, checked against
//! `expected_after` (SR-20). [`view`] converts those answers into rows, as
//! plain data, for the panel (`render`) and its semantic snapshot alike. A
//! row's widget is its [`Shape`], read from the value type's schema.
//!
//! The editor of one room or space lists the settings that it can hold. Its
//! rows come from the store's [`RoomReport`], since only the account's actor
//! knows which room it is, and a change is handed to the workspace for the
//! actor to make ([`RoomWrite`], D146).
//!
//! The feature modules add three notes, from their declarations and the
//! account's resolutions ([`ModuleNotes`]): an `Experimental` module's
//! settings are listed last, under "Labs"; a setting read when an
//! account's client is built says that a change takes effect at the
//! account's next start; and in an account's editor a module whose gate is
//! closed for the account marks its settings "inactive here"
//! ([features-and-mscs.md, Settings contributions](../../docs/features-and-mscs.md#settings-contributions)).

#![expect(
    clippy::unsafe_derive_deserialize,
    reason = "the unsafe is in the impls gpui's Action derive generates; these argument structs hold a plain string and enum"
)]

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    Action, App, BorrowAppContext as _, Entity, EntityId, FocusHandle, Focusable as _,
    ListAlignment, ListState, ScrollHandle, Subscription, Window, px,
};
use gpui_base::input::InputState;
use kyubi_core::app_link::{LinkGuard, LinkInput, guarded};
use kyubi_core::members::selection_after;
use kyubi_core::navigator::Step;
use kyubi_core::settings_outline::{ListedSection, Outline, all_toggled, fold_toggled, outline};
use kyubi_core::settings_search::{SettingEntry, nearest_scope, settings_listed};
use kyubi_feature_api::registry::Modules;
use kyubi_matrix::account::room_settings::RoomChange;
use kyubi_settings::areas;
use kyubi_settings::edit::EditOp;
use kyubi_settings::rooms::{RoomReport, RoomSetting};
use kyubi_settings::schema::{FileFormat, Slot, SlotPermit, plain_text};
use kyubi_settings::shape::{Choice, Shape, one_line};
use kyubi_settings::store::{
    Context, ContextStack, FileId, Inspection, LayerReport, Origin, Place, Role as LayerRole,
    Settings, SettingsError,
};
use kyubi_settings::write::{Edit as SettingsEdit, Target};
use kyubi_settings::{Scope, SettingGroup, SettingMeta};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::accounts::{Reader, Text};
use crate::features::ModulesGlobal;
use crate::matching::best;
use crate::palette::fold;
use crate::settings::SettingsGlobal;
use crate::workspace::LinkBrowsers;
use crate::workspace::link_settings::OPEN_WITH;
use crate::workspace::move_in;

mod browser_list;
pub(crate) mod choices;
mod render;

pub(crate) use render::readable;
pub use render::{Asked, Drawing, TabView, render};

gpui::actions!(
    settings_editor,
    [
        /// Select the next setting, or the next value of an open list.
        SelectNext,
        /// Select the previous setting, or the previous value of an open
        /// list.
        SelectPrev,
        /// Select the first setting listed.
        SelectFirst,
        /// Select the last setting listed.
        SelectLast,
        /// Select the first setting of the next section.
        NextSection,
        /// Select the first setting of the previous section.
        PrevSection,
        /// Fold the area of the marked section in the list of sections, or
        /// unfold it.
        FoldArea,
        /// Fold every area in the list of sections, or unfold them all where
        /// none is open.
        FoldAreas,
        /// Edit in the next, narrower scope file of the editor's context.
        NextTarget,
        /// Edit in the previous, broader scope file of the editor's context.
        PrevTarget,
        /// Change the selected setting: switch it on or off, open the list
        /// of its values, or type a new value.
        Edit,
        /// Write the typed value, or the value selected in the open list.
        Apply,
        /// Stop editing without writing anything.
        Cancel,
        /// Remove the selected setting from the edited scope's file, so
        /// broader scopes show through.
        Reset,
        /// Copy a link to the selected setting, which opens it in Kyubi for
        /// whoever clicks it. It names the setting and never its value.
        CopyLink,
        /// Type in the search field.
        FocusSearch,
        /// Go from the search field to the settings it lists.
        LeaveSearch,
        /// Empty the search field and go back to the settings.
        ClearSearch,
        /// Open the settings shown, or the profile's, as text in your text
        /// editor. A file that is not there is made first; an account's, a
        /// room's and a space's settings, which Kyubi keeps encrypted, go to
        /// a file without names until you are done.
        OpenFile,
        /// Be done with the text of encrypted settings: take the last save
        /// and delete the file. With a mistake in that save it stays open.
        FinishText,
        /// Give up a save that has mistakes, and delete the text file.
        DiscardText,
    ]
);

/// Select a setting by its key.
#[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = settings_editor)]
pub struct Select {
    /// The setting's key, such as `writing.composer.send_key`.
    pub key: String,
}

/// Select the first setting of a section.
#[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = settings_editor)]
pub struct SelectSection {
    /// The section's name: its settings' common prefix, such as
    /// `writing.composer`, or `labs`.
    pub section: String,
}

/// Fold an area in the list of sections, or unfold it.
#[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = settings_editor)]
pub struct ToggleArea {
    /// The area's name: the first word of its settings' keys, such as
    /// `privacy`.
    pub area: String,
}

/// Give a setting a value, in the edited scope or the nearest one that may
/// hold it.
#[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = settings_editor)]
pub struct Set {
    /// The setting's key, such as `writing.composer.send_key`.
    pub key: String,
    /// The value as it would be typed: `true`, `ctrl-enter`, `12` or a list
    /// with commas between its words.
    pub value: String,
}

/// A scope file the editor can write, as an action argument.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TargetArg {
    /// The application file.
    Application,
    /// The window's profile's file.
    Profile,
    /// An account's file, top level.
    Account,
}

/// Edit in one scope file.
#[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = settings_editor)]
pub struct SetTarget {
    /// Which scope.
    pub scope: TargetArg,
    /// Which account, by its position on the rail from 1, for the scope
    /// `account`. It may be left out where the profile has only one.
    #[serde(default)]
    pub account: Option<usize>,
}

/// A scope tab of the editor (D660).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    /// The application's file, under the profiles.
    Application,
    /// The window's profile's, which an edit goes to first (D145).
    #[default]
    Profile,
    /// An account's of the profile, by its index in the workspace, which no
    /// other account ever gets.
    Account(usize),
    /// The one tab of a room's or a space's editor.
    Itself,
}

impl Tab {
    /// Its number, no other tab's.
    fn number(self) -> u64 {
        match self {
            Self::Application => 0,
            Self::Profile => 1,
            Self::Itself => 2,
            Self::Account(account) => u64::try_from(account).unwrap_or(u64::MAX).saturating_add(3),
        }
    }

    /// Where it stands among `tabs`, if it does.
    pub fn place(self, tabs: &[Self]) -> Option<usize> {
        let numbers: Vec<u64> = tabs.iter().map(|tab| tab.number()).collect();
        selection_after(&numbers, Some(self.number()))
    }

    /// Its name in the snapshot, where a profile's has the profile's name
    /// and an account is `acct:<n>`; never an `acct-id`.
    pub fn name(self, subject: &Subject) -> String {
        match self {
            Self::Account(account) => account_name(account + 1),
            tab => subject
                .targets()
                .get(tab.target(subject))
                .map_or_else(String::new, target_name),
        }
    }

    /// The scope it edits, as an index into [`Subject::targets`] of the
    /// `subject` it shows.
    pub fn target(self, subject: &Subject) -> usize {
        match self {
            Self::Application => 0,
            _ => subject.targets().len().saturating_sub(1),
        }
    }
}

/// An account as a snapshot names it, by its position on the rail from 1.
pub fn account_name(position: usize) -> String {
    format!("{ACCOUNT}{position}")
}

/// What stands before an account's position in its name.
const ACCOUNT: &str = "acct:";

/// The name of an account that is not of the window's profile.
const ELSEWHERE: &str = "elsewhere";

/// The accounts of the window's profile: each one's position on the rail,
/// from 1, and its `acct-id`.
pub type Accounts = Rc<[(usize, String)]>;

/// What a settings editor lists the values of: what its tab stands for.
#[derive(Clone, PartialEq, Debug)]
pub enum Subject {
    /// A window of a profile: the values no account changes.
    Window {
        /// The window's profile.
        profile: String,
        /// The profile's accounts, which may each change them.
        accounts: Accounts,
    },
    /// One account, account-wide, resolved with its own profile (D37).
    Account {
        /// The account's `acct-id`.
        acct: String,
        /// The profile it belongs to.
        profile: String,
        /// The profile's accounts, itself among them.
        accounts: Accounts,
    },
    /// One room or space of an account: the settings it can hold, by the
    /// store's last report of them, which names no room (D146).
    Room(Rc<RoomReport>),
}

/// The scope a change in a room's or a space's editor is for. The account's
/// actor knows the room, so its ID is left empty.
fn room_target(report: &RoomReport) -> Target {
    let (account, id) = (String::new(), String::new());
    if report.space {
        Target::Space { account, space: id }
    } else {
        Target::Room { account, room: id }
    }
}

impl Subject {
    /// The scope files the editor can write for this context, broadest
    /// first; for a room or a space, itself alone. Condition blocks and the
    /// user's lock file wait (TODO.md).
    pub fn targets(&self) -> Vec<Target> {
        match self {
            Self::Window { profile, .. } => {
                vec![Target::Application, Target::Profile(profile.clone())]
            }
            Self::Account { acct, profile, .. } => vec![
                Target::Application,
                Target::Profile(profile.clone()),
                Target::Account(acct.clone()),
            ],
            Self::Room(report) => vec![room_target(report)],
        }
    }

    /// The store's lookup context; none for a room, whose report the store
    /// made already.
    pub fn context(&self) -> Option<Context<'_>> {
        match self {
            Self::Window { profile, .. } => Some(Context::Window { profile }),
            Self::Account { acct, .. } => Some(Context::Account {
                account: acct,
                place: Place::Account,
            }),
            Self::Room(_) => None,
        }
    }

    /// The name of the account `acct` in this editor: `account` is the one
    /// whose tab is shown.
    fn account_named(&self, acct: &str) -> String {
        let accounts = match self {
            Self::Account { acct: own, .. } if own == acct => return "account".to_owned(),
            Self::Window { accounts, .. } | Self::Account { accounts, .. } => accounts,
            Self::Room(_) => return "account".to_owned(),
        };
        accounts
            .iter()
            .find(|(_, a)| a == acct)
            .map_or_else(|| ELSEWHERE.to_owned(), |(n, _)| account_name(*n))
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

/// The origin of a value that the theme gives in the place of the default
/// (D886).
const THEME: &str = "theme";

/// The layer origin a target's file section is read as.
fn target_origin(target: &Target) -> Option<Origin> {
    match target {
        Target::Application => Some(Origin::Application),
        Target::Profile(name) => Some(Origin::Profile(name.clone())),
        Target::Account(acct) => Some(Origin::Account(acct.clone())),
        _ => None,
    }
}

/// What stands before a layer's name when the layer, or its value for the
/// setting, could not be read and the safest value stands in for it (D147).
const UNREAD: &str = "unread:";

/// A layer's name in a row, with its condition block's names if it is one.
fn layer_name(layer: &LayerReport) -> String {
    named_layer(layer, &layer.origin.name())
}

/// As [`layer_name`], for a layer whose origin is called `origin`.
fn named_layer(layer: &LayerReport, origin: &str) -> String {
    let place = if layer.conditions.is_empty() {
        origin.to_owned()
    } else {
        format!("[{}] in {origin}", layer.conditions.join("]["))
    };
    if layer.unread {
        format!("{UNREAD}{place}")
    } else {
        place
    }
}

/// A target as the editor names it to a reader, but for an account's, whose
/// tab has the account's own name.
pub fn target_label(target: &Target) -> String {
    match target {
        Target::Application => "All profiles".to_owned(),
        Target::Profile(name) => format!("Profile: {name}"),
        Target::Account(_) => "This account".to_owned(),
        Target::Space { .. } => "This space".to_owned(),
        Target::Room { .. } => "This room".to_owned(),
        Target::UserPolicy => "Policy".to_owned(),
    }
}

/// Whom a change written to `target` applies to.
fn whom(target: &Target) -> String {
    match target {
        Target::Application => "all profiles".to_owned(),
        Target::Profile(name) => format!("the profile {name}"),
        Target::Account(_) => "this account".to_owned(),
        Target::Space { .. } => "this space".to_owned(),
        Target::Room { .. } => "this room".to_owned(),
        Target::UserPolicy => "everything, as policy".to_owned(),
    }
}

/// A layer or file section's name, as [`Origin::name`] and
/// [`section_name`] give it, as the editor says it to a reader.
fn layer_label(name: &str, reader: Reader, names: &Names) -> String {
    if let Some(lost) = name.strip_prefix(UNREAD) {
        return format!("{} (could not be read)", layer_label(lost, reader, names));
    }
    if let Some((condition, file)) = name.rsplit_once("] in ") {
        return format!("{condition}] for {}", layer_label(file, reader, names));
    }
    if name.starts_with(ACCOUNT) {
        let named = names.iter().find(|(n, _)| n == name).map(|(_, text)| text);
        return named.map_or_else(
            || "another account".to_owned(),
            |text| match reader {
                Reader::Eye => text.drawn.clone(),
                Reader::Tree => text.label.clone(),
            },
        );
    }
    match name {
        ELSEWHERE => "an account outside this profile".to_owned(),
        "application" => "all profiles".to_owned(),
        "account" => "this account".to_owned(),
        "policy" => "your policy file".to_owned(),
        "machine-policy" => "this computer's policy".to_owned(),
        "command-line" => "the command line".to_owned(),
        "base-profile" => "a base profile".to_owned(),
        "space" => "a space".to_owned(),
        "room" => "a room".to_owned(),
        _ => match name.split_once(':') {
            Some(("profile", profile)) => format!("the profile {profile}"),
            _ => name.replace('-', " "),
        },
    }
}

/// Which scope a layer is, as the editor says it to a reader. It names no
/// account: a room's or a space's layers are of its own account.
pub(crate) fn layer_words(layer: &LayerReport) -> String {
    layer_label(&layer_name(layer), Reader::Eye, &[])
}

/// Each account of the profile, by its name in a row (`acct:<n>`), with
/// what a reader knows it by.
pub type Names = [(String, Text)];

/// What the registry says about a setting, in the form the editor uses. It
/// never changes, so it is made once for each setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    /// The form of its values, which picks its widget.
    pub shape: Shape,
    /// What it does, as plain text on one line.
    pub description: String,
    /// The text a search looks in, folded: its section, title, description,
    /// key and extra search words.
    text: Vec<u32>,
    /// Its search tags but `@modified`, folded.
    tags: Vec<Vec<u32>>,
}

/// Text as the search reads it: every white space a plain space (EX-3),
/// folded as the palette folds.
fn searched(text: &str) -> Vec<u32> {
    fold(&one_line(text))
}

/// The most values a list shows without a field to find one by typing.
pub(crate) const SHORT: usize = 12;

/// The places in `choices` of those that fit `sought`, the best first (D551).
pub(crate) fn fitting(choices: &[Choice], sought: &str) -> Vec<usize> {
    let sought = searched(sought);
    if sought.is_empty() {
        return (0..choices.len()).collect();
    }
    let names: Vec<Vec<u32>> = choices.iter().map(|c| searched(&c.label)).collect();
    best(&sought, &names)
}

/// The scopes a file section can stand for, for the `@scope:` tags.
const FILE_SCOPES: [Scope; 5] = [
    Scope::Application,
    Scope::Profile,
    Scope::Account,
    Scope::Space,
    Scope::Room,
];

/// Whether a file section of `scope` may hold the setting, if only empty.
fn refused(meta: &SettingMeta, scope: Scope) -> Option<&'static str> {
    let slot = Slot {
        scope,
        condition: None,
    };
    match kyubi_settings::convert::file_permits(meta, slot) {
        SlotPermit::Never(reason) => Some(reason.code()),
        SlotPermit::Any | SlotPermit::EmptyOnly => None,
    }
}

impl Facts {
    fn new(meta: &SettingMeta, group: Option<&SettingGroup>) -> Self {
        let description = one_line(&plain_text(meta.description));
        let section = group.map_or("", |g| g.title);
        let mut words = vec![section, meta.title, &description, meta.key];
        words.extend(meta.keywords);
        let mut tags = vec![format!("@id:{}", meta.key)];
        tags.extend(meta.tags.iter().map(|t| format!("@tag:{}", t.as_str())));
        tags.extend(
            FILE_SCOPES
                .into_iter()
                .filter(|scope| refused(meta, *scope).is_none())
                .map(|scope| format!("@scope:{}", scope.as_str())),
        );
        tags.extend(
            group
                .and_then(|g| g.feature)
                .map(|id| format!("@feature:{id}")),
        );
        Self {
            text: searched(&words.join(" ")),
            tags: tags.iter().map(|t| searched(t)).collect(),
            shape: Shape::of(meta),
            description,
        }
    }

    /// The facts of `meta` as they are now: a theme is chosen among those
    /// there are (D880).
    fn now(meta: &'static SettingMeta, group: Option<&SettingGroup>) -> Rc<Self> {
        let facts = Self::of(meta, group);
        match crate::theme::library::choices(meta.key) {
            Some(themes) => Rc::new(Self {
                shape: Shape::Choice(themes),
                ..(*facts).clone()
            }),
            None => facts,
        }
    }

    /// The facts of `meta`, made on first use.
    fn of(meta: &'static SettingMeta, group: Option<&SettingGroup>) -> Rc<Self> {
        thread_local! {
            static KNOWN: RefCell<HashMap<&'static str, Rc<Facts>>> = RefCell::default();
        }
        KNOWN.with_borrow_mut(|known| {
            Rc::clone(
                known
                    .entry(meta.key)
                    .or_insert_with(|| Rc::new(Self::new(meta, group))),
            )
        })
    }
}

/// One setting's row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowView {
    /// Its place among all settings in the editor's order, which names it
    /// to the core whatever a search lists.
    number: u64,
    /// The key.
    pub key: &'static str,
    /// The title.
    pub title: &'static str,
    /// The name of its section, as [`SelectSection`] takes it.
    pub section: &'static str,
    /// Its section's heading.
    pub section_title: &'static str,
    /// What never changes about it.
    pub facts: Rc<Facts>,
    /// The effective value in the editor's context, as JSON.
    pub value: String,
    /// The value its widget shows: `here`, or else the effective one.
    pub current: Value,
    /// The default, as JSON.
    pub default: String,
    /// Where the value came from: the winning layer's origin, or `default`.
    pub origin: String,
    /// The scope file a change is written to, as an index into
    /// [`Subject::targets`]: the edited one or the nearest that may hold
    /// the setting (SE-7). None when none may.
    pub set_in: Option<usize>,
    /// The scope file a reset removes the setting from: the edited one when
    /// it sets it, or else the one a change is written to when that does.
    /// None when there is nothing to remove (the "modified" bar).
    pub reset_in: Option<usize>,
    /// The value `reset_in` holds, as JSON.
    pub here: Option<String>,
    /// Whom a change applies to, when that is not the edited scope.
    pub applies_to: Option<String>,
    /// Why no scope file of the editor may hold the setting, as the core's
    /// reason code; `None` when one may.
    pub refusal: Option<&'static str>,
    /// Later layers that win over the value of `here` ("Overridden by"):
    /// for the profile and all profiles, also each account of the profile
    /// that has a value of its own in its place.
    pub overridden_by: Vec<String>,
    /// Met layers whose meet changed the value or whose own value was
    /// clamped ("Limited by"). A layer whose meet gave its own value is the
    /// winner, named in `origin` and not here, until Q368 is answered.
    pub limited_by: Vec<String>,
    /// The policy layer that pins the value, when one does ("Managed").
    pub managed_by: Option<String>,
    /// Other file sections that set the key ("Also set in").
    pub also_set_in: Vec<String>,
    /// The title of the setting's group when a feature module contributes
    /// it, such as a module's `labs.<id>` flag (features-and-mscs.md,
    /// Settings contributions).
    pub module: Option<&'static str>,
    /// The ID of that module, such as `polls`.
    pub module_id: Option<&'static str>,
    /// Whether the module's gate is closed for the context being edited:
    /// the editor marks its settings "inactive here" (features-and-mscs.md,
    /// Settings contributions), from [`ModuleNotes::inactive`].
    pub inactive_here: bool,
    /// Whether the module's maturity is `Experimental`: the editor lists
    /// the setting under "Labs", after every other.
    pub experimental: bool,
    /// Whether the setting is read when an account's client is built, so
    /// that a change takes effect at the account's next start.
    pub next_start: bool,
    /// Whether the setting is read once, when kyubi starts (`AT_LAUNCH`).
    pub next_launch: bool,
    /// What the system made of the setting, where there is something to say.
    pub said: Option<&'static str>,
    /// Whether turning it off waits for the next start of kyubi, and
    /// turning it on does not.
    pub off_at_launch: bool,
}

impl RowView {
    /// Why the row cannot be changed, for a reader; none when it can.
    pub fn locked(&self) -> Option<String> {
        if let Some(policy) = &self.managed_by {
            return Some(format!(
                "Managed by {}: it cannot be changed here",
                layer_label(policy, Reader::Tree, &[])
            ));
        }
        self.refusal
            .map(|code| format!("No file of this editor may hold it ({code})"))
    }

    /// The value at place `at` of those in the row's list that fit `sought`.
    pub fn choice(&self, sought: &str, at: usize) -> Option<String> {
        match &self.facts.shape {
            Shape::Choice(choices) => {
                let at = *fitting(choices, sought).get(at)?;
                choices.get(at).map(|c| c.value.clone())
            }
            _ => None,
        }
    }

    /// The entries of a table that the file a change goes to holds itself.
    /// The scopes' tables are merged, so those of another one stay there.
    pub fn own_entries(&self) -> Map<String, Value> {
        self.here
            .as_deref()
            .and_then(|here| serde_json::from_str(here).ok())
            .unwrap_or_default()
    }

    /// What the row says to `reader` under its widget, each a short phrase,
    /// with the accounts called by their `names`.
    pub fn notes(&self, reader: Reader, names: &Names) -> Vec<String> {
        let layer_label = |name: &str| layer_label(name, reader, names);
        let list = |layers: &[String]| {
            layers
                .iter()
                .map(|n| layer_label(n))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut notes: Vec<String> = self.locked().into_iter().collect();
        if let Some(whom) = &self.applies_to {
            notes.push(format!("Applies to {whom}"));
        }
        // Where a value that is not this row's own comes from.
        let from = Some(&self.origin).filter(|origin| {
            self.reset_in.is_none() && self.managed_by.is_none() && *origin != "default"
        });
        if let Some(origin) = from {
            notes.push(match origin.strip_prefix(UNREAD) {
                None if origin == THEME => "From the theme".to_owned(),
                Some(lost) => format!(
                    "The settings for {} could not be read, so the safest value is used",
                    layer_label(lost)
                ),
                None => format!("Set for {}", layer_label(origin)),
            });
        }
        if !self.overridden_by.is_empty() {
            notes.push(format!("Overridden by {}", list(&self.overridden_by)));
        }
        if !self.limited_by.is_empty() {
            notes.push(format!("Limited by {}", list(&self.limited_by)));
        }
        let mut also = self.also_set_in.clone();
        also.retain(|name| Some(name) != from);
        if !also.is_empty() {
            notes.push(format!("Also set for {}", list(&also)));
        }
        if self.inactive_here {
            notes.push("Inactive here".to_owned());
        }
        if self.next_start {
            notes.push(NEXT_START.to_owned());
        }
        if self.next_launch {
            notes.push(NEXT_LAUNCH.to_owned());
        }
        if self.off_at_launch {
            notes.push(OFF_AT_NEXT_LAUNCH.to_owned());
        }
        notes.extend(self.said.map(str::to_owned));
        notes
    }
}

/// What the editor says about the feature modules beside the store's
/// answer (features-and-mscs.md, Settings contributions and Flag tier).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModuleNotes {
    /// The IDs of the modules whose maturity is `Experimental`: their
    /// settings are listed last, under "Labs".
    pub experimental: Vec<&'static str>,
    /// The keys the modules read when an account's client is built: a
    /// change takes effect at the account's next start.
    pub next_start: Vec<&'static str>,
    /// The IDs of the modules whose gate is closed for the edited account,
    /// by its account-level resolution: their settings are "inactive
    /// here". Empty for a window's editor, which has no single context.
    pub inactive: Vec<&'static str>,
    /// The browsers found on this computer, by their names in the settings
    /// and for a reader: the values `general.links.open_with` offers.
    pub browsers: Vec<(String, String)>,
    /// What the system made of a setting, by its key (`link_types`).
    pub said: Vec<(&'static str, &'static str)>,
}

impl ModuleNotes {
    /// The notes of `modules`, with `inactive` saying, by module ID,
    /// whether the edited account's resolution closes a module's gate.
    pub fn of(modules: &Modules, inactive: &dyn Fn(&str) -> bool) -> Self {
        Self {
            experimental: modules.experimental(),
            next_start: modules.start_settings().iter().map(|(_, k)| *k).collect(),
            inactive: modules
                .modules()
                .iter()
                .map(|m| m.id.as_str())
                .filter(|id| inactive(id))
                .collect(),
            browsers: Vec::new(),
            said: Vec::new(),
        }
    }

    /// The notes of the window's installed modules; none before they are
    /// installed. With them, what the system made of some settings.
    pub fn installed(cx: &App, inactive: &dyn Fn(&str) -> bool) -> Self {
        let notes = cx
            .try_global::<ModulesGlobal>()
            .map_or_default(|m| Self::of(&m.0, inactive));
        Self {
            browsers: cx
                .try_global::<LinkBrowsers>()
                .map_or_default(LinkBrowsers::names),
            said: crate::link_types::notes(cx),
            ..notes
        }
    }

    fn is_experimental(&self, group: &SettingGroup) -> bool {
        group
            .feature
            .is_some_and(|id| self.experimental.contains(&id))
    }
}

/// The editor's contents for one context, edited scope and search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorView {
    /// The names of the scopes [`RowView::set_in`] and
    /// [`RowView::reset_in`] stand for, as [`target_name`] gives them.
    pub targets: Vec<String>,
    /// The edited scope's file format: the file's own, or the one a new
    /// file gets.
    pub format: FileFormat,
    /// Shown while the edited file is YAML (D40).
    pub notice: Option<&'static str>,
    /// The settings the search lists, by group order, then order in their
    /// group.
    pub rows: Vec<RowView>,
    /// Every setting's key in the same order, listed or not.
    pub order: Vec<&'static str>,
}

/// A run of rows under one heading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Section {
    /// Its name, as [`SelectSection`] takes it.
    pub name: &'static str,
    /// Its heading.
    pub title: &'static str,
    /// Its first row's place in [`EditorView::rows`].
    pub first: usize,
    /// How many rows it has.
    pub count: usize,
    /// Its area's place in [`areas::AREAS`]; past the end for one the list
    /// does not have.
    pub area: usize,
    /// Whether its area has no sections, as Labs: the section is then drawn
    /// as the area.
    pub alone: bool,
}

impl Section {
    /// Its area, if it has a heading of its own.
    pub fn area(&self) -> Option<&'static areas::Area> {
        areas::AREAS.get(self.area).filter(|_| !self.alone)
    }
}

/// The areas that are folded in the lists of sections of a window's editors,
/// by their places in [`areas::AREAS`] (D1192).
pub type Folds = Rc<RefCell<Vec<usize>>>;

/// What the list of sections shows, and which entry it marks where `here` is
/// the section in view. The core decides it (OU-1 to OU-4).
fn outline_of(
    sections: &[Section],
    folds: &Folds,
    searching: bool,
    here: Option<usize>,
) -> Outline {
    outline(&listed(sections), &folds.borrow(), searching, here)
}

/// Whether the query hides settings.
fn searches(query: &str) -> bool {
    !query.trim().is_empty()
}

fn listed(sections: &[Section]) -> Vec<ListedSection> {
    let listed = |s: &Section| ListedSection {
        area: s.area,
        alone: s.alone,
    };
    sections.iter().map(listed).collect()
}

impl EditorView {
    /// The selected row's place, where `selected` is the key last selected:
    /// that setting's, or the first row's while it is not listed.
    pub fn place(&self, selected: Option<&str>) -> Option<usize> {
        let number = selected
            .and_then(|key| self.order.iter().position(|k| *k == key))
            .and_then(|i| u64::try_from(i).ok());
        let listed: Vec<u64> = self.rows.iter().map(|r| r.number).collect();
        selection_after(&listed, number).or_else(|| move_in(None, self.rows.len(), Step::First))
    }

    /// The sections of the rows, in their order.
    pub fn sections(&self) -> Vec<Section> {
        let mut sections: Vec<Section> = Vec::new();
        for (i, row) in self.rows.iter().enumerate() {
            match sections.last_mut() {
                Some(last) if last.name == row.section => last.count += 1,
                _ => {
                    let spot = areas::spot(row.section);
                    sections.push(Section {
                        name: row.section,
                        title: row.section_title,
                        first: i,
                        count: 1,
                        area: spot.map_or(usize::MAX, |s| s.area_at),
                        alone: spot.is_none_or(|s| s.area.sections.is_empty()),
                    });
                }
            }
        }
        sections
    }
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
        Target::Account(acct) => FileId::Account(acct.clone()),
        Target::Space { account, .. } | Target::Room { account, .. } => {
            FileId::Rooms(account.clone())
        }
        Target::UserPolicy => FileId::UserPolicy,
    }
}

/// The file that `subject`'s editor edits in with its `target`th scope
/// chosen, if the user may open it as text: the application's or a
/// profile's.
pub fn file_of(subject: &Subject, target: usize) -> Option<FileId> {
    let targets = subject.targets();
    let edited = targets.get(target.min(targets.len().saturating_sub(1)))?;
    Some(target_file(edited)).filter(|id| matches!(id, FileId::Application | FileId::Profile(_)))
}

/// A settings file as messages name it.
pub(crate) fn file_label(id: &FileId) -> String {
    let say = |name: &str| layer_label(name, Reader::Eye, &[]);
    match id {
        FileId::Application => say("application"),
        FileId::Profile(name) => say(&format!("profile:{name}")),
        FileId::Account(_) | FileId::Rooms(_) => say("account"),
        FileId::UserPolicy => say("policy"),
        FileId::MachinePolicy => say("machine-policy"),
    }
}

/// A file section's name for "Also set in", without an identifier.
fn section_name(id: &FileId, section: &kyubi_settings::read::Section, subject: &Subject) -> String {
    let file = match id {
        FileId::Application => "application".to_owned(),
        FileId::Profile(name) => format!("profile:{name}"),
        FileId::Account(acct) | FileId::Rooms(acct) => match section.table {
            kyubi_settings::read::Table::Top => subject.account_named(acct),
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

/// Every registered setting in the editor's order: the areas and their
/// sections as `kyubi_settings::areas::AREAS` has them (D1190), with the
/// settings of `Experimental` modules under Labs, then each section's
/// settings by their own order. The panel, its selection and its snapshot
/// all take this order.
pub fn ordered(settings: &Settings, notes: &ModuleNotes) -> Vec<&'static SettingMeta> {
    let mut groups: Vec<_> = settings.registry().groups().collect();
    // Ties, such as the one-setting groups of module flags, go by title, so
    // the order modules link in changes nothing. A prefix that the list does
    // not have is a mistake a registry test finds; it goes last.
    groups.sort_by_key(|g| {
        let spot = areas::spot(listed_under(g, notes.is_experimental(g)));
        let place = spot.map_or((usize::MAX, 0), |s| (s.area_at, s.section_at));
        (place, g.order, g.prefix, g.title)
    });
    groups
        .into_iter()
        .flat_map(|group| {
            let mut metas: Vec<&'static SettingMeta> =
                group.metas.iter().filter(|m| !m.unlisted).collect();
            metas.sort_by_key(|m| m.order);
            metas
        })
        .collect()
}

/// The group that registers `key`.
fn group_of(settings: &Settings, key: &str) -> Option<&'static SettingGroup> {
    settings
        .registry()
        .groups()
        .find(|g| g.metas.iter().any(|m| m.key == key))
}

/// The heading and the title of the setting `key` names, or nothing where
/// this Kyubi has no such setting.
pub fn called(settings: &Settings, key: &str) -> Option<(&'static str, &'static str)> {
    let group = group_of(settings, key)?;
    let meta = group.metas.iter().find(|m| m.key == key)?;
    Some((section_of(Some(group), false).1, meta.title))
}

/// The name of the section a group's settings are listed under.
fn listed_under(group: &SettingGroup, experimental: bool) -> &'static str {
    if experimental {
        areas::LABS
    } else {
        group.prefix
    }
}

/// The section a group's settings are listed under: its name and heading.
fn section_of(
    group: Option<&'static SettingGroup>,
    experimental: bool,
) -> (&'static str, &'static str) {
    let Some(group) = group else {
        return ("", "");
    };
    let name = listed_under(group, experimental);
    (name, areas::spot(name).map_or(group.title, |s| s.title))
}

/// The editor's rows for `subject`, editing in its `target`th scope file,
/// that the search `query` lists, with the modules' `notes`.
///
/// # Errors
///
/// The store cannot build the context's layers, or a setting does not
/// resolve.
pub fn view(
    settings: &Settings,
    subject: &Subject,
    target: usize,
    query: &str,
    notes: &ModuleNotes,
) -> Result<EditorView, SettingsError> {
    let targets = subject.targets();
    let edited = target.min(targets.len().saturating_sub(1));
    let stack = match subject.context() {
        Some(context) => Some(settings.stack(&context)?),
        None => None,
    };
    let format = targets
        .get(edited)
        .and_then(|t| settings.file(&target_file(t)))
        .and_then(|f| f.format)
        .unwrap_or_else(|| settings.new_file_format());
    let mut metas = ordered(settings, notes);
    if let Subject::Room(report) = subject {
        metas.retain(|meta| report.settings.contains_key(meta.key));
    }
    let mut theirs = Theirs {
        settings,
        accounts: match subject {
            Subject::Window { accounts, .. } => accounts,
            Subject::Account { .. } | Subject::Room(_) => &[],
        },
        stacks: HashMap::new(),
    };
    let mut all = Vec::with_capacity(metas.len());
    for (meta, number) in metas.iter().zip(0..) {
        let found = match (subject, &stack) {
            (Subject::Room(report), _) => {
                let Some(setting) = report.settings.get(meta.key) else {
                    continue;
                };
                Found::in_room(setting, report.space)
            }
            (_, Some(stack)) => {
                Found::in_files(settings, stack, meta, subject, edited, &mut theirs)?
            }
            (_, None) => continue,
        };
        all.push(row(settings, meta, number, found, notes));
    }
    let query = searched(query);
    let entries: Vec<SettingEntry> = all
        .iter()
        .map(|row| {
            // A query without a word reads no entry (SE-6), so an editor
            // that is not searching copies no text.
            if query.is_empty() {
                return SettingEntry {
                    text: Vec::new(),
                    tags: Vec::new(),
                };
            }
            let mut tags = row.facts.tags.clone();
            tags.extend(row.reset_in.map(|_| searched("@modified")));
            SettingEntry {
                text: row.facts.text.clone(),
                tags,
            }
        })
        .collect();
    let mut all: Vec<Option<RowView>> = all.into_iter().map(Some).collect();
    let rows = settings_listed(&query, &entries)
        .into_iter()
        .filter_map(|i| all.get_mut(i)?.take())
        .collect();
    Ok(EditorView {
        targets: targets.iter().map(target_name).collect(),
        format,
        notice: (format == FileFormat::Yaml).then_some(YAML_NOTICE),
        rows,
        order: metas.iter().map(|m| m.key).collect(),
    })
}

/// The accounts that may override what a window's tabs show, with the
/// layers of each that was asked about.
struct Theirs<'a> {
    settings: &'a Settings,
    accounts: &'a [(usize, String)],
    /// By position; none for an account the store does not know.
    stacks: HashMap<usize, Option<ContextStack<'a>>>,
}

impl Theirs<'_> {
    /// The names of the accounts whose own value of `key` is the one they
    /// use, of those whose file is among its `occurrences`.
    fn overriding(
        &mut self,
        key: &str,
        occurrences: &[(FileId, kyubi_settings::read::Section)],
    ) -> Result<Vec<String>, SettingsError> {
        let mut names = Vec::new();
        for (n, acct) in self.accounts {
            let sets = |(id, section): &(FileId, kyubi_settings::read::Section)| {
                matches!(id, FileId::Account(a) if a == acct)
                    && section.table == kyubi_settings::read::Table::Top
            };
            if !occurrences.iter().any(sets) {
                continue;
            }
            let settings = self.settings;
            let stack = self.stacks.entry(*n).or_insert_with(|| {
                let place = Place::Account;
                settings
                    .stack(&Context::Account {
                        account: acct,
                        place,
                    })
                    .ok()
            });
            let Some(stack) = stack else {
                continue;
            };
            let wins = |l: &LayerReport| {
                l.role == LayerRole::Winner && matches!(&l.origin, Origin::Account(a) if a == acct)
            };
            if stack.inspect(key)?.layers.iter().any(wins) {
                names.push(account_name(*n));
            }
        }
        Ok(names)
    }
}

/// What the store says of one setting in the editor's context, and which of
/// the editor's scopes holds it and takes a change.
struct Found {
    inspection: Inspection,
    /// Whether the theme gives the default.
    themed: bool,
    /// The name of each of the inspection's layers.
    names: Vec<String>,
    /// The place among the layers of the one that holds `here`.
    own: Option<usize>,
    /// The value a reset removes.
    here: Option<Value>,
    set_in: Option<usize>,
    reset_in: Option<usize>,
    applies_to: Option<String>,
    refusal: Option<&'static str>,
    also_set_in: Vec<String>,
    /// The accounts whose own value stands in for `here`.
    overriding: Vec<String>,
}

impl Found {
    fn in_files(
        settings: &Settings,
        stack: &ContextStack<'_>,
        meta: &'static SettingMeta,
        subject: &Subject,
        edited: usize,
        theirs: &mut Theirs<'_>,
    ) -> Result<Self, SettingsError> {
        let targets = subject.targets();
        let inspection = stack.inspect(meta.key)?;
        let occurrences = settings.occurrences(meta.key);
        // The plain values of a scope's file, or the file's block for this
        // system where that sets the setting (D530).
        let place = |target: &Target| {
            let file = target_file(target);
            let section = settings.own_section(&file, meta.key);
            (file, section)
        };
        let holds = |target: &Target| occurrences.contains(&place(target));
        let permitted: Vec<bool> = targets
            .iter()
            .map(|t| refused(meta, target_scope(t)).is_none())
            .collect();
        let set_in = nearest_scope(&permitted, edited);
        // The edited file where it sets the key, even one that may not, so
        // that a stray value can be cleared; else the file a change goes to
        // (D150).
        let reset_in = [Some(edited), set_in]
            .into_iter()
            .flatten()
            .find(|i| targets.get(*i).is_some_and(holds));
        let shown_section = reset_in.and_then(|i| targets.get(i)).map(place);
        let own = reset_in
            .and_then(|i| targets.get(i))
            .and_then(target_origin)
            .zip(shown_section.as_ref())
            .and_then(|(origin, (_, section))| {
                let conditions = section.condition.as_deref().unwrap_or_default();
                inspection
                    .layers
                    .iter()
                    .position(|l| l.origin == origin && l.conditions == conditions && !l.unread)
            });
        let mut also_set_in: Vec<String> = occurrences
            .iter()
            .filter(|place| shown_section.as_ref() != Some(*place))
            .map(|(id, section)| section_name(id, section, subject))
            .collect();
        // Several accounts of other profiles go by one name, said last.
        let outside = |name: &String| {
            name.strip_suffix(ELSEWHERE)
                .is_some_and(|b| b.is_empty() || b.ends_with("] in "))
        };
        let mut elsewhere: Vec<String> = also_set_in.extract_if(.., |n| outside(n)).collect();
        elsewhere.sort_unstable();
        elsewhere.dedup();
        also_set_in.append(&mut elsewhere);
        let overriding = match own {
            Some(_) => theirs.overriding(meta.key, &occurrences)?,
            None => Vec::new(),
        };
        also_set_in.retain(|name| {
            !overriding
                .iter()
                .any(|o| name == o || name.ends_with(&format!(" in {o}")))
        });
        Ok(Self {
            names: inspection.layers.iter().map(layer_name).collect(),
            own,
            here: own
                .and_then(|i| inspection.layers.get(i))
                .and_then(|l| l.value.clone()),
            set_in,
            reset_in,
            applies_to: set_in
                .filter(|i| *i != edited)
                .and_then(|i| targets.get(i))
                .map(whom),
            refusal: match set_in {
                Some(_) => None,
                None => targets
                    .get(edited)
                    .and_then(|t| refused(meta, target_scope(t))),
            },
            also_set_in,
            overriding,
            themed: stack.is_themed(meta.key),
            inspection,
        })
    }

    /// In a room, or in a `space`, whose only scope is itself: what else
    /// sets the setting is what the report's layers name.
    fn in_room(setting: &RoomSetting, space: bool) -> Self {
        let inspection = setting.inspection.clone();
        let itself = if space { "this-space" } else { "this-room" };
        let named = |(i, layer): (usize, &LayerReport)| match &layer.origin {
            Origin::Room(_) => named_layer(layer, itself),
            Origin::Space(_) if setting.layer == Some(i) => named_layer(layer, itself),
            _ => layer_name(layer),
        };
        let names: Vec<String> = inspection.layers.iter().enumerate().map(named).collect();
        let also_set_in = inspection
            .layers
            .iter()
            .zip(&names)
            .enumerate()
            .filter(|(i, (layer, _))| Some(*i) != setting.layer && layer.value.is_some())
            .map(|(_, (_, name))| name.clone())
            .collect();
        let held = setting.own.is_some();
        Self {
            inspection,
            // No theme gives a room or a space a value.
            themed: false,
            names,
            own: setting.layer.filter(|_| held),
            here: setting.own.clone(),
            set_in: Some(0),
            reset_in: held.then_some(0),
            applies_to: None,
            refusal: None,
            also_set_in,
            overriding: Vec::new(),
        }
    }
}

fn row(
    settings: &Settings,
    meta: &'static SettingMeta,
    number: u64,
    found: Found,
    notes: &ModuleNotes,
) -> RowView {
    let inspection = &found.inspection;
    let layers = || inspection.layers.iter().zip(&found.names);
    let winner = layers()
        .find(|(l, _)| l.role == LayerRole::Winner)
        .map(|(_, name)| name.clone());
    let mut overridden_by = found.own.map_or_else(Vec::new, |own| {
        layers()
            .skip(own + 1)
            .filter(|(l, _)| l.role == LayerRole::Winner)
            .map(|(_, name)| name.clone())
            .collect()
    });
    overridden_by.extend(found.overriding);
    let limited_by = layers()
        .filter(|(l, _)| l.role.name() == "limited")
        .map(|(_, name)| name.clone())
        .collect();
    let group = group_of(settings, meta.key);
    let experimental = group.is_some_and(|g| notes.is_experimental(g));
    let (section, section_title) = section_of(group, experimental);
    RowView {
        number,
        key: meta.key,
        title: meta.title,
        section,
        section_title,
        facts: if meta.key == OPEN_WITH {
            Rc::new(Facts {
                shape: open_with(&notes.browsers),
                ..Facts::new(meta, group)
            })
        } else {
            Facts::now(meta, group)
        },
        value: shown(&inspection.value),
        default: shown(&inspection.default),
        managed_by: inspection
            .locked
            .then(|| winner.clone().unwrap_or_else(|| "policy".to_owned())),
        origin: winner.unwrap_or_else(|| {
            let own = if found.themed { THEME } else { "default" };
            own.to_owned()
        }),
        set_in: found.set_in,
        reset_in: found.reset_in,
        here: found.here.as_ref().map(shown),
        current: found.here.unwrap_or_else(|| inspection.value.clone()),
        applies_to: found.applies_to,
        refusal: found.refusal,
        overridden_by,
        limited_by,
        also_set_in: found.also_set_in,
        module: group.and_then(|g| g.feature.map(|_| g.title)),
        module_id: group.and_then(|g| g.feature),
        inactive_here: group
            .and_then(|g| g.feature)
            .is_some_and(|id| notes.inactive.contains(&id)),
        experimental,
        off_at_launch: OFF_AT_LAUNCH.contains(&meta.key),
        next_start: notes.next_start.contains(&meta.key),
        next_launch: AT_LAUNCH.contains(&meta.key),
        said: notes
            .said
            .iter()
            .find(|(key, _)| *key == meta.key)
            .map(|(_, says)| *says),
    }
}

/// The values of `general.links.open_with`, the `browsers` found among them.
fn open_with(browsers: &[(String, String)]) -> Shape {
    use kyubi_settings::groups::OpenLinksWith;

    let choice = |value: &str, label: &str, description: &str| Choice {
        value: value.to_owned(),
        label: label.to_owned(),
        description: description.to_owned(),
    };
    let mut choices = vec![
        choice(
            OpenLinksWith::ASK,
            "Ask for each link",
            "A panel at the link offers the browsers.",
        ),
        choice(
            OpenLinksWith::LAST,
            "The browser used last",
            "The one a link was opened in last.",
        ),
        choice(
            OpenLinksWith::SYSTEM,
            "The system\u{2019}s browser",
            "The one other programs open links in.",
        ),
    ];
    choices.extend(browsers.iter().map(|(id, name)| choice(id, name, "")));
    Shape::Choice(choices)
}

/// What the editor last said: a write's outcome or why an action was
/// refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// Whether it reports a failure.
    pub error: bool,
    /// The text: the step that failed, never a value or an identifier.
    pub text: String,
    /// The setting it is about, whose row shows it when it is a failure.
    pub key: Option<&'static str>,
}

/// What the keys act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// The settings.
    #[default]
    Rows,
    /// The selected setting's value field.
    Field,
    /// The list of the selected setting's values, with the place of the one
    /// selected among those that fit what is typed.
    Choices(usize),
}

/// A settings editor panel's own state, beside its context.
pub struct EditorState {
    /// The key last selected. A search may leave it out, so read the
    /// selected row from [`EditorView::place`].
    pub selected: Option<&'static str>,
    /// The scope tab shown. Its account may have left the window since it
    /// was chosen: [`Tab::place`] says.
    pub tab: Tab,
    /// What the keys act on.
    pub mode: Mode,
    /// What the editor last said.
    pub message: Option<Message>,
    /// The value field, and the one that finds a value in a long list.
    pub input: Entity<InputState>,
    /// What is typed to find a value in the open list.
    sought: String,
    /// Whether the open list is long enough to have that field.
    finding: bool,
    /// The search field.
    pub search: Entity<InputState>,
    /// The drawn list: one item for each heading and each row.
    list: ListState,
    /// What `list` was last given, each item by its name and by a digest of
    /// what sets its height.
    items: RefCell<Vec<(&'static str, u64)>>,
    /// How the next frame scrolls to the selected row.
    reveal: Cell<Reveal>,
    /// Whether the selected row is brought into view once more when the
    /// frame being drawn is laid out.
    measure: Cell<bool>,
    /// The scroll of the list of sections.
    sections: ScrollHandle,
    /// What is folded in it, the same for every editor of the window.
    folds: Folds,
    /// Whether the user scrolled the list since it last went to the
    /// selected row: the list of sections then marks the one in view
    /// (D661).
    scrolled: Rc<Cell<bool>>,
    /// The section last drawn as marked.
    marked: Cell<Option<&'static str>>,
    /// The change that waits for the account, by the value field it was
    /// typed in ([`Self::opened`]). Another one is refused until the row
    /// shows what the first did.
    saving: Option<u64>,
    /// Set while a link's opening of a setting may still catch a key or a
    /// click meant for something else (D710), with the time `made` counts.
    guard: Option<LinkGuard>,
    /// What the guard's times count from.
    made: Instant,
    /// How many times the value field was opened.
    opened: u64,
    /// Whether it asks before a room loses its own settings
    /// (`room::ResetSettings`).
    pub resetting: bool,
    _typing: [Subscription; 2],
}

/// How a frame scrolls the list to the selected row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Reveal {
    /// Not at all: the list stays where it was scrolled to.
    #[default]
    Not,
    /// As little as brings the row into view.
    Row,
    /// The row's section heading to the top, after a jump to the section.
    Section,
}

/// How far beyond its edges the list draws rows, so that a step finds the
/// next row measured.
const OVERDRAW: f32 = 400.;

impl EditorState {
    /// A fresh editor that shows `tab`: `input` is its value field and
    /// `search` its search field, whose edits `searching` reports to
    /// [`EditorState::searched`], as it does those of `input` to
    /// [`EditorState::seek`].
    pub fn new(
        tab: Tab,
        made: Instant,
        input: Entity<InputState>,
        search: Entity<InputState>,
        typing: [Subscription; 2],
        folds: Folds,
    ) -> Self {
        let list = ListState::new(0, ListAlignment::Top, px(OVERDRAW));
        let scrolled = Rc::new(Cell::new(false));
        let wheel = Rc::clone(&scrolled);
        list.set_scroll_handler(move |_, _, _| wheel.set(true));
        Self {
            selected: None,
            tab,
            mode: Mode::Rows,
            message: None,
            input,
            sought: String::new(),
            finding: false,
            search,
            list,
            items: RefCell::default(),
            reveal: Cell::default(),
            guard: None,
            made,
            measure: Cell::default(),
            sections: ScrollHandle::new(),
            folds,
            scrolled,
            marked: Cell::default(),
            saving: None,
            opened: 0,
            resetting: false,
            _typing: typing,
        }
    }

    /// What tells this editor from another that later has its panel's
    /// number.
    pub fn id(&self) -> EntityId {
        self.input.entity_id()
    }

    /// A change goes to the account: false while another one is still out.
    /// A value field stays open until it is made, so that a refusal does not
    /// lose what was typed.
    pub fn save(&mut self) -> bool {
        if self.saving.is_some() {
            return false;
        }
        self.saving = Some(self.opened);
        if !self.editing() {
            self.mode = Mode::Rows;
        }
        true
    }

    /// The account answered a change: it was made, and the editor says
    /// `saved`, or it was not, for the reason given.
    pub fn answered(&mut self, saved: Message, answer: Result<(), String>) {
        let from = self.saving.take();
        match answer {
            Ok(()) => {
                if self.editing() && from == Some(self.opened) {
                    self.mode = Mode::Rows;
                }
                self.message = Some(saved);
            }
            Err(why) => self.fail(saved.key, why),
        }
    }

    /// The names of the areas that are folded in the list of sections, in
    /// its order.
    pub fn folded(&self) -> Vec<&'static str> {
        let folds = self.folds.borrow();
        let areas = areas::AREAS.iter().enumerate();
        areas
            .filter(|(at, _)| folds.contains(at))
            .map(|(_, area)| area.name)
            .collect()
    }

    /// The section the list of sections last marked.
    #[cfg(test)]
    pub(crate) fn marked(&self) -> Option<&'static str> {
        self.marked.get()
    }

    /// Measures the rows again: every height changed with the interface zoom
    /// (D170).
    pub fn remeasure(&self) {
        self.list.remeasure();
    }

    /// Whether the value field is open.
    pub fn editing(&self) -> bool {
        self.mode == Mode::Field
    }

    /// Whether the list of a setting's values is open.
    pub fn choosing(&self) -> bool {
        matches!(self.mode, Mode::Choices(_))
    }

    /// The text searched for.
    pub fn query(&self, cx: &App) -> String {
        self.search.read(cx).value().to_string()
    }

    /// The field that has the keys, when the rows do not.
    pub fn field_handle(&self, cx: &App) -> Option<FocusHandle> {
        let typed_in = self.editing() || self.finding();
        typed_in.then(|| self.input.read(cx).focus_handle(cx))
    }

    /// Whether a list of values is open with a field that finds one.
    pub fn finding(&self) -> bool {
        self.choosing() && self.finding
    }

    /// What is typed to find a value in the open list.
    pub fn sought(&self) -> &str {
        if self.finding() { &self.sought } else { "" }
    }

    /// After an edit of the value field: a list of values shows those that
    /// fit `text`, with the best one selected.
    pub fn seek(&mut self, text: &str) {
        if self.finding() && self.sought != text {
            text.clone_into(&mut self.sought);
            self.mode = Mode::Choices(0);
        }
    }

    /// After an edit of the search field: what was open on a row is closed,
    /// since the row may be gone, and the selected row is shown.
    pub fn searched(&mut self) {
        self.mode = Mode::Rows;
        self.reveal.set(Reveal::Row);
    }

    /// Shows `tab`, and closes what was open on a row of the one before, so
    /// that a value typed for one scope is never written to another.
    pub fn show(&mut self, tab: Tab) {
        self.tab = tab;
        self.mode = Mode::Rows;
        self.message = None;
    }

    /// The time `cx` has, as the guard counts it.
    fn clock(&self, cx: &App) -> u64 {
        let now = cx.background_executor().now();
        u64::try_from(now.saturating_duration_since(self.made).as_millis()).unwrap_or(u64::MAX)
    }

    /// Whether `input` acts, by the core's rule for a setting that a link
    /// opened (KL-9 to KL-12).
    pub fn admits(&mut self, input: LinkInput, cx: &App) -> bool {
        let answer = guarded(self.guard, input, self.clock(cx));
        self.guard = answer.guard;
        answer.acts
    }

    /// Says why a key or a press that would have changed the setting did
    /// nothing.
    pub fn say_held_back(&mut self) {
        self.message = Some(Message {
            error: false,
            text: FROM_A_LINK.to_owned(),
            key: self.selected,
        });
    }

    /// The section the list of sections marks: the one in view after a scroll
    /// (D661), and else that of the row at `place`.
    fn section_marked(&self, sections: &[Section], place: Option<usize>) -> Option<usize> {
        let marked = self.marked.get().filter(|_| self.scrolled.get());
        marked
            .and_then(|name| sections.iter().position(|s| s.name == name))
            .or_else(|| place.and_then(|p| sections.iter().rposition(|s| s.first <= p)))
    }

    /// Folds the area `section` is in, or unfolds it. Without one the editor
    /// says `why`.
    fn fold_area(
        &mut self,
        section: Option<&Section>,
        why: &str,
        query: &str,
        cx: &App,
    ) -> Outcome {
        let Some(section) = section else {
            self.fail(None, why);
            return self.keys_stay(cx);
        };
        let searching = searches(query);
        let now = fold_toggled(&self.folds.borrow(), section.area, searching);
        self.fold(now, searching, cx)
    }

    /// Takes `folds` for what is folded in the list of sections, and says why
    /// nothing changed where a search shows every section it finds.
    fn fold(&mut self, folds: Vec<usize>, searching: bool, cx: &App) -> Outcome {
        *self.folds.borrow_mut() = folds;
        if searching {
            self.fail(None, "Nothing folds while you search");
        }
        self.keys_stay(cx)
    }

    /// Nothing was written, and the keys stay where they are.
    fn keys_stay(&self, cx: &App) -> Outcome {
        Outcome {
            in_field: self.field_handle(cx).is_some(),
            ..Outcome::default()
        }
    }

    /// Selects `key`'s row and closes what was open on another, so that the
    /// text typed for one setting is never applied to another.
    fn select(&mut self, key: Option<&'static str>) {
        self.selected = key;
        self.mode = Mode::Rows;
        self.message = None;
        self.reveal.set(Reveal::Row);
    }

    /// Says why something was not done, on `key`'s row if it is about one.
    pub fn fail(&mut self, key: Option<&'static str>, text: impl Into<String>) {
        self.message = Some(Message {
            error: true,
            text: text.into(),
            key,
        });
    }
}

/// Said where a key or a click might have been meant for something else than
/// the setting that a link opened.
const FROM_A_LINK: &str = "A link opened this setting. Press again to change it";

/// Said about a second change to a room's settings while the first is out.
pub const STILL_SAVING: &str = "The last change is still being saved";

/// The note on a setting read when an account's client is built.
pub const NEXT_START: &str = "Takes effect at the account's next start";

/// The note on a setting read once, when kyubi starts.
pub const NEXT_LAUNCH: &str = "Takes effect when Kyubi is restarted";

/// The note on a setting that acts at once when it is turned on, and is
/// read when kyubi starts otherwise.
pub const OFF_AT_NEXT_LAUNCH: &str = "Turning it off takes effect when Kyubi is restarted";

/// The settings marked with [`NEXT_LAUNCH`]: the account manager is given
/// them when kyubi starts, so accounts already connected stay as they are
/// until then.
const AT_LAUNCH: &[&str] = &[
    "network.connections.ipv4_only",
    "network.connections.key_exchange",
    "security.encryption.send_to",
    "security.encryption.receive_from",
    "security.encryption.backup_download",
];

/// The settings marked with [`OFF_AT_NEXT_LAUNCH`]: turning Tor's
/// requirement on disconnects every account it refuses
/// (`workspace/require_tor.rs`).
const OFF_AT_LAUNCH: &[&str] = &["network.tor.required"];

/// One settings editor action, as the workspace hands it over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorAction {
    /// Move the row selection, or an open list's.
    Step(Step),
    /// Select the row of a key.
    Select(String),
    /// Select the row of a key for a link that names it (D710), and end a
    /// search that hides it.
    Show(String),
    /// Move to another section's first row.
    Section(Step),
    /// Select the first row of this section.
    SelectSection(String),
    /// Fold the marked section's area in the list of sections, or unfold it.
    FoldArea,
    /// Fold every area there, or unfold them all.
    FoldAreas,
    /// Fold the area of this name there, or unfold it.
    ToggleArea(String),
    /// Change the selected row with its widget.
    Edit,
    /// Write the value field's text or the selected choice.
    Apply,
    /// Close the value field or the list of values.
    Cancel,
    /// Remove the selected setting from the file that sets it here.
    Reset,
    /// Give a key a value, by its text.
    Set {
        /// The key.
        key: String,
        /// The value's text.
        value: String,
    },
    /// Give the search field the keys.
    FocusSearch,
    /// Give the rows the keys.
    LeaveSearch,
    /// Empty the search field and give the rows the keys.
    ClearSearch,
}

impl EditorAction {
    /// What the action is to the guard of a setting that a link opened, or
    /// nothing for the link itself.
    fn input(&self) -> Option<LinkInput> {
        match self {
            Self::Show(_) => None,
            Self::Step(_)
            | Self::Section(_)
            | Self::FoldArea
            | Self::FoldAreas
            | Self::Cancel
            | Self::FocusSearch
            | Self::LeaveSearch
            | Self::ClearSearch => Some(LinkInput::Choose),
            // A press names what it is on: a setting, a section, or a
            // setting's control and value.
            Self::Select(_) | Self::SelectSection(_) | Self::ToggleArea(_) | Self::Set { .. } => {
                Some(LinkInput::Click)
            }
            Self::Edit | Self::Apply | Self::Reset => Some(LinkInput::Key),
        }
    }
}

/// A change to a room's or a space's own settings, for its account to make
/// ([`EditorState::answered`]).
#[derive(Debug, Clone, PartialEq)]
pub struct RoomWrite {
    /// The change.
    pub change: RoomChange,
    /// What the editor says once it is made.
    pub saved: Message,
}

/// What [`act`] did.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Outcome {
    /// Whether a file was written.
    pub wrote: bool,
    /// The change the account is to make, in a room's or a space's editor.
    pub ask: Option<RoomWrite>,
    /// Whether a field took the keys: they go to the rows otherwise.
    pub in_field: bool,
}

/// What a value of `shape` is typed as, for a text that does not fit.
pub(crate) fn expected(shape: &Shape) -> String {
    match shape {
        Shape::Toggle => "Expected true or false".to_owned(),
        Shape::Choice(choices) => {
            let values: Vec<&str> = choices.iter().map(|c| c.value.as_str()).collect();
            format!("Expected one of {}", values.join(", "))
        }
        Shape::Number { min, max, auto } => {
            let number = match (min, max) {
                (Some(min), Some(max)) => format!("a whole number from {min} to {max}"),
                (Some(min), None) => format!("a whole number of {min} or more"),
                _ => "a whole number".to_owned(),
            };
            let or = if *auto { ", or auto" } else { "" };
            format!("Expected {number}{or}")
        }
        Shape::Text => "The text does not fit this setting".to_owned(),
        Shape::Set(choices) => {
            let values: Vec<&str> = choices.iter().map(|c| c.value.as_str()).collect();
            format!(
                "Expected any of {}, with commas between them",
                values.join(", ")
            )
        }
        Shape::Words => "Expected words with commas between them".to_owned(),
        Shape::Table(choices) => {
            let values: Vec<&str> = choices.iter().map(|c| c.value.as_str()).collect();
            format!(
                "Expected `name = value` with commas between them, where a value is one of {}",
                values.join(", ")
            )
        }
        Shape::Json => "Expected JSON that fits this setting".to_owned(),
    }
}

/// Carries out `action` on one editor. Selection and scope moves are the
/// core's (NV-1 to NV-5), and so is the scope a change goes to (SE-7); a
/// write is the store's write procedure, and its refusal is shown as the
/// `WriteError`'s own text, which names the step and never the value.
pub fn act(
    state: &mut EditorState,
    subject: &Subject,
    action: EditorAction,
    window: &mut Window,
    cx: &mut App,
) -> Outcome {
    if !action.input().is_none_or(|input| state.admits(input, cx)) {
        // The second click of a double click on a row says nothing.
        if !matches!(
            action,
            EditorAction::Select(_) | EditorAction::SelectSection(_) | EditorAction::ToggleArea(_)
        ) {
            state.say_held_back();
        }
        return Outcome::default();
    }
    let query = state.query(cx);
    let Some(settings) = cx.try_global::<SettingsGlobal>().map(|g| &g.0) else {
        state.fail(None, "No settings store in this window");
        return Outcome::default();
    };
    // The order alone matters here, and it does not depend on which
    // modules are inactive.
    let notes = ModuleNotes::installed(cx, &|_| false);
    let targets = subject.targets();
    let target = state.tab.target(subject);
    let view = match view(settings, subject, target, &query, &notes) {
        Ok(view) => view,
        Err(e) => {
            state.fail(None, e.to_string());
            return Outcome::default();
        }
    };
    let place = view.place(state.selected);
    let row = place.and_then(|i| view.rows.get(i));
    let key_at = |i: Option<usize>| i.and_then(|i| view.rows.get(i)).map(|r| r.key);
    let in_field = Outcome {
        in_field: true,
        ..Outcome::default()
    };
    match action {
        EditorAction::Step(step) => match (state.mode, row.map(|r| &r.facts.shape)) {
            (Mode::Choices(at), Some(Shape::Choice(choices))) => {
                let count = fitting(choices, state.sought()).len();
                state.mode = Mode::Choices(move_in(Some(at), count, step).unwrap_or(0));
                if state.finding() {
                    return in_field;
                }
            }
            _ => state.select(key_at(move_in(place, view.rows.len(), step))),
        },
        EditorAction::Select(key) => match view.order.iter().find(|k| **k == key) {
            Some(key) => state.select(Some(key)),
            None => state.fail(None, "No setting has this key"),
        },
        EditorAction::Show(key) => match view.order.iter().find(|k| **k == key) {
            Some(key) => {
                if view.rows.iter().all(|row| row.key != *key) {
                    state
                        .search
                        .update(cx, |search, cx| search.set_value("", window, cx));
                }
                state.select(Some(key));
                state.guard = Some(LinkGuard::opened(state.clock(cx)));
            }
            None => state.fail(None, "No setting has this key"),
        },
        EditorAction::Section(step) => {
            let sections = view.sections();
            let now = state.section_marked(&sections, place);
            let to = move_in(now, sections.len(), step).and_then(|i| sections.get(i));
            state.select(key_at(to.map(|s| s.first)));
            state.reveal.set(Reveal::Section);
        }
        EditorAction::FoldArea => {
            let sections = view.sections();
            let here = state.section_marked(&sections, place);
            let area = here.and_then(|s| sections.get(s)).filter(|s| !s.alone);
            return state.fold_area(area, "Nothing folds here", &query, cx);
        }
        EditorAction::ToggleArea(name) => {
            let sections = view.sections();
            let named = |s: &&Section| s.area().is_some_and(|area| area.name == name);
            let area = sections.iter().find(named);
            return state.fold_area(area, "No area listed has this name", &query, cx);
        }
        EditorAction::FoldAreas => {
            let searching = searches(&query);
            let now = all_toggled(&listed(&view.sections()), &state.folds.borrow(), searching);
            return state.fold(now, searching, cx);
        }
        EditorAction::SelectSection(name) => {
            match view.sections().iter().find(|s| s.name == name) {
                Some(section) => {
                    state.select(key_at(Some(section.first)));
                    state.reveal.set(Reveal::Section);
                }
                None => state.fail(None, "No section listed has this name"),
            }
        }
        EditorAction::Edit => {
            let Some(row) = row else {
                return Outcome::default();
            };
            state.select(Some(row.key));
            if let Some(why) = row.locked() {
                state.fail(Some(row.key), why);
                return Outcome::default();
            }
            match &row.facts.shape {
                Shape::Toggle => {
                    let on = row.current.as_bool().unwrap_or(false);
                    return set(state, cx, row, &targets, Value::Bool(!on));
                }
                Shape::Choice(choices) => {
                    let now = choices
                        .iter()
                        .position(|c| Some(c.value.as_str()) == row.current.as_str());
                    state.mode = Mode::Choices(now.unwrap_or(0));
                    state.finding = choices.len() > SHORT;
                    state.sought.clear();
                    if state.finding {
                        state.input.update(cx, |input, cx| {
                            input.set_placeholder("Type to find one", window, cx);
                            input.set_value("", window, cx);
                            input.focus(window, cx);
                        });
                        return in_field;
                    }
                }
                shape => {
                    let table = matches!(shape, Shape::Table(_));
                    let text = if table {
                        shape.edit_text(&Value::Object(row.own_entries()))
                    } else {
                        shape.edit_text(&row.current)
                    };
                    state.mode = Mode::Field;
                    state.opened += 1;
                    state.input.update(cx, |input, cx| {
                        input.set_placeholder("", window, cx);
                        input.set_value(text, window, cx);
                        // A table is added to, not typed anew.
                        if !table {
                            input.select_all(window, cx);
                        }
                        input.focus(window, cx);
                    });
                    return in_field;
                }
            }
        }
        EditorAction::Apply => {
            let Some(row) = row else {
                return Outcome::default();
            };
            let text = match (state.mode, &row.facts.shape) {
                (Mode::Field, _) => state.input.read(cx).value().to_string(),
                (Mode::Choices(at), Shape::Choice(_)) => match row.choice(state.sought(), at) {
                    Some(value) => value,
                    // Nothing fits what is typed, so the list stays open.
                    None => return in_field,
                },
                _ => return Outcome::default(),
            };
            let outcome = set_text(state, cx, row, &targets, &text);
            // A field whose text was refused stays open, to be corrected.
            return Outcome {
                in_field: state.editing(),
                ..outcome
            };
        }
        EditorAction::Set { key, value } => {
            // The search does not matter here: every setting has a row
            // without it.
            let all = self::view(settings, subject, target, "", &notes);
            let Some(row) = all.iter().flat_map(|v| &v.rows).find(|r| r.key == key) else {
                state.fail(None, "No setting has this key");
                return Outcome::default();
            };
            state.select(Some(row.key));
            if let Some(why) = row.locked() {
                state.fail(Some(row.key), why);
                return Outcome::default();
            }
            return set_text(state, cx, row, &targets, &value);
        }
        EditorAction::Cancel => {
            state.mode = Mode::Rows;
            state.message = None;
        }
        EditorAction::Reset => {
            let Some(row) = row else {
                return Outcome::default();
            };
            state.select(Some(row.key));
            let Some(target) = row.reset_in.and_then(|i| targets.get(i)) else {
                let in_file = match subject {
                    Subject::Room(report) => report
                        .settings
                        .get(row.key)
                        .is_some_and(RoomSetting::in_file),
                    _ => false,
                };
                let title = &row.title;
                state.message = Some(Message {
                    error: false,
                    text: if in_file {
                        format!("{title} is set in the account's settings file, not here")
                    } else {
                        format!("{title} is not set here")
                    },
                    key: Some(row.key),
                });
                return Outcome::default();
            };
            return write(state, cx, row, target, EditOp::Remove);
        }
        EditorAction::FocusSearch => {
            state.mode = Mode::Rows;
            state.search.update(cx, |search, cx| {
                search.select_all(window, cx);
                search.focus(window, cx);
            });
            return in_field;
        }
        EditorAction::LeaveSearch => state.reveal.set(Reveal::Row),
        EditorAction::ClearSearch => {
            state
                .search
                .update(cx, |search, cx| search.set_value("", window, cx));
            state.searched();
            state.message = None;
        }
    }
    Outcome::default()
}

/// Gives `row`'s setting the value that `text` writes.
fn set_text(
    state: &mut EditorState,
    cx: &mut App,
    row: &RowView,
    targets: &[Target],
    text: &str,
) -> Outcome {
    let shape = &row.facts.shape;
    let value = cx
        .try_global::<SettingsGlobal>()
        .and_then(|g| g.0.registry().get(row.key))
        .and_then(|meta| meta.value_from_text(&shape.typed(text)).ok());
    if let Some(value) = value {
        set(state, cx, row, targets, value)
    } else {
        state.fail(Some(row.key), expected(shape));
        Outcome::default()
    }
}

/// Writes `value` to the scope file a change of `row` goes to (SE-7).
fn set(
    state: &mut EditorState,
    cx: &mut App,
    row: &RowView,
    targets: &[Target],
    value: Value,
) -> Outcome {
    match row.set_in.and_then(|i| targets.get(i)) {
        Some(target) => write(state, cx, row, target, EditOp::Set(value)),
        None => Outcome::default(),
    }
}

/// Writes one edit through the store and records the outcome.
fn write(
    state: &mut EditorState,
    cx: &mut App,
    row: &RowView,
    target: &Target,
    op: EditOp,
) -> Outcome {
    let did = match op {
        EditOp::Remove => "Reset",
        EditOp::Set(_) => "Saved",
    };
    let saved = Message {
        error: false,
        text: format!("{did} {} for {}", row.title, whom(target)),
        key: Some(row.key),
    };
    if matches!(target, Target::Room { .. } | Target::Space { .. }) {
        if !state.save() {
            state.fail(Some(row.key), STILL_SAVING);
            return Outcome::default();
        }
        let value = match op {
            EditOp::Set(value) => Some(value),
            EditOp::Remove => None,
        };
        return Outcome {
            ask: Some(RoomWrite {
                change: RoomChange {
                    key: row.key.to_owned(),
                    value,
                },
                saved,
            }),
            ..Outcome::default()
        };
    }
    let edit = SettingsEdit {
        target: target.clone(),
        condition: None,
        key: row.key.to_owned(),
        op,
    };
    match cx.update_global::<SettingsGlobal, _>(|g, _| g.0.write(&edit)) {
        Ok(()) => {
            state.mode = Mode::Rows;
            state.message = Some(saved);
            Outcome {
                wrote: true,
                ..Outcome::default()
            }
        }
        Err(e) => {
            state.fail(Some(row.key), e.to_string());
            Outcome::default()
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
        .expect("the store loads")
        .with_memory_accounts();
        settings.set_account(
            ACCT,
            AccountInfo {
                profile: "default".to_owned(),
                network: NetworkPolicy::Direct,
            },
        );
        settings
    }

    /// The profile's only account, first on the rail.
    fn accounts() -> Accounts {
        Rc::from([(1, ACCT.to_owned())])
    }

    fn account() -> Subject {
        Subject::Account {
            acct: ACCT.to_owned(),
            profile: "default".to_owned(),
            accounts: accounts(),
        }
    }

    fn row<'a>(view: &'a EditorView, key: &str) -> &'a RowView {
        view.rows.iter().find(|r| r.key == key).expect("a row")
    }

    fn window() -> Subject {
        Subject::Window {
            profile: "default".to_owned(),
            accounts: accounts(),
        }
    }

    /// The names of accounts, as [`Names`] has them.
    fn names(of: &[(&str, &str, &str)]) -> Vec<(String, Text)> {
        let named = |(name, drawn, label): &(&str, &str, &str)| {
            let text = Text {
                drawn: (*drawn).to_owned(),
                label: (*label).to_owned(),
            };
            ((*name).to_owned(), text)
        };
        of.iter().map(named).collect()
    }

    /// What a row says to a screen reader, where no account is named.
    fn said(row: &RowView) -> Vec<String> {
        row.notes(Reader::Tree, &[])
    }

    /// The editor's contents without modules' notes.
    fn shown_in(settings: &Settings, subject: &Subject, target: usize, query: &str) -> EditorView {
        view(settings, subject, target, query, &ModuleNotes::default()).expect("the view")
    }

    fn keys(view: &EditorView) -> Vec<&'static str> {
        view.rows.iter().map(|r| r.key).collect()
    }

    /// A row whose value stands in for one that could not be read says so,
    /// and does not offer it as the file's own (D147).
    #[test]
    fn rows_say_what_could_not_be_read() {
        let dir = config(
            "unread",
            &[
                ("settings.jsonc", "{"),
                (
                    "profiles/default/settings.jsonc",
                    "{ \"privacy.screen_capture.exclude\": \"yes\" }",
                ),
            ],
        );
        let settings = load(&dir);
        let subject = account();
        // The profile's file is the edited scope.
        let view = shown_in(&settings, &subject, 1, "");
        let tor = row(&view, "network.tor.required");
        assert_eq!(tor.value, "true");
        assert_eq!(tor.origin, "unread:application");
        assert_eq!(
            said(tor).first().map(String::as_str),
            Some("The settings for all profiles could not be read, so the safest value is used")
        );
        // The value that stands in is not the file's: nothing to reset.
        let capture = row(&view, "privacy.screen_capture.exclude");
        assert_eq!(capture.value, "true");
        assert_eq!(capture.origin, "unread:profile:default");
        assert_eq!((capture.reset_in, capture.here.as_deref()), (None, None));
        assert_eq!(
            layer_label("unread:[dm] in account", Reader::Tree, &[]),
            "[dm] for this account (could not be read)"
        );
        assert_eq!(row(&view, "writing.composer.send_key").origin, "default");
    }

    /// A value in the file's block for this system is the file's own: the row
    /// shows it, names the block and offers to reset it. One in another
    /// system's block changes nothing here (D530).
    #[test]
    fn rows_show_the_block_for_this_system() {
        use kyubi_core::keys::System;
        let text = "{ \"writing.composer.send_key\": \"enter\", \
            \"[os=linux]\": { \"writing.composer.send_key\": \"ctrl-enter\" }, \
            \"[os=macos]\": { \"messages.timeline.show_membership_events\": false } }";
        let dir = config("systems", &[("profiles/default/settings.jsonc", text)]);
        let mut settings = load(&dir);
        let subject = window();
        let shown = |settings: &Settings| {
            let view = shown_in(settings, &subject, 1, "");
            let send = row(&view, "writing.composer.send_key");
            let events = row(&view, "messages.timeline.show_membership_events");
            [send, events].map(|r| (r.value.clone(), r.origin.clone(), r.reset_in))
        };
        settings.set_system(System::Linux);
        let [send, events] = shown(&settings);
        assert_eq!(send.0, "\"ctrl-enter\"");
        assert_eq!(send.1, "[os=linux] in profile:default");
        assert_eq!(send.2, Some(1), "it can be reset here");
        assert_eq!((events.1.as_str(), events.2), ("default", None));
        settings.set_system(System::MacOs);
        let [send, events] = shown(&settings);
        assert_eq!(send.0, "\"enter\"");
        assert_eq!(send.1, "profile:default");
        assert_eq!(events.1, "[os=macos] in profile:default");
    }

    /// The rows follow the registry; each shows its value, its origin, the
    /// indicators and where a change goes.
    #[test]
    fn rows_show_values_origins_and_indicators() {
        let dir = config(
            "rows",
            &[
                (
                    "settings.jsonc",
                    "{ \"writing.composer.send_key\": \"ctrl-enter\", \"messages.timeline.show_membership_events\": false }",
                ),
                (
                    "policy.jsonc",
                    "{ \"messages.timeline.show_membership_events\": true }",
                ),
                (
                    &format!("accounts/{ACCT}/settings.jsonc"),
                    "{ \"accounts.names.tag\": \"W\" }",
                ),
            ],
        );
        let mut settings = load(&dir);
        settings
            .set_command_line("writing.composer.send_key", serde_json::json!("enter"))
            .expect("a command-line value");
        let subject = account();
        // The application file is the edited scope.
        let view = shown_in(&settings, &subject, 0, "");
        assert_eq!(keys(&view), view.order, "no search lists every setting");
        assert_eq!(view.targets, ["application", "profile:default", "account"]);
        assert_eq!(view.format, FileFormat::Jsonc);
        assert_eq!(view.notice, None);
        let send = row(&view, "writing.composer.send_key");
        assert_eq!(send.value, "\"enter\"");
        assert_eq!(send.origin, "command-line");
        assert_eq!(send.here.as_deref(), Some("\"ctrl-enter\""));
        assert_eq!(send.current, serde_json::json!("ctrl-enter"));
        assert_eq!(send.overridden_by, ["command-line"]);
        assert_eq!(said(send), ["Overridden by the command line"]);
        assert_eq!(send.locked(), None);
        let shown = row(&view, "messages.timeline.show_membership_events");
        assert_eq!(shown.managed_by.as_deref(), Some("policy"));
        assert_eq!(shown.value, "true");
        assert!(shown.locked().is_some(), "policy alone locks a row");
        let tag = row(&view, "accounts.names.tag");
        assert_eq!(tag.value, "\"W\"");
        assert_eq!(tag.origin, "account");
        assert_eq!(tag.here, None);
        assert_eq!(tag.also_set_in, ["account"]);
        // It says so once.
        assert_eq!(said(tag), ["Set for this account"]);
        // The account file is the edited scope: the tag is its own value.
        let view = shown_in(&settings, &subject, 2, "");
        let tag = row(&view, "accounts.names.tag");
        assert_eq!(tag.here.as_deref(), Some("\"W\""));
        assert_eq!(tag.applies_to, None);
        assert_eq!(tag.also_set_in, Vec::<String>::new());
        let _removed = std::fs::remove_dir_all(&dir);
    }

    /// The tabs of the profile and of all profiles name each account that
    /// has a value of its own: one that wins over the tab's own value, and
    /// one that is set where the tab has none. An account of another profile
    /// is not named, and no name holds an `acct-id` (D660).
    #[test]
    fn a_shared_tab_names_the_accounts_that_differ() {
        const SECOND: &str = "acct-00000000-0000-4000-8000-000000000002";
        const OTHER: &str = "acct-00000000-0000-4000-8000-000000000003";
        // Sorts before the others.
        const FIRST: &str = "acct-00000000-0000-4000-8000-000000000000";
        let file = |acct: &str| format!("accounts/{acct}/settings.jsonc");
        let quiet = "{ \"privacy.activity.typing_notices\": false }";
        let dir = config(
            "differ",
            &[
                (
                    "profiles/default/settings.jsonc",
                    "{ \"writing.composer.send_key\": \"enter\" }",
                ),
                (
                    &file(ACCT),
                    "{ \"writing.composer.send_key\": \"ctrl-enter\", \"privacy.activity.typing_notices\": false }",
                ),
                (&file(SECOND), quiet),
                (&file(OTHER), quiet),
                (&file(FIRST), quiet),
            ],
        );
        let mut settings = load(&dir);
        for (acct, profile) in [(SECOND, "default"), (OTHER, "work")] {
            let info = AccountInfo {
                profile: profile.to_owned(),
                network: NetworkPolicy::Direct,
            };
            settings.set_account(acct, info);
        }
        let accounts: Accounts = Rc::from([(1, ACCT.to_owned()), (3, SECOND.to_owned())]);
        let subject = Subject::Window {
            profile: "default".to_owned(),
            accounts: Rc::clone(&accounts),
        };
        let names = names(&[
            ("acct:1", "@a:example.org", "Account 1"),
            ("acct:3", "@b:example.org", "Account 3"),
        ]);
        let shared = shown_in(&settings, &subject, 1, "");
        let send = row(&shared, "writing.composer.send_key");
        assert_eq!(send.overridden_by, ["acct:1"]);
        assert_eq!(send.also_set_in, Vec::<String>::new(), "it is said once");
        assert_eq!(
            send.notes(Reader::Eye, &names),
            ["Overridden by @a:example.org"]
        );
        assert_eq!(
            send.notes(Reader::Tree, &names),
            ["Overridden by Account 1"]
        );
        let typing = row(&shared, "privacy.activity.typing_notices");
        assert_eq!(typing.also_set_in, ["acct:1", "acct:3", "elsewhere"]);
        assert_eq!(
            typing.notes(Reader::Tree, &names),
            ["Also set for Account 1, Account 3, an account outside this profile"]
        );
        // On the first account's own tab the value is its own, and the other
        // accounts are still named.
        let own = Subject::Account {
            acct: ACCT.to_owned(),
            profile: "default".to_owned(),
            accounts,
        };
        let view = shown_in(&settings, &own, 2, "");
        let typing = row(&view, "privacy.activity.typing_notices");
        assert_eq!(typing.here.as_deref(), Some("false"));
        assert_eq!(typing.overridden_by, Vec::<String>::new());
        assert_eq!(typing.also_set_in, ["acct:3", "elsewhere"]);
        for view in [&shared, &view] {
            assert!(!format!("{view:?}").contains("acct-"));
        }
        let _removed = std::fs::remove_dir_all(&dir);
    }

    /// A tab stands where it is among the tabs, and one of an account that
    /// left has no place, whatever the numbers of the others are (D660).
    #[test]
    fn a_tab_has_its_own_place() {
        let tabs = [
            Tab::Application,
            Tab::Profile,
            Tab::Account(0),
            Tab::Account(4),
        ];
        for (i, tab) in tabs.iter().enumerate() {
            assert_eq!(tab.place(&tabs), Some(i));
        }
        assert_eq!(Tab::Account(1).place(&tabs), None);
        assert_eq!(Tab::Itself.place(&tabs), None);
        let named = tabs.map(|tab| {
            let subject = match tab {
                Tab::Account(_) => account(),
                _ => window(),
            };
            (tab.name(&subject), tab.target(&subject))
        });
        let expected = [
            ("application", 0),
            ("profile:default", 1),
            ("acct:1", 2),
            ("acct:5", 2),
        ];
        assert_eq!(named, expected.map(|(name, at)| (name.to_owned(), at)));
    }

    /// A setting the edited file may not hold is changed in the nearest
    /// scope that may, and says whom that applies to; a reset clears the
    /// edited file first, and the modified mark follows it (D150, SE-7).
    #[test]
    fn a_shared_setting_is_changed_from_any_tab() {
        let dir = config(
            "shared",
            &[("settings.jsonc", "{ \"advanced.logs.filter\": \"debug\" }")],
        );
        let settings = load(&dir);
        for target in 0..3 {
            let view = shown_in(&settings, &account(), target, "");
            let filter = row(&view, "advanced.logs.filter");
            assert_eq!((filter.set_in, filter.reset_in), (Some(0), Some(0)));
            assert_eq!(filter.here.as_deref(), Some("\"debug\""));
            assert_eq!(filter.refusal, None);
            assert_eq!(filter.locked(), None);
            let whom = (target != 0).then_some("all profiles");
            assert_eq!(filter.applies_to.as_deref(), whom);
        }
        // No setting is an account's alone, which the profile's tab could
        // only refuse.
        let refused = shown_in(&settings, &window(), 1, "").rows.into_iter();
        let refused: Vec<_> = refused.filter(|r| r.refusal.is_some()).collect();
        assert!(refused.is_empty(), "{refused:?}");
        // An unset one has nothing to reset.
        let view = shown_in(&settings, &account(), 1, "");
        assert_eq!(row(&view, "writing.composer.send_key").reset_in, None);
        let _removed = std::fs::remove_dir_all(&dir);
    }

    /// A search lists the settings every word finds, in the order they have
    /// without it; a word with `@` finds a tag, and `@modified` follows the
    /// file a reset clears.
    #[test]
    fn a_search_narrows_the_rows_and_keeps_their_order() {
        let dir = config(
            "search",
            &[(
                "settings.jsonc",
                "{ \"writing.composer.send_key\": \"ctrl-enter\" }",
            )],
        );
        let settings = load(&dir);
        let listed = |target, query| keys(&shown_in(&settings, &window(), target, query));
        let all = listed(1, "");
        let receipts = listed(1, "  RECEIPTS\u{a0}send ");
        assert_eq!(
            receipts,
            [
                "writing.composer.read_only",
                "privacy.activity.read_receipts"
            ]
        );
        assert_eq!(
            listed(1, "@id:advanced.logs.filter"),
            ["advanced.logs.filter"]
        );
        assert_eq!(listed(0, "@modified"), ["writing.composer.send_key"]);
        assert_eq!(listed(1, "@modified"), Vec::<&str>::new());
        let private = listed(1, "@tag:privacy");
        assert!(private.len() > 1 && private.len() < all.len());
        let places: Vec<_> = private
            .iter()
            .map(|k| all.iter().position(|a| a == k).expect("listed before"))
            .collect();
        assert!(places.is_sorted());
        // The account may not hold it, so its scope filter leaves it out.
        assert!(!listed(1, "@scope:account").contains(&"advanced.logs.filter"));
        assert!(listed(1, "@scope:application").contains(&"advanced.logs.filter"));
        assert_eq!(listed(1, "no-such-word"), Vec::<&str>::new());
        let _removed = std::fs::remove_dir_all(&dir);
    }

    /// The selection stays on its setting while a search lists it, is on the
    /// first row while it does not, and is back when the search is cleared.
    #[test]
    fn a_search_keeps_the_selected_setting() {
        let dir = config("place", &[]);
        let settings = load(&dir);
        let place = |query, selected: Option<&str>| {
            let view = shown_in(&settings, &window(), 1, query);
            view.place(selected).map(|i| view.rows[i].key)
        };
        let key = Some("privacy.activity.typing_notices");
        assert_eq!(place("", key), key);
        assert_eq!(place("@tag:privacy", key), key);
        assert_eq!(
            place("@id:advanced.logs.filter", key),
            Some("advanced.logs.filter")
        );
        assert_eq!(place("no-such-word", key), None);
        let first = shown_in(&settings, &window(), 1, "").order[0];
        assert_eq!(place("", None), Some(first));
        let _removed = std::fs::remove_dir_all(&dir);
    }

    /// Every row is under one heading, and the rows of a heading follow one
    /// another.
    #[test]
    fn every_row_is_in_one_section() {
        let dir = config("sections", &[]);
        let settings = load(&dir);
        let view = shown_in(&settings, &window(), 1, "");
        let sections = view.sections();
        let mut next = 0;
        for section in &sections {
            assert_eq!(section.first, next);
            assert!(section.count > 0 && !section.title.is_empty());
            next += section.count;
        }
        assert_eq!(next, view.rows.len());
        let mut names: Vec<_> = sections.iter().map(|s| s.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), sections.len(), "no section comes twice");
        // What the core's outline is given in order (D1192).
        assert!(sections.is_sorted_by_key(|s| s.area));
        let _removed = std::fs::remove_dir_all(&dir);
    }

    /// A YAML target shows D40's notice; a window context edits the
    /// application and profile files only.
    #[test]
    fn a_yaml_target_shows_the_style_notice() {
        let dir = config(
            "yaml",
            &[("settings.yaml", "writing.composer:\n  send_key: enter\n")],
        );
        let settings = load(&dir);
        let view = shown_in(&settings, &window(), 0, "");
        assert_eq!(view.format, FileFormat::Yaml);
        assert_eq!(view.notice, Some(YAML_NOTICE));
        assert_eq!(view.targets.len(), 2);
        let view = shown_in(&settings, &window(), 1, "");
        assert_eq!(view.notice, None, "a new profile file is JSONC");
        let _removed = std::fs::remove_dir_all(&dir);
    }

    /// The settings the account manager is given at launch say that a
    /// change waits for a restart, and Tor's requirement that turning it
    /// off does; no other setting says either.
    #[test]
    fn settings_read_at_launch_say_they_wait_for_a_restart() {
        let dir = config("require-tor", &[]);
        let settings = load(&dir);
        let view = shown_in(&settings, &account(), 0, "");
        let keys = |marked: fn(&RowView) -> bool| -> Vec<_> {
            view.rows
                .iter()
                .filter(|r| marked(r))
                .map(|r| r.key)
                .collect()
        };
        let mut at_launch = keys(|r| r.next_launch);
        at_launch.sort_unstable();
        assert_eq!(
            at_launch,
            [
                "network.connections.ipv4_only",
                "network.connections.key_exchange",
                "security.encryption.backup_download",
                "security.encryption.receive_from",
                "security.encryption.send_to",
            ]
        );
        assert_eq!(keys(|r| r.off_at_launch), ["network.tor.required"]);
        let _removed = std::fs::remove_dir_all(&dir);
    }

    /// The settings of an `Experimental` module come after every other, in
    /// the order the panel, its selection and its snapshot share; a key read
    /// when an account's client is built says so; and a module whose gate is
    /// closed for the account is inactive here. The test binary links one
    /// module, `kyubi_test` (`features::tests`), whose flag is
    /// `labs.kyubi_test`.
    #[test]
    fn module_settings_are_grouped_and_noted() {
        let dir = config("modules", &[]);
        let settings = load(&dir);
        let subject = account();
        let flag = "labs.kyubi_test";

        let plain = shown_in(&settings, &subject, 2, "");
        let module = row(&plain, flag);
        assert_eq!(module.module_id, Some("kyubi_test"));
        assert!(!module.experimental && !module.next_start && !module.inactive_here);

        let notes = ModuleNotes {
            experimental: vec!["kyubi_test"],
            next_start: vec![flag],
            inactive: vec!["kyubi_test"],
            browsers: Vec::new(),
            said: vec![(flag, "What the system did")],
        };
        let noted = view(&settings, &subject, 2, "", &notes).expect("the view");
        let module = row(&noted, flag);
        assert!(module.experimental && module.next_start && module.inactive_here);
        assert_eq!(module.said, Some("What the system did"));
        assert_eq!(noted.rows.iter().filter(|r| r.said.is_some()).count(), 1);
        // Only the module's own settings are marked.
        assert!(
            noted
                .rows
                .iter()
                .filter(|r| r.module_id != Some("kyubi_test"))
                .all(|r| !r.experimental && !r.next_start && !r.inactive_here)
        );
        // Every experimental row comes after every other row.
        let first = noted
            .rows
            .iter()
            .position(|r| r.experimental)
            .expect("an experimental row");
        assert!(noted.rows[first..].iter().all(|r| r.experimental));
        assert!(first > 0, "the core's settings come first");
        assert_eq!(noted.sections().last().map(|s| s.title), Some("Labs"));
        // The same order is the one selection moves through.
        let keys: Vec<&str> = ordered(&settings, &notes).iter().map(|m| m.key).collect();
        let shown: Vec<&str> = noted.rows.iter().map(|r| r.key).collect();
        assert_eq!(keys, shown);
        let _removed = std::fs::remove_dir_all(&dir);
    }
}
