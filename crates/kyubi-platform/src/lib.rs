// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Every `unsafe` operating-system call kyubi makes outside `kyubi-ui`'s
//! window-handle and clipboard calls (D35;
//! [implementation/rust.md](../../docs/implementation/rust.md#unsafe-and-platform-calls)).
//!
//! This crate is the exception to the workspace's `unsafe_code = "deny"`:
//! each function that calls the OS carries `#[expect(unsafe_code)]`, and
//! each `unsafe` block holds one operation with a safety comment.
//! Everything else in kyubi reaches these calls through the safe functions
//! here. The crate depends on no other kyubi crate.
//!
//! It carries out decisions and reports facts; it decides nothing. Whether
//! an ACL read with `read_acl` (Windows only, so not linked here: rustdoc on
//! other platforms cannot resolve it) is acceptable is a `kyubi-core`
//! predicate over [`AclFacts`].

use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::path::Path;

mod browsers;
mod confined;
#[cfg(target_os = "macos")]
pub mod dock;
mod handover;
mod harden;
mod instance;
#[cfg(target_os = "macos")]
pub mod lights;
mod opener;
mod received;
pub mod secret_mem;
mod session;
#[cfg(feature = "stack")]
pub mod stack;
#[cfg(windows)]
pub mod taskbar;
#[cfg(unix)]
mod unix;
mod wake;
#[cfg(windows)]
mod windows;

pub use browsers::{
    BrowserIcon, FoundBrowser, IconFormat, TOR_BROWSER, TorRunning, browser_at, find_browsers,
};
pub use confined::{
    Allowance, Attempts, Confined, Pipes, Reach, STARTED_BY_REACH, confine_self, reach,
    spawn_confined,
};
pub use handover::{MeetingPlace, PATIENCE, Taking, hand_over, let_come_forward, take_handed};
pub use harden::{Hardened, Program, harden_process};
pub use instance::{INSTANCE_LOCK, InstanceError, SoleInstance, hold_instance, runs_on};
pub use opener::{Opened, open_text};
pub use received::{InternetMark, Writes, write_received};
pub use session::{SessionEvent, SessionSink, SessionWatch, SleepHold, watch_session};
pub use wake::{WakeCause, WakeSink, WakeWatch, watch_wakes};

/// Restricts `dir` to its owner, so that nothing created inside it is
/// readable by other users
/// ([privacy-and-security.md](../../docs/privacy-and-security.md#file-permissions)).
///
/// On Windows the directory gets a protected DACL (it inherits nothing from
/// its parent) with three entries, each inherited by files and
/// subdirectories created inside it: full control for the current user,
/// SYSTEM and Administrators. Existing children receive the inheritable
/// entries too. On Unix the directory's mode becomes `0700`.
///
/// # Errors
///
/// When the directory's security cannot be read or set.
pub fn set_owner_only(dir: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        windows::set_owner_only(dir)
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
    }
}

/// Makes `dir` with everything above it, unless it is there, and closes it to
/// other users from the start ([`set_owner_only`]). A drive that keeps no
/// rights may refuse that; the folder is there all the same, and the check of
/// kyubi's folders at the next start says what it found (D633).
///
/// # Errors
///
/// When it cannot be looked for or made.
pub fn make_private_dir(dir: &Path) -> io::Result<()> {
    if !dir.try_exists()? {
        std::fs::create_dir_all(dir)?;
        let _tried = set_owner_only(dir);
    }
    Ok(())
}

/// Has the disk hold which names are in `dir`: that a file or a folder was
/// renamed into it, or is gone from it. Answers whether the file system does
/// that: on Windows only NTFS does, and the others say that it went well and
/// do nothing (MS-FSA 2.1.5.7, note 80, read 2026-12-23).
///
/// # Errors
///
/// When `dir` cannot be opened or flushed.
pub fn flush_names(dir: &Path) -> io::Result<bool> {
    #[cfg(windows)]
    {
        windows::flush_names(dir)
    }
    #[cfg(unix)]
    {
        File::open(dir)?.sync_all()?;
        Ok(true)
    }
}

/// Who an access-control entry names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trustee {
    /// The user this process runs as.
    CurrentUser,
    /// `NT AUTHORITY\SYSTEM`.
    System,
    /// `BUILTIN\Administrators`.
    Administrators,
    /// `OWNER RIGHTS` (S-1-3-4).
    OwnerRights,
    /// Any other SID.
    Other,
}

/// The type of an access-control entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AceKind {
    /// `ACCESS_ALLOWED_ACE_TYPE`.
    Allow,
    /// `ACCESS_DENIED_ACE_TYPE`.
    Deny,
    /// Any other type, by its number.
    Other(u8),
}

/// One access-control entry, as plain data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AceFact {
    /// Allow, deny or another type.
    pub kind: AceKind,
    /// The ACE flags (`OBJECT_INHERIT_ACE` 0x1, `CONTAINER_INHERIT_ACE` 0x2,
    /// `INHERIT_ONLY_ACE` 0x8, `INHERITED_ACE` 0x10, ...).
    pub flags: u8,
    /// The access mask; 0 for types other than allow and deny.
    pub mask: u32,
    /// Whom it names.
    pub trustee: Trustee,
}

/// A file's or directory's discretionary ACL, as plain data for the core's
/// check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AclFacts {
    /// Whether the DACL is protected from inheriting its parent's entries.
    pub protected: bool,
    /// Whether there is a DACL at all; without one, everyone has access.
    pub dacl_present: bool,
    /// The entries, in order.
    pub aces: Vec<AceFact>,
}

/// Whose a folder is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    /// The user this process runs as.
    CurrentUser,
    /// Root, or `NT AUTHORITY\SYSTEM` or `BUILTIN\Administrators`.
    System,
    /// Anyone else.
    Other,
}

/// Who may use a folder, as the system keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rights {
    /// Unix mode bits.
    Mode(u32),
    /// A Windows access list.
    Acl(AclFacts),
}

/// A folder's owner and rights, as plain data for the core's check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderFacts {
    /// Whose it is.
    pub owner: Owner,
    /// Who may use it.
    pub rights: Rights,
    /// Whether its volume says that it keeps access rights at all; FAT does
    /// not. Always so on Unix, where nothing says it. So too where the
    /// question fails.
    pub volume_keeps_rights: bool,
}

/// Reads whose `dir` is and who may use it.
///
/// # Errors
///
/// When the folder is not there or its security cannot be read.
pub fn folder_facts(dir: &Path) -> io::Result<FolderFacts> {
    #[cfg(windows)]
    {
        windows::folder_facts(dir)
    }
    #[cfg(unix)]
    {
        unix::folder_facts(dir)
    }
}

/// Reads the discretionary ACL of `path` (Windows only).
///
/// # Errors
///
/// When the security information cannot be read.
#[cfg(windows)]
pub fn read_acl(path: &Path) -> io::Result<AclFacts> {
    windows::read_acl(path)
}

/// Reads the discretionary ACL of this process (Windows only), as
/// [`harden_process`] leaves it.
///
/// # Errors
///
/// When the security information cannot be read.
#[cfg(windows)]
pub fn read_process_acl() -> io::Result<AclFacts> {
    windows::read_process_acl()
}

/// The machine's host name, as the operating system reports it: on
/// Windows the physical DNS host name (`GetComputerNameExW` with
/// `ComputerNamePhysicalDnsHostname`, not the 15-character `NetBIOS` name),
/// elsewhere `gethostname`. Characters that do not convert are replaced
/// with U+FFFD. The name is the user's: it is for a check on this machine
/// and is never logged or sent.
///
/// # Errors
///
/// When the operating system does not give the name. The error is the
/// call's own and holds no part of the name.
pub fn host_name() -> io::Result<String> {
    #[cfg(windows)]
    {
        windows::host_name()
    }
    #[cfg(unix)]
    {
        unix::host_name()
    }
}

/// The name of the operating-system user this process runs as: on Windows
/// `GetUserNameW`, elsewhere the `pw_name` of the effective user's entry
/// in the user database (`getpwuid_r`). Characters that do not convert
/// are replaced with U+FFFD. As with [`host_name`], it is never logged or
/// sent.
///
/// # Errors
///
/// When the operating system does not give the name, or the user database
/// has no entry for the user. The error holds no part of the name.
pub fn user_name() -> io::Result<String> {
    #[cfg(windows)]
    {
        windows::user_name()
    }
    #[cfg(unix)]
    {
        unix::user_name()
    }
}

/// Gives a windowed process (`windows_subsystem = "windows"`) the console
/// of the terminal it was started from, so that what it prints is read
/// there. Output redirected to a file or a pipe stays redirected. Whether
/// the process has a console or a redirected stderr afterwards: started
/// from a menu it has neither, and what it prints is lost. Elsewhere there
/// is nothing to attach, and the answer is `true`.
#[must_use]
pub fn attach_parent_console() -> bool {
    #[cfg(windows)]
    {
        windows::attach_parent_console()
    }
    #[cfg(unix)]
    {
        true
    }
}

/// Opens a console window of this process's own, in the place of the
/// terminal it was started from, and has standard input, output and error
/// lead there. Whether it did; elsewhere than on Windows there is nothing to
/// open and the answer is `false`.
///
/// For a windowed process that asks questions: a shell may not wait for one,
/// and then reads what the user types itself.
#[must_use]
pub fn new_console() -> bool {
    #[cfg(windows)]
    {
        windows::new_console()
    }
    #[cfg(unix)]
    {
        false
    }
}

/// Whether the user asked the operating system for high contrast: a contrast
/// theme on Windows, "Increase contrast" on macOS. `None` when the system
/// does not say, and elsewhere, where a desktop is asked through its
/// settings portal, which is no call of this crate's.
#[must_use]
#[cfg_attr(
    target_os = "macos",
    expect(clippy::unnecessary_wraps, reason = "Windows may not say")
)]
pub fn high_contrast() -> Option<bool> {
    #[cfg(windows)]
    {
        windows::high_contrast()
    }
    #[cfg(target_os = "macos")]
    {
        let workspace = objc2_app_kit::NSWorkspace::sharedWorkspace();
        Some(workspace.accessibilityDisplayShouldIncreaseContrast())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        None
    }
}

/// A colour of the operating system's own look, for one of its roles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SystemColour {
    /// What the system draws in it, as a theme file calls it (D1222), such as
    /// `surface`.
    pub role: &'static str,
    /// In red, green and blue.
    pub colour: [u8; 3],
    /// How opaque it is, in percent. macOS draws text and lines in see-through
    /// colours.
    pub percent: u8,
}

/// What the operating system says of a window's looks (D884, D1001, D1220).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WindowLooks {
    /// Whether the user allows see-through windows, or `None` where the
    /// system has no such setting. Where it has one that cannot be read,
    /// `false`.
    pub transparency: Option<bool>,
    /// Whether a window can show the colours of the wallpaper: Mica and Mica
    /// Alt, from Windows build 22621.
    pub mica: bool,
    /// Whether a window can show what is behind it blurred: from Windows
    /// build 17763, and on macOS.
    pub blur: bool,
    /// The accent colour the user chose, in red, green and blue.
    pub accent: Option<[u8; 3]>,
    /// The other colours of the system's own look, in its light form and in
    /// its dark one, as far as it says.
    pub colours: [Vec<SystemColour>; 2],
    /// Whether those are of a contrast theme that the user chose. Both forms
    /// are the same then.
    pub contrast_theme: bool,
    /// Whether the user wants nothing to move by itself, or `None` where the
    /// system does not say.
    pub less_motion: Option<bool>,
    /// Whether the user wants nothing told by colour alone, or `None` where
    /// the system has no such setting, as Windows has none.
    pub without_colour: Option<bool>,
    /// How large the user wants text, as a multiple of the usual size, where
    /// the system has such a setting for every program: on Windows, from 1
    /// to 2.25.
    pub text_size: Option<f64>,
}

/// What Windows draws behind a window.
#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backdrop {
    /// Nothing.
    Nothing,
    /// The colours of the wallpaper: Mica.
    Mica,
    /// The same with a stronger tint, which Windows has behind tabs: Mica
    /// Alt.
    MicaAlt,
    /// What is behind the window, blurred: Acrylic.
    Blur,
}

/// Whether [`draw_behind`] does anything: from Windows build 22621.
#[cfg(windows)]
#[must_use]
pub fn draws_behind() -> bool {
    windows::draws_behind()
}

/// Has Windows draw `what` behind the window whose `HWND` is `window`, in its
/// dark or its light form, and nothing where [`draws_behind`] says no.
///
/// # Errors
///
/// When Windows refuses, as for a window that is gone.
#[cfg(windows)]
pub fn draw_behind(window: isize, what: Backdrop, dark: bool) -> io::Result<()> {
    windows::draw_behind(window, what, dark)
}

/// How Windows is to draw the window of a menu.
#[cfg(windows)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuDress {
    /// The colour of the line around it: red, green and blue.
    pub edge: [u8; 3],
    /// Whether what is behind it is seen through it, blurred.
    pub through: bool,
    /// Whether it is dark.
    pub dark: bool,
}

/// Makes the window whose `HWND` is `window` that of a menu (D1225): a press
/// on it leaves the keys where they are, and Windows rounds its corners as it
/// does its own menus'.
///
/// # Errors
///
/// When Windows refuses, as for a window that is gone.
#[cfg(windows)]
pub fn dress_menu(window: isize, dress: MenuDress) -> io::Result<()> {
    windows::dress_menu(window, dress)
}

/// What the operating system says of a window's looks. Where a desktop is
/// asked over its own protocols, which is no call of this crate's, nothing.
#[must_use]
pub fn window_looks() -> WindowLooks {
    #[cfg(windows)]
    {
        windows::window_looks()
    }
    #[cfg(target_os = "macos")]
    {
        let workspace = objc2_app_kit::NSWorkspace::sharedWorkspace();
        WindowLooks {
            transparency: Some(!workspace.accessibilityDisplayShouldReduceTransparency()),
            mica: false,
            blur: true,
            accent: mac_colour(&objc2_app_kit::NSColor::controlAccentColor()).map(|(c, _)| c),
            colours: mac_colours(),
            contrast_theme: false,
            less_motion: Some(workspace.accessibilityDisplayShouldReduceMotion()),
            without_colour: Some(workspace.accessibilityDisplayShouldDifferentiateWithoutColor()),
            text_size: None,
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        WindowLooks::default()
    }
}

/// A colour of macOS in sRGB, and how opaque it is, in percent.
#[cfg(target_os = "macos")]
fn mac_colour(colour: &objc2_app_kit::NSColor) -> Option<([u8; 3], u8)> {
    let colour = colour.colorUsingColorSpace(&objc2_app_kit::NSColorSpace::sRGBColorSpace())?;
    let part = |share: f64, whole: f64| {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to 0..=255 first"
        )]
        let part = (share * whole).round().clamp(0., whole) as u8;
        part
    };
    let channels = [
        colour.redComponent(),
        colour.greenComponent(),
        colour.blueComponent(),
    ];
    Some((
        channels.map(|share| part(share, 255.)),
        part(colour.alphaComponent(), 100.),
    ))
}

/// The colours of macOS in its light and its dark appearance, whichever is in
/// use: what it calls by a role has another value in each.
#[cfg(target_os = "macos")]
#[expect(unsafe_code, reason = "names of AppKit's appearances (D35, D1222)")]
fn mac_colours() -> [Vec<SystemColour>; 2] {
    use std::cell::RefCell;

    use objc2_app_kit::{
        NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSColor as C,
    };

    // SAFETY: both are constants of AppKit, which this crate links and macOS
    // has had since 10.14.
    let names = unsafe { [NSAppearanceNameAqua, NSAppearanceNameDarkAqua] };
    names.map(|name| {
        let found = RefCell::new(Vec::new());
        let Some(appearance) = NSAppearance::appearanceNamed(name) else {
            return Vec::new();
        };
        let read = block2::StackBlock::new(|| {
            let roles = [
                ("highlight", C::selectedTextBackgroundColor()),
                ("on-highlight", C::selectedTextColor()),
                ("window", C::windowBackgroundColor()),
                ("surface", C::textBackgroundColor()),
                ("sidebar", C::underPageBackgroundColor()),
                ("button", C::controlColor()),
                ("on-button", C::controlTextColor()),
                ("text", C::labelColor()),
                ("text-muted", C::secondaryLabelColor()),
                ("text-disabled", C::disabledControlTextColor()),
                ("link", C::linkColor()),
                ("divider", C::separatorColor()),
                ("danger", C::systemRedColor()),
                ("warning", C::systemOrangeColor()),
                ("success", C::systemGreenColor()),
            ];
            let read = roles.iter().filter_map(|(role, colour)| {
                let (colour, percent) = mac_colour(colour)?;
                Some(SystemColour {
                    role,
                    colour,
                    percent,
                })
            });
            found.borrow_mut().extend(read);
        });
        appearance.performAsCurrentDrawingAppearance(&read);
        found.into_inner()
    })
}

/// Shows `text` in an error dialog titled `title` and returns when the
/// user closes it: for a start refused where nobody reads stderr. Windows
/// only; elsewhere it goes to stderr.
pub fn error_dialog(title: &str, text: &str) {
    #[cfg(windows)]
    {
        windows::error_dialog(title, text);
    }
    #[cfg(unix)]
    {
        use std::io::Write as _;
        drop(writeln!(io::stderr(), "{title}: {text}"));
    }
}

/// Held while this process starts another, by every place that does.
///
/// A handle or descriptor meant for one child is, for a moment, one that any
/// child would get: Windows gives a process started with inherited handles
/// all that are marked so, and macOS cannot make a pipe that is closed in a
/// child from the start. One that got a decoding process's pipe would keep
/// it open, and kyubi would wait for an answer from a process long gone
/// (B863).
#[must_use = "it holds only as long as it is kept"]
pub fn starting() -> impl Drop {
    static STARTING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    STARTING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A child process started by [`spawn_detached`].
#[derive(Debug)]
pub struct DetachedChild {
    #[cfg(windows)]
    inner: windows::Child,
    #[cfg(unix)]
    inner: std::process::Child,
}

impl DetachedChild {
    /// The child's process ID.
    #[must_use]
    pub fn id(&self) -> u32 {
        self.inner.id()
    }

    /// The child's exit code if it has exited, without waiting.
    ///
    /// # Errors
    ///
    /// When the process's state cannot be read.
    pub fn try_wait(&mut self) -> io::Result<Option<i64>> {
        #[cfg(windows)]
        {
            Ok(self.inner.try_wait()?.map(i64::from))
        }
        #[cfg(unix)]
        {
            Ok(self
                .inner
                .try_wait()?
                .map(|status| status.code().map_or(-1, i64::from)))
        }
    }
}

/// Starts `program` with `args`, detached from this process: no console,
/// its own process group, stdin and stdout on the null device, stderr on
/// `stderr` (or the null device), and the variables in `env_remove` taken
/// out of the environment it inherits.
///
/// On Windows the child inherits exactly those three handles
/// (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`), never another inheritable handle
/// of this process, such as the pipe a caller's `$(...)` reads this
/// process's output from. A child holding that pipe would keep the
/// caller waiting until the child exits.
///
/// # Errors
///
/// When the process cannot be started.
pub fn spawn_detached(
    program: &Path,
    args: &[&OsStr],
    env_remove: &[&str],
    stderr: Option<File>,
) -> io::Result<DetachedChild> {
    let _alone = starting();
    #[cfg(windows)]
    {
        windows::spawn_detached(program, args, env_remove, stderr)
            .map(|inner| DetachedChild { inner })
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        let mut command = std::process::Command::new(program);
        command
            .args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(stderr.map_or_else(std::process::Stdio::null, std::process::Stdio::from))
            .process_group(0);
        for name in env_remove {
            command.env_remove(name);
        }
        command.spawn().map(|inner| DetachedChild { inner })
    }
}

/// What opens the links of a scheme.
#[cfg(windows)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkOpener {
    /// Nothing does.
    Nobody,
    /// This command, whoever chose it.
    Command(String),
    /// The system does not say, as it may of a program from its store.
    Unknown,
}

/// What opens links of `scheme` (`matrix`, without the colon) now.
#[cfg(windows)]
pub fn link_opener(scheme: &str) -> LinkOpener {
    windows::link_opener(scheme)
}

/// Tells the system's shell that an entry of what opens what was written.
#[cfg(windows)]
pub fn link_openers_changed() {
    windows::link_openers_changed();
}

#[cfg(all(test, windows))]
mod tests {
    use std::ffi::OsStr;
    use std::path::Path;

    #[test]
    fn command_lines_quote_as_the_msvc_runtime_parses() {
        let line = super::windows::command_line(
            Path::new(r"C:\Program Files\kyubi.exe"),
            &[
                OsStr::new("--data-root"),
                OsStr::new(r"C:\a b\c\"),
                OsStr::new(r#"say "hi""#),
                OsStr::new(""),
                OsStr::new(r"plain\path"),
            ],
        );
        assert_eq!(
            line,
            OsStr::new(
                r#""C:\Program Files\kyubi.exe" --data-root "C:\a b\c\\" "say \"hi\"" "" plain\path"#
            )
        );
    }
}
