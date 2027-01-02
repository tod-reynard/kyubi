// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Writing what the theme editor changed into a theme's own file (D889):
//! the lines of the values changed, and nothing else in the file.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{
    Colour, FROM, Given, IDENTITY, Overlay, PICTURE, Platform, ReadTheme, Recipe, SchemeKind,
    THEMES_DIR, Taken, Theme, Token, picture, platform, read_theme, theme_file, valid_theme_id,
};
use crate::edit::{EditError, EditOp, plan_at};
use crate::here::theme_stays;
use crate::schema::{FileFormat, SCHEMAS_DIR, THEME_SCHEMA};
use crate::write::{WriteError, io, read_text, write_atomic};

/// Where [`set_aside`] puts a theme. No theme can have this name.
const ASIDE_DIR: &str = ".aside";

/// One value of a theme, given another or, with `None`, left out.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// A colour of a scheme.
    Colour(SchemeKind, Token, Option<Colour>),
    /// The identity colours of a scheme, which can only be left out here.
    NoIdentity(SchemeKind),
    /// A setting that the theme gives (D886), by its key.
    Setting(&'static str, Option<Value>),
    /// The id of the theme that a part is taken from, empty for nobody
    /// (D1210).
    From(Taken, Option<String>),
}

/// A theme that has no file yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewTheme<'a> {
    /// What it is called.
    pub name: &'a str,
    /// The id of the theme it extends.
    pub extends: Option<&'a str>,
    /// The format of its file.
    pub format: FileFormat,
}

/// Why a theme was not saved. Its file is as it was.
#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    /// The name of its directory can't be one.
    #[error("the theme has no usable id")]
    Id,
    /// A value that no theme gives.
    #[error("a theme can't set this")]
    NotGiven,
    /// The file can't take the change.
    #[error(transparent)]
    Edit(#[from] EditError),
    /// The changed text would say something else than was asked for.
    #[error("the file could not be changed safely; edit it by hand")]
    Mismatch,
    /// Reading or writing failed.
    #[error(transparent)]
    Write(#[from] WriteError),
    /// Something in its folder leads to another computer (D1007).
    #[error("the folder themes/{0} in your settings has a link to another computer in it")]
    Away(String),
    /// The picture behind the window can't be copied into the theme.
    #[error("the picture can't be copied into the theme: {0}")]
    Picture(&'static str),
    /// Something else kept writing the file.
    #[error("the file changed while it was saved; try again")]
    Conflict,
}

/// Where `change` stands in a theme file.
fn path(change: &Change) -> Result<[&'static str; 2], SaveError> {
    match change {
        Change::Colour(kind, token, _) => Ok([kind.name(), token.name()]),
        Change::NoIdentity(kind) => Ok([kind.name(), IDENTITY]),
        Change::From(taken, _) => Ok([FROM, taken.name()]),
        Change::Setting(key, _) => Given::ALL
            .iter()
            .find(|given| given.key == *key)
            .map(|given| [given.part.name(), given.name])
            .ok_or(SaveError::NotGiven),
    }
}

impl Change {
    /// Whether `own`, what a theme has for one system, has the value.
    fn is_in(&self, own: &Overlay) -> bool {
        match self {
            Self::Colour(kind, token, _) => own.schemes.get(kind).is_some_and(|s| s.sets(*token)),
            Self::NoIdentity(kind) => own.schemes.get(kind).is_some_and(|s| s.identity.is_some()),
            Self::Setting(key, _) => own.settings.contains_key(key),
            // What a theme takes from others is the same on every system.
            Self::From(..) => false,
        }
    }

    /// Makes the change in `theme`, in its table for one system or outside
    /// those.
    fn make(&self, theme: &mut Theme, table: Option<Platform>) {
        let (schemes, settings) = match table {
            Some(platform) => {
                let own = theme.platforms.entry(platform).or_default();
                (&mut own.schemes, &mut own.settings)
            }
            None => (&mut theme.schemes, &mut theme.settings),
        };
        match self {
            Self::Colour(kind, token, colour) => {
                let scheme = schemes.entry(*kind).or_default();
                match colour {
                    Some(colour) => scheme.put(*token, Recipe::Colour(*colour)),
                    None => scheme.take_out(*token),
                }
            }
            Self::NoIdentity(kind) => schemes.entry(*kind).or_default().identity = None,
            Self::From(taken, Some(id)) => {
                theme.from.insert(*taken, id.clone());
            }
            Self::From(taken, None) => {
                theme.from.remove(taken);
            }
            Self::Setting(key, Some(value)) => {
                settings.insert(key, value.clone());
            }
            Self::Setting(key, None) => {
                settings.remove(key);
            }
        }
    }

    /// The value as the file has it.
    fn value(&self) -> Option<Value> {
        match self {
            Self::Colour(_, _, colour) => colour.map(|colour| Value::String(colour.to_string())),
            Self::NoIdentity(_) => None,
            Self::Setting(_, value) => value.clone(),
            Self::From(_, id) => id.clone().map(Value::String),
        }
    }
}

/// The names that what `change` changes had before, in the same table.
fn former_names(change: &Change) -> impl Iterator<Item = &'static str> {
    let given = match change {
        Change::Setting(key, _) => Given::ALL.iter().find(|given| given.key == *key),
        Change::Colour(..) | Change::NoIdentity(_) | Change::From(..) => None,
    };
    given.into_iter().flat_map(Given::former_names)
}

/// `text` with `op` done at `path`.
fn edited(text: &str, format: FileFormat, path: &[&str], op: &EditOp) -> Result<String, EditError> {
    match format {
        FileFormat::Toml => {
            crate::toml::edit_by(text, |tree| plan_at(tree, text, path, op, &["#"]))
        }
        FileFormat::Jsonc => {
            crate::jsonc::edit_by(text, |tree| plan_at(tree, text, path, op, &["//", "/*"]))
        }
        FileFormat::Yaml => {
            crate::yaml::edit_by(text, |tree| plan_at(tree, text, path, op, &["#"]))
        }
    }
}

/// The text of a theme file with `changes` made and every other byte outside
/// their entries kept. The new text is read again and has to say exactly
/// what the old one said with these changes.
///
/// `here` has the tables `[platform.*]` that count on this system, in their
/// order (OW-6). A value that one of them has is changed there, since
/// nothing else would be seen of it, and one that is left out is left out of
/// all of them.
///
/// # Errors
///
/// The file has mistakes in its form, or the change can't be made safely.
pub fn changed(
    text: &str,
    format: FileFormat,
    changes: &[Change],
    here: &[Platform],
) -> Result<String, SaveError> {
    let mut wanted = read_theme(text, format).theme.ok_or(EditError::Syntax)?;
    let mut new = text.to_owned();
    for change in changes {
        let has = |platform: &Platform| {
            let own = wanted.platforms.get(platform);
            own.is_some_and(|own| change.is_in(own))
        };
        let mut tables: Vec<Option<Platform>> =
            here.iter().copied().filter(has).map(Some).collect();
        let value = change.value();
        if value.is_some() {
            tables.truncate(1);
        }
        if value.is_none() || tables.is_empty() {
            tables.push(None);
        }
        let op = value.map_or(EditOp::Remove, EditOp::Set);
        let [part, name] = path(change)?;
        for table in tables {
            change.make(&mut wanted, table);
            let own = table.map(|platform| [platform::TABLE, platform.name()]);
            let within: Vec<&str> = own.into_iter().flatten().chain([part]).collect();
            // The line that says it by a former name goes.
            for former in former_names(change) {
                let path = [within.as_slice(), &[former]].concat();
                new = edited(&new, format, &path, &EditOp::Remove)?;
            }
            new = edited(&new, format, &[within.as_slice(), &[name]].concat(), &op)?;
        }
    }
    let mut got = read_theme(&new, format).theme.ok_or(SaveError::Mismatch)?;
    // A scheme that says nothing is as good as none, and so is a table.
    for theme in [&mut wanted, &mut got] {
        theme.schemes.retain(|_, scheme| !scheme.is_empty());
        for own in theme.platforms.values_mut() {
            own.schemes.retain(|_, scheme| !scheme.is_empty());
        }
        let nothing = Overlay::default();
        theme.platforms.retain(|_, own| *own != nothing);
    }
    if got == wanted {
        Ok(new)
    } else {
        Err(SaveError::Mismatch)
    }
}

/// The text of a new theme's file, with `changes` in it.
fn first(new: NewTheme<'_>, changes: &[Change]) -> Result<String, SaveError> {
    // From the theme's directory, `<config>/themes/<id>`.
    let schema = format!("../../{SCHEMAS_DIR}/{THEME_SCHEMA}");
    let mut text = match new.format {
        FileFormat::Jsonc => format!("{{\n  \"$schema\": \"{schema}\"\n}}\n"),
        FileFormat::Toml => format!("#:schema {schema}\n"),
        FileFormat::Yaml => format!("# yaml-language-server: $schema={schema}\n"),
    };
    let about = [("name", Some(new.name)), ("extends", new.extends)];
    for (key, value) in about {
        if let Some(value) = value {
            text = edited(&text, new.format, &[key], &EditOp::Set(value.into()))?;
        }
    }
    changed(&text, new.format, changes, &[])
}

/// Saves `changes` in the user's own theme `id` under `config`, which is made
/// as `new` says where it has no file yet, and gives what the file now says.
/// A picture is copied into the theme, whose file then has the copy's name
/// (D1004). `here` is as for [`changed`].
///
/// # Errors
///
/// See [`SaveError`]. Nothing was written then.
pub fn save_theme(
    config: &Path,
    id: &str,
    new: NewTheme<'_>,
    changes: &[Change],
    here: &[Platform],
) -> Result<ReadTheme, SaveError> {
    if !valid_theme_id(id) {
        return Err(SaveError::Id);
    }
    let dir = config.join(THEMES_DIR).join(id);
    if !theme_stays(&dir, config) {
        return Err(SaveError::Away(id.to_owned()));
    }
    let mut changes = changes.to_vec();
    for change in &mut changes {
        if let Change::Setting(PICTURE, Some(value)) = change {
            picture::bring(value, &dir, config)?;
        }
    }
    let changes = changes.as_slice();
    for _attempt in 0..2 {
        let (path, format) = theme_file(&dir)
            .unwrap_or_else(|| (dir.join(format!("theme.{}", new.format.name())), new.format));
        let old = read_text(&path)?;
        let text = match &old {
            Some(text) => changed(text, format, changes, here)?,
            None => first(new, changes)?,
        };
        if read_text(&path)? != old {
            continue;
        }
        if old.is_none() {
            std::fs::create_dir_all(&dir).map_err(io("directory creation"))?;
        }
        write_atomic(&path, &text)?;
        return Ok(read_theme(&text, format));
    }
    Err(SaveError::Conflict)
}

/// Moves the user's own theme `id` out of the way, into a directory beside
/// the themes that none is read from, and says where it is now.
///
/// # Errors
///
/// There is no such theme, or its directory can't be moved.
pub fn set_aside(config: &Path, id: &str) -> Result<PathBuf, SaveError> {
    if !valid_theme_id(id) {
        return Err(SaveError::Id);
    }
    let themes = config.join(THEMES_DIR);
    let aside = themes.join(ASIDE_DIR);
    std::fs::create_dir_all(&aside).map_err(io("directory creation"))?;
    let numbered = (2_u32..).map(|n| format!("{id}-{n}"));
    let free = std::iter::once(id.to_owned())
        .chain(numbered)
        .map(|name| aside.join(name))
        .find(|dir| !dir.exists())
        .ok_or(SaveError::Id)?;
    std::fs::rename(themes.join(id), &free).map_err(io("move"))?;
    Ok(free)
}

/// The names of all that is in the folder of the user's themes, also of what
/// is passed over as a theme.
#[must_use]
pub fn names_in_themes(config: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(config.join(THEMES_DIR));
    let entries = entries.into_iter().flatten().flatten();
    entries
        .map(|entry| entry.file_name().to_string_lossy().to_lowercase())
        .collect()
}

/// An id for a theme called `name` that is not among `taken`: the letters
/// and digits of the name, with a number behind them where it needs one.
#[must_use]
pub fn free_theme_id(name: &str, taken: &[&str]) -> String {
    let mut id = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            id.push(c);
        } else if !id.is_empty() && !id.ends_with('-') {
            id.push('-');
        }
    }
    // Room for a number.
    id.truncate(26);
    let id = id.trim_end_matches('-');
    let id = if id.is_empty() { "theme" } else { id };
    let numbered = (2_u32..).map(|n| format!("{id}-{n}"));
    std::iter::once(id.to_owned())
        .chain(numbered)
        .find(|id| !taken.contains(&id.as_str()))
        .unwrap_or_default()
}
