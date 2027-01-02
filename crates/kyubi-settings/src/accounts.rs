// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Accounts' own settings, which are kept sealed (D620;
//! [configuration.md, Sealed account settings](../../../docs/configuration.md#sealed-account-settings)).
//!
//! An [`AccountVault`] holds one text for each account; the binary gives the
//! store one over the account book, once that is open. Until then, and
//! wherever the vault cannot say what an account's settings are, they count
//! as unread: the safest values stand in for them (D147) and a change is
//! refused.
//!
//! An account's settings file from before is moved into the vault when the
//! store first meets the account. Which of the two counts, and when the old
//! file may go, is the core's to say
//! ([`account_settings_source`]).
//!
//! Every change starts from what the vault holds at that moment, under the
//! account's lock, so that the app and `kyubi config edit` never lose each
//! other's changes.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};

use kyubi_core::sealed_settings::{
    AccountSource, PlainFound, SealedFound, account_settings_source,
};

use crate::edit::{EditOp, SettingEdit};
use crate::read::{Diagnostic, ReadFile, Section, Table, Unread, parse_condition_key};
use crate::registry::Registry;
use crate::schema::FileFormat;
use crate::store::{FileId, ScopeFile, Settings, SettingsError, file_diagnostic, parse};
use crate::write::WriteError;

/// An account's settings as they are sealed: the text, as it was typed and
/// in its format, and beside it the values that identify someone, which no
/// text to edit holds (D621). It has no `Debug`, since it can say whose
/// settings they are.
#[derive(Clone, PartialEq)]
pub struct SealedText {
    /// The text's format.
    pub format: FileFormat,
    /// The text.
    pub text: String,
    /// The values beside it, by the condition block they are in (`None` for
    /// plain values) and their setting.
    pub kept: Kept,
}

/// Values of an account's settings that are not in its text.
pub type Kept = BTreeMap<Option<Vec<String>>, BTreeMap<String, Value>>;

/// The version of the sealed document.
const VERSION: u64 = 1;

impl SealedText {
    /// A text with nothing beside it.
    pub fn new(format: FileFormat, text: impl Into<String>) -> Self {
        Self {
            format,
            text: text.into(),
            kept: Kept::new(),
        }
    }

    /// The document a vault seals.
    pub fn document(&self) -> String {
        json!({
            "v": VERSION,
            "format": self.format.name(),
            "text": self.text,
            "kept": self.kept_blocks(),
        })
        .to_string()
    }

    /// The values beside the text, by condition block; the plain ones are
    /// under an empty name, which no block has.
    fn kept_blocks(&self) -> serde_json::Map<String, Value> {
        self.kept
            .iter()
            .map(|(condition, values)| {
                let block = Section {
                    table: Table::Top,
                    condition: condition.clone(),
                };
                let values = values.iter().map(|(k, v)| (k.clone(), v.clone()));
                (
                    block.condition_key().unwrap_or_default(),
                    Value::Object(values.collect()),
                )
            })
            .collect()
    }

    /// The values beside the text as a settings file of their own.
    fn kept_file(&self) -> String {
        let mut blocks = self.kept_blocks();
        if let Some(Value::Object(plain)) = blocks.remove("") {
            blocks.extend(plain);
        }
        Value::Object(blocks).to_string()
    }

    /// Reads what [`Self::document`] wrote; `None` for anything else, a later
    /// version included.
    pub fn from_document(document: &str) -> Option<Self> {
        let whole: Value = serde_json::from_str(document).ok()?;
        if whole.get("v")?.as_u64()? != VERSION {
            return None;
        }
        let mut kept = Kept::new();
        for (block, values) in whole.get("kept")?.as_object()? {
            let condition = match block.as_str() {
                "" => None,
                block => Some(parse_condition_key(block)?),
            };
            let values = values.as_object()?;
            let values = values.iter().map(|(k, v)| (k.clone(), v.clone()));
            kept.insert(condition, values.collect());
        }
        Some(Self {
            format: FileFormat::from_name(whole.get("format")?.as_str()?)?,
            text: whole.get("text")?.as_str()?.to_owned(),
            kept,
        })
    }

    /// Makes one edit of a value beside the text. One that is there under a
    /// former key of the setting goes (D1191).
    pub(crate) fn keep(&mut self, registry: &Registry, edit: &SettingEdit) {
        let condition = &edit.section.condition;
        if let Some(values) = self.kept.get_mut(condition) {
            values.retain(|key, _| registry.named(key).is_none_or(|meta| meta.key != edit.key));
        }
        match &edit.op {
            EditOp::Set(value) => {
                self.kept
                    .entry(condition.clone())
                    .or_default()
                    .insert(edit.key.to_owned(), value.clone());
            }
            EditOp::Remove => self.kept.retain(|_, values| !values.is_empty()),
        }
    }

    /// Whether it sets nothing and says nothing.
    fn is_empty(&self) -> bool {
        self.kept.values().all(BTreeMap::is_empty)
            && (self.text.is_empty() || self.text == empty_text(self.format))
    }
}

/// What a vault holds of an account.
#[derive(Clone, PartialEq)]
pub enum Held {
    /// Nothing: the account has no settings of its own.
    Missing,
    /// This text.
    Text(SealedText),
    /// Something that could not be read or opened.
    Unread,
}

fn sealed_found(held: &Held) -> SealedFound {
    match held {
        Held::Missing => SealedFound::Missing,
        Held::Text(_) => SealedFound::Opened,
        Held::Unread => SealedFound::Unopened,
    }
}

/// Holds an account's lock until it is dropped.
pub type VaultLock = Box<dyn Send>;

/// Where accounts' settings are kept sealed. Every call blocks.
pub trait AccountVault: Send + Sync {
    /// Keeps other programs from changing what is held of `account` until
    /// the answer is dropped.
    ///
    /// # Errors
    ///
    /// The lock cannot be taken.
    fn lock(&self, account: &str) -> std::io::Result<VaultLock>;

    /// What is held of `account`. Only a file that is not there is
    /// [`Held::Missing`].
    fn read(&self, account: &str) -> Held;

    /// Replaces what is held of `account`, whole or not at all.
    ///
    /// # Errors
    ///
    /// It could not be sealed or written; what was held stays.
    fn write(&self, account: &str, text: &SealedText) -> std::io::Result<()>;

    /// Sets aside what is held of `account`, still sealed.
    ///
    /// # Errors
    ///
    /// It could not be moved.
    fn discard(&self, account: &str) -> std::io::Result<()>;
}

/// A vault in memory, for tests and for tools that have no key.
#[derive(Default)]
pub struct MemoryVault(Mutex<BTreeMap<String, Held>>);

impl MemoryVault {
    /// Puts `held` in the place of what is held of `account`.
    pub fn put(&self, account: &str, held: Held) {
        self.held().insert(account.to_owned(), held);
    }

    fn held(&self) -> MutexGuard<'_, BTreeMap<String, Held>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl AccountVault for MemoryVault {
    fn lock(&self, _account: &str) -> std::io::Result<VaultLock> {
        Ok(Box::new(()))
    }

    fn read(&self, account: &str) -> Held {
        self.held().get(account).cloned().unwrap_or(Held::Missing)
    }

    fn write(&self, account: &str, text: &SealedText) -> std::io::Result<()> {
        self.put(account, Held::Text(text.clone()));
        Ok(())
    }

    fn discard(&self, account: &str) -> std::io::Result<()> {
        self.held().remove(account);
        Ok(())
    }
}

/// A text of `format` that sets nothing.
pub(crate) fn empty_text(format: FileFormat) -> &'static str {
    match format {
        FileFormat::Jsonc => "{\n}\n",
        FileFormat::Toml | FileFormat::Yaml => "",
    }
}

/// What nothing certain is known of.
fn lost() -> ReadFile {
    ReadFile {
        unread: Unread {
            file: true,
            ..Unread::default()
        },
        ..ReadFile::default()
    }
}

/// Why nothing certain is known of an account's own settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lost {
    /// The store has no vault yet, or no more.
    NotOpened,
    /// Another program holds their lock.
    InUse,
    /// The sealed ones do not open.
    Sealed,
    /// An old plain file cannot be used, and no one but the user can tell
    /// what it was meant to say.
    OldFile,
    /// An old plain file says something else than the sealed ones.
    Disagree,
}

impl Lost {
    /// What a diagnostic says of it.
    fn message(self) -> &'static str {
        match self {
            Self::NotOpened => "this account's settings are not opened yet",
            Self::InUse => "this account's settings could not be locked",
            Self::Sealed => "this account's sealed settings could not be opened",
            Self::OldFile => "this account's old settings file cannot be used",
            Self::Disagree => {
                "this account's old settings file says something else than its sealed settings"
            }
        }
    }
}

/// Settings in plain text that the store found and leaves to the user.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LeftPlain {
    /// Folders of accounts the registry does not hold, with a settings file
    /// in them: another computer's, where the folder is shared, or ones kept
    /// when an account was removed.
    pub unknown: usize,
    /// Whether an old settings file was a link, whose target is still there.
    pub linked: bool,
}

/// An account's settings as the store found them.
struct Settled {
    /// Their text, if they have one and it is known.
    text: Option<SealedText>,
    /// Why they are not known, if they are not.
    unread: Option<Lost>,
    /// Whether the old plain file is still there, so that a change would
    /// make the two differ.
    plain_left: bool,
    /// Whether the old plain file that went was a link.
    linked: bool,
}

impl Settled {
    fn unread(why: Lost) -> Self {
        Self {
            text: None,
            unread: Some(why),
            plain_left: false,
            linked: false,
        }
    }
}

impl Settings {
    /// The store with a vault in memory, for tests of what is built on it.
    /// Accounts' settings files in the directory are moved into it.
    #[must_use]
    pub fn with_memory_accounts(mut self) -> Self {
        // An account that cannot be read counts as its safest values.
        let _opened = self.open_accounts(Arc::new(MemoryVault::default()));
        self
    }

    /// Gives the store the vault, moves the old plain settings file of every
    /// account it knows into it and reads what it holds of each. A folder of
    /// an account it does not know is left alone: it may be another
    /// computer's that shares the directory, or belong to a registry that
    /// did not open this time ([`Self::left_plain`]).
    ///
    /// # Errors
    ///
    /// The directory of the old files cannot be listed, or a schema is
    /// missing.
    pub fn open_accounts(&mut self, vault: Arc<dyn AccountVault>) -> Result<(), SettingsError> {
        self.vault = Some(vault);
        self.left_plain.unknown = self
            .plain_accounts()?
            .into_iter()
            .filter(|account| !self.accounts.contains_key(account))
            .filter(|account| {
                self.located(&FileId::Account(account.clone()))
                    .is_ok_and(|found| !found.files.is_empty())
            })
            .count();
        self.read_accounts()
    }

    /// What the store found in plain text and did not move or delete.
    pub fn left_plain(&self) -> LeftPlain {
        self.left_plain
    }

    /// Takes the vault away, as when kyubi is locked: every account's
    /// settings count as unread until [`Self::open_accounts`], and what was
    /// read of them and of their rooms is forgotten.
    ///
    /// # Errors
    ///
    /// A schema is missing.
    pub fn close_accounts(&mut self) -> Result<(), SettingsError> {
        self.vault = None;
        self.rooms.clear();
        self.read_accounts()
    }

    /// Reads what the vault holds of every account again. Answers whether
    /// any of it changed, as when `kyubi config edit` wrote it.
    ///
    /// # Errors
    ///
    /// A schema is missing.
    pub fn refresh_accounts(&mut self) -> Result<bool, SettingsError> {
        let texts = |store: &Self| -> Vec<_> {
            store
                .files
                .values()
                .filter(|f| matches!(f.id, FileId::Account(_)))
                .map(|f| (f.id.clone(), f.format, f.text.clone(), f.read.unread.file))
                .collect()
        };
        let before = texts(self);
        self.read_accounts()?;
        Ok(texts(self) != before)
    }

    /// Reads every known account's settings.
    pub(crate) fn read_accounts(&mut self) -> Result<(), SettingsError> {
        let accounts: Vec<String> = self.accounts.keys().cloned().collect();
        for account in accounts {
            self.read_account(&account)?;
        }
        Ok(())
    }

    /// Reads one account's settings into the store. Answers whether a change
    /// to them may be written.
    pub(crate) fn read_account(&mut self, account: &str) -> Result<bool, SettingsError> {
        let settled = self.settle(account);
        let changeable = settled.unread.is_none() && !settled.plain_left;
        let id = FileId::Account(account.to_owned());
        let mut file = match settled.text {
            Some(text) => self.account_file(account, text)?,
            None => ScopeFile::empty(id.clone()),
        };
        if let Some(why) = settled.unread {
            file.read = lost();
            file.diagnostics
                .push(file_diagnostic("", 0..0, "unopened", why.message()));
        }
        self.left_plain.linked |= settled.linked;
        match settled.unread {
            Some(why) => self.lost.insert(account.to_owned(), why),
            None => self.lost.remove(account),
        };
        self.files.insert(id, file);
        Ok(changeable)
    }

    /// Finds where an account's settings are, and carries out what the core
    /// says of an old plain file.
    fn settle(&self, account: &str) -> Settled {
        let Some(vault) = &self.vault else {
            return Settled::unread(Lost::NotOpened);
        };
        let Ok(_lock) = vault.lock(account) else {
            return Settled::unread(Lost::InUse);
        };
        let (mut held, mut plain, mut text) = self.found(&**vault, account);
        let mut source = account_settings_source(sealed_found(&held), plain);
        if source == AccountSource::Move
            && let Some(moving) = &text
            && vault.write(account, moving).is_ok()
        {
            // What is there now is looked at anew, and only the core's answer
            // to that lets the plain file go.
            (held, plain, text) = self.found(&**vault, account);
            source = account_settings_source(sealed_found(&held), plain);
        }
        let mut plain_left = !matches!(plain, PlainFound::None);
        let mut linked = false;
        if !plain_left {
            // An interrupted write of an old kyubi may have left its own.
            self.drop_temporary(account);
        }
        let text = match source {
            AccountSource::Nothing => None,
            AccountSource::Sealed { drop_plain } => {
                if drop_plain {
                    linked = self.plain_is_link(account);
                    plain_left = !self.drop_plain(account);
                }
                match held {
                    Held::Text(text) => Some(text),
                    Held::Missing | Held::Unread => None,
                }
            }
            // It could not be sealed. The plain file still says what the
            // settings are; they only cannot be changed.
            AccountSource::Move => text,
            AccountSource::Unread => {
                return Settled::unread(match (held, plain) {
                    (Held::Unread, _) => Lost::Sealed,
                    (Held::Text(_), PlainFound::Whole { .. }) => Lost::Disagree,
                    _ => Lost::OldFile,
                });
            }
        };
        Settled {
            text,
            unread: None,
            plain_left,
            linked,
        }
    }

    /// Both of an account's files as they are now, and the plain one's text.
    fn found(
        &self,
        vault: &dyn AccountVault,
        account: &str,
    ) -> (Held, PlainFound, Option<SealedText>) {
        let held = vault.read(account);
        let (plain, text) = self.plain_account(account, &held);
        (held, plain, text)
    }

    /// What stands in the place of an account's old settings file, and its
    /// text where there is one that parses.
    fn plain_account(&self, account: &str, held: &Held) -> (PlainFound, Option<SealedText>) {
        let id = FileId::Account(account.to_owned());
        let Ok(found) = self.located(&id) else {
            return (PlainFound::Broken, None);
        };
        let (path, format) = match found.files.as_slice() {
            [] if !found.blocked => return (PlainFound::None, None),
            [one] if !found.blocked => one,
            _ => return (PlainFound::Broken, None),
        };
        let read = std::fs::read(path)
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .filter(|text| matches!(parse(text, *format), Ok((_, None))));
        match read {
            None => (PlainFound::Broken, None),
            Some(text) => {
                let Ok(text) = self.split(*format, &text) else {
                    return (PlainFound::Broken, None);
                };
                let same = matches!(held, Held::Text(sealed) if *sealed == text);
                (PlainFound::Whole { same }, Some(text))
            }
        }
    }

    /// Whether an account's old settings file is a link to another.
    fn plain_is_link(&self, account: &str) -> bool {
        self.located(&FileId::Account(account.to_owned()))
            .is_ok_and(|found| found.files.iter().any(|(path, _)| path.is_symlink()))
    }

    /// Deletes an account's old settings file, what an interrupted write of
    /// it left, and its folder once that is empty. Answers whether the file
    /// is gone.
    fn drop_plain(&self, account: &str) -> bool {
        let id = FileId::Account(account.to_owned());
        let Ok(found) = self.located(&id) else {
            return false;
        };
        let gone = found
            .files
            .iter()
            .all(|(path, _)| std::fs::remove_file(path).is_ok());
        self.drop_temporary(account);
        gone
    }

    /// Deletes what an interrupted write of an account's old settings file
    /// left, and its folder if that is empty then.
    fn drop_temporary(&self, account: &str) {
        let id = FileId::Account(account.to_owned());
        let Some(dir) = self.directory(&id).filter(|dir| dir.is_dir()) else {
            return;
        };
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let left = name
                .to_str()
                .is_some_and(|n| n.starts_with(".settings.") && has_extension(n, "tmp"));
            if left {
                let _removed = std::fs::remove_file(entry.path());
            }
        }
        // Neither goes while something else is in it.
        let _removed = std::fs::remove_dir(&dir);
        if let Some(accounts) = dir.parent() {
            let _removed = std::fs::remove_dir(accounts);
        }
    }

    /// Seals `text` as an account's settings and takes it. The account's lock
    /// is held by the caller.
    pub(crate) fn seal_account(
        &mut self,
        vault: &dyn AccountVault,
        account: &str,
        text: SealedText,
    ) -> Result<(), WriteError> {
        vault
            .write(account, &text)
            .map_err(|source| WriteError::Io {
                step: "file write",
                source,
            })?;
        let file = self.account_file(account, text)?;
        self.files.insert(file.id.clone(), file);
        Ok(())
    }

    /// An account's settings as the store holds them: the text's, and the
    /// values beside it as if they stood there.
    pub(crate) fn account_file(
        &self,
        account: &str,
        held: SealedText,
    ) -> Result<ScopeFile, SettingsError> {
        let mut file = ScopeFile::empty(FileId::Account(account.to_owned()));
        let beside_text = held.kept_file();
        self.read_into(&mut file, held.text, held.format, lost)?;
        if held.kept.is_empty() {
            return Ok(file);
        }
        // Read by the same rules as a file, in a file of their own.
        let mut beside = ScopeFile::empty(file.id.clone());
        self.read_into(&mut beside, beside_text, FileFormat::Jsonc, lost)?;
        for (section, values) in beside.read.sections {
            file.read
                .sections
                .entry(section)
                .or_default()
                .extend(values);
        }
        file.read.unread.file |= beside.read.unread.file;
        file.read
            .unread
            .blocks
            .append(&mut beside.read.unread.blocks);
        file.read.unread.keys.append(&mut beside.read.unread.keys);
        // They stand nowhere in the text.
        file.diagnostics
            .extend(beside.diagnostics.into_iter().map(|d| Diagnostic {
                range: 0..0,
                start: crate::tree::LineCol { line: 1, column: 1 },
                ..d
            }));
        Ok(file)
    }

    /// Runs `change` on the text of an account's settings as the vault holds
    /// it now, and seals what it answers, if that is something else.
    pub(crate) fn change_account(
        &mut self,
        account: &str,
        change: impl FnOnce(&Self, SealedText) -> Result<SealedText, WriteError>,
    ) -> Result<(), WriteError> {
        let vault = self.vault.clone().ok_or(WriteError::AccountUnread)?;
        if !self.accounts.contains_key(account) {
            return Err(WriteError::Store(SettingsError::UnknownAccount));
        }
        // Reading may move the old file, which takes the lock itself.
        if !self.read_account(account)? {
            return Err(WriteError::AccountUnread);
        }
        let _lock = vault.lock(account).map_err(|source| WriteError::Io {
            step: "file lock",
            source,
        })?;
        let old = match vault.read(account) {
            Held::Text(text) => text,
            Held::Missing => {
                SealedText::new(self.new_file_format(), empty_text(self.new_file_format()))
            }
            Held::Unread => return Err(WriteError::AccountUnread),
        };
        let new = change(self, old.clone())?;
        // An account with nothing of its own needs no file.
        if new == old || (new.is_empty() && matches!(vault.read(account), Held::Missing)) {
            return Ok(());
        }
        self.seal_account(&*vault, account, new)
    }

    /// Makes an account's settings known again. Sealed ones that do not open
    /// are set aside, still sealed, and an old plain file, if there is one,
    /// takes their place. An old plain file that contradicts sealed ones that
    /// do open is deleted, since only those were changed in kyubi. One that
    /// cannot be read is left for the user to repair. Answers whether the
    /// settings are known now.
    ///
    /// # Errors
    ///
    /// They could not be moved, or the store has no vault.
    pub fn discard_account(&mut self, account: &str) -> Result<bool, WriteError> {
        let vault = self.vault.clone().ok_or(WriteError::AccountUnread)?;
        // What stopped them from opening may have passed.
        if !self.read_account(account)? && self.account_unread(account) {
            let io = |step| move |source| WriteError::Io { step, source };
            let lock = vault.lock(account).map_err(io("file lock"))?;
            let held = vault.read(account);
            let (plain, _text) = self.plain_account(account, &held);
            match held {
                Held::Unread => vault.discard(account).map_err(io("file rename"))?,
                Held::Text(_) if matches!(plain, PlainFound::Whole { same: false }) => {
                    let _gone = self.drop_plain(account);
                }
                Held::Text(_) | Held::Missing => {}
            }
            drop(lock);
            self.read_account(account)?;
        }
        Ok(!self.account_unread(account))
    }

    /// Whether nothing certain is known of an account's own settings.
    pub fn account_unread(&self, account: &str) -> bool {
        self.files
            .get(&FileId::Account(account.to_owned()))
            .is_none_or(|file| file.read.unread.file)
    }

    /// Why nothing certain is known of an account's own settings; `None`
    /// when they are known.
    pub fn account_lost(&self, account: &str) -> Option<Lost> {
        self.lost.get(account).copied()
    }
}

fn has_extension(name: &str, extension: &str) -> bool {
    Path::new(name).extension().is_some_and(|e| e == extension)
}
