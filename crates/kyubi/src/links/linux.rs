// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a Linux desktop is told of the links that Kyubi opens
//! ([D712](../../../../docs/architecture.md#decision-records)): the user's
//! `kyubi-links.desktop`, and Kyubi's name in the user's `mimeapps.list`.
//!
//! The core says whose each entry is, what to do with it and how the lines
//! of the list change (`kyubi_core::link_registration`, `link_command` and
//! `link_list`). This reads the files, asks, and writes what differs. In
//! doubt, as with a file that cannot be read, another program is there, and
//! nothing of it is changed.

use std::ffi::OsStr;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use kyubi_core::link_command::link_desktop_file;
use kyubi_core::link_list::{
    DESKTOP_FILE, LinkList, LinkScheme, ListEdit, another_in_desktop_file, another_in_list, edited,
    listed, put_in, take_out,
};
use kyubi_core::link_registration::{
    Entry, EntryName, Held, Registrar, Step, register_program, register_scheme, whose,
};
use kyubi_ui::link_types::{LinkType, LinkTypes};

use super::{Told, Wants};

/// The user's list of what opens what, and the end of the names of those
/// that a desktop brings (`gnome-mimeapps.list`).
const LIST: &str = "mimeapps.list";

/// The older lists of the same form, which some programs still read.
const OLD_LISTS: [&str; 2] = ["defaults.list", "mimeinfo.cache"];

/// How deep a folder of desktop files is searched.
const DEEP: usize = 8;

/// Where a desktop looks, by the
/// [specification](https://specifications.freedesktop.org/mime-apps-spec/latest/).
#[derive(Clone, Debug)]
pub(crate) struct Places {
    /// The user's settings folder: `$XDG_CONFIG_HOME`.
    config: PathBuf,
    /// The user's data folder: `$XDG_DATA_HOME`.
    data: PathBuf,
    /// The system's settings folders, and its data folders.
    configs: Vec<PathBuf>,
    datas: Vec<PathBuf>,
}

impl Places {
    /// Those of this user, none where they have no home.
    pub(crate) fn of_user() -> Option<Self> {
        let base = directories::BaseDirs::new()?;
        let list = |name: &str, usual: &[&str]| -> Vec<PathBuf> {
            let given = std::env::var_os(name).unwrap_or_default();
            // The specification has a path that is not absolute ignored.
            let folders: Vec<PathBuf> = std::env::split_paths(&given)
                .filter(|dir| dir.is_absolute())
                .collect();
            if folders.is_empty() {
                usual.iter().map(PathBuf::from).collect()
            } else {
                folders
            }
        };
        Some(Self {
            config: base.config_dir().to_path_buf(),
            data: base.data_dir().to_path_buf(),
            configs: list("XDG_CONFIG_DIRS", &["/etc/xdg"]),
            datas: list("XDG_DATA_DIRS", &["/usr/local/share", "/usr/share"]),
        })
    }

    /// The user's own list, the only one that is written.
    fn list(&self) -> PathBuf {
        self.config.join(LIST)
    }

    /// Kyubi's own desktop file.
    fn desktop_file(&self) -> PathBuf {
        self.data.join("applications").join(DESKTOP_FILE)
    }

    /// Whether another program is named for `scheme`, by whatever file.
    fn another(&self, scheme: LinkScheme) -> bool {
        let configs = std::iter::once(&self.config).chain(&self.configs);
        let datas = std::iter::once(&self.data).chain(&self.datas);
        let own = self.desktop_file();
        configs
            .map(|dir| (dir.clone(), 0))
            .chain(datas.map(|dir| (dir.join("applications"), DEEP)))
            .any(|(dir, deep)| another_under(&dir, deep, &own, scheme))
    }
}

/// Whether a file in `dir`, or in a folder `deep` below it at most, names
/// another program for `scheme`. What cannot be read may.
fn another_under(dir: &Path, deep: usize, own: &Path, scheme: LinkScheme) -> bool {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => return !is_absent(&e),
    };
    entries.into_iter().any(|entry| {
        let Ok(entry) = entry else {
            return true;
        };
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let list = name.ends_with(LIST) || OLD_LISTS.contains(&name.as_ref());
        let desktop = deep > 0 && path.extension() == Some(OsStr::new("desktop"));
        if (list || desktop) && path != own {
            // To read a pipe is to wait for whoever writes to it.
            return match std::fs::metadata(&path).and_then(|about| {
                if about.is_file() || about.is_dir() {
                    std::fs::read(&path)
                } else {
                    Err(io::ErrorKind::InvalidInput.into())
                }
            }) {
                Ok(bytes) => {
                    let text = String::from_utf8_lossy(&bytes);
                    let lines: Vec<&str> = text.split('\n').collect();
                    if list {
                        another_in_list(&lines, scheme)
                    } else {
                        another_in_desktop_file(&lines, scheme)
                    }
                }
                // A link to a file that is gone names nothing.
                Err(e) => !is_absent(&e) && !path.is_dir(),
            };
        }
        deep > 0 && path.is_dir() && another_under(&path, deep - 1, own, scheme)
    })
}

/// Whether there is nothing at a path that was to be read.
fn is_absent(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}

/// What stands at a path of the user's own.
enum Found {
    Nothing,
    Text(String),
    /// A link to another file.
    Link,
    /// What cannot be read as text.
    Unknown,
}

impl Found {
    fn at(path: &Path) -> Self {
        match std::fs::symlink_metadata(path) {
            Err(e) if is_absent(&e) => Self::Nothing,
            Ok(about) if about.is_symlink() => Self::Link,
            Ok(about) if about.is_file() => {
                std::fs::read_to_string(path).map_or(Self::Unknown, Self::Text)
            }
            _ => Self::Unknown,
        }
    }

    fn held(&self) -> Held<'_> {
        match self {
            Self::Nothing => Held::Missing,
            Self::Text(text) => Held::Text { text },
            Self::Link => Held::Symlink,
            Self::Unknown => Held::Unknown,
        }
    }
}

/// Makes what the desktop has agree with `wants`, for the Kyubi whose program
/// is `program`, and says what came of it.
pub(super) fn register(places: &Places, program: Option<&str>, wants: Wants) -> Told {
    let list_at = places.list();
    let list = Found::at(&list_at);
    let file = program.and_then(link_desktop_file);
    let who = Registrar {
        changeable: matches!(list, Found::Nothing | Found::Text(_)),
        command: file.is_some(),
        ..wants.who
    };
    let text = match &list {
        Found::Text(text) => text.as_str(),
        _ => "",
    };
    let own_at = places.desktop_file();
    let own = Found::at(&own_at);
    let own = whose(EntryName::DesktopFile, own.held(), file.as_deref(), None);
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    let mut told = |wanted: bool, scheme: LinkScheme| {
        let entry = |lines: &[String], list| listed(&borrowed(lines), list, scheme);
        let steps = register_scheme(
            who,
            wanted,
            own,
            entry(&lines, LinkList::Added),
            entry(&lines, LinkList::Default),
            // What is off is taken back whoever else is there.
            wanted && places.another(scheme),
        );
        for (step, list) in [
            (steps.choice, LinkList::Added),
            (steps.opener, LinkList::Default),
        ] {
            let edit = match step {
                Step::Keep => ListEdit::Keep,
                Step::Write => put_in(&borrowed(&lines), list, scheme),
                Step::Remove => take_out(&borrowed(&lines), list, scheme),
            };
            if !matches!(edit, ListEdit::Keep) {
                lines = edited(&borrowed(&lines), edit);
            }
        }
        if !wanted {
            LinkType::Off
        } else if !who.command {
            LinkType::NoCommand
        } else if !who.changeable || own == Entry::Other {
            LinkType::SystemDecides
        } else if steps.other_opens {
            LinkType::Another
        } else if entry(&lines, LinkList::Default) == Entry::Right {
            LinkType::Opens
        } else {
            LinkType::Another
        }
    };
    let types = LinkTypes {
        matrix: told(wants.matrix, LinkScheme::Matrix),
        kyubi: told(wants.kyubi, LinkScheme::Kyubi),
    };
    let step = register_program(who, wants.matrix, wants.kyubi, own);
    let after = lines.join("\n");
    let changed = after != text;
    let write_list = || {
        if changed {
            replace(&list_at, &after, text)
        } else {
            Ok(())
        }
    };
    // What the list leads to is there before the list says so, and goes after.
    let done = match (step, &file) {
        (Step::Write, Some(file)) => write(&own_at, file, || Ok(())).and_then(|()| write_list()),
        (Step::Remove, _) => write_list().and_then(|()| std::fs::remove_file(&own_at)),
        _ => write_list(),
    };
    Told {
        types,
        changed: changed || !matches!(step, Step::Keep),
        done,
    }
}

fn borrowed(lines: &[String]) -> Vec<&str> {
    lines.iter().map(String::as_str).collect()
}

/// Writes `text` as the whole of `path`, or nothing of it, where `still` says
/// at the last moment that it may.
fn write(path: &Path, text: &str, still: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(dir)?;
    let mut new = tempfile_in(dir)?;
    // Before there is anything to read in it.
    if let Ok(about) = std::fs::metadata(path) {
        new.1.set_permissions(about.permissions())?;
    }
    new.1.write_all(text.as_bytes())?;
    new.1.sync_all()?;
    still()?;
    std::fs::rename(&new.0.0, path)
}

/// As [`write()`], where `path` still holds `before`: another program may have
/// changed the list since it was read.
fn replace(path: &Path, text: &str, before: &str) -> io::Result<()> {
    write(path, text, || {
        let same = match Found::at(path) {
            Found::Nothing => before.is_empty(),
            Found::Text(now) => now == before,
            Found::Link | Found::Unknown => false,
        };
        if same {
            Ok(())
        } else {
            Err(io::Error::other("the list has changed meanwhile"))
        }
    })
}

/// A file that goes when this is dropped, unless it was renamed.
struct Passing(PathBuf);

impl Drop for Passing {
    fn drop(&mut self) {
        let _renamed = std::fs::remove_file(&self.0);
    }
}

/// A new file in `dir` that no program looks at.
fn tempfile_in(dir: &Path) -> io::Result<(Passing, std::fs::File)> {
    let path = dir.join(format!(".kyubi-links-{}.new", std::process::id()));
    let _left = std::fs::remove_file(&path);
    let file = std::fs::File::options()
        .write(true)
        .create_new(true)
        .open(&path)?;
    Ok((Passing(path), file))
}

#[cfg(test)]
mod tests {
    use kyubi_core::dirs::RootSource;
    use kyubi_core::link_command::LinkSystem;

    use super::*;

    const PROGRAM: &str = "/opt/a b/kyubi";

    fn places(name: &str) -> Places {
        let root = std::env::temp_dir().join(format!("kyubi-links-{name}-{}", std::process::id()));
        let _clean = std::fs::remove_dir_all(&root);
        let places = Places {
            config: root.join("config"),
            data: root.join("data"),
            configs: vec![root.join("etc")],
            datas: vec![root.join("share")],
        };
        for dir in [&places.config, &places.configs[0]] {
            std::fs::create_dir_all(dir).expect("a folder");
        }
        for dir in [&places.data, &places.datas[0]] {
            std::fs::create_dir_all(dir.join("applications")).expect("a folder");
        }
        places
    }

    fn wants(matrix: bool, kyubi: bool) -> Wants {
        Wants {
            matrix,
            kyubi,
            who: Registrar {
                system: LinkSystem::Linux,
                source: RootSource::PlatformDefaults,
                automation: false,
                changeable: true,
                command: true,
            },
        }
    }

    fn run(places: &Places, matrix: bool, kyubi: bool) -> (LinkTypes, bool) {
        let told = register(places, Some(PROGRAM), wants(matrix, kyubi));
        told.done.expect("it is written");
        (told.types, told.changed)
    }

    fn list(places: &Places) -> Option<String> {
        std::fs::read_to_string(places.list()).ok()
    }

    /// Turned on and off again: what the desktop reads is there, nothing is
    /// written twice, and the user's own lines are left as they were.
    #[test]
    fn what_is_turned_on_is_taken_back() {
        let places = places("back");
        let own = "[Default Applications]\ntext/html=web.desktop\n# mine\r\n";
        std::fs::write(places.list(), own).expect("the user's list");
        assert_eq!(
            run(&places, false, false),
            (LinkTypes::default(), false),
            "off, nothing is touched"
        );
        assert!(!places.desktop_file().exists());
        let both = LinkTypes {
            matrix: LinkType::Opens,
            kyubi: LinkType::Opens,
        };
        assert_eq!(run(&places, true, true), (both, true));
        let file = std::fs::read_to_string(places.desktop_file()).expect("the entry");
        assert!(
            file.contains("Exec=\"/opt/a b/kyubi\" --open-link %u\n"),
            "{file}"
        );
        assert!(!file.contains("MimeType"), "{file}");
        let now = list(&places).expect("the list");
        for scheme in ["matrix", "kyubi"] {
            let line = format!("x-scheme-handler/{scheme}=kyubi-links.desktop");
            assert_eq!(now.matches(&line).count(), 2, "{now}");
        }
        assert!(now.contains("text/html=web.desktop\n# mine\r\n"), "{now}");
        assert_eq!(
            run(&places, true, true),
            (both, false),
            "it is there already"
        );

        // One stays while the other goes.
        assert!(run(&places, false, true).1);
        assert!(places.desktop_file().exists());
        assert!(run(&places, false, false).1);
        assert!(!places.desktop_file().exists());
        let left = list(&places).expect("the list");
        assert!(!left.contains("kyubi"), "{left}");
        assert!(left.starts_with(own), "{left}");
        let strays = std::fs::read_dir(&places.config)
            .expect("the folder")
            .count();
        assert_eq!(strays, 1, "no file is left behind");
    }

    /// A Kyubi that was moved writes its new path.
    #[test]
    fn a_moved_program_is_written_anew() {
        let places = places("moved");
        assert!(run(&places, true, false).1);
        let told = register(&places, Some("/new/kyubi"), wants(true, false));
        told.done.expect("it is written");
        assert!(told.changed);
        let file = std::fs::read_to_string(places.desktop_file()).expect("the entry");
        assert!(
            file.contains("/new/kyubi") && !file.contains("/opt"),
            "{file}"
        );
    }

    /// Wherever another program is named, Kyubi adds itself to nothing.
    #[test]
    fn another_program_keeps_its_links() {
        type At = fn(&Places) -> PathBuf;
        let named = "[Desktop Entry]\nType=Application\nMimeType=x-scheme-handler/matrix;\n";
        let listed = "[Added Associations]\nx-scheme-handler/matrix=other.desktop;\n";
        let cases: [(&str, At, &str); 6] = [
            ("mine", |p| p.data.join("applications/other.desktop"), named),
            (
                "deep",
                |p| p.datas[0].join("applications/kde/other.desktop"),
                named,
            ),
            ("own-list", |p| p.config.join("gnome-mimeapps.list"), listed),
            ("etc", |p| p.configs[0].join("mimeapps.list"), listed),
            (
                "old",
                |p| p.datas[0].join("applications/defaults.list"),
                listed,
            ),
            ("list", Places::list, listed),
        ];
        for (name, at, text) in cases {
            let places = places(name);
            let at = at(&places);
            std::fs::create_dir_all(at.parent().expect("a folder")).expect("it is made");
            std::fs::write(&at, text).expect("another's file");
            let (types, _) = run(&places, true, true);
            assert_eq!(types.matrix, LinkType::Another, "{name}");
            assert_eq!(types.kyubi, LinkType::Opens, "{name}");
            let list = list(&places).expect("the list");
            assert!(!list.contains("matrix=kyubi"), "{name}: {list}");
            if at != places.list() {
                assert_eq!(std::fs::read_to_string(&at).expect("it is there"), text);
            }
            assert!(run(&places, false, false).1);
        }
    }

    /// A list that somebody else has written meanwhile stays as they wrote it,
    /// and no file is left behind.
    #[test]
    fn a_list_that_changed_is_not_written_over() {
        let places = places("changed");
        std::fs::write(places.list(), "theirs").expect("the list");
        replace(&places.list(), "ours", "before").expect_err("it has changed");
        assert_eq!(list(&places).as_deref(), Some("theirs"));
        replace(&places.list(), "ours", "theirs").expect("it is as it was read");
        assert_eq!(list(&places).as_deref(), Some("ours"));
        let files = std::fs::read_dir(&places.config).expect("the folder");
        assert_eq!(files.count(), 1);
    }

    /// Nobody writes to this pipe, and nothing waits for them.
    #[test]
    fn a_pipe_among_the_desktop_files_is_not_read() {
        let places = places("pipe");
        let made = std::process::Command::new("mkfifo")
            .arg(places.data.join("applications/other.desktop"))
            .status();
        assert!(made.is_ok_and(|made| made.success()), "a pipe");
        let (types, _) = run(&places, true, false);
        assert_eq!(types.matrix, LinkType::Another, "in doubt, another's");
    }

    /// A list that is a link to another file, or no text, is not the user's
    /// to have changed, and neither is a desktop file that is a link.
    #[test]
    fn what_is_not_plainly_the_users_is_left_alone() {
        let linked = places("linked");
        let real = linked.config.join("real");
        std::fs::write(&real, "[Default Applications]\n").expect("a file");
        std::os::unix::fs::symlink(&real, linked.list()).expect("a link");
        let odd = places("odd");
        std::fs::write(odd.list(), b"[Default Applications]\n\xFF\n").expect("no text");
        let entry = places("entry");
        std::os::unix::fs::symlink(&real, entry.desktop_file()).expect("a link");
        for places in [linked, odd, entry] {
            let before = std::fs::read(places.list()).ok();
            let (types, changed) = run(&places, true, true);
            assert_eq!(types.matrix, LinkType::SystemDecides);
            assert!(!changed);
            assert_eq!(std::fs::read(places.list()).ok(), before);
            assert!(!run(&places, false, false).1);
        }
        assert_eq!(
            std::fs::read_to_string(real).expect("it is there"),
            "[Default Applications]\n"
        );
    }

    /// Without a command nothing is registered, and what an earlier program
    /// wrote goes.
    #[test]
    fn a_path_that_cannot_be_written_registers_nothing() {
        let places = places("path");
        assert!(run(&places, true, true).1);
        for program in [None, Some("/with=sign/kyubi"), Some("relative/kyubi")] {
            let told = register(&places, program, wants(true, true));
            told.done.expect("it is written");
            assert_eq!(told.types.matrix, LinkType::NoCommand);
            assert!(!places.desktop_file().exists());
            assert!(!list(&places).unwrap_or_default().contains("kyubi"));
        }
    }

    /// Neither an automation session nor a data directory of its own writes.
    #[test]
    fn one_that_takes_no_part_writes_nothing() {
        for who in [
            Registrar {
                automation: true,
                ..wants(true, true).who
            },
            Registrar {
                source: RootSource::Flag,
                ..wants(true, true).who
            },
        ] {
            let places = places("part");
            let told = register(
                &places,
                Some(PROGRAM),
                Wants {
                    who,
                    ..wants(true, true)
                },
            );
            told.done.expect("there is nothing to do");
            assert!(!told.changed);
            assert!(!places.desktop_file().exists() && list(&places).is_none());
        }
    }

    /// A list that another program wrote meanwhile is not written over.
    #[test]
    fn a_list_changed_meanwhile_is_not_overwritten() {
        let places = places("meanwhile");
        std::fs::write(places.list(), "theirs").expect("the list");
        replace(&places.list(), "ours", "read before").expect_err("it has changed");
        replace(&places.list(), "ours", "").expect_err("it is there now");
        assert_eq!(list(&places).as_deref(), Some("theirs"));
    }
}
