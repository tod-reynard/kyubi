// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The browsers of a freedesktop system: the entries that take `https` links
//! ([Desktop Entry Specification 1.5](https://specifications.freedesktop.org/desktop-entry-spec/1.5/)),
//! which of them the user made the default
//! ([MIME Applications 1.0.1](https://specifications.freedesktop.org/mime-apps-spec/1.0.1/)),
//! and their icons in the `hicolor` theme. Parsing file formats is EX-5.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[cfg(all(unix, not(target_os = "macos")))]
use super::unpacked_in;
use super::{Arg, FoundBrowser, IconAt, family, tor_browser_of};

/// The type whose handlers are browsers.
const HTTPS: &str = "x-scheme-handler/https";

/// What is read of a desktop entry.
#[derive(Debug, Default, PartialEq, Eq)]
struct Entry {
    name: String,
    exec: String,
    try_exec: Option<String>,
    icon: Option<String>,
    takes_https: bool,
    hidden: bool,
}

/// The value of `key` in the group `group` of a file of groups and keys.
fn value<'a>(text: &'a str, group: &str, key: &str) -> Option<&'a str> {
    let mut here = false;
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            here = name == group;
        } else if here
            && let Some((found, value)) = line.split_once('=')
            && found.trim_end() == key
        {
            return Some(value.trim_start());
        }
    }
    None
}

/// A value of the type string, with its escapes read.
fn string(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') | None => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
        }
    }
    out
}

impl Entry {
    fn read(text: &str) -> Option<Self> {
        let get = |key| value(text, "Desktop Entry", key);
        let is = |key| get(key) == Some("true");
        if get("Type") != Some("Application") {
            return None;
        }
        Some(Self {
            name: string(get("Name")?),
            exec: string(get("Exec")?),
            try_exec: get("TryExec").map(string),
            icon: get("Icon").map(string),
            takes_https: get("MimeType")
                .is_some_and(|types| types.split(';').any(|t| t.trim() == HTTPS)),
            hidden: is("Hidden") || is("NoDisplay"),
        })
    }
}

/// The words of an `Exec` line, unquoted: `"` quotes, and a backslash in
/// quotes stands before a character that is meant as it is. `None` where a
/// quote is not closed.
fn words(exec: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            '\\' if quoted => word.get_or_insert_default().push(chars.next()?),
            ' ' | '\t' if !quoted => words.extend(word.take()),
            c => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word.take());
    (!quoted).then_some(words)
}

/// The program and the arguments of an `Exec` line, with the address where
/// its field code stands, or last where it has none. The argument for a
/// private window stands before the address, and before the `@@u` with which
/// Flatpak marks one.
fn command(exec: &str) -> Option<(PathBuf, Vec<Arg>)> {
    let mut words = words(exec)?.into_iter();
    let program = PathBuf::from(words.next()?);
    let mut args: Vec<Arg> = Vec::new();
    let mut placed = false;
    for word in words {
        match word.as_str() {
            "%u" | "%U" | "%f" | "%F" if !placed => {
                placed = true;
                let marked = args.last() == Some(&Arg::Text("@@u".into()));
                let at = args.len() - usize::from(marked);
                args.insert(at, Arg::Private);
                args.push(Arg::Address);
            }
            // Other field codes, such as the entry's icon, are left out.
            code if code.len() == 2 && code.starts_with('%') && code != "%%" => {}
            _ => args.push(Arg::Text(OsString::from(word.replace("%%", "%")))),
        }
    }
    if !placed {
        args.extend([Arg::Private, Arg::Address]);
    }
    Some((program, args))
}

/// The names an entry's program goes by: that of its file, leaving out what
/// only starts another program, and the entry's own.
fn names<'a>(program: &'a Path, id: &'a str) -> Vec<&'a str> {
    program
        .file_name()
        .and_then(|name| name.to_str())
        .into_iter()
        .chain([id])
        .collect()
}

/// The absolute folders a variable lists, or `otherwise`.
#[cfg(all(unix, not(target_os = "macos")))]
fn listed(variable: &str, otherwise: &str) -> Vec<PathBuf> {
    let set = std::env::var_os(variable).filter(|v| !v.is_empty());
    std::env::split_paths(&set.unwrap_or_else(|| otherwise.into()))
        .filter(|p| p.is_absolute())
        .collect()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn home() -> Option<PathBuf> {
    std::env::home_dir().filter(|p| p.is_absolute())
}

/// The folders of data, the user's first: the specification's, and where
/// Flatpak and Snap put their entries, which not every session names.
#[cfg(all(unix, not(target_os = "macos")))]
fn data_folders() -> Vec<PathBuf> {
    let home = home();
    let own = home.as_deref().map(|h| h.join(".local/share"));
    let mut all = listed(
        "XDG_DATA_HOME",
        own.as_deref().and_then(Path::to_str).unwrap_or_default(),
    );
    all.extend(home.map(|h| h.join(".local/share/flatpak/exports/share")));
    all.extend(listed("XDG_DATA_DIRS", "/usr/local/share:/usr/share"));
    all.push("/var/lib/flatpak/exports/share".into());
    all.push("/var/lib/snapd/desktop".into());
    let mut seen = std::collections::BTreeSet::new();
    all.retain(|folder| seen.insert(folder.clone()));
    all
}

/// The entries of the system that take `https` links.
#[cfg(all(unix, not(target_os = "macos")))]
pub(super) fn registered() -> Vec<FoundBrowser> {
    let data = data_folders();
    let home = home();
    let own = home.as_deref().map(|h| h.join(".config"));
    let mut config = listed(
        "XDG_CONFIG_HOME",
        own.as_deref().and_then(Path::to_str).unwrap_or_default(),
    );
    config.extend(listed("XDG_CONFIG_DIRS", "/etc/xdg"));
    let desktops = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    browsers_in(&data, &config, &desktops.to_lowercase())
}

/// The browsers whose entries are in `data`. The first entry of a name
/// counts, also where it hides the browser.
fn browsers_in(data: &[PathBuf], config: &[PathBuf], desktops: &str) -> Vec<FoundBrowser> {
    let default = default_entry(data, config, desktops);
    let mut seen = std::collections::BTreeSet::new();
    let mut found = Vec::new();
    for folder in data {
        let mut entries: Vec<(String, PathBuf)> = Vec::new();
        entries_in(&folder.join("applications"), "", &mut entries);
        entries.sort();
        for (id, path) in entries {
            if !seen.insert(id.clone()) {
                continue;
            }
            let entry = std::fs::read_to_string(&path)
                .ok()
                .and_then(|text| Entry::read(&text));
            if let Some(entry) = entry
                && entry.takes_https
                && !entry.hidden
                && entry.try_exec.as_deref().is_none_or(is_there)
                && let Some((program, args)) = command(&entry.exec)
            {
                let system = default.as_deref() == Some(id.as_str());
                // A link to it in a folder of programs is followed.
                let absolute = program.is_absolute().then_some(&program);
                let real = absolute.and_then(|program| program.canonicalize().ok());
                if let Some(tor) = real.as_deref().and_then(tor_browser_of) {
                    found.push(FoundBrowser { system, ..tor });
                    continue;
                }
                found.push(FoundBrowser {
                    system,
                    family: family(&names(&program, &id)),
                    icon: entry.icon.and_then(|icon| icon_file(&icon, data)),
                    name: entry.name,
                    id,
                    program,
                    args,
                });
            }
        }
    }
    found
}

/// The entries in `folder` and one folder below it, each with its name: the
/// path below `applications`, with `-` for `/` and without `.desktop`.
fn entries_in(folder: &Path, before: &str, entries: &mut Vec<(String, PathBuf)>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let file = entry.file_name();
        let Some(name) = file.to_str() else {
            continue;
        };
        if let Some(name) = name.strip_suffix(".desktop") {
            entries.push((format!("{before}{name}"), path));
        } else if before.is_empty() && path.is_dir() {
            entries_in(&path, &format!("{name}-"), entries);
        }
    }
}

/// The entry the system opens `https` links with: the first that is there,
/// in the order the specification reads the lists.
fn default_entry(data: &[PathBuf], config: &[PathBuf], desktops: &str) -> Option<String> {
    let mut lists = Vec::new();
    let files: Vec<String> = desktops
        .split(':')
        .filter(|d| !d.is_empty() && !d.contains('/'))
        .map(|d| format!("{d}-mimeapps.list"))
        .chain(["mimeapps.list".to_owned()])
        .collect();
    for folder in config {
        lists.extend(files.iter().map(|file| folder.join(file)));
    }
    for folder in data {
        lists.extend(files.iter().map(|f| folder.join("applications").join(f)));
    }
    lists
        .iter()
        .filter_map(|list| std::fs::read_to_string(list).ok())
        .find_map(|text| {
            value(&text, "Default Applications", HTTPS)?
                .split(';')
                .filter_map(|id| id.trim().strip_suffix(".desktop"))
                .find(|id| is_installed(id, data))
                .map(str::to_owned)
        })
}

fn is_installed(id: &str, data: &[PathBuf]) -> bool {
    data.iter().any(|folder| {
        let folder = folder.join("applications");
        folder.join(format!("{id}.desktop")).is_file()
            || id.split_once('-').is_some_and(|(below, rest)| {
                folder.join(below).join(format!("{rest}.desktop")).is_file()
            })
    })
}

/// Whether a program is there: by its path, or by its name in `PATH`.
fn is_there(program: &str) -> bool {
    if program.contains('/') {
        return super::is_program(Path::new(program));
    }
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|folder| super::is_program(&folder.join(program)))
    })
}

/// The file of an entry's icon: its path, or its name in the `hicolor` theme,
/// where every application puts one, in a size that is drawn well at 32 to 64
/// pixels, or in the folder used before there were themes.
fn icon_file(icon: &str, data: &[PathBuf]) -> Option<IconAt> {
    let path = Path::new(icon);
    if path.is_absolute() {
        return Some(IconAt::File(path.to_owned()));
    }
    if icon.contains('/') {
        return None;
    }
    let sizes = [
        "128x128", "96x96", "64x64", "256x256", "scalable", "48x48", "512x512", "32x32",
    ];
    for size in sizes {
        for folder in data {
            let folder = folder.join("icons/hicolor").join(size).join("apps");
            for ending in ["png", "svg"] {
                let file = folder.join(format!("{icon}.{ending}"));
                if file.is_file() {
                    return Some(IconAt::File(file));
                }
            }
        }
    }
    data.iter()
        .flat_map(|folder| {
            ["png", "svg"].map(|e| folder.join("pixmaps").join(format!("{icon}.{e}")))
        })
        .find(|file| file.is_file())
        .map(IconAt::File)
}

/// Where Tor Browser may be unpacked: the user's own folders, where
/// `torbrowser-launcher` puts it, as a package and as a Flatpak, and `/opt`.
#[cfg(all(unix, not(target_os = "macos")))]
pub(super) fn tor_places() -> Vec<PathBuf> {
    let mut parents = Vec::new();
    if let Some(home) = home() {
        for below in [
            ".local/share/torbrowser/tbb/x86_64",
            ".local/share/torbrowser/tbb/aarch64",
            ".var/app/org.torproject.torbrowser-launcher/data/torbrowser/tbb/x86_64",
            ".var/app/org.torproject.torbrowser-launcher/data/torbrowser/tbb/aarch64",
            "",
            "Applications",
            "Apps",
            "apps",
            "bin",
            ".local/share",
            ".local/opt",
            "Desktop",
            "Downloads",
        ] {
            parents.push(home.join(below));
        }
    }
    parents.push("/opt".into());
    unpacked_in(parents)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Arg {
        Arg::Text(text.into())
    }

    #[test]
    fn an_exec_line_gives_the_address_its_place() {
        let of = |exec| command(exec).unwrap();
        assert_eq!(
            of("/usr/lib/firefox/firefox %u"),
            (
                PathBuf::from("/usr/lib/firefox/firefox"),
                vec![Arg::Private, Arg::Address]
            )
        );
        assert_eq!(
            of("/usr/bin/flatpak run --command=firefox --file-forwarding org.mozilla.firefox @@u %u @@").1,
            [
                text("run"),
                text("--command=firefox"),
                text("--file-forwarding"),
                text("org.mozilla.firefox"),
                Arg::Private,
                text("@@u"),
                Arg::Address,
                text("@@"),
            ]
        );
        assert_eq!(
            of("env A=1 \"/a b/web \\\"x\\\"\" --name %c --class=a%%b").1,
            [
                text("A=1"),
                text("/a b/web \"x\""),
                text("--name"),
                text("--class=a%b"),
                Arg::Private,
                Arg::Address,
            ]
        );
        assert_eq!(command("\"open"), None);
        assert_eq!(command(""), None);
    }

    #[test]
    fn an_entry_is_read_from_its_own_group() {
        let entry = Entry::read(
            "# x\n[Desktop Entry]\nType=Application\nName=Web\\sBrowser\nName[de]=Netz\n\
             Exec=web %U\nMimeType=text/html;x-scheme-handler/https;\n\n\
             [Desktop Action new]\nName=Other\nExec=other\n",
        )
        .unwrap();
        assert_eq!(entry.name, "Web Browser");
        assert_eq!(entry.exec, "web %U");
        assert!(entry.takes_https && !entry.hidden);
        assert_eq!(
            Entry::read("[Desktop Entry]\nType=Link\nName=a\nExec=a"),
            None
        );
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn entry(name: &str, more: &str) -> String {
        format!(
            "[Desktop Entry]\nType=Application\nName={name}\nExec=/x/{name} %u\n\
             MimeType=x-scheme-handler/https;\n{more}"
        )
    }

    #[test]
    fn the_users_entries_come_first_and_the_default_is_marked() {
        let root = std::env::temp_dir().join(format!("kyubi-browsers-{}", std::process::id()));
        let (own, all, config) = (root.join("own"), root.join("all"), root.join("config"));
        let at = |folder: &Path, name: &str| folder.join("applications").join(name);
        write(&at(&own, "firefox.desktop"), &entry("mine", "Icon=web\n"));
        write(&at(&own, "gone.desktop"), &entry("gone", "Hidden=true\n"));
        write(&at(&all, "firefox.desktop"), &entry("theirs", ""));
        write(&at(&all, "gone.desktop"), &entry("gone", ""));
        write(&at(&all, "kde/konq.desktop"), &entry("konq", ""));
        write(
            &at(&all, "try.desktop"),
            &entry("try", "TryExec=/no/such\n"),
        );
        write(
            &at(&all, "editor.desktop"),
            "[Desktop Entry]\nType=Application\nName=e\nExec=e\nMimeType=text/html;\n",
        );
        write(&all.join("icons/hicolor/48x48/apps/web.png"), "");
        write(&all.join("icons/hicolor/128x128/apps/web.png"), "");
        write(
            &config.join("mimeapps.list"),
            "[Default Applications]\nx-scheme-handler/https=missing.desktop;kde-konq.desktop;\n",
        );
        let data = [own, all.clone()];
        let found = browsers_in(&data, &[config], "a:b");
        std::fs::remove_dir_all(&root).unwrap();
        let seen: Vec<_> = found
            .iter()
            .map(|b| (b.id.as_str(), b.name.as_str(), b.system))
            .collect();
        assert_eq!(
            seen,
            [("firefox", "mine", false), ("kde-konq", "konq", true)]
        );
        assert_eq!(
            found.first().unwrap().icon,
            Some(IconAt::File(all.join("icons/hicolor/128x128/apps/web.png")))
        );
        assert!(found.first().unwrap().takes_private());
    }

    /// Tor Browser with an entry of its own is known by its files, through
    /// a link too, and is offered once beside what only has its name. On
    /// macOS, which has no such entries, its files lie in an application.
    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn a_registered_tor_browser_is_known_by_its_files() {
        use std::os::unix::fs::{PermissionsExt as _, symlink};
        let root = std::env::temp_dir().join(format!("kyubi-tor-entry-{}", std::process::id()));
        let inside = root.join("opt/tor-browser/Browser");
        let program = inside.join("start-tor-browser");
        std::fs::create_dir_all(inside.join("TorBrowser")).unwrap();
        write(
            &inside.join("application.ini"),
            "[App]\nRemotingName=Tor Browser\n",
        );
        write(&program, "");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::create_dir_all(root.join("bin")).unwrap();
        symlink(&program, root.join("bin/tor")).unwrap();
        let entries = root.join("data/applications");
        let started = |name: &str, program: &Path| {
            format!(
                "[Desktop Entry]\nType=Application\nName={name}\nExec={} %u\n\
                 MimeType=x-scheme-handler/https;\n",
                program.display()
            )
        };
        write(
            &entries.join("anon.desktop"),
            &started("Anon", &root.join("bin/tor")),
        );
        write(
            &entries.join("org.example.torbrowser-launcher.desktop"),
            &started("Launcher", Path::new("/x/launcher")),
        );
        write(
            &entries.join("tor-browser.desktop"),
            &started("Tor", Path::new("/x/script")),
        );
        write(&entries.join("web.desktop"), &entry("web", ""));
        write(
            &root.join("config/mimeapps.list"),
            "[Default Applications]\nx-scheme-handler/https=tor-browser.desktop;\n",
        );
        let found = browsers_in(&[root.join("data")], &[root.join("config")], "");
        let program = program.canonicalize().unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(found.len(), 4);
        let once = super::super::each_once(found);
        let seen: Vec<_> = once
            .iter()
            .map(|b| (b.id.as_str(), b.is_tor(), b.system))
            .collect();
        assert_eq!(seen, [("tor-browser", true, true), ("web", false, false)]);
        assert_eq!(once.first().unwrap().program, program);
    }
}
