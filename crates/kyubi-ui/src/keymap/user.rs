// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The user's keymap file (D531;
//! [ui-and-keyboard.md, User keymap files](../../../../docs/ui-and-keyboard.md#user-keymap-files)):
//! what its entries mean, and how they are bound.
//!
//! `kyubi_settings::keymap` reads the file's form. [`check`] says what each
//! entry comes to on one operating system, and needs no `App`, so `kyubi
//! config check` calls it too: every entry is checked for all three systems
//! wherever the file is read. [`install`] keeps a copy of the bindings kyubi
//! and its libraries made, and [`reload`] binds that copy and the file's
//! entries after it, so that a key taken out of the file goes back to what
//! it was.
//!
//! What a `when` comes to once the system is known is the core's
//! (`kyubi_core::keys::settle`, component 120): this file converts GPUI's
//! predicate to the core's and back.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::LazyLock;

use gpui::{
    Action, App, Global, KeyBinding, KeyBindingContextPredicate as Predicate, KeyContext,
    Keystroke, MacroActionData, NoAction, OperatingSystem, SharedString,
};
use kyubi_core::keys::{
    Chord, ChordKey, Settled, System, When, double_equals, first_reserved, settle,
};
use kyubi_settings::keymap::{At, KeymapEntry, KeymapFile, KeymapRead, diagnostic, load};
use kyubi_settings::read::{Diagnostic, Severity};
use kyubi_settings::store::SettingsError;
use serde_json::Value;

/// The systems an entry is checked for, with their names for the user.
const SYSTEMS: [(System, &str); 3] = [
    (System::Linux, "Linux"),
    (System::MacOs, "macOS"),
    (System::Windows, "Windows"),
];

/// The longest condition read. GPUI's parser and the conversions below call
/// themselves for each bracket, so a file of brackets would end the process.
const LONGEST_WHEN: usize = 1_000;

/// What a keymap file comes to on one system.
#[derive(Debug, Default)]
pub struct Checked {
    /// The entries that may hold there, in file order.
    entries: Vec<Entry>,
    /// Every problem of the file, in file order.
    pub diagnostics: Vec<Diagnostic>,
}

/// An entry that is right.
#[derive(Debug)]
struct Entry {
    keys: Vec<String>,
    action: Box<dyn Action>,
    /// Its arguments as JSON, as `KeyBinding` keeps them.
    args: Option<SharedString>,
    when: Option<Rc<Predicate>>,
}

/// Checks a keymap file, and says what it comes to on `os`.
pub fn check(file: &KeymapFile, os: System) -> Checked {
    let mut checked = Checked {
        entries: Vec::new(),
        diagnostics: file.diagnostics.clone(),
    };
    let KeymapRead::Entries(entries) = &file.read else {
        return checked;
    };
    for entry in entries {
        let mut problems = Problems {
            text: &file.text,
            found: Vec::new(),
        };
        let read = problems.entry(entry, os);
        let wrong = problems.found.iter().any(|d| d.severity == Severity::Error);
        checked.diagnostics.append(&mut problems.found);
        if !wrong {
            checked.entries.extend(read);
        }
    }
    checked
        .diagnostics
        .sort_by_key(|d| (d.range.start, d.range.end));
    checked
}

struct Problems<'t> {
    text: &'t str,
    found: Vec<Diagnostic>,
}

impl Problems<'_> {
    fn error<T>(&mut self, at: &At<T>, code: &'static str, message: String) {
        self.found.push(diagnostic(
            self.text,
            at.span.clone(),
            Severity::Error,
            code,
            message,
        ));
    }

    fn warning<T>(&mut self, at: &At<T>, code: &'static str, message: String) {
        self.found.push(diagnostic(
            self.text,
            at.span.clone(),
            Severity::Warning,
            code,
            message,
        ));
    }

    /// What the entry comes to on `os`: `None` where it never holds there,
    /// and where it has an error, which is then among the problems.
    fn entry(&mut self, entry: &KeymapEntry, os: System) -> Option<Entry> {
        let action = match &entry.action.value {
            Some(name) => self.action(name, entry),
            None => Some(Box::new(NoAction) as Box<dyn Action>),
        };
        let mut places = Vec::new();
        for (system, name) in SYSTEMS {
            match Place::of(entry.when.as_ref().map(|w| w.value.as_str()), system) {
                Ok(Some(place)) => places.push((system, name, place)),
                Ok(None) => {}
                Err(message) => {
                    if let Some(when) = &entry.when {
                        self.error(when, "bad-condition", message);
                    }
                    break;
                }
            }
        }
        for keys in &entry.keys {
            self.keys(keys, entry.action.value.is_some(), &places);
        }
        let (.., place) = places.into_iter().find(|(system, ..)| *system == os)?;
        Some(Entry {
            keys: entry.keys.iter().map(|k| k.value.clone()).collect(),
            action: action?,
            args: entry
                .args
                .as_ref()
                .map(|args| args.value.to_string().into()),
            when: place.0,
        })
    }

    /// The action `name` with the entry's arguments.
    fn action(&mut self, name: &str, entry: &KeymapEntry) -> Option<Box<dyn Action>> {
        let at = &entry.action;
        let found = actions()
            .iter()
            .find(|a| a.name == name || a.deprecated_aliases.contains(&name));
        let Some(found) = found else {
            let message = match nearest(name) {
                Some(near) => format!("there is no action `{name}`; did you mean `{near}`?"),
                None => format!("there is no action `{name}`"),
            };
            self.error(at, "unknown-action", message);
            return None;
        };
        if found.name != name {
            self.warning(
                at,
                "deprecated",
                format!("`{name}` is now called `{}`", found.name),
            );
        }
        let schema = (found.json_schema)(&mut generator());
        if let Some(args) = &entry.args {
            let Some(schema) = &schema else {
                self.error(
                    args,
                    "bad-arguments",
                    format!("`{}` takes no arguments", found.name),
                );
                return None;
            };
            if let Some(unknown) = unknown_argument(schema.as_value(), &args.value) {
                self.error(
                    args,
                    "bad-arguments",
                    format!("`{}` has no argument `{unknown}`", found.name),
                );
                return None;
            }
        }
        let args = entry.args.as_ref().map_or_else(
            || Value::Object(serde_json::Map::new()),
            |a| a.value.clone(),
        );
        match (found.build)(args) {
            Ok(action) => Some(action),
            Err(e) => {
                let what = format!("the arguments of `{}` do not fit: {e}", found.name);
                match &entry.args {
                    Some(args) => self.error(args, "bad-arguments", what),
                    None => self.error(at, "bad-arguments", what),
                }
                None
            }
        }
    }

    /// Checks one binding, whose entry may hold in `places`.
    fn keys(&mut self, keys: &At<String>, acts: bool, places: &[(System, &str, Place)]) {
        for stroke in keys.value.split_whitespace() {
            let parsed = Keystroke::parse_with_os(stroke, crate::keymap::host_os());
            let key = match parsed {
                Ok(parsed) if !parsed.key.is_empty() && parsed.key_char.is_none() => parsed.key,
                _ => {
                    self.error(keys, "bad-keys", format!("`{stroke}` is not a key"));
                    return;
                }
            };
            if key.chars().count() > 1 && !is_named_key(&key) {
                self.warning(
                    keys,
                    "unknown-key-name",
                    format!("no key is called `{key}`"),
                );
            }
        }
        if !acts {
            return;
        }
        let taken: Vec<&str> = places
            .iter()
            .filter(|(system, ..)| {
                let chords: Vec<Chord> = keys
                    .value
                    .split_whitespace()
                    .filter_map(|k| Keystroke::parse_with_os(k, gpui_os(*system)).ok())
                    .map(|k| chord(&k))
                    .collect();
                first_reserved(*system, &chords).is_some()
            })
            .map(|(_, name, _)| *name)
            .collect();
        if !taken.is_empty() {
            self.warning(
                keys,
                "reserved-keys",
                format!(
                    "{} may take `{}` before Kyubi sees it",
                    taken.join(" and "),
                    keys.value
                ),
            );
        }
        if types(&keys.value) && places.iter().any(|(.., place)| place.holds_while_typing()) {
            self.warning(
                keys,
                "takes-typing",
                format!(
                    "`{}` would act while you type; add `!Input` to `when`",
                    keys.value
                ),
            );
        }
    }
}

/// Where an entry holds on one system: everywhere without a predicate.
#[derive(Debug)]
struct Place(Option<Rc<Predicate>>);

impl Place {
    /// The place a condition comes to on `system`, `None` when it never
    /// holds there, and what is wrong with it otherwise. An error is the same
    /// on every system.
    fn of(when: Option<&str>, system: System) -> Result<Option<Self>, String> {
        let Some(when) = when else {
            return Ok(Some(Self(None)));
        };
        if when.len() > LONGEST_WHEN {
            return Err(format!("a condition has at most {LONGEST_WHEN} characters"));
        }
        let text: Vec<char> = when.chars().collect();
        let doubled: String = double_equals(&text).into_iter().collect();
        let predicate = Predicate::parse(&doubled)
            .map_err(|_its_text_is_for_programmers| "the condition does not parse".to_owned())?;
        let mut leaves = Vec::new();
        let asked = core_of(&predicate, &mut leaves)?;
        match settle(asked, system) {
            Settled::Always => Ok(Some(Self(None))),
            Settled::Never => Ok(None),
            Settled::When(left) => match gpui_of(&left, &leaves) {
                Some(predicate) => Ok(Some(Self(Some(Rc::new(predicate))))),
                None => Err("the condition does not settle".to_owned()),
            },
            Settled::BesideArrow => Err(
                "`os` may not decide a side of `>` alone; write it beside the whole condition"
                    .to_owned(),
            ),
        }
    }

    /// Whether the entry would act while a message or a search is typed.
    fn holds_while_typing(&self) -> bool {
        let Some(predicate) = &self.0 else {
            return true;
        };
        TYPING.iter().any(|stack| {
            let contexts: Vec<KeyContext> = stack
                .iter()
                .filter_map(|c| KeyContext::parse(c).ok())
                .collect();
            predicate.depth_of(&contexts).is_some()
        })
    }
}

/// Where text is typed: the key contexts from the window's down to the field,
/// of each kind of view that holds one.
const TYPING: [&[&str]; 7] = [
    &[
        "Workspace",
        "TabGroup",
        "Panel view=timeline Timeline",
        "Composer",
        "Input",
    ],
    &[
        "Workspace",
        "TabGroup",
        "Panel view=thread ThreadPanel",
        "Composer",
        "Input",
    ],
    &[
        "Workspace",
        "TabGroup",
        "Panel Navigation Navigator",
        "NavigatorFilter",
        "Input",
    ],
    &[
        "Workspace",
        "TabGroup",
        "Panel SettingsEditor",
        "SettingsSearch",
        "Input",
    ],
    &[
        "Workspace",
        "TabGroup",
        "Panel SearchPanel",
        "SearchField",
        "Input",
    ],
    &["Palette mode=commands", "Input"],
    &["Palette mode=switcher", "Input"],
];

/// The core's form of a predicate. Each leaf that is not about the system
/// becomes its place in `leaves`.
fn core_of(predicate: &Predicate, leaves: &mut Vec<Predicate>) -> Result<When, String> {
    let mut both = |left: &Predicate, right: &Predicate| {
        Ok::<_, String>((
            Box::new(core_of(left, leaves)?),
            Box::new(core_of(right, leaves)?),
        ))
    };
    Ok(match predicate {
        Predicate::Not(inner) => When::Not(Box::new(core_of(inner, leaves)?)),
        Predicate::And(left, right) => {
            let (left, right) = both(left, right)?;
            When::And(left, right)
        }
        Predicate::Or(left, right) => {
            let (left, right) = both(left, right)?;
            When::Or(left, right)
        }
        Predicate::Descendant(parent, child) => {
            let (parent, child) = both(parent, child)?;
            When::Under(parent, child)
        }
        Predicate::Equal(name, value) if name == "os" => When::Os {
            system: system(value)?,
            is: true,
        },
        Predicate::NotEqual(name, value) if name == "os" => When::Os {
            system: system(value)?,
            is: false,
        },
        Predicate::Identifier(name) if name == "os" => {
            return Err("`os` needs a system: os=linux, os=macos or os=windows".to_owned());
        }
        Predicate::Identifier(name) => leaf(predicate, &[name], leaves)?,
        Predicate::Equal(name, value) | Predicate::NotEqual(name, value) => {
            leaf(predicate, &[name, value], leaves)?
        }
    })
}

/// A leaf about key contexts. GPUI takes `A>B` for one name, which nothing
/// has, so the binding would be dead without a word.
fn leaf(
    predicate: &Predicate,
    names: &[&SharedString],
    leaves: &mut Vec<Predicate>,
) -> Result<When, String> {
    for name in names {
        if name.contains('>') {
            return Err(format!("`{name}` needs spaces around its `>`"));
        }
        if let Some(sign) = name.chars().find(|c| matches!(c, '<' | '~' | '"' | '?')) {
            return Err(format!("`{sign}` means nothing in a condition"));
        }
    }
    leaves.push(predicate.clone());
    Ok(When::Atom(leaves.len() - 1))
}

/// The system a condition names, by the one list of names there is.
fn system(name: &str) -> Result<System, String> {
    kyubi_settings::convert::system(name)
        .ok_or_else(|| format!("there is no system `{name}`: os is linux, macos or windows"))
}

/// GPUI's form of a settled condition; `None` for a term about the system or
/// a leaf that is not there, which the core leaves none of (KW-2).
fn gpui_of(when: &When, leaves: &[Predicate]) -> Option<Predicate> {
    let one = |when: &When| gpui_of(when, leaves).map(Box::new);
    Some(match when {
        When::Os { .. } => return None,
        When::Atom(at) => leaves.get(*at)?.clone(),
        When::Not(inner) => Predicate::Not(one(inner)?),
        When::And(left, right) => Predicate::And(one(left)?, one(right)?),
        When::Or(left, right) => Predicate::Or(one(left)?, one(right)?),
        When::Under(parent, child) => Predicate::Descendant(one(parent)?, one(child)?),
    })
}

/// Every action a binding may name, by name. GPUI's own way of taking keys
/// away is `action = false` here.
pub(crate) fn actions() -> &'static [MacroActionData] {
    static ACTIONS: LazyLock<Vec<MacroActionData>> = LazyLock::new(|| {
        let mut all: Vec<_> = gpui::generate_list_of_all_registered_actions()
            .filter(|a| !a.name.starts_with("zed::"))
            .collect();
        all.sort_by_key(|a| a.name);
        all
    });
    &ACTIONS
}

/// The generator of the arguments' schemas, which writes each out in place.
pub(crate) fn generator() -> schemars::SchemaGenerator {
    schemars::generate::SchemaSettings::draft07()
        .with(|s| s.inline_subschemas = true)
        .into_generator()
}

/// A member of `args` that the action's arguments do not have: serde leaves
/// it out without a word.
fn unknown_argument<'a>(schema: &Value, args: &'a Value) -> Option<&'a str> {
    let known = schema.get("properties")?.as_object()?;
    args.as_object()?
        .keys()
        .find(|name| !known.contains_key(*name))
        .map(String::as_str)
}

/// The action whose name is `name` but for its case, or whose name begins
/// as `name` does, or that has the same last part in another namespace.
fn nearest(name: &str) -> Option<&'static str> {
    let asked = name.to_lowercase();
    let last = |name: &str| name.rsplit("::").next().map(str::to_owned);
    let near = |f: &dyn Fn(&str) -> bool| {
        let mut names = actions().iter().map(|a| a.name);
        names.find(|n| f(&n.to_lowercase()))
    };
    near(&|n| n == asked)
        .or_else(|| near(&|n| asked.contains("::") && n.starts_with(&asked)))
        .or_else(|| near(&|n| last(n) == last(&asked)))
}

/// Whether GPUI gives a key of the keyboard this name (gpui 0.3.0, the
/// platforms' keyboard and event files).
fn is_named_key(name: &str) -> bool {
    matches!(
        name,
        "back"
            | "backspace"
            | "delete"
            | "down"
            | "end"
            | "enter"
            | "escape"
            | "forward"
            | "home"
            | "insert"
            | "left"
            | "menu"
            | "pagedown"
            | "pageup"
            | "right"
            | "space"
            | "tab"
            | "up"
            | "shift"
            | "control"
            | "alt"
            | "platform"
            | "function"
    ) || name
        .strip_prefix('f')
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (1..=35).contains(&n))
}

/// Whether the first key of a binding types a character.
fn types(keys: &str) -> bool {
    let first = keys.split_whitespace().next();
    first
        .and_then(|k| Keystroke::parse_with_os(k, crate::keymap::host_os()).ok())
        .is_some_and(|k| {
            let m = k.modifiers;
            !(m.control || m.alt || m.platform || m.function)
                && (k.key == "space" || k.key.chars().count() == 1)
        })
}

/// GPUI's name of a system.
fn gpui_os(system: System) -> OperatingSystem {
    match system {
        System::Linux => OperatingSystem::Linux,
        System::MacOs => OperatingSystem::Mac,
        System::Windows => OperatingSystem::Windows,
    }
}

/// The core's form of a keystroke.
fn chord(stroke: &Keystroke) -> Chord {
    let m = stroke.modifiers;
    let mut chars = stroke.key.chars();
    let key = match (stroke.key.as_str(), chars.next(), chars.next()) {
        ("space", ..) => ChordKey::Space,
        ("tab", ..) => ChordKey::Tab,
        ("escape", ..) => ChordKey::Escape,
        ("delete", ..) => ChordKey::Delete,
        ("up", ..) => ChordKey::Up,
        ("down", ..) => ChordKey::Down,
        (_, Some(one), None) => ChordKey::Char(one),
        (name, ..) => name
            .strip_prefix('f')
            .and_then(|n| n.parse().ok())
            .map_or(ChordKey::Other, ChordKey::F),
    };
    Chord {
        control: m.control,
        alt: m.alt,
        shift: m.shift,
        platform: m.platform,
        function: m.function,
        key,
    }
}

/// The user's keymap as it is bound.
pub struct UserKeymap {
    /// The configuration directory; `None` in a test of a window without
    /// files.
    config: Option<PathBuf>,
    /// What was bound before the file's entries.
    built_in: Vec<KeyBinding>,
    /// The entries of the last file that could be read.
    entries: Vec<KeyBinding>,
    /// The problems of the last read.
    diagnostics: Vec<Diagnostic>,
    /// The file's text at the last read, empty when it could not be read.
    text: String,
}

impl Global for UserKeymap {}

impl UserKeymap {
    /// The configuration directory the keymap file is in.
    pub fn config(&self) -> Option<&PathBuf> {
        self.config.as_ref()
    }

    /// The problems the last read found, in file order.
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// How many bindings the file adds.
    pub fn bound(&self) -> usize {
        self.entries.len()
    }

    /// What the status bar says of the last read's problems: how many, and
    /// the first error, or the first warning when there is no error.
    pub fn problems(&self) -> Option<String> {
        let of = |severity| self.diagnostics.iter().find(|d| d.severity == severity);
        let first = of(Severity::Error).or_else(|| of(Severity::Warning))?;
        let count = match self.diagnostics.len() {
            1 => "a problem".to_owned(),
            n => format!("{n} problems"),
        };
        Some(format!(
            "Your keyboard shortcuts file has {count}. Line {}: {}",
            first.start.line, first.message
        ))
    }
}

/// Takes the bindings made so far as the built-in ones, and binds the
/// entries of the keymap file of `config` after them. To call once every
/// built-in binding is made, before a window opens. When the built-in ones
/// are made anew later, [`rebind`] is.
pub fn install(config: Option<PathBuf>, cx: &mut App) {
    let built_in = cx.key_bindings().borrow().bindings().cloned().collect();
    cx.set_global(UserKeymap {
        config,
        built_in,
        entries: Vec::new(),
        diagnostics: Vec::new(),
        text: String::new(),
    });
    reload(cx);
}

/// Takes the bindings in force as the built-in ones, which another preset
/// has made anew, and binds the entries of the last file that could be read
/// after them.
pub(crate) fn rebind(cx: &mut App) {
    if !cx.has_global::<UserKeymap>() {
        return;
    }
    let built_in = cx.key_bindings().borrow().bindings().cloned().collect();
    let user = cx.global_mut::<UserKeymap>();
    user.built_in = built_in;
    let entries = user.entries.clone();
    cx.bind_keys(entries);
    cx.refresh_windows();
}

/// What the keymap file holds now, beside what is bound.
pub struct KeymapLook {
    read: Option<Result<KeymapFile, SettingsError>>,
    changed: bool,
    lost: bool,
}

impl KeymapLook {
    /// Whether the file held something and is gone, empty or not to be
    /// opened now, as it may be between two steps of a save.
    pub fn lost(&self) -> bool {
        self.lost
    }

    /// Binds what was found, if it is something else than what is bound.
    pub fn take(self, cx: &mut App) {
        if let Some(read) = self.read.filter(|_| self.changed) {
            bind(read, cx);
        }
    }
}

/// Reads the keymap file again and binds nothing yet.
pub fn look(cx: &App) -> KeymapLook {
    let nothing = KeymapLook {
        read: None,
        changed: false,
        lost: false,
    };
    let Some(user) = cx.try_global::<UserKeymap>() else {
        return nothing;
    };
    let Some(config) = &user.config else {
        return nothing;
    };
    let read = load(config);
    let (changed, lost) = match &read {
        Ok(file) => {
            let found = check(file, kyubi_settings::convert::host_system()).diagnostics;
            let empty = file.text.trim().is_empty() && file.diagnostics.is_empty();
            (
                file.text != user.text || found != user.diagnostics,
                empty && !user.text.trim().is_empty(),
            )
        }
        Err(_) => (true, true),
    };
    KeymapLook {
        read: Some(read),
        changed,
        lost,
    }
}

/// Reads the keymap file again and binds what it says now. A file that
/// cannot be read as a keymap leaves the keys as they were.
pub fn reload(cx: &mut App) {
    let Some(config) = cx
        .try_global::<UserKeymap>()
        .and_then(|user| user.config.clone())
    else {
        return;
    };
    bind(load(&config), cx);
}

/// Binds the entries of a read, or says why the last ones stay.
fn bind(read: Result<KeymapFile, SettingsError>, cx: &mut App) {
    let mut text = String::new();
    let (entries, diagnostics) = match read {
        Ok(file) => {
            let checked = check(&file, kyubi_settings::convert::host_system());
            let entries = (file.read != KeymapRead::Unread).then(|| bindings(&checked, cx));
            text = file.text;
            (entries, checked.diagnostics)
        }
        Err(e) => {
            let what = diagnostic("", 0..0, Severity::Error, "io", e.to_string());
            (None, vec![what])
        }
    };
    let user = cx.global_mut::<UserKeymap>();
    user.diagnostics = diagnostics;
    user.text = text;
    if let Some(entries) = entries {
        user.entries = entries;
    }
    let all: Vec<KeyBinding> = user.built_in.iter().chain(&user.entries).cloned().collect();
    cx.clear_key_bindings();
    cx.bind_keys(all);
    cx.refresh_windows();
}

/// The bindings of the entries, in file order.
fn bindings(checked: &Checked, cx: &App) -> Vec<KeyBinding> {
    let entries = checked.entries.iter();
    entries
        .flat_map(|entry| {
            entry.keys.iter().filter_map(|keys| {
                // `check` parsed the keys, so none fails here.
                KeyBinding::load(
                    keys,
                    entry.action.boxed_clone(),
                    entry.when.clone(),
                    false,
                    entry.args.clone(),
                    cx,
                )
                .ok()
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
