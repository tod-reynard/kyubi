// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The browsers on this computer, and starting one with a link (D901, D902;
//! [verification.md, 158](../../../docs/verification.md#158-which-browser-a-link-opens-in)).
//!
//! [`find_browsers`] reads where the system keeps its list of browsers and
//! where Tor Browser is usually unpacked. It starts nothing and changes
//! nothing. Which browser gets a link is decided in `kyubi-core`'s
//! `link_browser`; [`FoundBrowser::open`] carries that out and is one of the
//! two calls that hand a link to a program (docs/implementation/rust.md,
//! Sanctioned sites).
//!
//! No text of this module names a path of the user's in an error.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
#[cfg(any(test, not(target_os = "macos")))]
use std::time::Duration;
use std::time::SystemTime;

#[cfg(any(test, all(unix, not(target_os = "macos"))))]
mod desktop;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

/// The name Tor Browser goes by in the settings, wherever it was found.
pub const TOR_BROWSER: &str = "tor-browser";

/// What tells browsers apart when one is started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    /// Tor Browser, known by its files (D901).
    Tor,
    /// A browser whose every window is private.
    Private,
    /// A browser that opens an address in a private window when this
    /// argument stands before it.
    Flag(&'static str),
    /// Any other.
    Other,
}

/// The argument for a private window, by what a program's or an entry's name
/// begins with. Read in each browser's own documentation or `--help` on
/// 2026-12-25: Firefox and what is built from it take `--private-window`,
/// Chromium and most of what is built from it `--incognito`.
const PRIVATE: &[(&str, Family)] = &[
    ("mullvad", Family::Private),
    ("net.mullvad", Family::Private),
    ("firefox", Family::Flag("--private-window")),
    ("org.mozilla.firefox", Family::Flag("--private-window")),
    ("librewolf", Family::Flag("--private-window")),
    ("io.gitlab.librewolf", Family::Flag("--private-window")),
    ("waterfox", Family::Flag("--private-window")),
    ("net.waterfox", Family::Flag("--private-window")),
    ("floorp", Family::Flag("--private-window")),
    ("one.ablaze.floorp", Family::Flag("--private-window")),
    ("zen", Family::Flag("--private-window")),
    ("app.zen_browser", Family::Flag("--private-window")),
    ("chrome", Family::Flag("--incognito")),
    ("google-chrome", Family::Flag("--incognito")),
    ("com.google.chrome", Family::Flag("--incognito")),
    ("chromium", Family::Flag("--incognito")),
    ("org.chromium", Family::Flag("--incognito")),
    ("ungoogled", Family::Flag("--incognito")),
    ("io.github.ungoogled", Family::Flag("--incognito")),
    ("brave", Family::Flag("--incognito")),
    ("com.brave", Family::Flag("--incognito")),
    ("vivaldi", Family::Flag("--incognito")),
    ("com.vivaldi", Family::Flag("--incognito")),
    ("msedge", Family::Flag("--inprivate")),
    ("microsoft-edge", Family::Flag("--inprivate")),
    ("com.microsoft.edge", Family::Flag("--inprivate")),
    ("opera", Family::Flag("--private")),
    ("com.opera", Family::Flag("--private")),
];

/// The family of a browser called by any of `names`: its program's file name
/// and the name of its entry.
fn family(names: &[&str]) -> Family {
    names
        .iter()
        .find_map(|name| {
            let name = name.to_lowercase();
            PRIVATE
                .iter()
                .find(|(start, _)| name.starts_with(start))
                .map(|(_, family)| *family)
        })
        .unwrap_or(Family::Other)
}

/// One argument a browser is started with.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Arg {
    /// This text.
    Text(OsString),
    /// The place of the argument for a private window, if one is wanted.
    Private,
    /// The address.
    Address,
}

/// Where a browser's icon is read from.
#[derive(Clone, Debug, PartialEq, Eq)]
enum IconAt {
    /// A picture file.
    #[cfg(any(test, all(unix, not(target_os = "macos"))))]
    File(PathBuf),
    /// The resources of a program, by the icon's number.
    #[cfg(windows)]
    Resource(PathBuf, i32),
    /// What the system draws for an application.
    #[cfg(target_os = "macos")]
    Application(PathBuf),
}

/// The form an icon's bytes have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconFormat {
    /// PNG.
    Png,
    /// SVG.
    Svg,
    /// TIFF.
    Tiff,
}

/// A browser's icon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserIcon {
    /// A picture as its file holds it.
    Encoded {
        /// The form of `bytes`.
        format: IconFormat,
        /// The file's bytes.
        bytes: Vec<u8>,
    },
    /// Pixels, four bytes each: blue, green, red and alpha, which the
    /// colours are not multiplied by; the top row first.
    Bgra {
        /// Pixels in a row.
        width: u32,
        /// Rows.
        height: u32,
        /// The pixels.
        pixels: Vec<u8>,
    },
}

/// The most bytes read of an icon's file.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
const ICON_BYTES: u64 = 4 << 20;

/// What is known of a Tor Browser that may already run (D902).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TorRunning {
    /// It does not run.
    No,
    /// It runs, and was started to take links.
    TakesLinks,
    /// It runs, and was not started to take links, as far as can be seen.
    TakesNone,
    /// The system does not say.
    Unknown,
}

/// A browser on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundBrowser {
    /// The name the settings know it by: its entry's name in the system's
    /// list, [`TOR_BROWSER`], or the path the user gave.
    pub id: String,
    /// Its name for a reader.
    pub name: String,
    /// Whether the system opens links with it.
    pub system: bool,
    program: PathBuf,
    args: Vec<Arg>,
    family: Family,
    icon: Option<IconAt>,
}

impl FoundBrowser {
    /// Whether it is Tor Browser, known by its files (D901).
    #[must_use]
    pub fn is_tor(&self) -> bool {
        self.family == Family::Tor
    }

    /// Whether every window it opens is private, so that there is nothing to
    /// choose.
    #[must_use]
    pub fn always_private(&self) -> bool {
        matches!(self.family, Family::Tor | Family::Private)
    }

    /// Whether Kyubi knows how to have it open an address in a private
    /// window.
    #[must_use]
    pub fn takes_private(&self) -> bool {
        matches!(self.family, Family::Flag(_))
    }

    /// Reads its icon. `None` where it has none, or none that can be read.
    #[must_use]
    pub fn icon(&self) -> Option<BrowserIcon> {
        match self.icon.as_ref()? {
            #[cfg(any(test, all(unix, not(target_os = "macos"))))]
            IconAt::File(path) => read_icon(path),
            #[cfg(windows)]
            IconAt::Resource(path, number) => crate::windows::icon_of(path, *number),
            #[cfg(target_os = "macos")]
            IconAt::Application(path) => macos::icon_of(path),
        }
    }

    /// Whether this Tor Browser runs, and takes links. `started` is when
    /// Kyubi last started it. Of any other browser the answer is
    /// [`TorRunning::Unknown`].
    #[must_use]
    pub fn running(&self, started: Option<SystemTime>) -> TorRunning {
        if !self.is_tor() {
            return TorRunning::Unknown;
        }
        #[cfg(target_os = "macos")]
        {
            // The system hands a link to the application, running or not.
            let _ = started;
            TorRunning::Unknown
        }
        #[cfg(not(target_os = "macos"))]
        {
            tor_lock(&self.program, started)
        }
    }

    /// Starts it with `address`, in a private window with `private` where it
    /// has them. The address is one argument of its own, and no shell reads
    /// it.
    ///
    /// # Errors
    ///
    /// [`io::ErrorKind::InvalidInput`] for an address that begins neither
    /// with `http://` nor with `https://`, which a browser could take for an
    /// option; and what the system says when the program does not start.
    pub fn open(&self, address: &str, private: bool) -> io::Result<()> {
        if !(address.starts_with("https://") || address.starts_with("http://")) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let args = self.arguments(address, private);
        let args: Vec<&OsStr> = args.iter().map(OsString::as_os_str).collect();
        // What an AppImage says of itself is not the browser's (D800).
        let hidden = ["APPDIR", "APPIMAGE", "ARGV0", "OWD"];
        let child = crate::spawn_detached(&self.program, &args, &hidden, None)?;
        #[cfg(unix)]
        reap(child);
        #[cfg(windows)]
        drop(child);
        Ok(())
    }

    /// What it is started with to open `address`.
    fn arguments(&self, address: &str, private: bool) -> Vec<OsString> {
        self.args
            .iter()
            .filter_map(|arg| match (arg, self.family) {
                (Arg::Text(text), _) => Some(text.clone()),
                (Arg::Address, _) => Some(address.into()),
                (Arg::Private, Family::Flag(flag)) if private => Some(flag.into()),
                (Arg::Private, _) => None,
            })
            .collect()
    }
}

/// Waits for `child` on a thread of its own, or it would stay in the
/// system's list of processes, ended, until Kyubi ends.
#[cfg(unix)]
fn reap(mut child: crate::DetachedChild) {
    // Without the thread the browser runs all the same.
    let _thread = std::thread::Builder::new()
        .name("browser".to_owned())
        .stack_size(64 << 10)
        .spawn(move || child.inner.wait());
}

/// Finds the browsers of this computer: those in the system's list, in its
/// order, and then Tor Browser. Reads files or the registry, so not for the
/// interface's thread.
#[must_use]
pub fn find_browsers() -> Vec<FoundBrowser> {
    #[cfg(windows)]
    let (mut found, places) = (windows::registered(), windows::tor_places());
    #[cfg(target_os = "macos")]
    let (mut found, places) = (macos::registered(), macos::tor_places());
    #[cfg(all(unix, not(target_os = "macos")))]
    let (mut found, places) = (desktop::registered(), desktop::tor_places());
    if !found.iter().any(FoundBrowser::is_tor)
        && let Some(tor) = places.iter().find_map(|place| tor_browser(place))
    {
        found.push(tor);
    }
    each_once(found)
}

/// `found` with every browser in it once. A Tor Browser known by its files
/// takes the place of the entries that only have its name, such as those of
/// a launcher or a script (D901): two of them would be offered otherwise,
/// one with a warning that it is not on Tor.
fn each_once(mut found: Vec<FoundBrowser>) -> Vec<FoundBrowser> {
    if found.iter().any(FoundBrowser::is_tor) {
        let system = found
            .iter()
            .any(|one| one.system && (one.is_tor() || named_tor_browser(one)));
        found.retain(|one| one.is_tor() || !named_tor_browser(one));
        for tor in found.iter_mut().filter(|one| one.is_tor()) {
            tor.system = system;
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    found.retain(|browser| seen.insert(browser.id.clone()));
    found
}

/// Whether `browser` calls itself Tor Browser, which proves nothing.
fn named_tor_browser(browser: &FoundBrowser) -> bool {
    let is = |name: &str| {
        let letters = name.chars().filter(|c| c.is_ascii_alphabetic());
        let letters: String = letters.map(|c| c.to_ascii_lowercase()).collect();
        letters.starts_with("torbrowser")
    };
    is(&browser.name) || browser.id.split('.').any(is)
}

/// The browser whose program is at `path`, which the user named. `None`
/// where there is no such program.
#[must_use]
pub fn browser_at(path: &Path) -> Option<FoundBrowser> {
    #[cfg(target_os = "macos")]
    if path.extension().is_some_and(|e| e == "app") {
        return macos::application(path, path.to_str()?.to_owned(), false);
    }
    if !path.is_absolute() || !is_program(path) {
        return None;
    }
    let id = path.to_str()?.to_owned();
    if let Some(tor) = tor_browser_of(path) {
        return Some(FoundBrowser { id, ..tor });
    }
    let stem = path.file_stem()?.to_str()?;
    Some(FoundBrowser {
        id,
        name: stem.to_owned(),
        system: false,
        program: path.to_owned(),
        args: vec![Arg::Private, Arg::Address],
        family: family(&[stem]),
        #[cfg(windows)]
        icon: Some(IconAt::Resource(path.to_owned(), 0)),
        #[cfg(not(windows))]
        icon: None,
    })
}

/// Whether `path` is a file that can be started.
fn is_program(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        path.metadata()
            .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    }
    #[cfg(windows)]
    {
        path.is_file()
            && path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    }
}

/// The Tor Browser that `program` starts: the program itself, or the script
/// beside its folder.
fn tor_browser_of(program: &Path) -> Option<FoundBrowser> {
    program.ancestors().skip(1).take(2).find_map(tor_browser)
}

/// The Tor Browser unpacked in `place`, if there is one: the folder of its
/// program holds `TorBrowser`, and `application.ini` there names it (D901).
fn tor_browser(place: &Path) -> Option<FoundBrowser> {
    #[cfg(target_os = "macos")]
    {
        let (inside, files) = (place.join("Contents/Resources"), place.join("Contents"));
        if !names_tor_browser(&inside) && !names_tor_browser(&files) {
            return None;
        }
        macos::application(place, TOR_BROWSER.to_owned(), true)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let inside = place.join("Browser");
        if !inside.join("TorBrowser").is_dir() || !names_tor_browser(&inside) {
            return None;
        }
        #[cfg(windows)]
        let (program, before) = (inside.join("firefox.exe"), None);
        // The script sets up what the program needs, and leaves it running
        // by itself with `--detach`.
        #[cfg(unix)]
        let (program, before) = (inside.join("start-tor-browser"), Some("--detach"));
        if !is_program(&program) {
            return None;
        }
        Some(FoundBrowser {
            id: TOR_BROWSER.to_owned(),
            name: "Tor Browser".to_owned(),
            system: false,
            args: before
                .into_iter()
                .chain(["--allow-remote"])
                .map(|text| Arg::Text(text.into()))
                .chain([Arg::Address])
                .collect(),
            family: Family::Tor,
            #[cfg(windows)]
            icon: Some(IconAt::Resource(program.clone(), 0)),
            #[cfg(unix)]
            icon: Some(IconAt::File(
                inside.join("browser/chrome/icons/default/default128.png"),
            )),
            program,
        })
    }
}

/// Whether the `application.ini` in `folder` is Tor Browser's.
fn names_tor_browser(folder: &Path) -> bool {
    std::fs::read_to_string(folder.join("application.ini")).is_ok_and(|text| {
        text.lines().any(|line| {
            line.split_once('=').is_some_and(|(key, value)| {
                key.trim() == "RemotingName" && value.trim() == "Tor Browser"
            })
        })
    })
}

/// How long a Tor Browser that Kyubi started may take to lock its profile.
#[cfg(any(test, not(target_os = "macos")))]
const STARTS_WITHIN: Duration = Duration::from_mins(2);

/// Whether a lock made at `made` is of the start at `started`.
#[cfg(any(test, not(target_os = "macos")))]
fn is_of_the_start(made: Option<SystemTime>, started: Option<SystemTime>) -> bool {
    match (made, started) {
        (Some(made), Some(started)) => made
            .duration_since(started)
            .is_ok_and(|after| after <= STARTS_WITHIN),
        _ => false,
    }
}

/// Reads from the lock of its profile whether the Tor Browser of `program`
/// runs. On Linux the lock names the process, whose arguments tell whether it
/// takes links; elsewhere that is known only of the one Kyubi started.
#[cfg(not(target_os = "macos"))]
fn tor_lock(program: &Path, started: Option<SystemTime>) -> TorRunning {
    let Some(inside) = program.parent() else {
        return TorRunning::Unknown;
    };
    let profile = inside.join("TorBrowser/Data/Browser/profile.default");
    #[cfg(windows)]
    {
        // The browser holds the file open for itself alone, and Windows
        // removes it with the last handle.
        let lock = profile.join("parent.lock");
        match std::fs::OpenOptions::new().read(true).open(&lock) {
            Ok(_) => TorRunning::No,
            Err(e) if e.kind() == io::ErrorKind::NotFound => TorRunning::No,
            Err(_) => {
                let made = lock.metadata().and_then(|meta| meta.modified()).ok();
                if is_of_the_start(made, started) {
                    TorRunning::TakesLinks
                } else {
                    TorRunning::TakesNone
                }
            }
        }
    }
    #[cfg(unix)]
    {
        // A link to `address:+process`, left behind by one that crashed.
        let lock = profile.join("lock");
        let target = match std::fs::read_link(&lock) {
            Ok(target) => target,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return TorRunning::No,
            Err(_) => return TorRunning::Unknown,
        };
        let process = target
            .to_str()
            .and_then(|text| text.rsplit_once('+'))
            .and_then(|(_, number)| number.parse::<u32>().ok());
        let Some(process) = process else {
            return TorRunning::Unknown;
        };
        let line = match std::fs::read(format!("/proc/{process}/cmdline")) {
            Ok(line) => line,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return TorRunning::No,
            Err(_) => return TorRunning::Unknown,
        };
        // Another program may have the number of one that crashed.
        let mut words = line.split(|&b| b == 0);
        if !words
            .next()
            .is_some_and(|w| w.ends_with(b"firefox.real") || w.ends_with(b"firefox"))
        {
            return TorRunning::No;
        }
        let made = lock
            .symlink_metadata()
            .and_then(|meta| meta.modified())
            .ok();
        if words.any(|word| word == b"--allow-remote") || is_of_the_start(made, started) {
            TorRunning::TakesLinks
        } else {
            TorRunning::TakesNone
        }
    }
}

/// Reads an icon's file, of a form that is known.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn read_icon(path: &Path) -> Option<BrowserIcon> {
    use std::io::Read as _;
    let format = match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => IconFormat::Png,
        "svg" => IconFormat::Svg,
        _ => return None,
    };
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).ok()?;
    let read = file.take(ICON_BYTES + 1).read_to_end(&mut bytes).ok()?;
    let whole = u64::try_from(read).is_ok_and(|read| read <= ICON_BYTES);
    whole.then_some(BrowserIcon::Encoded { format, bytes })
}

/// The folders in `parents` whose name begins as those Tor Browser is
/// unpacked to, by name.
#[cfg(not(target_os = "macos"))]
fn unpacked_in(parents: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut places = Vec::new();
    for parent in parents {
        let mut here: Vec<PathBuf> = std::fs::read_dir(parent)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| {
                entry.file_name().to_str().is_some_and(|name| {
                    let name = name.to_ascii_lowercase();
                    ["tor-browser", "tor browser", "torbrowser"]
                        .iter()
                        .any(|start| name.starts_with(start))
                })
            })
            .map(|entry| entry.path())
            .collect();
        here.sort();
        places.append(&mut here);
    }
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    fn browser(family: Family, args: Vec<Arg>) -> FoundBrowser {
        FoundBrowser {
            id: "x".to_owned(),
            name: "X".to_owned(),
            system: false,
            program: PathBuf::from("x"),
            args,
            family,
            icon: None,
        }
    }

    #[test]
    fn the_address_is_one_argument_and_the_flag_stands_before_it() {
        let args = vec![Arg::Text("run".into()), Arg::Private, Arg::Address];
        let address = "https://a.example/?q=1 2&x=\"$(id)\"";
        let firefox = browser(Family::Flag("--private-window"), args.clone());
        assert_eq!(
            firefox.arguments(address, true),
            ["run", "--private-window", address]
        );
        assert_eq!(firefox.arguments(address, false), ["run", address]);
        for other in [Family::Tor, Family::Private, Family::Other] {
            let other = browser(other, args.clone());
            assert_eq!(other.arguments(address, true), ["run", address]);
        }
    }

    #[test]
    fn nothing_but_a_web_address_starts_a_browser() {
        let found = browser(Family::Other, vec![Arg::Address]);
        for address in [
            "",
            "--help",
            "file:///etc/passwd",
            "HTTPS://a.example",
            "http:x",
        ] {
            assert_eq!(
                found.open(address, false).unwrap_err().kind(),
                io::ErrorKind::InvalidInput,
                "{address}"
            );
        }
    }

    #[test]
    fn families_are_known_by_how_a_name_begins() {
        for (name, expected) in [
            ("firefox-esr", Family::Flag("--private-window")),
            ("Firefox-308046B0AF4A39CB", Family::Flag("--private-window")),
            ("google-chrome-stable", Family::Flag("--incognito")),
            ("Google-Chrome", Family::Flag("--incognito")),
            ("msedge", Family::Flag("--inprivate")),
            ("mullvadbrowser", Family::Private),
            ("epiphany", Family::Other),
        ] {
            assert_eq!(family(&[name]), expected, "{name}");
        }
        assert_eq!(
            family(&["env", "chromium"]),
            Family::Flag("--incognito"),
            "the first name that is known"
        );
    }

    /// What only has the name of Tor Browser gives way to one known by its
    /// files, and stays where there is none.
    #[test]
    fn one_tor_browser_is_offered() {
        let named = |id: &str, name: &str, family| FoundBrowser {
            id: id.to_owned(),
            name: name.to_owned(),
            ..browser(family, Vec::new())
        };
        let other = || {
            vec![
                named("a", "Tor Browser Launcher", Family::Other),
                named(TOR_BROWSER, "Tor", Family::Other),
                named("hector", "Hector Browser", Family::Other),
            ]
        };
        let ids = |found: Vec<FoundBrowser>| -> Vec<String> {
            each_once(found).into_iter().map(|one| one.id).collect()
        };
        assert_eq!(ids(other()), ["a", TOR_BROWSER, "hector"]);
        let mut with = other();
        with.push(named(TOR_BROWSER, "Tor Browser", Family::Tor));
        let once = each_once(with);
        assert!(once.iter().any(FoundBrowser::is_tor));
        assert_eq!(ids(once), ["hector", TOR_BROWSER]);
    }

    #[test]
    fn a_lock_is_of_the_start_shortly_before_it() {
        let at = |s| Some(SystemTime::UNIX_EPOCH + Duration::from_secs(s));
        assert!(is_of_the_start(at(1000), at(1000)));
        assert!(is_of_the_start(at(1120), at(1000)));
        assert!(!is_of_the_start(at(1121), at(1000)));
        assert!(!is_of_the_start(at(999), at(1000)), "it ran before");
        assert!(!is_of_the_start(None, at(1000)));
        assert!(!is_of_the_start(at(1000), None));
    }
}
