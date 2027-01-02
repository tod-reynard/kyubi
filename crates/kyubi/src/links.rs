// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Links that the system hands to Kyubi, and how it comes to do so
//! ([D711, D712](../../../docs/architecture.md#decision-records)).
//!
//! `kyubi --open-link <link>` gives the link to the Kyubi that runs, or
//! starts one, to which it writes the link: a process's arguments can be read
//! by other users of the computer for as long as it runs, so the one that has
//! the link there ends at once ([`pass_on`]). The wish for the list of profiles
//! (`kyubi --choose-profile`, D1340) goes to the Kyubi that runs the same way. Either way the window asks
//! before it opens anything (`kyubi_ui::take_brought`). What a start's arguments ask for, what text is
//! such a link and who takes part are the core's
//! (`kyubi_core::outside_link`); so is what is written in the system's lists
//! of what opens what (`kyubi_core::link_registration`), which [`follow`]
//! keeps in agreement with the `links.system` settings.

use std::ffi::OsString;
use std::io::{self, Read, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use kyubi_core::choose_profile::{Brought, brought};
use kyubi_core::dirs::RootSource;
use kyubi_core::link_command::LinkSystem;
use kyubi_core::link_registration::Registrar;
use kyubi_core::outside_link::{
    MOST_BYTES, OutsideLink, StartAsk, StartRefusal, from_outside, start_asks, takes_part,
};
use kyubi_matrix::log_events;
use kyubi_platform::{
    InstanceError, MeetingPlace, SoleInstance, Taking, hand_over, hold_instance, take_handed,
};
use kyubi_settings::groups::SystemLinks;
use kyubi_ui::link_types::{self, LinkType, LinkTypes};
use kyubi_ui::settings::SettingsGlobal;
use tokio::sync::{mpsc, watch};

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod linux;
#[cfg(windows)]
mod windows;

/// How long a start with a link waits before it tries again to reach a Kyubi
/// that is starting or ending.
const AGAIN: Duration = Duration::from_millis(50);

/// How long it tries. A Kyubi that quits may take [`kyubi_core::profiles::QUIT_TOTAL_MS`]
/// for its accounts, and its window three seconds more.
const PATIENCE: Duration =
    Duration::from_millis(kyubi_core::profiles::QUIT_TOTAL_MS as u64 + 5_000);

/// How long a Kyubi that runs may be busy with the link before.
#[cfg(any(windows, test))]
pub(crate) const NOT_BUSY: Duration = Duration::from_secs(1);

/// How long a data directory that another Kyubi had must be free before a
/// start with a link takes it: one that starts itself again (D634) comes
/// first, or the reason for which it did would be lost.
const AFTER_ANOTHER: Duration = Duration::from_secs(1);

/// The argument of the Kyubi that [`pass_on`] starts, whose standard input is
/// the link.
pub(crate) const GIVEN: &str = "--open-given-link";

/// How many of them may wait for the window's next turn. One more is not taken,
/// and the start that brought it tries again.
const WAITING: usize = 8;

/// What a start's arguments ask for.
pub(crate) enum Asked {
    /// No link: an ordinary start.
    Nothing,
    /// The link among the arguments, to be passed on.
    Pass(OutsideLink),
    /// The link that [`pass_on`] wrote, to be opened by this Kyubi or by the
    /// one that runs.
    Open(OutsideLink),
}

/// Reads the arguments after the program's name, and `input`, the standard
/// input, where they say that the link is there.
///
/// # Errors
///
/// Why such a start is refused. The text never holds what was given.
pub(crate) fn asked(args: &[OsString], input: impl Read) -> Result<Asked, String> {
    let no_link = || "--open-link was given something that is no matrix: or kyubi: link".to_owned();
    if args == [GIVEN] {
        let mut given = Vec::new();
        // One byte more than a link may have, so that a longer text is none
        // and not the beginning of one.
        let most = u64::try_from(MOST_BYTES).unwrap_or(u64::MAX);
        return input
            .take(most.saturating_add(1))
            .read_to_end(&mut given)
            .ok()
            .and_then(|_read| from_outside(&given))
            .map(Asked::Open)
            .ok_or_else(no_link);
    }
    let args: Vec<&[u8]> = args.iter().map(|arg| arg.as_encoded_bytes()).collect();
    match start_asks(&args) {
        StartAsk::Ordinary => Ok(Asked::Nothing),
        StartAsk::Open { link } => Ok(Asked::Pass(link)),
        StartAsk::Refused {
            reason: StartRefusal::Arguments,
        } => Err("--open-link takes one link and nothing else".to_owned()),
        StartAsk::Refused {
            reason: StartRefusal::Link,
        } => Err(no_link()),
    }
}

/// Gives `what` to the Kyubi that has one of the data directories `data`, and
/// says whether one took it. One that takes something else just then takes this
/// a moment later, so it is asked again for as long as `within`.
pub(crate) fn give(data: &[PathBuf], what: &Brought, within: Duration) -> bool {
    let places: Vec<MeetingPlace> = data.iter().map(|data| place(data)).collect();
    let begun = Instant::now();
    loop {
        let bytes = what.bytes();
        if places.iter().any(|place| hand_over(place, bytes).is_ok()) {
            return true;
        }
        if begun.elapsed() >= within {
            return false;
        }
        std::thread::park_timeout(AGAIN);
    }
}

/// Gives `link` to the Kyubi that has one of `data`, or else starts one that
/// has it from its standard input. This process ends then, and its arguments
/// with it.
///
/// # Errors
///
/// When no Kyubi could be started.
pub(crate) fn pass_on(data: &[PathBuf], link: OutsideLink) -> Result<(), String> {
    let link = Brought::Link(link);
    if give(data, &link, Duration::ZERO) {
        return Ok(());
    }
    running()
        .and_then(|program| start_with(Command::new(program).arg(GIVEN), &link))
        .map_err(|e| format!("Kyubi could not be started: {e}"))
}

/// Starts `next` and writes `link` to it.
fn start_with(next: &mut Command, link: &Brought) -> io::Result<()> {
    let mut next = next.stdin(Stdio::piped()).spawn()?;
    // The person clicked the link, so its window may come to the front.
    kyubi_platform::let_come_forward(next.id());
    match next.stdin.take() {
        Some(mut input) => input.write_all(link.bytes()),
        None => Ok(()),
    }
}

/// Where the Kyubi of the data directory `data` is met, by whatever path it
/// is named. macOS has no runtime directory, and takes no socket's path of
/// more than 103 bytes, which a data directory may pass; the user's own
/// temporary directory there never does.
fn place(data: &Path) -> MeetingPlace {
    let whole = std::fs::canonicalize(data).unwrap_or_else(|_not_there| data.to_path_buf());
    let hash = blake3::hash(whole.as_os_str().as_encoded_bytes()).to_hex();
    let runtime =
        directories::BaseDirs::new().and_then(|base| base.runtime_dir().map(Path::to_path_buf));
    let last = cfg!(target_os = "macos").then(std::env::temp_dir);
    MeetingPlace {
        folders: runtime
            .into_iter()
            .chain([data.to_path_buf()])
            .chain(last)
            .collect(),
        name: hash.chars().take(32).collect(),
    }
}

/// Makes this process the one Kyubi of `data`, or gives `what` to the one
/// that is, and answers nothing then. A Kyubi that is ending takes nothing
/// any more, and one that has just begun not yet: both are waited for.
///
/// # Errors
///
/// When neither came to be, or the data directory cannot be told free.
pub(crate) fn hold_or_give(data: &Path, what: &Brought) -> Result<Option<SoleInstance>, String> {
    let place = place(data);
    let begun = Instant::now();
    // Whether another Kyubi had the directory, and since when it is free.
    let mut another = false;
    let mut free = None;
    loop {
        match hold_instance(data, Duration::ZERO) {
            Ok(instance) => {
                let since: &mut Instant = free.get_or_insert_with(Instant::now);
                if !another || since.elapsed() >= AFTER_ANOTHER {
                    return Ok(Some(instance));
                }
            }
            Err(InstanceError::Held) => {
                another = true;
                free = None;
            }
            Err(e @ InstanceError::Io(_)) => return Err(super::not_held(&e)),
        }
        if hand_over(&place, what.bytes()).is_ok() {
            return Ok(None);
        }
        if begun.elapsed() >= PATIENCE {
            return Err(match what {
                Brought::Link(_) => {
                    "Kyubi is running, but it did not take the link. Copy the link into a \
                     message to yourself and open it from there."
                }
                Brought::Profiles => {
                    "Kyubi is running, but it did not answer. Open its window and choose the \
                     profile there."
                }
            }
            .to_owned());
        }
        std::thread::park_timeout(AGAIN);
    }
}

/// What the window is given from outside.
pub(crate) struct Incoming {
    /// What this Kyubi was started with.
    pub(crate) first: Option<Brought>,
    /// What later starts give.
    pub(crate) more: mpsc::Receiver<Brought>,
}

/// The way in for later starts, open until it is dropped: after the accounts
/// have ended, and before the data directory is given up. The next Kyubi's
/// way in may have the same name.
pub(crate) struct WayIn {
    taking: Option<io::Result<Taking>>,
}

impl WayIn {
    /// Opens it for the one Kyubi of `data`, where it takes part: from here
    /// on, since a start that finds the directory held looks for it.
    pub(crate) fn open(
        source: RootSource,
        automation: bool,
        data: &Path,
        first: Option<Brought>,
    ) -> (Self, Incoming) {
        let (given, more) = mpsc::channel(WAITING);
        let taking = takes_part(source, automation).then(|| {
            // More than a link may have is refused there, and never cut.
            take_handed(&place(data), MOST_BYTES, move |bytes| {
                // Where the window has closed for good, the start that gave
                // it keeps it and becomes the next Kyubi.
                brought(bytes).is_some_and(|what| given.try_send(what).is_ok())
            })
        });
        (Self { taking }, Incoming { first, more })
    }

    /// Logs that no later start can reach this Kyubi, where that is so. The
    /// way in is opened before there is a log.
    pub(crate) fn log(&self) {
        if let Some(Err(e)) = &self.taking {
            tracing::warn!(
                name: log_events::LINKS_WAY_IN_FAILED,
                os_error = e.raw_os_error().unwrap_or_default()
            );
        }
    }
}

/// What the settings ask for, and who would register.
#[derive(Clone, Copy)]
#[cfg_attr(
    not(any(target_os = "linux", target_os = "freebsd", windows)),
    expect(dead_code, reason = "no pass reads the settings on macOS yet (D712)")
)]
struct Wants {
    /// `general.outside_links.matrix`.
    matrix: bool,
    /// `general.outside_links.kyubi`.
    kyubi: bool,
    /// Who asks.
    who: Registrar,
}

/// What came of a pass over the system's entries.
struct Told {
    /// What the settings editor says of each kind.
    types: LinkTypes,
    /// Whether anything was to be written.
    changed: bool,
    /// Whether it was.
    done: io::Result<()>,
}

/// The program that a link starts: this one's file, or the `AppImage` it runs
/// from, whose own folder is gone when it ends. Where no file has it any more
/// it is the running one itself, by Linux's name for that.
fn running() -> io::Result<PathBuf> {
    let running = std::env::current_exe()?;
    let image = image_of(
        &running,
        std::env::var_os("APPIMAGE").map(PathBuf::from),
        std::env::var_os("APPDIR").map(PathBuf::from),
    );
    Ok(image.unwrap_or_else(|| super::start_again::program(running)))
}

/// That program as the system's entries can name it. None where the path is no
/// text, or no file has it any more.
fn program() -> Option<String> {
    let path = running().ok()?;
    (path != Path::new("/proc/self/exe"))
        .then(|| path.into_os_string().into_string().ok())
        .flatten()
}

/// The `AppImage` that `running` was started from: where it lies under the
/// folder that one has mounted. The two variables alone say nothing, since a
/// program that an `AppImage` starts inherits them.
fn image_of(running: &Path, image: Option<PathBuf>, folder: Option<PathBuf>) -> Option<PathBuf> {
    let folder = folder.filter(|folder| folder.is_absolute())?;
    image.filter(|image| image.is_absolute() && running.starts_with(folder))
}

/// One pass over the system's entries for links.
fn pass(wants: Wants, program: Option<&str>) -> Told {
    let nothing = |which: LinkType| Told {
        types: LinkTypes {
            matrix: which,
            kyubi: which,
        },
        changed: false,
        done: Ok(()),
    };
    if !takes_part(wants.who.source, wants.who.automation) {
        return nothing(LinkType::NoPart);
    }
    system_pass(wants, program).unwrap_or_else(|| nothing(LinkType::Unavailable))
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn system_pass(wants: Wants, program: Option<&str>) -> Option<Told> {
    linux::Places::of_user().map(|places| linux::register(&places, program, wants))
}

#[cfg(windows)]
#[expect(clippy::unnecessary_wraps, reason = "other systems may have no place")]
fn system_pass(wants: Wants, program: Option<&str>) -> Option<Told> {
    let told = match windows_registry::CURRENT_USER.create("Software") {
        Ok(software) => windows::register(&software, program, wants, &kyubi_platform::link_opener),
        Err(e) => Told {
            types: LinkTypes::default(),
            changed: false,
            done: Err(e.into()),
        },
    };
    if told.changed {
        kyubi_platform::link_openers_changed();
    }
    Some(told)
}

/// macOS reads them from an application bundle, which there is none of yet
/// (D712).
#[cfg(not(any(target_os = "linux", target_os = "freebsd", windows)))]
fn system_pass(_wants: Wants, _program: Option<&str>) -> Option<Told> {
    None
}

/// As [`pass`], once more where it failed: another program may have written
/// the same list. What the settings editor says then is that it failed.
fn agreed(wants: Wants, program: Option<&str>) -> LinkTypes {
    let mut told = pass(wants, program);
    if told.done.is_err() {
        let first = told.changed;
        told = pass(wants, program);
        told.changed |= first;
    }
    let ok = told.done.is_ok();
    if !ok {
        told.types = LinkTypes {
            matrix: LinkType::Failed,
            kyubi: LinkType::Failed,
        };
    }
    if told.changed || !ok {
        log_events::ended!(
            ok,
            info | warn,
            name: log_events::LINKS_REGISTERED,
            ok = ok,
            matrix = told.types.matrix.name(),
            kyubi = told.types.kyubi.name()
        );
    }
    told.types
}

/// Keeps the system's entries for links in agreement with the settings, now
/// and whenever one of the two changes, one pass at a time and off the
/// window's thread.
pub(crate) fn follow(source: RootSource, automation: bool, cx: &mut gpui::App) {
    let who = Registrar {
        system: if cfg!(windows) {
            LinkSystem::Windows
        } else {
            LinkSystem::Linux
        },
        source,
        automation,
        // Each system's own pass says what it finds.
        changeable: true,
        command: true,
    };
    // Settings that do not resolve change nothing: they do not say "off".
    let read = |cx: &gpui::App| {
        let settings = &cx.global::<SettingsGlobal>().0;
        super::application_group::<SystemLinks>(settings)
            .ok()
            .map(|links| (links.matrix, links.kyubi))
    };
    let (wanted, mut changes) = watch::channel(read(cx));
    changes.mark_changed();
    cx.observe_global::<SettingsGlobal>(move |cx| {
        let now = read(cx);
        wanted.send_if_modified(|last| {
            let changed = now.is_some() && *last != now;
            if changed {
                *last = now;
            }
            changed
        });
    })
    .detach();
    cx.spawn(async move |cx| {
        while changes.changed().await.is_ok() {
            let Some((matrix, kyubi)) = *changes.borrow_and_update() else {
                continue;
            };
            let wants = Wants { matrix, kyubi, who };
            let types = cx
                .background_executor()
                .spawn(async move { agreed(wants, program().as_deref()) })
                .await;
            cx.update(|cx| link_types::report(types, cx));
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given(args: &[&str]) -> Result<Option<String>, String> {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        asked(&args, io::empty()).map(|asked| match asked {
            Asked::Nothing => None,
            Asked::Pass(link) => Some(link.text().to_owned()),
            Asked::Open(_) => panic!("nothing was written"),
        })
    }

    /// The Kyubi that a link starts has it from its input, whole or not at
    /// all, and beside no other argument.
    #[test]
    fn a_link_is_read_from_the_input() {
        let read = |args: &[&str], input: &[u8]| {
            let args: Vec<OsString> = args.iter().map(OsString::from).collect();
            match asked(&args, input) {
                Ok(Asked::Open(link)) => Some(link.text().to_owned()),
                Ok(Asked::Pass(_)) => panic!("it was in no argument"),
                Ok(Asked::Nothing) | Err(_) => None,
            }
        };
        let link = "matrix:r/tea:example.org";
        assert_eq!(read(&[GIVEN], link.as_bytes()).as_deref(), Some(link));
        assert_eq!(read(&[GIVEN], b""), None);
        assert_eq!(read(&[GIVEN], b"--data-root"), None);
        assert_eq!(read(&[GIVEN, "--automation"], link.as_bytes()), None);
        let longest = format!("{link}?x={}", "x".repeat(MOST_BYTES - link.len() - 3));
        assert_eq!(read(&[GIVEN], longest.as_bytes()), Some(longest.clone()));
        assert_eq!(read(&[GIVEN], format!("{longest}x").as_bytes()), None);
    }

    /// Where the test program writes what it read, as the Kyubi that a link
    /// starts.
    const STARTED: &str = "KYUBI_TEST_GIVEN_LINK";

    /// Not a test by itself: what the started process does.
    #[test]
    fn a_started_process() {
        if let Some(file) = std::env::var_os(STARTED) {
            let own: Vec<OsString> = std::env::args_os().collect();
            assert!(own.iter().all(|arg| !arg.to_string_lossy().contains("tea")));
            let Ok(Asked::Open(link)) = asked(&[GIVEN.into()], io::stdin().lock()) else {
                panic!("it was given a link");
            };
            let part = PathBuf::from(&file).with_extension("part");
            std::fs::write(&part, link.text()).expect("written");
            std::fs::rename(part, file).expect("renamed");
        }
    }

    /// With a real process: the link is in its input and not in its arguments.
    #[test]
    fn a_started_kyubi_gets_the_link_from_its_input() {
        const LINK: &str = "matrix:r/tea:example.org";
        let file = std::env::temp_dir().join(format!("kyubi-links-read-{}", std::process::id()));
        let _clean = std::fs::remove_file(&file);
        let mut next = Command::new(std::env::current_exe().expect("this test's file"));
        next.args(["--exact", "links::tests::a_started_process"])
            .env(STARTED, &file)
            .stdout(Stdio::null());
        let link = brought(LINK.as_bytes()).expect("a link");
        start_with(&mut next, &link).expect("started");
        let begun = Instant::now();
        let read = loop {
            if let Ok(read) = std::fs::read_to_string(&file) {
                break read;
            }
            assert!(begun.elapsed().as_secs() < 20, "it never read the link");
            std::thread::park_timeout(Duration::from_millis(20));
        };
        let _removed = std::fs::remove_file(&file);
        assert_eq!(read, LINK);
    }

    /// What a start says of a link it refuses holds nothing of it.
    #[test]
    fn a_start_opens_one_link_and_nothing_beside_it() {
        const LINK: &str = "matrix:r/tea:example.org";
        assert_eq!(given(&[]), Ok(None));
        assert_eq!(given(&["--profile", "work"]), Ok(None));
        assert_eq!(given(&["--open-link", LINK]), Ok(Some(LINK.to_owned())));
        for args in [
            &["--open-link"][..],
            &["--open-link", LINK, "--data-root"],
            &["--data-root", "/x", "--open-link", LINK],
            &["--open-link", "https://matrix.to/#/#tea:example.org"],
            &["--open-link", "matrix:r/te\na:example.org"],
        ] {
            let why = given(args).expect_err("it is refused");
            assert!(!why.contains("example") && !why.contains("/x"), "{why}");
        }
    }

    /// The variables of an `AppImage` count only for the program in it.
    #[cfg(unix)]
    #[test]
    fn an_appimage_is_what_a_link_starts() {
        let path = |text: &str| Some(PathBuf::from(text));
        let inside = Path::new("/tmp/.mount_x/usr/bin/kyubi");
        let image = path("/home/u/Kyubi.AppImage");
        let folder = path("/tmp/.mount_x");
        assert_eq!(image_of(inside, image.clone(), folder.clone()), image);
        assert_eq!(
            image_of(Path::new("/opt/kyubi"), image.clone(), folder.clone()),
            None
        );
        assert_eq!(image_of(inside, None, folder), None);
        assert_eq!(image_of(inside, image, None), None);
        assert_eq!(image_of(inside, path("Kyubi.AppImage"), path("/tmp")), None);
    }

    /// A second start gives its link to the one that runs, and is the one
    /// itself where that one takes nothing any more and ends.
    #[test]
    fn a_link_reaches_the_kyubi_that_runs_or_starts_one() {
        const LINK: &str = "matrix:r/tea:example.org";
        let data = std::env::temp_dir().join(format!("kyubi-links-given-{}", std::process::id()));
        let _clean = std::fs::remove_dir_all(&data);
        kyubi_platform::make_private_dir(&data).expect("a folder");
        let link = brought(LINK.as_bytes()).expect("a link");

        let first = hold_or_give(&data, &link)
            .expect("nobody has it")
            .expect("it is the one");
        let (way, mut incoming) =
            WayIn::open(RootSource::PlatformDefaults, false, &data, Some(link));
        assert!(matches!(way.taking, Some(Ok(_))));
        assert!(incoming.first.is_some());
        let link = brought(LINK.as_bytes()).expect("a link");
        assert!(hold_or_give(&data, &link).expect("it is given").is_none());
        let came = incoming.more.try_recv().expect("it came");
        assert_eq!(came.bytes(), LINK.as_bytes());

        // One that could not move its folder is met at the second place (D792).
        let nobody = data.join("nobody");
        assert!(!give(std::slice::from_ref(&nobody), &link, AGAIN));
        assert!(give(&[nobody, data.clone()], &link, NOT_BUSY));
        let came = incoming.more.try_recv().expect("it came");
        assert_eq!(came.bytes(), LINK.as_bytes());

        // The wish for the list of profiles comes the same way (D1340).
        let wish = Brought::Profiles;
        assert!(hold_or_give(&data, &wish).expect("it is given").is_none());
        assert!(matches!(incoming.more.try_recv(), Ok(Brought::Profiles)));

        // The window is gone, and the process a little later.
        drop(incoming);
        let ends = std::thread::spawn(move || {
            std::thread::park_timeout(Duration::from_millis(300));
            drop(way);
            drop(first);
        });
        let begun = Instant::now();
        let next = hold_or_give(&data, &link).expect("it was free in time");
        assert!(next.is_some());
        // One that started itself again would have come first.
        assert!(begun.elapsed() >= AFTER_ANOTHER);
        ends.join().expect("it ended");
        let _removed = std::fs::remove_dir_all(&data);
    }

    /// Neither an automation session nor a data directory of its own has a
    /// way in.
    #[test]
    fn one_that_takes_no_part_has_no_way_in() {
        let data = std::env::temp_dir().join("kyubi-links-no-way");
        for (source, automation) in [
            (RootSource::Flag, false),
            (RootSource::Environment, false),
            (RootSource::PlatformDefaults, true),
        ] {
            let (way, _incoming) = WayIn::open(source, automation, &data, None);
            assert!(way.taking.is_none());
        }
    }
}
