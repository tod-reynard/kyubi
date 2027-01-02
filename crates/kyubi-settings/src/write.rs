// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The write procedure: one edit of one scope file, through its format's
//! adapter, checked against the values `kyubi-core` expects before anything
//! reaches the disk
//! ([configuration.md, Write procedure](../../../docs/configuration.md#write-procedure)).
//!
//! 1. Find the scope file, or the text of a new one with its schema
//!    reference.
//! 2. Read its bytes.
//! 3. Parse it; a file with syntax errors is refused.
//! 4. Apply the edit through the format's adapter.
//! 5. Re-read the new text through the whole pipeline. The edited section
//!    must hold exactly what the core's `expected_after` computes from its
//!    old values (SR-20), and every other section what it held before.
//!    Otherwise nothing is written.
//! 6. Read the file again; if another program changed it, start over once.
//! 7. Write a temporary file beside it, sync it, and rename it over the
//!    file (through a symlink to its target), keeping its permissions.
//! 8. Re-read the file into the store. The watcher's look then finds what the
//!    store holds.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use kyubi_core::settings as core;
use serde_json::Value;

use crate::convert;
use crate::edit::{EditError, EditOp, SettingEdit};
use crate::read::{ReadContext, ReadFile, Section, Table, read};
use crate::schema::{FileFormat, Refusal, Slot, SlotPermit, new_file};
use crate::store::{FileId, Settings, SettingsError, parse};
use crate::{Scope, SettingMeta, ValueError};

/// Which file section an edit writes.
#[derive(Clone, PartialEq, Eq)]
pub enum Target {
    /// The application file.
    Application,
    /// A profile's file.
    Profile(String),
    /// An account's file, top level.
    Account(String),
    /// A space's table in an account's sealed room settings.
    Space {
        /// The account's `acct-id`.
        account: String,
        /// The space's room ID.
        space: String,
    },
    /// A room's table in an account's sealed room settings.
    Room {
        /// The account's `acct-id`.
        account: String,
        /// The room ID.
        room: String,
    },
    /// The user's lock file.
    UserPolicy,
}

impl Target {
    pub(crate) fn file(&self) -> FileId {
        match self {
            Self::Application => FileId::Application,
            Self::Profile(name) => FileId::Profile(name.clone()),
            Self::Account(acct) => FileId::Account(acct.clone()),
            Self::Space { account, .. } | Self::Room { account, .. } => {
                FileId::Rooms(account.clone())
            }
            Self::UserPolicy => FileId::UserPolicy,
        }
    }

    pub(crate) fn table(&self) -> Table {
        match self {
            Self::Space { space, .. } => Table::Space(space.clone()),
            Self::Room { room, .. } => Table::Room(room.clone()),
            _ => Table::Top,
        }
    }

    pub(crate) fn scope(&self) -> Scope {
        match self {
            Self::Application => Scope::Application,
            Self::Profile(_) => Scope::Profile,
            Self::Account(_) => Scope::Account,
            Self::Space { .. } => Scope::Space,
            Self::Room { .. } => Scope::Room,
            Self::UserPolicy => Scope::Policy,
        }
    }
}

/// One edit: set or reset one setting in one file section.
#[derive(Clone, PartialEq)]
pub struct Edit {
    /// The file and table.
    pub target: Target,
    /// The condition block's names. With `None` the edit goes where the
    /// value is: to the block for this system if that sets the setting, and
    /// else to the plain values (D530).
    pub condition: Option<Vec<String>>,
    /// The setting.
    pub key: String,
    /// Set or reset.
    pub op: EditOp,
}

/// An edit that passed every check that needs no file text.
pub(crate) struct Checked {
    /// The file it is for.
    pub(crate) file: FileId,
    /// The edit, as the format adapters take it. With no condition, the text
    /// being edited decides whether a block takes it.
    pub(crate) edit: SettingEdit,
    /// Whether it goes to the section it names even where a block for this
    /// system holds the setting.
    pub(crate) exact: bool,
    /// The scope of the table it is for.
    scope: Scope,
    /// The edit, as the core takes it.
    expected: core::EditOp,
}

/// Why a write did not happen. The file is left as it was. Messages name
/// the step, never an identifier or a value, and `Debug` shows no file text.
#[derive(thiserror::Error)]
pub enum WriteError {
    /// No setting has the key.
    #[error("no setting has this key")]
    UnknownKey,
    /// The condition block names a condition Kyubi does not know.
    #[error("the condition block names a condition Kyubi does not know")]
    UnknownCondition,
    /// The value does not fit the setting's type.
    #[error("the value does not fit the setting")]
    Value(#[from] ValueError),
    /// The section may not hold the setting, or not this value.
    #[error("this setting cannot be set here")]
    NotPermitted(Refusal),
    /// The scope has two files; which one is meant is unknown.
    #[error("the scope has more than one settings file; remove one first")]
    TwoFiles,
    /// The settings file's name, or its directory's, is a link to nothing or
    /// a directory, so the file that may be meant cannot be read.
    #[error("the settings file's name leads to no file; repair the link first")]
    NotAFile,
    /// The file's adapter refused the edit, for instance because the file
    /// has syntax errors.
    #[error("the file cannot be edited: {0}")]
    Edit(#[from] EditError),
    /// The edited text does not re-read to what the core expected. This is
    /// kyubi's bug; both texts are kept for a report the user may export.
    #[error("the edit did not give the expected values; nothing was written")]
    Mismatch {
        /// The file before the edit.
        old: String,
        /// The text the adapter produced.
        new: String,
    },
    /// The file has a block for this system that cannot be read, so the
    /// safest value stands in it (D147) and would hold over the edit.
    #[error("the file's block for this system cannot be read; repair it first")]
    BlockUnread,
    /// Another program changed the file since it was read, or twice while kyubi
    /// was editing it.
    #[error("the file changed while it was being edited")]
    Conflict,
    /// A value or a setting's metadata did not convert for the core.
    #[error("a value could not be converted for the resolver")]
    Convert(#[from] convert::ConvertError),
    /// The target is not a file kyubi writes.
    #[error("this file is not written by Kyubi")]
    NotWritable,
    /// A room's or a space's settings are sealed, and the account's actor
    /// writes them ([`Settings::edit_rooms`]).
    #[error("a room's settings are written through its account")]
    Sealed,
    /// The account's own settings could not be read, or are not open yet, or
    /// their old plain file could not be deleted, so an edit would lose what
    /// they say.
    #[error("this account's settings could not be read")]
    AccountUnread,
    /// The account's sealed room settings could not be read, or were not
    /// given yet, so an edit would lose what they hold.
    #[error("this account's room settings could not be read")]
    RoomsUnread,
    /// The value stands in a table the account's settings had for a room or a
    /// space before those were sealed on their own, and was not moved yet
    /// ([`Settings::fold_rooms`]).
    #[error("this account's old room settings are not moved yet; start it first")]
    InPlainFile,
    /// The target names no file section kyubi would write: a profile name
    /// or `acct-id` that is not one, a table that is not keyed by a room
    /// ID, or a condition block in a policy file.
    #[error("the edit's target is not a settings section")]
    InvalidTarget,
    /// The value does not fit the setting's schema at the target, such as
    /// a string longer than its type allows.
    #[error("the value does not fit the setting's schema")]
    Invalid,
    /// The store could not find or re-read the file.
    #[error("the settings store failed")]
    Store(#[from] SettingsError),
    /// The file could not be read or written.
    #[error("settings {step} failed")]
    Io {
        /// What was being done.
        step: &'static str,
        /// The error.
        #[source]
        source: std::io::Error,
    },
}

impl std::fmt::Debug for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownKey => f.write_str("UnknownKey"),
            Self::UnknownCondition => f.write_str("UnknownCondition"),
            Self::Value(_) => f.write_str("Value(..)"),
            Self::NotPermitted(r) => write!(f, "NotPermitted({r:?})"),
            Self::TwoFiles => f.write_str("TwoFiles"),
            Self::NotAFile => f.write_str("NotAFile"),
            Self::Edit(e) => write!(f, "Edit({e:?})"),
            Self::Mismatch { old, new } => write!(
                f,
                "Mismatch {{ old: <{} bytes>, new: <{} bytes> }}",
                old.len(),
                new.len()
            ),
            Self::BlockUnread => f.write_str("BlockUnread"),
            Self::Conflict => f.write_str("Conflict"),
            Self::Convert(e) => write!(f, "Convert({e:?})"),
            Self::Sealed => f.write_str("Sealed"),
            Self::AccountUnread => f.write_str("AccountUnread"),
            Self::RoomsUnread => f.write_str("RoomsUnread"),
            Self::InPlainFile => f.write_str("InPlainFile"),
            Self::NotWritable => f.write_str("NotWritable"),
            Self::InvalidTarget => f.write_str("InvalidTarget"),
            Self::Invalid => f.write_str("Invalid"),
            Self::Store(e) => write!(f, "Store({e:?})"),
            Self::Io { step, source } => {
                write!(f, "Io {{ step: {step:?}, kind: {:?} }}", source.kind())
            }
        }
    }
}

impl std::fmt::Debug for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Application => f.write_str("Application"),
            Self::Profile(name) => write!(f, "Profile({name:?})"),
            Self::Account(acct) => write!(f, "Account({acct:?})"),
            Self::Space { account, .. } => write!(f, "Space({account:?}, ..)"),
            Self::Room { account, .. } => write!(f, "Room({account:?}, ..)"),
            Self::UserPolicy => f.write_str("UserPolicy"),
        }
    }
}

impl std::fmt::Debug for Edit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Edit")
            .field("target", &self.target)
            .field("condition", &self.condition)
            .field("key", &self.key)
            .field("set", &matches!(self.op, EditOp::Set(_)))
            .finish()
    }
}

/// Whether an `acct-id` is one path component kyubi could have made.
fn valid_account_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

impl Target {
    /// Whether the target names a section kyubi writes: a valid profile
    /// name or `acct-id` (each becomes a directory name) and a room or
    /// space table keyed by a room ID.
    pub(crate) fn valid(&self) -> bool {
        match self {
            Self::Application | Self::UserPolicy => true,
            Self::Profile(name) => crate::store::valid_profile_name(name),
            Self::Account(account) => valid_account_id(account),
            Self::Space { account, space: id } | Self::Room { account, room: id } => {
                valid_account_id(account) && kyubi_core::ids::RoomId::parse(id).is_ok()
            }
        }
    }
}

/// The value at its place in the target file's canonical tree, for the
/// target's scope schema.
fn instance(section: &Section, key: &str, value: &Value) -> Value {
    let mut inner = serde_json::Map::new();
    inner.insert(key.to_owned(), value.clone());
    let mut node = Value::Object(inner);
    if let Some(block) = section.condition_key() {
        let mut wrap = serde_json::Map::new();
        wrap.insert(block, node);
        node = Value::Object(wrap);
    }
    for segment in section.table.path().into_iter().rev() {
        let mut wrap = serde_json::Map::new();
        wrap.insert(segment, node);
        node = Value::Object(wrap);
    }
    node
}

pub(crate) fn io(step: &'static str) -> impl FnOnce(std::io::Error) -> WriteError {
    move |source| WriteError::Io { step, source }
}

/// The file's current text, or `None` if it does not exist.
pub(crate) fn read_text(path: &Path) -> Result<Option<String>, WriteError> {
    match std::fs::read(path) {
        Ok(bytes) => String::from_utf8(bytes)
            .map(Some)
            .map_err(|_error| WriteError::Edit(EditError::Syntax)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io("file read")(e)),
    }
}

/// Writes `bytes` over `path` atomically: a temporary file in the same
/// directory, synced, then renamed over the target. A symlink's target is
/// written, and the old file's permissions are kept.
pub(crate) fn write_atomic(path: &Path, bytes: impl AsRef<[u8]>) -> Result<(), WriteError> {
    let is_link = std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink());
    let target = if is_link {
        std::fs::canonicalize(path).map_err(io("symlink resolution"))?
    } else {
        path.to_owned()
    };
    let dir = target.parent().ok_or(WriteError::Io {
        step: "file write",
        source: std::io::Error::from(std::io::ErrorKind::NotFound),
    })?;
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("settings");
    let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    let result = (|| {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(bytes.as_ref())?;
        file.sync_all()?;
        drop(file);
        if let Ok(old) = std::fs::metadata(&target) {
            std::fs::set_permissions(&tmp, old.permissions())?;
        }
        std::fs::rename(&tmp, &target)
    })();
    if result.is_err() {
        // The temporary file is ours; nothing else uses its name.
        let _removed = std::fs::remove_file(&tmp);
    }
    result.map_err(io("file write"))
}

/// Writes a new file and its directories, unless there is one. Returns
/// whether it wrote.
pub(crate) fn create(path: &Path, text: &str) -> Result<bool, WriteError> {
    if read_text(path)?.is_some() {
        return Ok(false);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(io("directory creation"))?;
    }
    write_atomic(path, text)?;
    Ok(true)
}

/// The values of every section other than `except`.
fn others(read: &ReadFile, except: &Section) -> BTreeMap<Section, BTreeMap<&'static str, Value>> {
    read.sections
        .iter()
        .filter(|(s, v)| *s != except && !v.is_empty())
        .map(|(s, v)| (s.clone(), v.clone()))
        .collect()
}

impl Settings {
    /// The core's entries of one section.
    fn core_entries(
        &self,
        read: &ReadFile,
        section: &Section,
    ) -> Result<Vec<(String, core::Value)>, WriteError> {
        let mut out = Vec::new();
        if let Some(values) = read.sections.get(section) {
            for (key, value) in values {
                let meta = self.registry().get(key).ok_or(WriteError::UnknownKey)?;
                out.push(((*key).to_owned(), convert::to_core(meta, value)?));
            }
        }
        Ok(out)
    }

    /// Whether `new` holds exactly `expected`, in any order.
    fn same_entries(expected: &[(String, core::Value)], new: &[(String, core::Value)]) -> bool {
        expected.len() == new.len()
            && expected
                .iter()
                .all(|(k, v)| new.iter().any(|(nk, nv)| nk == k && nv.same(v)))
    }

    /// Sets or resets one setting in one scope file (configuration.md's
    /// write procedure). On success the file holds exactly the old values
    /// with this edit applied, as the core computes them (SR-20), and the
    /// store holds the new file.
    ///
    /// # Errors
    ///
    /// The edit is refused before anything is written: see [`WriteError`].
    pub fn write(&mut self, edit: &Edit) -> Result<(), WriteError> {
        let checked = self.checked(edit)?;
        self.write_checked(&checked)
    }

    /// Writes as [`Self::write`] does, but to the section that `edit` names
    /// even where a block for this system holds the setting too: for a change
    /// of what each section says, one after the other.
    pub(crate) fn write_in_place(&mut self, edit: &Edit) -> Result<(), WriteError> {
        let mut checked = self.checked(edit)?;
        checked.exact = true;
        self.write_checked(&checked)
    }

    fn write_checked(&mut self, checked: &Checked) -> Result<(), WriteError> {
        let id = checked.file.clone();
        match &id {
            FileId::Rooms(_) => return Err(WriteError::Sealed),
            FileId::Account(account) => {
                return self.change_account(account, |store, mut old| {
                    let meta = store.registry().get(checked.edit.key);
                    if meta.is_some_and(|meta| meta.identifies == Some(true)) {
                        let now = store.account_file(account, old.clone())?.read;
                        let edit = store.placed(checked, &now)?;
                        old.keep(store.registry(), &edit);
                        // A text that could not be split holds it still.
                        let gone = Checked {
                            file: checked.file.clone(),
                            edit: SettingEdit {
                                op: EditOp::Remove,
                                ..edit
                            },
                            exact: true,
                            scope: checked.scope,
                            expected: core::EditOp::Remove,
                        };
                        old.text = store.edited(&gone, &old.text, old.format)?;
                    } else {
                        old.text = store.edited(checked, &old.text, old.format)?;
                    }
                    Ok(old)
                });
            }
            _ => {}
        }
        let (path, format) = self.target_path(&id)?;
        for _attempt in 0..2 {
            let current = read_text(&path)?;
            let old = current
                .clone()
                .unwrap_or_else(|| new_file(id.schema(), format));
            let new = self.edited(checked, &old, format)?;
            if read_text(&path)? != current {
                continue;
            }
            // Nothing to write: a reset of a key the section does not set.
            // The comparison above has already checked the adapter's text.
            if new == old {
                return Ok(());
            }
            if current.is_none()
                && let Some(dir) = path.parent()
            {
                std::fs::create_dir_all(dir).map_err(io("directory creation"))?;
            }
            write_atomic(&path, &new)?;
            self.record_write(&id)?;
            return Ok(());
        }
        Err(WriteError::Conflict)
    }

    /// Where the file of a scope is, for the user to edit; one that is not
    /// there yet is made, with the reference to its schema and nothing else.
    ///
    /// # Errors
    ///
    /// The scope has two files, or something else in the file's place; the
    /// file is not one a user edits as text; or it cannot be written.
    pub fn file_to_edit(&mut self, id: &FileId) -> Result<PathBuf, WriteError> {
        if !matches!(id, FileId::Application | FileId::Profile(_)) {
            return Err(WriteError::NotWritable);
        }
        let (path, format) = self.target_path(id)?;
        let text = new_file(id.schema(), format);
        if create(&path, &text)? {
            self.record_write(id)?;
        }
        Ok(path)
    }

    /// Checks an edit against the registry, the core's `permits` and the
    /// schema of the file it is for, before any text is read.
    pub(crate) fn checked(&self, edit: &Edit) -> Result<Checked, WriteError> {
        let meta = self
            .registry()
            .get(&edit.key)
            .ok_or(WriteError::UnknownKey)?;
        if let Some(names) = &edit.condition
            && convert::conditions(names).is_none()
        {
            return Err(WriteError::UnknownCondition);
        }
        let section = Section {
            table: edit.target.table(),
            condition: edit.condition.as_ref().map(|names| {
                let mut sorted = names.clone();
                sorted.sort();
                sorted.dedup();
                sorted
            }),
        };
        if !edit.target.valid() || (edit.target == Target::UserPolicy && edit.condition.is_some()) {
            return Err(WriteError::InvalidTarget);
        }
        let file = edit.target.file();
        if let EditOp::Set(value) = &edit.op {
            (meta.check)(value.clone())?;
            self.admitted(meta, value, &file, edit.target.scope(), &section)?;
        }
        let expected = match &edit.op {
            EditOp::Set(value) => core::EditOp::Set(convert::to_core(meta, value)?),
            EditOp::Remove => core::EditOp::Remove,
        };
        Ok(Checked {
            file,
            edit: SettingEdit {
                section,
                key: meta.key,
                op: edit.op.clone(),
            },
            exact: false,
            scope: edit.target.scope(),
            expected,
        })
    }

    /// Whether `section` of `file` may hold `value`: the core's `permits` and
    /// the file's schema.
    fn admitted(
        &self,
        meta: &SettingMeta,
        value: &Value,
        file: &FileId,
        scope: Scope,
        section: &Section,
    ) -> Result<(), WriteError> {
        let condition = match &section.condition {
            None => None,
            Some(names) => Some(convert::conditions(names).ok_or(WriteError::UnknownCondition)?),
        };
        match convert::file_permits(meta, Slot { scope, condition }) {
            SlotPermit::Any => {}
            SlotPermit::EmptyOnly if convert::to_core(meta, value)?.is_empty_set() => {}
            SlotPermit::EmptyOnly => {
                return Err(WriteError::NotPermitted(Refusal::NonEmptyScope));
            }
            SlotPermit::Never(reason) => return Err(WriteError::NotPermitted(reason)),
        }
        let validator = self
            .validator(file.schema())
            .ok_or(WriteError::Store(SettingsError::Schema))?;
        if validator.is_valid(&instance(section, meta.key, value)) {
            Ok(())
        } else {
            Err(WriteError::Invalid)
        }
    }

    /// The edit as it applies to a text that was read as `old`: one that
    /// names no block goes where the value is (SR-27).
    fn placed(&self, checked: &Checked, old: &ReadFile) -> Result<SettingEdit, WriteError> {
        let mut edit = checked.edit.clone();
        if checked.exact || edit.section.condition.is_some() {
            return Ok(edit);
        }
        let meta = self
            .registry()
            .get(edit.key)
            .ok_or(WriteError::UnknownKey)?;
        // The layers of a room's or a space's table are made of the sealed
        // settings and the account's own together, so a block in either
        // would hold over a plain value written here.
        let mut held = vec![old];
        if let FileId::Rooms(account) = &checked.file
            && let Some(file) = self.file(&FileId::Account(account.clone()))
        {
            held.push(&file.read);
        }
        // A block lost whole may have set the key. Where the safest value
        // stands in it, that would hold over whatever is written here.
        let lost: Vec<core::CondSet> = held
            .iter()
            .flat_map(|read| &read.unread.blocks)
            .filter(|block| block.table == edit.section.table)
            .filter_map(|block| convert::conditions(block.condition.as_deref()?))
            .collect();
        if let Some(condition) = core::edit_block(&lost, self.system()) {
            let key = core::LayerKey {
                scope: convert::scope(checked.scope),
                depth: 0,
                condition: Some(condition),
                source: core::Source::File,
            };
            if core::unread_value(&convert::meta(meta)?, &key).is_some() {
                return Err(WriteError::BlockUnread);
            }
        }
        edit.section = self.edit_section(&held, &edit.section.table, edit.key);
        if let EditOp::Set(value) = &edit.op {
            self.admitted(meta, value, &checked.file, checked.scope, &edit.section)?;
        }
        Ok(edit)
    }

    /// `old` with the edit applied by its format's adapter, once the new text
    /// re-reads to exactly what the core expects of it (SR-20).
    pub(crate) fn edited(
        &self,
        checked: &Checked,
        old: &str,
        format: FileFormat,
    ) -> Result<String, WriteError> {
        let file = &checked.file;
        let old_read = self.pipeline(file, old, format)?;
        let edit = &self.placed(checked, &old_read)?;
        let new = match format {
            FileFormat::Jsonc => crate::jsonc::edit(old, file.kind(), self.registry(), edit)?,
            FileFormat::Toml => crate::toml::edit(old, file.kind(), self.registry(), edit)?,
            FileFormat::Yaml => crate::yaml::edit(old, file.kind(), self.registry(), edit)?,
        };
        let mismatch = || WriteError::Mismatch {
            old: old.to_owned(),
            new: new.clone(),
        };
        let new_read = self
            .pipeline(file, &new, format)
            .map_err(|_error| mismatch())?;
        let expected = core::expected_after(
            &self.core_entries(&old_read, &edit.section)?,
            edit.key,
            &checked.expected,
        );
        let got = self.core_entries(&new_read, &edit.section)?;
        if !Self::same_entries(&expected, &got)
            || others(&old_read, &edit.section) != others(&new_read, &edit.section)
            || old_read.extends != new_read.extends
            || old_read.settings_parents != new_read.settings_parents
        {
            return Err(mismatch());
        }
        Ok(new)
    }

    /// `old`, a sealed file's text, without a room's or a space's table, and
    /// with every other section as it was.
    pub(crate) fn cleared(&self, target: &Target, old: &str) -> Result<String, WriteError> {
        let table = target.table();
        let path = table.path();
        let [kind, name] = path.as_slice() else {
            return Err(WriteError::InvalidTarget);
        };
        let new = crate::jsonc::without_table(old, kind, name)?;
        let kept = |read: ReadFile| {
            let mut sections = read.sections;
            sections.retain(|section, values| section.table != table && !values.is_empty());
            let mut parents = read.settings_parents;
            parents.remove(&table);
            (sections, parents)
        };
        let file = target.file();
        let before = self.pipeline(&file, old, FileFormat::Jsonc)?;
        let mismatch = || WriteError::Mismatch {
            old: old.to_owned(),
            new: new.clone(),
        };
        let after = self
            .pipeline(&file, &new, FileFormat::Jsonc)
            .map_err(|_error| mismatch())?;
        let gone = !after.sections.keys().any(|s| s.table == table)
            && !after.settings_parents.contains_key(&table);
        if gone && kept(before) == kept(after) {
            Ok(new)
        } else {
            Err(mismatch())
        }
    }

    /// Where a file of `id` is, or would be created.
    pub(crate) fn target_path(&self, id: &FileId) -> Result<(PathBuf, FileFormat), WriteError> {
        let found = self.located(id)?;
        if found.blocked {
            return Err(WriteError::NotAFile);
        }
        match found.files.as_slice() {
            [one] => Ok(one.clone()),
            [] => {
                // Every file kyubi writes has a directory; only the machine
                // policy, which is never written, may lack one.
                let dir = self.directory(id).ok_or(WriteError::NotWritable)?;
                let format = self.new_file_format();
                let name = format!("{}.{}", id.stem(), format.extension());
                Ok((dir.join(name), format))
            }
            _ => Err(WriteError::TwoFiles),
        }
    }

    /// Reads a sealed text: an account's, or the one of its rooms, which has
    /// the same form.
    pub(crate) fn sealed_read(
        &self,
        text: &str,
        format: FileFormat,
    ) -> Result<ReadFile, WriteError> {
        self.pipeline(&FileId::Account(String::new()), text, format)
    }

    /// The whole reading pipeline over a text, refusing one that does not
    /// parse.
    pub(crate) fn pipeline(
        &self,
        id: &FileId,
        text: &str,
        format: FileFormat,
    ) -> Result<ReadFile, WriteError> {
        let (root, further) = parse(text, format).map_err(|_error| EditError::Syntax)?;
        if further.is_some() {
            return Err(WriteError::Edit(EditError::FurtherDocuments));
        }
        let validator = self
            .validator(id.schema())
            .ok_or(WriteError::Store(SettingsError::Schema))?;
        let cx = ReadContext {
            registry: self.registry(),
            permits: &convert::file_permits,
            validator,
        };
        Ok(read(&root, text, id.kind(), &cx))
    }
}
