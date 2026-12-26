// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A profile's settings folder as a whole: copied under another name,
//! deleted, and what other files say of the profile by its name changed
//! (D243, D244).
//!
//! A renamed profile's folder is copied, and the old one is deleted only
//! once the accounts' registry names the new one, which is the caller's to
//! see to (`kyubi_core::profiles::work`). The copy is made beside its place
//! under a name no profile can have and then given its own, so a folder that
//! has the new name is whole.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use kyubi_core::settings::DEFAULT_PROFILE;
use serde::Deserialize as _;
use serde_json::Value;

use crate::edit::{EditError, EditOp};
use crate::read::{ReadFile, Section};
use crate::schema::FileFormat;
use crate::store::{FileId, Settings, SettingsError, valid_profile_name};
use crate::write::{Edit, Target, WriteError, read_text, write_atomic};

/// The setting that holds the groups of profiles that never run together.
const APART: &str = "privacy.timing.apart";
/// The setting that names the profile Kyubi starts with.
const START_PROFILE: &str = "application.start_profile";

fn failed(step: &'static str) -> impl FnOnce(io::Error) -> WriteError {
    move |source| WriteError::Io { step, source }
}

/// Makes a link at `to` that leads where `from` does. A link that leads
/// somewhere by a relative path leads to the same place, since both stand in
/// one directory, or in one and its copy beside it.
fn copy_link(from: &Path, to: &Path) -> io::Result<()> {
    let target = fs::read_link(from)?;
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, to)
    }
    #[cfg(windows)]
    {
        if fs::metadata(from).is_ok_and(|m| m.is_dir()) {
            std::os::windows::fs::symlink_dir(target, to)
        } else {
            std::os::windows::fs::symlink_file(target, to)
        }
    }
}

/// Copies one file with its permissions, and does not return before it is on
/// the disk.
fn copy_file(from: &Path, to: &Path) -> io::Result<()> {
    let mut old = fs::File::open(from)?;
    let mut new = fs::File::create_new(to)?;
    io::copy(&mut old, &mut new)?;
    new.sync_all()?;
    drop(new);
    fs::set_permissions(to, old.metadata()?.permissions())
}

/// Copies a folder with everything in it to `to`, which is not there yet.
/// Links are copied as links.
fn copy_folder(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir(to)?;
    // Before anything is in it, so that nobody reads what they could not.
    #[cfg(unix)]
    fs::set_permissions(to, fs::metadata(from)?.permissions())?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let (old, new) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            copy_link(&old, &new)?;
        } else if kind.is_dir() {
            copy_folder(&old, &new)?;
        } else if kind.is_file() {
            copy_file(&old, &new)?;
        } else {
            // A pipe or a device is no part of a profile's settings.
            return Err(io::Error::from(io::ErrorKind::Unsupported));
        }
    }
    sync_folder(to)
}

/// Has what `dir` lists written to the disk, where the system can.
fn sync_folder(dir: &Path) -> io::Result<()> {
    if cfg!(unix) {
        fs::File::open(dir)?.sync_all()?;
    }
    Ok(())
}

/// Deletes what stands at `path`: of a link the link alone, of a folder
/// everything in it. Nothing there is nothing to do.
fn delete(path: &Path) -> io::Result<()> {
    let kind = match fs::symlink_metadata(path) {
        Ok(found) => found.file_type(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if !kind.is_symlink() {
        return fs::remove_dir_all(path);
    }
    // Windows deletes a link to a folder as a folder.
    if cfg!(windows) {
        fs::remove_dir(path).or_else(|_| fs::remove_file(path))
    } else {
        fs::remove_file(path)
    }
}

impl Settings {
    /// The folder of profile `name`, for names a profile may have.
    fn profile_folder(&self, name: &str) -> Result<PathBuf, WriteError> {
        if !valid_profile_name(name) {
            return Err(WriteError::InvalidTarget);
        }
        self.directory(&FileId::Profile(name.to_owned()))
            .ok_or(WriteError::NotWritable)
    }

    /// Copies the settings folder of profile `from` to `to`, which must not
    /// be there, and reads the copy. A folder that is a link becomes a link
    /// to the same place. A profile with no folder has nothing to copy.
    ///
    /// # Errors
    ///
    /// A name is no profile's, `to` is there, or something could not be read
    /// or written; then nothing stands under the new name that did not stand
    /// there before.
    pub fn copy_profile(&mut self, from: &str, to: &str) -> Result<(), WriteError> {
        let (old, new) = (self.profile_folder(from)?, self.profile_folder(to)?);
        if fs::symlink_metadata(&new).is_ok() {
            return Err(failed("profile copy")(io::ErrorKind::AlreadyExists.into()));
        }
        let kind = match fs::symlink_metadata(&old) {
            Ok(found) => found.file_type(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(failed("profile copy")(e)),
        };
        // No profile can have this name, so a copy that a crash cut short is
        // never taken for one; the next try begins it again.
        let half = new.with_file_name(format!(".{to}.new"));
        let copied = delete(&half).and_then(|()| {
            if kind.is_symlink() {
                copy_link(&old, &half)?;
            } else {
                copy_folder(&old, &half)?;
            }
            fs::rename(&half, &new)
        });
        if let Err(e) = copied {
            // The half is this function's own; what may have the new name by
            // now is not.
            let _tidied = delete(&half);
            return Err(failed("profile copy")(e));
        }
        let read = new
            .parent()
            .map_or(Ok(()), sync_folder)
            .map_err(failed("profile copy"))
            .and_then(|()| self.read_profile(to).map_err(WriteError::from));
        if read.is_err() {
            let _tidied = delete(&new);
            self.files.remove(&FileId::Profile(to.to_owned()));
        }
        read
    }

    /// Deletes the settings folder of profile `name` for good, or only the
    /// link where it is one, and forgets what was read of it. A profile with
    /// no folder has nothing to delete.
    ///
    /// # Errors
    ///
    /// The name is no profile's, or `default`'s, or not everything could be
    /// deleted.
    pub fn delete_profile(&mut self, name: &str) -> Result<(), WriteError> {
        if name == DEFAULT_PROFILE {
            return Err(WriteError::InvalidTarget);
        }
        let folder = self.profile_folder(name)?;
        let deleted = delete(&folder).map_err(failed("profile deletion"));
        // What a failure left is read as it now is.
        self.read_profile(name)?;
        deleted
    }

    /// Whether another profile's settings may be built on `name`'s: they say
    /// so (`extends`), or what they say could not be read. Both what Kyubi
    /// holds, which it goes on using where a file cannot be read, and what the
    /// files say now count.
    #[must_use]
    pub fn is_base(&self, name: &str) -> bool {
        let built =
            |read: &ReadFile| read.unread.file || read.unread.extends || extends(read, name);
        self.others(name).iter().any(|other| {
            let id = FileId::Profile(other.clone());
            self.file(&id).is_some_and(|file| built(&file.read))
                || self.read_file(&id).map_or(true, |file| built(&file.read))
        })
    }

    /// The profiles other than `name` whose settings are built on its by
    /// name (`extends`), as Kyubi read them or as the files say now.
    #[must_use]
    pub fn built_on(&self, name: &str) -> Vec<String> {
        let mut others = self.others(name);
        others.retain(|other| {
            let id = FileId::Profile(other.clone());
            self.file(&id).is_some_and(|file| extends(&file.read, name))
                || self
                    .read_file(&id)
                    .is_ok_and(|file| extends(&file.read, name))
        });
        others
    }

    /// Every profile but `name` that has a settings folder, one made since
    /// Kyubi started among them.
    fn others(&self, name: &str) -> Vec<String> {
        let mut others = self.profiles();
        others.extend(self.profile_entries());
        others.retain(|other| other != name && valid_profile_name(other));
        others.sort();
        others.dedup();
        others
    }

    /// Has the settings of `profile` built on `to` where they were built on
    /// `from`, and changes nothing else of its file.
    ///
    /// # Errors
    ///
    /// The file does not say `from`, could not be read or written, or does
    /// not read as expected after the change; then it is left as it was.
    pub fn change_base(&mut self, profile: &str, from: &str, to: &str) -> Result<(), WriteError> {
        if !valid_profile_name(to) {
            return Err(WriteError::InvalidTarget);
        }
        let id = FileId::Profile(profile.to_owned());
        let (path, format) = self.target_path(&id)?;
        let old = read_text(&path)?.ok_or(WriteError::Conflict)?;
        let new = self.with_base(&id, &old, format, from, to)?;
        if read_text(&path)?.as_deref() != Some(old.as_str()) {
            return Err(WriteError::Conflict);
        }
        write_atomic(&path, &new)?;
        self.record_write(&id)?;
        Ok(())
    }

    /// `old` with `extends` naming `to`, which it named as `from`, once the
    /// new text reads as `old` does but for that.
    fn with_base(
        &self,
        id: &FileId,
        old: &str,
        format: FileFormat,
        from: &str,
        to: &str,
    ) -> Result<String, WriteError> {
        let before = self.pipeline(id, old, format)?;
        let span = before
            .extends_span
            .clone()
            .filter(|_| extends(&before, from))
            .ok_or(WriteError::Conflict)?;
        // The value's own text, with its quotes if it has any. A name is
        // plain letters, digits, `-` and `_`, so it needs no escape.
        let (Some(head), Some(tail)) = (old.get(..span.start), old.get(span.end..)) else {
            return Err(WriteError::Edit(EditError::Syntax));
        };
        let new = format!("{head}\"{to}\"{tail}");
        let after = self.pipeline(id, &new, format);
        let as_meant = after.is_ok_and(|after| {
            after.extends.as_deref() == Some(to)
                && after.sections == before.sections
                && after.settings_parents == before.settings_parents
        });
        if as_meant {
            Ok(new)
        } else {
            Err(WriteError::Mismatch {
                old: old.to_owned(),
                new,
            })
        }
    }

    /// Has Kyubi start with profile `to` wherever the user's own files say
    /// that it starts with `from`, or say nothing there where `to` is none.
    /// A machine policy is not Kyubi's to change.
    ///
    /// # Errors
    ///
    /// A file could not be written; those before it are changed.
    pub fn change_start(&mut self, from: &str, to: Option<&str>) -> Result<(), WriteError> {
        let mut edits = Vec::new();
        for (file, section) in self.occurrences(START_PROFILE) {
            let target = match &file {
                FileId::Application => Target::Application,
                FileId::UserPolicy => Target::UserPolicy,
                _ => continue,
            };
            if self.start_in(&file, &section) == Some(from) {
                edits.push(Edit {
                    target,
                    condition: section.condition,
                    key: START_PROFILE.to_owned(),
                    op: to.map_or(EditOp::Remove, |to| EditOp::Set(to.into())),
                });
            }
        }
        for edit in edits {
            self.write_in_place(&edit)?;
        }
        Ok(())
    }

    /// Puts `to` into every group of `privacy.timing.apart` that holds
    /// `from`, beside it: for a rename, before anything else has the new
    /// name, so that the profile is in its groups at every moment of it.
    ///
    /// # Errors
    ///
    /// A file could not be written, or names `from` and is one that Kyubi
    /// does not write; those before it are changed.
    pub fn join_apart(&mut self, from: &str, to: &str) -> Result<(), WriteError> {
        self.change_apart(false, |group| {
            let at = group.iter().position(|name| name == from);
            if let Some(at) = at.filter(|_| !group.iter().any(|name| name == to)) {
                group.insert(at + 1, to.to_owned());
            }
        })
    }

    /// Takes `name` out of every group of `privacy.timing.apart`, and with it
    /// a group in which fewer than two are left. The machine's policy, which
    /// Kyubi does not write, may go on naming it.
    ///
    /// # Errors
    ///
    /// A file could not be written; those before it are changed.
    pub fn leave_apart(&mut self, name: &str) -> Result<(), WriteError> {
        self.change_apart(true, |group| {
            if group.iter().any(|other| other == name) {
                group.retain(|other| other != name);
                if group.len() < 2 {
                    group.clear();
                }
            }
        })
    }

    /// Does `change` to every group of `privacy.timing.apart` in every file,
    /// and drops the ones it empties. A change to a file that Kyubi does not
    /// write is an error, or is left out with `skip`.
    fn change_apart(
        &mut self,
        skip: bool,
        change: impl Fn(&mut Vec<String>),
    ) -> Result<(), WriteError> {
        let mut edits = Vec::new();
        for (file, section) in self.occurrences(APART) {
            let groups = self
                .file(&file)
                .and_then(|file| file.read.sections.get(&section)?.get(APART))
                .and_then(|value| Vec::<Vec<String>>::deserialize(value).ok());
            let Some(groups) = groups else {
                continue;
            };
            let mut changed = false;
            let mut now = Vec::with_capacity(groups.len());
            for group in groups {
                let mut new = group.clone();
                change(&mut new);
                changed |= new != group;
                if new == group || !new.is_empty() {
                    now.push(new);
                }
            }
            if !changed {
                continue;
            }
            let target = match &file {
                FileId::Application => Target::Application,
                FileId::UserPolicy => Target::UserPolicy,
                _ if skip => continue,
                _ => return Err(WriteError::NotWritable),
            };
            edits.push(Edit {
                target,
                condition: section.condition,
                key: APART.to_owned(),
                op: EditOp::Set(now.into()),
            });
        }
        for edit in edits {
            self.write_in_place(&edit)?;
        }
        Ok(())
    }

    fn start_in(&self, file: &FileId, section: &Section) -> Option<&str> {
        self.file(file)?
            .read
            .sections
            .get(section)?
            .get(START_PROFILE)
            .and_then(Value::as_str)
    }

    /// Reads profile `name`'s file as it now is; with no folder there is no
    /// such file.
    fn read_profile(&mut self, name: &str) -> Result<(), SettingsError> {
        let id = FileId::Profile(name.to_owned());
        // What was read of it before is not its last good read.
        self.files.remove(&id);
        let there = self
            .directory(&id)
            .is_some_and(|dir| fs::symlink_metadata(dir).is_ok());
        if there {
            let file = self.read_file(&id)?;
            self.files.insert(id, file);
        }
        self.check_chains();
        Ok(())
    }
}

fn extends(read: &ReadFile, name: &str) -> bool {
    read.extends.as_deref() == Some(name)
}
