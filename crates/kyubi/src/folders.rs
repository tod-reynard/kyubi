// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The check of kyubi's folders before anything in them is opened (D633;
//! [privacy-and-security.md](../../docs/privacy-and-security.md#file-permissions)):
//! whose each one is and who else may use it. What follows from that is the
//! core's answer (`folder_step`, ST-23, ST-27, ST-28).

use std::io;
use std::path::Path;

use kyubi_core::storage::{
    Ace, AceKind, FolderAce, FolderOwner, FolderRefusal, FolderStep, OthersMay, Trustee,
    acl_others, folder_step, mode_others,
};
use kyubi_platform::{FolderFacts, Owner, Rights};

use crate::Dirs;

/// What the log says of a folder that was not simply right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Finding {
    /// `config`, `data` or `cache`.
    pub(crate) folder: &'static str,
    /// `mended`, `exposed` or `unprotected`.
    pub(crate) outcome: &'static str,
}

/// Checks each of kyubi's folders that is there, and makes it the user's
/// alone where it is not.
///
/// # Errors
///
/// The reason to stop the start, before anything was opened.
pub(crate) fn check(dirs: &Dirs) -> Result<Vec<Finding>, String> {
    let mut findings = Vec::new();
    for (folder, what, dir) in [
        ("config", "settings", &dirs.config),
        ("data", "data", &dirs.data),
        ("cache", "cache", &dirs.cache),
    ] {
        match check_one(dir, kyubi_platform::set_owner_only) {
            Ok(None) => {}
            Ok(Some(outcome)) => findings.push(Finding { folder, outcome }),
            Err(why) => return Err(format!("the folder with Kyubi's {what} {why}")),
        }
    }
    Ok(findings)
}

/// Makes the folders that are not there yet, the user's alone from the
/// start.
///
/// # Errors
///
/// When one cannot be made.
pub(crate) fn make(dirs: &Dirs) -> io::Result<()> {
    [&dirs.config, &dirs.data, &dirs.cache]
        .into_iter()
        .try_for_each(|dir| make_one(dir))
}

/// Makes one folder if it is not there, the user's alone from the start.
///
/// # Errors
///
/// When it cannot be made.
pub(crate) fn make_one(dir: &Path) -> io::Result<()> {
    if !dir.try_exists()? {
        std::fs::create_dir_all(dir)?;
        // A drive that keeps no rights may refuse; the next start says what
        // it found.
        let _tried = kyubi_platform::set_owner_only(dir);
    }
    Ok(())
}

/// Checks one folder, mending it with `mend`. `None` when it is not there or
/// is right as it is.
fn check_one(
    dir: &Path,
    mend: impl Fn(&Path) -> io::Result<()>,
) -> Result<Option<&'static str>, String> {
    let read = || kyubi_platform::folder_facts(dir);
    let mut facts = match read() {
        Ok(facts) => facts,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("could not be checked: {e}")),
    };
    let mut keeps_rights = facts.volume_keeps_rights;
    let mut mended = false;
    loop {
        let owner = match facts.owner {
            Owner::CurrentUser => FolderOwner::CurrentUser,
            Owner::System => FolderOwner::System,
            Owner::Other => FolderOwner::Other,
        };
        match folder_step(owner, others(&facts), keeps_rights, mended) {
            FolderStep::Open => return Ok(mended.then_some("mended")),
            FolderStep::OpenExposed => return Ok(Some("exposed")),
            FolderStep::OpenUnprotected => return Ok(Some("unprotected")),
            FolderStep::Refuse(FolderRefusal::AnotherOwner) => {
                return Err(
                    "belongs to another user of this computer, who could change what Kyubi \
                     reads there; nothing was opened"
                        .to_owned(),
                );
            }
            FolderStep::Refuse(FolderRefusal::OthersWrite) => {
                return Err(
                    "can be changed by other users of this computer, and Kyubi could not \
                     close it to them; nothing was opened"
                        .to_owned(),
                );
            }
            FolderStep::Mend => {
                let done = mend(dir).is_ok();
                let before = facts;
                facts = read().map_err(|e| format!("could not be checked: {e}"))?;
                // FAT on Linux and macOS: a change of the mode succeeds and
                // changes nothing (D633).
                if done && matches!(facts.rights, Rights::Mode(_)) && facts.rights == before.rights
                {
                    keeps_rights = false;
                }
                mended = true;
            }
        }
    }
}

/// `INHERIT_ONLY_ACE` apart, what an entry's flags have to be for all that is
/// made inside to get it: `OBJECT_INHERIT_ACE` and `CONTAINER_INHERIT_ACE`,
/// without `NO_PROPAGATE_INHERIT_ACE` (winnt.h).
const PASSES_ON: u8 = 0x3;
const PASSES_ON_MASK: u8 = 0x7;

/// Every right that lets somebody write, delete, or change the access or the
/// owner: `FILE_WRITE_DATA`, `FILE_APPEND_DATA`, `FILE_WRITE_EA`,
/// `FILE_DELETE_CHILD`, `FILE_WRITE_ATTRIBUTES`, `DELETE`, `WRITE_DAC`,
/// `WRITE_OWNER`, `MAXIMUM_ALLOWED`, `GENERIC_ALL` and `GENERIC_WRITE`
/// (winnt.h).
const WRITES: u32 = 0x2
    | 0x4
    | 0x10
    | 0x40
    | 0x100
    | 0x0001_0000
    | 0x0004_0000
    | 0x0008_0000
    | 0x0200_0000
    | 0x1000_0000
    | 0x4000_0000;

/// What others may do in a folder, by the core's reading of its rights.
fn others(facts: &FolderFacts) -> OthersMay {
    let acl = match &facts.rights {
        Rights::Mode(mode) => return mode_others(*mode),
        Rights::Acl(acl) => acl,
    };
    let aces: Vec<FolderAce> =
        acl.aces
            .iter()
            .map(|entry| {
                let kind = match entry.kind {
                    kyubi_platform::AceKind::Allow => AceKind::Allow,
                    kyubi_platform::AceKind::Deny => AceKind::Deny,
                    kyubi_platform::AceKind::Other(_) => AceKind::Other,
                };
                FolderAce {
                    ace: Ace {
                        kind,
                        trustee: match entry.trustee {
                            kyubi_platform::Trustee::CurrentUser => Trustee::CurrentUser,
                            kyubi_platform::Trustee::System => Trustee::System,
                            kyubi_platform::Trustee::Administrators => Trustee::Administrators,
                            // The owner's rights: whose the folder is was asked
                            // for itself, but a file inside may be another's.
                            kyubi_platform::Trustee::OwnerRights
                            | kyubi_platform::Trustee::Other => Trustee::Other,
                        },
                    },
                    passes_on: entry.flags & PASSES_ON_MASK == PASSES_ON,
                    // The mask of a type this program does not know is not read.
                    lets_write: kind == AceKind::Other || entry.mask & WRITES != 0,
                }
            })
            .collect();
    acl_others(acl.protected, acl.dacl_present, &aces)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("kyubi-folders-{name}-{}", std::process::id()));
            let _before = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("a directory");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _removed = std::fs::remove_dir_all(&self.0);
        }
    }

    fn checked(dir: &Path) -> Result<Option<&'static str>, String> {
        check_one(dir, kyubi_platform::set_owner_only)
    }

    /// A folder as any program makes it is mended once, and right from then
    /// on, with whatever is made inside.
    #[test]
    fn a_folder_open_to_others_is_mended() {
        let dir = TempDir::new("mended");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let open = std::fs::Permissions::from_mode(0o777);
            std::fs::set_permissions(&dir.0, open).expect("opened to all");
        }
        assert_eq!(checked(&dir.0), Ok(Some("mended")));
        assert_eq!(checked(&dir.0), Ok(None));
    }

    #[test]
    fn a_folder_that_is_not_there_is_no_reason_to_stop() {
        let dir = TempDir::new("missing");
        assert_eq!(checked(&dir.0.join("none")), Ok(None));
    }

    /// Where the change fails, others who read are lived with, and others who
    /// write are not.
    #[cfg(unix)]
    #[test]
    fn a_folder_that_cannot_be_mended() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = TempDir::new("stuck");
        let fails = |_: &Path| Err(io::Error::from(io::ErrorKind::PermissionDenied));
        let set = |mode| {
            std::fs::set_permissions(&dir.0, std::fs::Permissions::from_mode(mode)).expect("set");
        };
        set(0o755);
        assert_eq!(check_one(&dir.0, fails), Ok(Some("exposed")));
        set(0o775);
        let refused = check_one(&dir.0, fails).expect_err("others write there");
        assert!(refused.contains("could not close it"), "{refused}");
        // A drive that keeps no modes says yes and does nothing.
        assert_eq!(check_one(&dir.0, |_| Ok(())), Ok(Some("unprotected")));
    }
}
