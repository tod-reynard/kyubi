// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Win32 calls, through the `windows` crate (D35). Every `unsafe` block
//! holds one operation and says why it is sound; nothing here decides policy.

use std::ffi::{OsStr, OsString, c_void};
use std::fs::File;
use std::io;
use std::io::{Read as _, Write as _};
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, IntoRawHandle as _};
use std::path::Path;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    CloseHandle, ERROR_NO_ASSOCIATION, ERROR_PIPE_CONNECTED, HANDLE, HANDLE_FLAG_INHERIT,
    HANDLE_FLAGS, HLOCAL, LocalFree, MAX_PATH, SetHandleInformation, WAIT_OBJECT_0,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, HBITMAP,
    HDC, ReleaseDC,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
    GetNamedSecurityInfoW, GetSecurityInfo, SDDL_REVISION_1, SE_FILE_OBJECT, SE_KERNEL_OBJECT,
    SetNamedSecurityInfoW, SetSecurityInfo,
};
use windows::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, ACL_SIZE_INFORMATION, AclSizeInformation, CopySid,
    CreateWellKnownSid, DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetAclInformation,
    GetSecurityDescriptorControl, GetSecurityDescriptorDacl, GetSecurityDescriptorOwner,
    GetTokenInformation, OBJECT_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION,
    PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SE_DACL_PROTECTED,
    SECURITY_ATTRIBUTES, SECURITY_MAX_SID_SIZE, TOKEN_QUERY, TOKEN_USER, TokenUser,
    WELL_KNOWN_SID_TYPE, WinBuiltinAdministratorsSid, WinCreatorOwnerRightsSid, WinLocalSystemSid,
};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_FIRST_PIPE_INSTANCE, GetVolumeInformationByHandleW,
    PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION,
};
use windows::Win32::Storage::FileSystem::{GetVolumeInformationW, GetVolumePathNameW};
use windows::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AllocConsole, AttachConsole, FreeConsole, GetStdHandle,
    STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle,
};
use windows::Win32::System::ErrorReporting::{
    WER_FAULT_REPORTING_FLAG_NOHEAP, WerAddExcludedApplication, WerSetFlags,
};
use windows::Win32::System::Memory::{
    MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualLock,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeServerProcessId,
    PIPE_READMODE_MESSAGE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_MESSAGE, PIPE_WAIT, PeekNamedPipe,
};
use windows::Win32::System::SystemInformation::{
    ComputerNamePhysicalDnsHostname, GetComputerNameExW,
};
use windows::Win32::System::Threading::{
    CREATE_NEW_PROCESS_GROUP, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DETACHED_PROCESS,
    DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess,
    GetExitCodeProcess, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
    OpenProcessToken, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION,
    ProcessImageLoadPolicy, STARTF_USESTDHANDLES, STARTUPINFOEXW, SetProcessMitigationPolicy,
    UpdateProcThreadAttribute, WaitForSingleObject,
};
use windows::Win32::System::WindowsProgramming::GetUserNameW;
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::Shell::{
    ASSOCF_INIT_IGNOREUNKNOWN, ASSOCF_IS_PROTOCOL, ASSOCF_NOTRUNCATE, ASSOCSTR, ASSOCSTR_APPID,
    ASSOCSTR_COMMAND, ASSOCSTR_EXECUTABLE, AssocQueryStringW, SHCNE_ASSOCCHANGED, SHCNF_IDLIST,
    SHChangeNotify, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, DestroyIcon, GetIconInfo, HICON, ICONINFO, MB_ICONERROR, MB_OK,
    MB_SETFOREGROUND, MessageBoxW, PrivateExtractIconsW, SPI_GETHIGHCONTRAST, SW_SHOWNORMAL,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::{PCWSTR, PWSTR, w};

use crate::handover::{AFTER_ERROR, MeetingPlace, PATIENCE, TAKEN, not_taken};
use crate::{
    AceFact, AceKind, AclFacts, BrowserIcon, FolderFacts, LinkOpener, Opened, Owner, Rights,
    Trustee,
};

/// `ACCESS_ALLOWED_ACE_TYPE` and `ACCESS_DENIED_ACE_TYPE` (winnt.h).
const ACCESS_ALLOWED: u8 = 0;
const ACCESS_DENIED: u8 = 1;

/// The volume flag of a file system with named streams (winnt.h).
const FILE_NAMED_STREAMS: u32 = 0x0004_0000;

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

/// The system's own error of a call. `windows` hands out the `HRESULT` that
/// its number is wrapped in (`HRESULT_FROM_WIN32`, `0x8007` and the number),
/// which the standard library takes for a number of its own and knows no kind
/// for: a missing file would not be [`io::ErrorKind::NotFound`].
pub(crate) fn win_err(e: &windows::core::Error) -> io::Error {
    let code = e.code().0;
    let number = code & 0xFFFF;
    io::Error::from_raw_os_error(if code.cast_unsigned() >> 16 == 0x8007 {
        number
    } else {
        code
    })
}

// --- Files -------------------------------------------------------------------

/// Whether the file system an open file is on keeps named streams.
#[expect(unsafe_code, reason = "Win32 volume query (D304)")]
pub(crate) fn holds_streams(file: &File) -> io::Result<bool> {
    let mut flags = 0;
    // SAFETY: the handle is `file`'s, open for the call, and `flags` is a
    // writable `u32`; nothing else is asked for.
    unsafe {
        GetVolumeInformationByHandleW(
            HANDLE(file.as_raw_handle()),
            None,
            None,
            None,
            Some(&raw mut flags),
            None,
        )
    }
    .map_err(|e| win_err(&e))?;
    Ok(flags & FILE_NAMED_STREAMS != 0)
}

// --- Directories -------------------------------------------------------------

/// `flush_names` in the crate's root.
#[expect(unsafe_code, reason = "the name of a volume's file system (D792)")]
pub(crate) fn flush_names(dir: &Path) -> io::Result<bool> {
    // Its flush asks for the right to write.
    let dir = File::options()
        .write(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(dir)?;
    dir.sync_all()?;
    let mut name = [0_u16; 16];
    // SAFETY: the handle is of a directory that is open until the end of this
    // function, and the buffer is passed with its length.
    unsafe {
        GetVolumeInformationByHandleW(
            HANDLE(dir.as_raw_handle()),
            None,
            None,
            None,
            None,
            Some(&mut name),
        )
    }
    .map_err(|e| win_err(&e))?;
    Ok(wide_text(&name) == "NTFS")
}

// --- Console and dialog ------------------------------------------------------

/// Attaches the parent's console, if it has one, and says whether stderr
/// leads anywhere afterwards.
#[expect(unsafe_code, reason = "Win32 console attachment (D93)")]
pub(crate) fn attach_parent_console() -> bool {
    // SAFETY: the call takes no pointer. It fails when the parent has no
    // console or this process has one already, which changes nothing.
    let attached = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.is_ok();
    // SAFETY: the call takes no pointer and returns a borrowed handle.
    let stderr = unsafe { GetStdHandle(STD_ERROR_HANDLE) };
    attached || stderr.is_ok_and(|handle| !handle.is_invalid())
}

/// Leaves the console this process has, if any, and opens one of its own
/// for its standard streams. Whether all three lead there.
#[expect(unsafe_code, reason = "Win32 console window (D623)")]
pub(crate) fn new_console() -> bool {
    // SAFETY: the call takes no pointer. Without a console it fails, which is
    // as good.
    let _none = unsafe { FreeConsole() };
    // SAFETY: the call takes no pointer.
    unsafe { AllocConsole() }.is_ok()
        && [
            (STD_INPUT_HANDLE, "CONIN$"),
            (STD_OUTPUT_HANDLE, "CONOUT$"),
            (STD_ERROR_HANDLE, "CONOUT$"),
        ]
        .into_iter()
        .all(|(stream, device)| {
            let Ok(file) = File::options().read(true).write(true).open(device) else {
                return false;
            };
            // SAFETY: the handle is open and stays so until the process ends:
            // nothing owns it from here on.
            unsafe { SetStdHandle(stream, HANDLE(file.into_raw_handle())) }.is_ok()
        })
}

/// A modal error dialog with an OK button, in front of other windows.
#[expect(unsafe_code, reason = "Win32 message box (D93)")]
pub(crate) fn error_dialog(title: &str, text: &str) {
    let title = wide(OsStr::new(title));
    let text = wide(OsStr::new(text));
    // SAFETY: both strings are NUL-terminated and outlive the call, which
    // returns only once the dialog is closed.
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(text.as_ptr()),
            PCWSTR(title.as_ptr()),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
        );
    }
}

/// Whether a contrast theme is on, or `None` when Windows does not say.
#[expect(unsafe_code, reason = "Win32 system parameter (D35, D401)")]
pub(crate) fn high_contrast() -> Option<bool> {
    let size = u32::try_from(size_of::<HIGHCONTRASTW>()).ok()?;
    let mut answer = HIGHCONTRASTW {
        cbSize: size,
        ..Default::default()
    };
    // SAFETY: `answer` is a HIGHCONTRASTW with its size set, which the call
    // fills before it returns. The scheme's name it points to is not read.
    unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            size,
            Some((&raw mut answer).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .ok()?;
    Some(answer.dwFlags.contains(HCF_HIGHCONTRASTON))
}

/// The transparency setting, the effects this build can draw, the accent
/// colour, the animation effects and the text size. A transparency setting
/// that cannot be read counts as off.
pub(crate) fn window_looks() -> crate::WindowLooks {
    use windows::UI::ViewManagement::{UIColorType as C, UISettings};

    /// The accent colour's three lighter and three darker shades, as a theme
    /// file calls them.
    const SHADES: [(&str, C); 6] = [
        ("accent-light-1", C::AccentLight1),
        ("accent-light-2", C::AccentLight2),
        ("accent-light-3", C::AccentLight3),
        ("accent-dark-1", C::AccentDark1),
        ("accent-dark-2", C::AccentDark2),
        ("accent-dark-3", C::AccentDark3),
    ];

    let build = build_number().unwrap_or(0);
    let settings = UISettings::new();
    let settings = settings.as_ref().ok();
    let transparency = settings.and_then(|s| s.AdvancedEffectsEnabled().ok());
    let colour = |of: C| {
        let colour = settings.and_then(|s| s.GetColorValue(of).ok())?;
        Some([colour.R, colour.G, colour.B])
    };
    let contrast_theme = high_contrast() == Some(true);
    let colours: Vec<crate::SystemColour> = if contrast_theme {
        contrast_colours().to_vec()
    } else {
        let shades = SHADES.iter().filter_map(|(role, of)| {
            Some(crate::SystemColour {
                role,
                colour: colour(*of)?,
                percent: 100,
            })
        });
        shades.collect()
    };
    let animations = settings.and_then(|s| s.AnimationsEnabled().ok());
    let text = settings.and_then(|s| s.TextScaleFactor().ok());
    crate::WindowLooks {
        transparency: Some(transparency.unwrap_or(false)),
        mica: build >= 22621,
        blur: build >= 17763,
        accent: colour(C::Accent),
        colours: [colours.clone(), colours],
        contrast_theme,
        less_motion: animations.map(|on| !on),
        without_colour: None,
        text_size: text,
    }
}

/// The eight colours of the contrast theme in use, each for what Windows
/// says to draw in it
/// (<https://learn.microsoft.com/en-us/windows/apps/design/accessibility/high-contrast-themes>),
/// and for the outlines, which it has in the colour of text.
#[expect(unsafe_code, reason = "Win32 system colours (D35, D1222)")]
fn contrast_colours() -> [crate::SystemColour; 11] {
    use windows::Win32::Graphics::Gdi::{
        COLOR_BTNFACE, COLOR_BTNTEXT, COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT,
        COLOR_HOTLIGHT, COLOR_WINDOW, COLOR_WINDOWTEXT, GetSysColor,
    };

    [
        ("window", COLOR_WINDOW),
        ("surface", COLOR_WINDOW),
        ("text", COLOR_WINDOWTEXT),
        ("border", COLOR_WINDOWTEXT),
        ("divider", COLOR_WINDOWTEXT),
        ("text-disabled", COLOR_GRAYTEXT),
        ("link", COLOR_HOTLIGHT),
        ("highlight", COLOR_HIGHLIGHT),
        ("on-highlight", COLOR_HIGHLIGHTTEXT),
        ("button", COLOR_BTNFACE),
        ("on-button", COLOR_BTNTEXT),
    ]
    .map(|(role, of)| {
        // SAFETY: the call takes an index and gives a number.
        let [red, green, blue, _] = unsafe { GetSysColor(of) }.to_le_bytes();
        crate::SystemColour {
            role,
            colour: [red, green, blue],
            percent: 100,
        }
    })
}

/// Whether this build of Windows has `DWMWA_SYSTEMBACKDROP_TYPE`.
pub(crate) fn draws_behind() -> bool {
    build_number().is_some_and(|build| build >= 22621)
}

/// More pixels than a window is high.
const TALL: i32 = 20_000;

/// Sets what the window manager draws behind a window, and extends the
/// window's frame under all of it: Windows draws a backdrop only where the
/// frame is, and GPUI 0.3.0 doesn't extend it (B915). It is extended from
/// below, since a frame that reaches in from above, or from every side at
/// once, has Windows' own buttons on it (B916).
#[expect(unsafe_code, reason = "Win32 window backdrop (D35, D1001)")]
pub(crate) fn draw_behind(window: isize, what: crate::Backdrop, dark: bool) -> io::Result<()> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{
        DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TABBEDWINDOW, DWMSBT_TRANSIENTWINDOW,
        DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWINDOWATTRIBUTE,
        DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
    };
    use windows::Win32::UI::Controls::MARGINS;

    if !draws_behind() {
        return Ok(());
    }
    let window = HWND(std::ptr::without_provenance_mut(window.cast_unsigned()));
    let (kind, height) = match what {
        crate::Backdrop::Nothing => (DWMSBT_NONE, 0),
        crate::Backdrop::Mica => (DWMSBT_MAINWINDOW, TALL),
        crate::Backdrop::MicaAlt => (DWMSBT_TABBEDWINDOW, TALL),
        crate::Backdrop::Blur => (DWMSBT_TRANSIENTWINDOW, TALL),
    };
    let margins = MARGINS {
        cyBottomHeight: height,
        ..Default::default()
    };
    let set = |name: DWMWINDOWATTRIBUTE, value: i32| {
        // SAFETY: both attributes used here are four bytes wide, read during
        // the call from `value`. The call checks the handle.
        unsafe { DwmSetWindowAttribute(window, name, (&raw const value).cast(), 4) }
    };
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, i32::from(dark))?;
    set(DWMWA_SYSTEMBACKDROP_TYPE, kind.0)?;
    // SAFETY: `margins` is read during the call, which checks the handle.
    unsafe { DwmExtendFrameIntoClientArea(window, &raw const margins) }?;
    Ok(())
}

/// See [`crate::dress_menu`].
#[expect(unsafe_code, reason = "Win32 window of a menu (D35, D1225)")]
pub(crate) fn dress_menu(window: isize, dress: crate::MenuDress) -> io::Result<()> {
    use windows::Win32::Foundation::{HWND, SetLastError, WIN32_ERROR};
    use windows::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_NOACTIVATE,
    };

    let handle = HWND(std::ptr::without_provenance_mut(window.cast_unsigned()));
    let more = isize::try_from(WS_EX_NOACTIVATE.0).map_err(io::Error::other)?;
    // SAFETY: the call checks the handle and takes no other pointer.
    let style = unsafe { GetWindowLongPtrW(handle, GWL_EXSTYLE) };
    // The style before, which may be 0 without an error, is told from a
    // failure by the last error alone.
    // SAFETY: it sets a number of this thread.
    unsafe { SetLastError(WIN32_ERROR(0)) };
    // SAFETY: the call checks the handle, and the style is a number.
    let before = unsafe { SetWindowLongPtrW(handle, GWL_EXSTYLE, style | more) };
    if before == 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(0) {
            return Err(error);
        }
    }
    let [red, green, blue] = dress.edge;
    let edge = u32::from_le_bytes([red, green, blue, 0]);
    for (name, value) in [
        (
            DWMWA_WINDOW_CORNER_PREFERENCE,
            DWMWCP_ROUND.0.cast_unsigned(),
        ),
        (DWMWA_BORDER_COLOR, edge),
    ] {
        // SAFETY: both attributes are four bytes wide and read during the
        // call, which checks the handle.
        unsafe { DwmSetWindowAttribute(handle, name, (&raw const value).cast(), 4) }?;
    }
    let behind = if dress.through {
        crate::Backdrop::Blur
    } else {
        crate::Backdrop::Nothing
    };
    draw_behind(window, behind, dress.dark)
}

/// The build of Windows, such as 22621.
#[expect(unsafe_code, reason = "the system's version (D35, D1001)")]
fn build_number() -> Option<u32> {
    use windows::Wdk::System::SystemServices::RtlGetVersion;
    use windows::Win32::System::SystemInformation::OSVERSIONINFOW;

    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: u32::try_from(size_of::<OSVERSIONINFOW>()).ok()?,
        ..Default::default()
    };
    // SAFETY: `version` has its size set and is filled before the call
    // returns.
    unsafe { RtlGetVersion(&raw mut version) }.ok().ok()?;
    Some(version.dwBuildNumber)
}

// --- SIDs --------------------------------------------------------------------

/// A SID in an owned, suitably aligned buffer.
pub(crate) struct OwnedSid {
    // u64 storage keeps the SID's u32 sub-authorities aligned.
    buf: Vec<u64>,
}

impl OwnedSid {
    pub(crate) fn psid(&self) -> PSID {
        PSID(self.buf.as_ptr().cast_mut().cast())
    }
}

#[expect(unsafe_code, reason = "Win32 SID construction (D35)")]
pub(crate) fn well_known_sid(kind: WELL_KNOWN_SID_TYPE) -> io::Result<OwnedSid> {
    let mut buf = vec![0u64; (SECURITY_MAX_SID_SIZE as usize).div_ceil(8)];
    let mut size = SECURITY_MAX_SID_SIZE;
    // SAFETY: `buf` holds SECURITY_MAX_SID_SIZE writable bytes, the size the
    // call is told, and no domain SID is needed for these machine-wide SIDs.
    unsafe {
        CreateWellKnownSid(
            kind,
            None,
            Some(PSID(buf.as_mut_ptr().cast())),
            &raw mut size,
        )
    }
    .map_err(|e| win_err(&e))?;
    Ok(OwnedSid { buf })
}

/// The SID of the user this process runs as, from its token.
#[expect(unsafe_code, reason = "Win32 token query (D35)")]
pub(crate) fn current_user_sid() -> io::Result<OwnedSid> {
    let mut token = HANDLE::default();
    // SAFETY: GetCurrentProcess returns a pseudo-handle that needs no closing.
    let process = unsafe { GetCurrentProcess() };
    // SAFETY: `token` is a valid out-pointer; the handle is closed below.
    unsafe { OpenProcessToken(process, TOKEN_QUERY, &raw mut token) }.map_err(|e| win_err(&e))?;
    let token = Handle(token);
    let mut len = 0u32;
    // SAFETY: a null buffer of length 0 asks only for the needed length,
    // written to `len`; the call fails with ERROR_INSUFFICIENT_BUFFER by design.
    let _sizing = unsafe { GetTokenInformation(token.0, TokenUser, None, 0, &raw mut len) };
    let mut buf = vec![0u64; (len as usize).div_ceil(8)];
    // SAFETY: `buf` holds at least `len` writable bytes, aligned for TOKEN_USER.
    unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            Some(buf.as_mut_ptr().cast()),
            len,
            &raw mut len,
        )
    }
    .map_err(|e| win_err(&e))?;
    // SAFETY: the call above wrote a TOKEN_USER at the start of `buf`.
    let sid = unsafe { buf.as_ptr().cast::<TOKEN_USER>().read() }.User.Sid;
    // Copy the SID out of `buf`, which it points into.
    let mut out = vec![0u64; (SECURITY_MAX_SID_SIZE as usize).div_ceil(8)];
    // SAFETY: `out` holds SECURITY_MAX_SID_SIZE writable bytes; `sid` points
    // into `buf`, which is alive.
    unsafe { CopySid(SECURITY_MAX_SID_SIZE, PSID(out.as_mut_ptr().cast()), sid) }
        .map_err(|e| win_err(&e))?;
    Ok(OwnedSid { buf: out })
}

/// The SID of the user this process runs as, as SDDL writes it.
#[expect(unsafe_code, reason = "Win32 SID conversion (D35)")]
fn current_user_text() -> io::Result<String> {
    let user = current_user_sid()?;
    let mut string = PWSTR::null();
    // SAFETY: `user` is a valid SID in a live buffer; the string the call
    // allocates is freed by take_local_wide.
    unsafe { ConvertSidToStringSidW(user.psid(), &raw mut string) }.map_err(|e| win_err(&e))?;
    Ok(take_local_wide(string))
}

/// Converts a `LocalAlloc`-allocated wide string to a Rust string and frees it.
#[expect(unsafe_code, reason = "Win32 string conversion (D35)")]
fn take_local_wide(string: PWSTR) -> String {
    // SAFETY: `string` is a NUL-terminated wide string the OS allocated.
    let text = unsafe { string.to_string() }.unwrap_or_default();
    // SAFETY: the string was allocated with LocalAlloc and is not used again.
    let _freed = unsafe { LocalFree(Some(HLOCAL(string.0.cast()))) };
    text
}

// --- security descriptors ----------------------------------------------------

/// A self-relative security descriptor the OS allocated, freed on drop.
struct SecurityDescriptor(PSECURITY_DESCRIPTOR);

impl SecurityDescriptor {
    #[expect(unsafe_code, reason = "Win32 SDDL parsing (D35)")]
    fn from_sddl(sddl: &str) -> io::Result<Self> {
        let text = wide(OsStr::new(sddl));
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `text` is NUL-terminated and outlives the call; the
        // descriptor it allocates is freed by Drop.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(text.as_ptr()),
                SDDL_REVISION_1,
                &raw mut sd,
                None,
            )
        }
        .map_err(|e| win_err(&e))?;
        Ok(Self(sd))
    }

    #[expect(unsafe_code, reason = "Win32 security descriptor query (D35)")]
    fn dacl(&self) -> io::Result<*mut ACL> {
        let mut present = windows::core::BOOL::default();
        let mut defaulted = windows::core::BOOL::default();
        let mut dacl: *mut ACL = std::ptr::null_mut();
        // SAFETY: `self.0` is a valid descriptor; the out-pointers are valid,
        // and the DACL pointer it returns lives as long as the descriptor.
        unsafe {
            GetSecurityDescriptorDacl(self.0, &raw mut present, &raw mut dacl, &raw mut defaulted)
        }
        .map_err(|e| win_err(&e))?;
        Ok(dacl)
    }

    #[expect(unsafe_code, reason = "Win32 security descriptor query (D35)")]
    fn protected(&self) -> io::Result<bool> {
        let mut control = 0u16;
        let mut revision = 0u32;
        // SAFETY: `self.0` is a valid descriptor; the out-pointers are valid.
        unsafe { GetSecurityDescriptorControl(self.0, &raw mut control, &raw mut revision) }
            .map_err(|e| win_err(&e))?;
        Ok(control & SE_DACL_PROTECTED.0 != 0)
    }
}

impl Drop for SecurityDescriptor {
    #[expect(unsafe_code, reason = "Win32 free (D35)")]
    fn drop(&mut self) {
        // SAFETY: the descriptor was allocated by the OS with LocalAlloc and
        // nothing borrows it past this point.
        let _freed = unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
    }
}

// --- directory ACLs ----------------------------------------------------------

/// Gives `dir` a protected DACL that allows full control to the current
/// user, SYSTEM and Administrators only, inherited by everything created
/// inside it (privacy-and-security.md, File permissions).
#[expect(unsafe_code, reason = "Win32 ACL write (D35)")]
pub(crate) fn set_owner_only(dir: &Path) -> io::Result<()> {
    let user = current_user_text()?;
    let sd = SecurityDescriptor::from_sddl(&format!(
        "D:P(A;OICI;FA;;;{user})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)"
    ))?;
    let dacl = sd.dacl()?;
    let path = wide(dir.as_os_str());
    // SAFETY: `path` is NUL-terminated; `dacl` points into `sd`, which lives
    // to the end of this function.
    let status = unsafe {
        SetNamedSecurityInfoW(
            PCWSTR(path.as_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(dacl.cast_const()),
            None,
        )
    };
    status.ok().map_err(|e| win_err(&e))
}

/// Reads the security descriptor of `path`, as far as `what` says.
#[expect(unsafe_code, reason = "Win32 security query (D35)")]
fn descriptor_of(path: &Path, what: OBJECT_SECURITY_INFORMATION) -> io::Result<SecurityDescriptor> {
    let wide_path = wide(path.as_os_str());
    let mut raw = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `wide_path` is NUL-terminated; the descriptor it allocates is
    // freed by SecurityDescriptor's Drop.
    let status = unsafe {
        GetNamedSecurityInfoW(
            PCWSTR(wide_path.as_ptr()),
            SE_FILE_OBJECT,
            what,
            None,
            None,
            None,
            None,
            &raw mut raw,
        )
    };
    status.ok().map_err(|e| win_err(&e))?;
    Ok(SecurityDescriptor(raw))
}

/// Reads `path`'s DACL.
pub(crate) fn read_acl(path: &Path) -> io::Result<AclFacts> {
    facts_of(&descriptor_of(path, DACL_SECURITY_INFORMATION)?)
}

/// Whose `dir` is, its DACL, and whether its volume keeps such things.
#[expect(unsafe_code, reason = "Win32 security query (D35)")]
pub(crate) fn folder_facts(dir: &Path) -> io::Result<FolderFacts> {
    let sd = descriptor_of(dir, OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION)?;
    let mut sid = PSID::default();
    let mut defaulted = windows::core::BOOL::default();
    // SAFETY: `sd` is a valid descriptor; both out-pointers are live.
    unsafe { GetSecurityDescriptorOwner(sd.0, &raw mut sid, &raw mut defaulted) }
        .map_err(|e| win_err(&e))?;
    let is = |known: &OwnedSid| {
        // SAFETY: a null SID is not passed on; `sid` points into `sd`, and
        // `known` is a valid SID in a live buffer.
        !sid.is_invalid() && unsafe { EqualSid(sid, known.psid()) }.is_ok()
    };
    let owner = if is(&current_user_sid()?) {
        Owner::CurrentUser
    } else if is(&well_known_sid(WinLocalSystemSid)?)
        || is(&well_known_sid(WinBuiltinAdministratorsSid)?)
    {
        Owner::System
    } else {
        Owner::Other
    };
    Ok(FolderFacts {
        owner,
        rights: Rights::Acl(facts_of(&sd)?),
        volume_keeps_rights: volume_keeps_rights(dir).unwrap_or(true),
    })
}

/// `FILE_PERSISTENT_ACLS` (winnt.h): the volume keeps and enforces ACLs.
const PERSISTENT_ACLS: u32 = 0x8;

/// Whether the volume that holds `path` keeps access lists.
#[expect(unsafe_code, reason = "Win32 volume query (D35)")]
fn volume_keeps_rights(path: &Path) -> io::Result<bool> {
    let path = wide(path.as_os_str());
    // The root is never longer than the path, but for a relative one.
    let mut root = vec![0u16; path.len().max(MAX_PATH as usize) + 1];
    // SAFETY: `path` is NUL-terminated; the call writes at most the length of
    // `root`, which it is given.
    unsafe { GetVolumePathNameW(PCWSTR(path.as_ptr()), &mut root) }.map_err(|e| win_err(&e))?;
    let mut flags = 0;
    // SAFETY: `root` is NUL-terminated by the call above; `flags` is live.
    unsafe {
        GetVolumeInformationW(
            PCWSTR(root.as_ptr()),
            None,
            None,
            None,
            Some(&raw mut flags),
            None,
        )
    }
    .map_err(|e| win_err(&e))?;
    Ok(flags & PERSISTENT_ACLS != 0)
}

/// The DACL of `sd` as plain facts.
#[expect(unsafe_code, reason = "Win32 ACL read (D35)")]
fn facts_of(sd: &SecurityDescriptor) -> io::Result<AclFacts> {
    let protected = sd.protected()?;
    let dacl = sd.dacl()?;
    if dacl.is_null() {
        return Ok(AclFacts {
            protected,
            dacl_present: false,
            aces: Vec::new(),
        });
    }

    let user = current_user_sid()?;
    let system = well_known_sid(WinLocalSystemSid)?;
    let admins = well_known_sid(WinBuiltinAdministratorsSid)?;
    let owner_rights = well_known_sid(WinCreatorOwnerRightsSid)?;
    let known = [
        (Trustee::CurrentUser, &user),
        (Trustee::System, &system),
        (Trustee::Administrators, &admins),
        (Trustee::OwnerRights, &owner_rights),
    ];

    // SAFETY: `dacl` is non-null and points to the DACL inside `sd`, which the
    // caller keeps for the whole call; the descriptor the OS allocated holds
    // the ACL's `AclSize` bytes.
    let aces = unsafe { read_aces(dacl, &known) }?;
    Ok(AclFacts {
        protected,
        dacl_present: true,
        aces,
    })
}

/// New memory of `len` bytes, all zero, at a page boundary, which is never
/// given back; and whether the system keeps it out of its page file.
#[expect(unsafe_code, reason = "Win32 memory locking (D35, D639)")]
pub(crate) fn locked_pages(len: usize) -> io::Result<(NonNull<u8>, bool)> {
    // SAFETY: new memory wherever the system has room touches none in use.
    let memory = unsafe { VirtualAlloc(None, len, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) };
    let start = NonNull::new(memory.cast::<u8>()).ok_or_else(io::Error::last_os_error)?;
    // SAFETY: the `len` bytes at `memory` were allocated above.
    let locked = unsafe { VirtualLock(memory, len) }.is_ok();
    Ok((start, locked))
}

// --- this process ------------------------------------------------------------

/// What the user's other programs may still do with this process: wait for
/// its end, see that it runs and end it (`SYNCHRONIZE`,
/// `PROCESS_QUERY_LIMITED_INFORMATION` and `PROCESS_TERMINATE`, winnt.h). It
/// is what Windows leaves of a protected process.
const OTHERS_MAY: u32 = 0x0010_0000 | 0x1000 | 0x0001;

/// `PROCESS_MITIGATION_IMAGE_LOAD_POLICY`'s `NoRemoteImages` and
/// `NoLowMandatoryLabelImages` (winnt.h).
const NO_REMOTE_OR_LOW_IMAGES: u32 = 0b11;

/// Takes from the user's other programs the right to read this process's
/// memory, to write it and to change this list again. The `OWNER RIGHTS` entry
/// is what holds the last of these: without one, whoever owns a process may
/// always rewrite its DACL.
#[expect(unsafe_code, reason = "Win32 process ACL write (D632)")]
pub(crate) fn refuse_others() -> io::Result<()> {
    let user = current_user_text()?;
    let sd = SecurityDescriptor::from_sddl(&format!(
        "D:P(A;;{OTHERS_MAY:#x};;;{user})(A;;RC;;;OW)(A;;0x1fffff;;;SY)(A;;0x1fffff;;;BA)"
    ))?;
    let dacl = sd.dacl()?;
    // SAFETY: GetCurrentProcess returns a pseudo-handle that needs no closing.
    let process = unsafe { GetCurrentProcess() };
    // SAFETY: the pseudo-handle has every right to this process; `dacl` points
    // into `sd`, which lives to the end of this function.
    let status = unsafe {
        SetSecurityInfo(
            process,
            SE_KERNEL_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(dacl.cast_const()),
            None,
        )
    };
    status.ok().map_err(|e| win_err(&e))
}

/// Reads this process's DACL into plain facts.
#[expect(unsafe_code, reason = "Win32 process ACL read (D632)")]
pub(crate) fn read_process_acl() -> io::Result<AclFacts> {
    let mut raw = PSECURITY_DESCRIPTOR::default();
    // SAFETY: GetCurrentProcess returns a pseudo-handle that needs no closing.
    let process = unsafe { GetCurrentProcess() };
    // SAFETY: the pseudo-handle has every right to this process; the
    // descriptor the call allocates is freed by SecurityDescriptor's Drop.
    let status = unsafe {
        GetSecurityInfo(
            process,
            SE_KERNEL_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            None,
            None,
            Some(&raw mut raw),
        )
    };
    status.ok().map_err(|e| win_err(&e))?;
    facts_of(&SecurityDescriptor(raw))
}

/// Keeps this process's memory out of Windows Error Reporting: no report is
/// made for this program under this user, nor for `others`, which cannot ask
/// for themselves, and one of this program's made all the same (an
/// administrator's setting) leaves the heap out.
#[expect(unsafe_code, reason = "Windows Error Reporting (D632)")]
pub(crate) fn no_crash_reports(others: &[&str]) -> io::Result<()> {
    // SAFETY: the call takes no pointer.
    unsafe { WerSetFlags(WER_FAULT_REPORTING_FLAG_NOHEAP) }.map_err(|e| win_err(&e))?;
    let program = std::env::current_exe()?;
    let own = program.file_name().ok_or(io::ErrorKind::NotFound)?;
    for name in others.iter().map(OsStr::new).chain([own]) {
        let name = wide(name);
        // SAFETY: `name` is NUL-terminated and outlives the call.
        unsafe { WerAddExcludedApplication(PCWSTR(name.as_ptr()), false) }
            .map_err(|e| win_err(&e))?;
    }
    Ok(())
}

/// Has Windows refuse to load a library from another machine, or one that a
/// program of low integrity wrote.
#[expect(unsafe_code, reason = "Win32 process mitigation (D632)")]
pub(crate) fn no_foreign_libraries() -> io::Result<()> {
    let flags = NO_REMOTE_OR_LOW_IMAGES;
    // SAFETY: the policy's structure is one 32-bit set of flags, which `flags`
    // is; the call reads it before it returns.
    unsafe {
        SetProcessMitigationPolicy(
            ProcessImageLoadPolicy,
            (&raw const flags).cast(),
            size_of::<u32>(),
        )
    }
    .map_err(|e| win_err(&e))
}

/// The length of a SID with no sub-authorities: its revision, its
/// sub-authority count and its six-byte identifier authority (winnt.h's
/// `SID`). Each sub-authority adds a `u32`.
const SID_MIN_LEN: usize = 8;
/// Where a SID keeps its sub-authority count.
const SID_COUNT_AT: usize = 1;

fn malformed_ace() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "an ACL entry does not fit its ACL or is too short for its contents",
    )
}

/// Reads the entries of the ACL at `dacl`, naming each trustee found in
/// `known`.
///
/// Nothing is read outside the ACL's `AclSize` bytes or past an entry's
/// `AceSize`: an entry that does not fit the ACL, or an allowed or denied
/// entry whose size does not cover its mask and its whole SID, is an
/// `InvalidData` error.
///
/// # Safety
///
/// `dacl` must point to an ACL whose header's `AclSize` bytes are readable
/// for the whole call.
#[expect(unsafe_code, reason = "Win32 ACL read (D35)")]
unsafe fn read_aces(dacl: *const ACL, known: &[(Trustee, &OwnedSid)]) -> io::Result<Vec<AceFact>> {
    // SAFETY: the caller guarantees the ACL header at `dacl` is readable.
    let acl_size = usize::from(unsafe { dacl.read_unaligned() }.AclSize);
    let mut info = ACL_SIZE_INFORMATION::default();
    // SAFETY: `dacl` is a readable ACL (the caller's guarantee); `info` is a
    // writable ACL_SIZE_INFORMATION of the size given.
    unsafe {
        GetAclInformation(
            dacl,
            (&raw mut info).cast::<c_void>(),
            u32::try_from(size_of::<ACL_SIZE_INFORMATION>()).unwrap_or(u32::MAX),
            AclSizeInformation,
        )
    }
    .map_err(|e| win_err(&e))?;

    let sid_at = std::mem::offset_of!(ACCESS_ALLOWED_ACE, SidStart);
    let mut aces = Vec::new();
    for index in 0..info.AceCount {
        let mut ace: *mut c_void = std::ptr::null_mut();
        // SAFETY: `index` is below the ACL's ACE count; `ace` receives a
        // pointer into the ACL.
        unsafe { GetAce(dacl, index, &raw mut ace) }.map_err(|e| win_err(&e))?;
        if ace.is_null() {
            return Err(malformed_ace());
        }
        // The bytes of the ACL from the entry's start to the ACL's end. An
        // entry outside the ACL has none: one before it wraps to an offset
        // beyond `acl_size`.
        let room = acl_size
            .checked_sub(ace.addr().wrapping_sub(dacl.addr()))
            .ok_or_else(malformed_ace)?;
        if room < size_of::<ACE_HEADER>() {
            return Err(malformed_ace());
        }
        // SAFETY: the header's bytes lie inside the ACL's `AclSize` bytes,
        // which the caller guarantees are readable.
        let header = unsafe { ace.cast::<ACE_HEADER>().read_unaligned() };
        let ace_size = usize::from(header.AceSize);
        if ace_size < size_of::<ACE_HEADER>() || ace_size > room {
            return Err(malformed_ace());
        }
        // From here every read stays inside the entry's `ace_size` bytes,
        // which lie inside the ACL.
        let kind = match header.AceType {
            ACCESS_ALLOWED => AceKind::Allow,
            ACCESS_DENIED => AceKind::Deny,
            other => AceKind::Other(other),
        };
        let (mask, trustee) = if matches!(kind, AceKind::Allow | AceKind::Deny) {
            // Allowed and denied ACEs share ACCESS_ALLOWED_ACE's layout: the
            // header, the mask, then a SID from SidStart to the entry's end.
            // The entry must hold at least a SID without sub-authorities.
            if ace_size < sid_at + SID_MIN_LEN {
                return Err(malformed_ace());
            }
            let base = ace.cast::<u8>().cast_const();
            #[expect(
                clippy::cast_ptr_alignment,
                reason = "the mask is read with read_unaligned"
            )]
            let mask_at = base
                .wrapping_add(std::mem::offset_of!(ACCESS_ALLOWED_ACE, Mask))
                .cast::<u32>();
            // SAFETY: the mask ends where the SID starts, at `sid_at`, which
            // is inside the entry (checked above).
            let mask = unsafe { mask_at.read_unaligned() };
            let sid_start = base.wrapping_add(sid_at);
            // SAFETY: the count byte is among the SID's first SID_MIN_LEN
            // bytes, which are inside the entry (checked above).
            let count = unsafe { sid_start.wrapping_add(SID_COUNT_AT).read() };
            let sid_len = SID_MIN_LEN + size_of::<u32>() * usize::from(count);
            if ace_size < sid_at + sid_len {
                return Err(malformed_ace());
            }
            let sid = PSID(sid_start.cast_mut().cast());
            let trustee = known
                .iter()
                .find(|(_, known)| {
                    // SAFETY: both SIDs are readable to their length: this
                    // one inside the entry (its length, from its count, was
                    // checked above), the other in an owned buffer.
                    unsafe { EqualSid(sid, known.psid()) }.is_ok()
                })
                .map_or(Trustee::Other, |(t, _)| *t);
            (mask, trustee)
        } else {
            (0, Trustee::Other)
        };
        aces.push(AceFact {
            kind,
            flags: header.AceFlags,
            mask,
            trustee,
        });
    }
    Ok(aces)
}

// --- names -------------------------------------------------------------------

/// The text of a wide-string buffer up to its first NUL, or all of it.
fn wide_text(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(buf.get(..end).unwrap_or_default())
}

/// The physical DNS host name: the machine's own, also in a cluster.
#[expect(unsafe_code, reason = "Win32 computer name query (D35)")]
pub(crate) fn host_name() -> io::Result<String> {
    let format = ComputerNamePhysicalDnsHostname;
    let mut len = 0u32;
    // SAFETY: a null buffer of size 0 asks only for the needed size, with
    // its NUL, written to `len`; the call fails with ERROR_MORE_DATA by
    // design.
    let _sizing = unsafe { GetComputerNameExW(format, None, &raw mut len) };
    let mut buf = vec![0u16; (len as usize).max(1)];
    let mut size = u32::try_from(buf.len()).map_err(|_overflow| io::ErrorKind::InvalidData)?;
    // SAFETY: `buf` holds `size` writable UTF-16 units, as `size` says; the
    // call writes at most that many, with a NUL.
    unsafe { GetComputerNameExW(format, Some(PWSTR(buf.as_mut_ptr())), &raw mut size) }
        .map_err(|e| win_err(&e))?;
    Ok(wide_text(&buf))
}

/// The user name of the thread's token: the process's user, since kyubi
/// impersonates no one.
#[expect(unsafe_code, reason = "Win32 user name query (D35)")]
pub(crate) fn user_name() -> io::Result<String> {
    let mut len = 0u32;
    // SAFETY: a null buffer of size 0 asks only for the needed size, with
    // its NUL, written to `len`; the call fails with
    // ERROR_INSUFFICIENT_BUFFER by design.
    let _sizing = unsafe { GetUserNameW(None, &raw mut len) };
    let mut buf = vec![0u16; (len as usize).max(1)];
    let mut size = u32::try_from(buf.len()).map_err(|_overflow| io::ErrorKind::InvalidData)?;
    // SAFETY: `buf` holds `size` writable UTF-16 units, as `size` says; the
    // call writes at most that many, with a NUL.
    unsafe { GetUserNameW(Some(PWSTR(buf.as_mut_ptr())), &raw mut size) }
        .map_err(|e| win_err(&e))?;
    Ok(wide_text(&buf))
}

// --- processes ---------------------------------------------------------------

/// An owned process or thread handle, closed on drop.
#[derive(Debug)]
pub(crate) struct Handle(pub(crate) HANDLE);

impl Drop for Handle {
    #[expect(unsafe_code, reason = "Win32 handle close (D35)")]
    fn drop(&mut self) {
        // SAFETY: the handle is owned here and closed exactly once.
        let _closed = unsafe { CloseHandle(self.0) };
    }
}

/// A child started by [`spawn_detached`].
#[derive(Debug)]
pub(crate) struct Child {
    process: Handle,
    pid: u32,
}

impl Child {
    pub(crate) fn id(&self) -> u32 {
        self.pid
    }

    #[expect(unsafe_code, reason = "Win32 process wait (D35)")]
    pub(crate) fn try_wait(&self) -> io::Result<Option<u32>> {
        // SAFETY: `process` is a live process handle with SYNCHRONIZE access.
        let event = unsafe { WaitForSingleObject(self.process.0, 0) };
        if event != WAIT_OBJECT_0 {
            return Ok(None);
        }
        let mut code = 0u32;
        // SAFETY: `process` is live and has PROCESS_QUERY_INFORMATION access.
        unsafe { GetExitCodeProcess(self.process.0, &raw mut code) }.map_err(|e| win_err(&e))?;
        Ok(Some(code))
    }
}

/// Marks a handle this module owns as inheritable, so it can be listed.
#[expect(unsafe_code, reason = "Win32 handle flag (D35)")]
fn make_inheritable(file: &File) -> io::Result<HANDLE> {
    let handle = HANDLE(file.as_raw_handle());
    // SAFETY: `file` owns the handle and outlives the spawn that uses it.
    unsafe {
        SetHandleInformation(
            handle,
            HANDLE_FLAG_INHERIT.0,
            HANDLE_FLAGS(HANDLE_FLAG_INHERIT.0),
        )
    }
    .map_err(|e| win_err(&e))?;
    Ok(handle)
}

/// A process thread attribute list with one slot, freed on drop.
pub(crate) struct AttributeList {
    // usize storage keeps the opaque list pointer-aligned.
    buf: Vec<usize>,
}

impl AttributeList {
    pub(crate) fn ptr(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        LPPROC_THREAD_ATTRIBUTE_LIST(self.buf.as_mut_ptr().cast())
    }

    #[expect(unsafe_code, reason = "Win32 attribute list (D35)")]
    pub(crate) fn with_attributes(count: u32) -> io::Result<Self> {
        let mut size = 0usize;
        // SAFETY: a null list asks only for the size, written to `size`; the
        // call fails with ERROR_INSUFFICIENT_BUFFER by design.
        let _sizing =
            unsafe { InitializeProcThreadAttributeList(None, count, None, &raw mut size) };
        let mut list = Self {
            buf: vec![0usize; size.div_ceil(size_of::<usize>())],
        };
        let ptr = list.ptr();
        // SAFETY: `buf` holds at least `size` writable, aligned bytes.
        unsafe { InitializeProcThreadAttributeList(Some(ptr), count, None, &raw mut size) }
            .map_err(|e| win_err(&e))?;
        Ok(list)
    }
}

impl Drop for AttributeList {
    #[expect(unsafe_code, reason = "Win32 attribute list (D35)")]
    fn drop(&mut self) {
        let ptr = self.ptr();
        // SAFETY: the list was initialized and is not used after this.
        unsafe { DeleteProcThreadAttributeList(ptr) };
    }
}

/// Quotes one argument for `CommandLineToArgvW` and the MSVC runtime: the
/// rules in "Parsing C++ command-line arguments".
pub(crate) fn push_arg(line: &mut Vec<u16>, arg: &OsStr) {
    let units: Vec<u16> = arg.encode_wide().collect();
    let quote = units.is_empty()
        || units
            .iter()
            .any(|&u| u == u16::from(b' ') || u == u16::from(b'\t') || u == u16::from(b'"'));
    if !line.is_empty() {
        line.push(u16::from(b' '));
    }
    if !quote {
        line.extend_from_slice(&units);
        return;
    }
    line.push(u16::from(b'"'));
    let mut backslashes = 0usize;
    for &u in &units {
        if u == u16::from(b'\\') {
            backslashes += 1;
        } else {
            if u == u16::from(b'"') {
                // Double the run of backslashes and escape the quote.
                line.extend(std::iter::repeat_n(u16::from(b'\\'), backslashes + 1));
            }
            backslashes = 0;
        }
        line.push(u);
    }
    // Backslashes before the closing quote are doubled.
    line.extend(std::iter::repeat_n(u16::from(b'\\'), backslashes));
    line.push(u16::from(b'"'));
}

/// The child's environment block: this process's environment without the
/// names in `remove`, sorted case-insensitively as `CreateProcessW` requires.
fn environment_block(remove: &[&str]) -> Vec<u16> {
    let mut vars: Vec<(OsString, OsString)> = std::env::vars_os()
        .filter(|(name, _)| {
            !remove
                .iter()
                .any(|r| name.to_string_lossy().eq_ignore_ascii_case(r))
        })
        .collect();
    vars.sort_by_key(|(name, _)| name.to_string_lossy().to_uppercase());
    let mut block = Vec::new();
    for (name, value) in vars {
        block.extend(name.encode_wide());
        block.push(u16::from(b'='));
        block.extend(value.encode_wide());
        block.push(0);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    block
}

/// Starts `program` detached from this process's console, with stdin and
/// stdout on `NUL`, stderr on `stderr` (or `NUL`), and exactly those three
/// handles inherited (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`), so the child
/// never holds a pipe of the caller's.
#[expect(
    unsafe_code,
    reason = "Win32 process creation with a handle list (D35)"
)]
pub(crate) fn spawn_detached(
    program: &Path,
    args: &[&OsStr],
    env_remove: &[&str],
    stderr: Option<File>,
) -> io::Result<Child> {
    let stdin = File::open("NUL")?;
    let stdout = std::fs::OpenOptions::new().write(true).open("NUL")?;
    let stderr = match stderr {
        Some(file) => file,
        None => std::fs::OpenOptions::new().write(true).open("NUL")?,
    };
    // The list holds each handle once; three distinct opens make three
    // distinct handles.
    let handles = [
        make_inheritable(&stdin)?,
        make_inheritable(&stdout)?,
        make_inheritable(&stderr)?,
    ];

    let mut list = AttributeList::with_attributes(1)?;
    let list_ptr = list.ptr();
    // SAFETY: `list` is initialized with one slot; `handles` lives until
    // after CreateProcessW below, as the attribute requires.
    unsafe {
        UpdateProcThreadAttribute(
            list_ptr,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            Some(handles.as_ptr().cast()),
            size_of_val(&handles),
            None,
            None,
        )
    }
    .map_err(|e| win_err(&e))?;

    let mut info = STARTUPINFOEXW::default();
    info.StartupInfo.cb = u32::try_from(size_of::<STARTUPINFOEXW>()).unwrap_or(u32::MAX);
    info.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    info.StartupInfo.hStdInput = handles[0];
    info.StartupInfo.hStdOutput = handles[1];
    info.StartupInfo.hStdError = handles[2];
    info.lpAttributeList = list_ptr;

    let application = wide(program.as_os_str());
    let mut line = Vec::new();
    push_arg(&mut line, program.as_os_str());
    for arg in args {
        push_arg(&mut line, arg);
    }
    line.push(0);
    let environment = environment_block(env_remove);
    let mut process = PROCESS_INFORMATION::default();
    // SAFETY: every pointer is valid for the call: the NUL-terminated
    // application name, the mutable NUL-terminated command line, the
    // double-NUL-terminated Unicode environment block (flagged as such), the
    // STARTUPINFOEXW (flagged with EXTENDED_STARTUPINFO_PRESENT) whose
    // attribute list and handle array outlive the call, and the out-struct.
    // bInheritHandles is true, which the handle list then narrows.
    unsafe {
        CreateProcessW(
            PCWSTR(application.as_ptr()),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            true,
            DETACHED_PROCESS
                | CREATE_NEW_PROCESS_GROUP
                | CREATE_UNICODE_ENVIRONMENT
                | EXTENDED_STARTUPINFO_PRESENT,
            Some(environment.as_ptr().cast()),
            PCWSTR::null(),
            &raw const info.StartupInfo,
            &raw mut process,
        )
    }
    .map_err(|e| win_err(&e))?;
    drop(Handle(process.hThread));
    drop(list);
    // The child has its own copies now; ours close here.
    drop((stdin, stdout, stderr));
    Ok(Child {
        process: Handle(process.hProcess),
        pid: process.dwProcessId,
    })
}

/// What the system knows of the program that opens files of an extension
/// (`.toml`), as `what` asks: `None` when no program is registered for it.
/// `ASSOCF_INIT_IGNOREUNKNOWN` keeps the "How do you want to open this
/// file?" dialog from counting as one.
#[expect(unsafe_code, reason = "the shell's file associations (D35)")]
fn association(extension: &OsStr, what: ASSOCSTR) -> Option<OsString> {
    use std::os::windows::ffi::OsStringExt as _;
    let extension = wide(extension);
    let mut text = vec![0_u16; 1024];
    let mut length = u32::try_from(text.len()).ok()?;
    // SAFETY: `extension` ends in NUL, `text` is writable for the `length`
    // units given, and both outlive the call.
    let answer = unsafe {
        AssocQueryStringW(
            ASSOCF_INIT_IGNOREUNKNOWN,
            what,
            PCWSTR(extension.as_ptr()),
            w!("open"),
            Some(PWSTR(text.as_mut_ptr())),
            &raw mut length,
        )
    };
    answer.ok().ok()?;
    let end = text.iter().position(|&unit| unit == 0)?;
    let text = OsString::from_wide(text.get(..end)?);
    (!text.is_empty()).then_some(text)
}

/// Opens `path` in the program registered for its extension.
#[expect(unsafe_code, reason = "the shell starts the program (D35)")]
fn open_in_registered(path: &Path) -> bool {
    let Some(extension) = path.extension() else {
        return false;
    };
    let mut dotted = OsString::from(".");
    dotted.push(extension);
    // A desktop program has a path, and one from the store an app ID.
    let program = association(&dotted, ASSOCSTR_EXECUTABLE)
        .filter(|program| {
            let name = Path::new(program).file_name().unwrap_or_default();
            !name.eq_ignore_ascii_case("OpenWith.exe")
        })
        .or_else(|| association(&dotted, ASSOCSTR_APPID));
    if program.is_none() {
        return false;
    }
    let file = wide(path.as_os_str());
    // SAFETY: both strings end in NUL and outlive the call, and no window
    // is named as the owner of a dialog.
    let answer = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(file.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // "If the function succeeds, it returns a value greater than 32."
    answer.0.addr() > 32
}

pub(crate) fn open_text(path: &Path) -> io::Result<Opened> {
    use std::process::Command;
    if open_in_registered(path) {
        return Ok(Opened::Editor);
    }
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let system = Path::new(&system);
    let notepad = system.join("System32").join("notepad.exe");
    if Command::new(notepad).arg(path).spawn().is_ok() {
        return Ok(Opened::Editor);
    }
    let folder = path.parent().unwrap_or(path);
    Command::new(system.join("explorer.exe"))
        .arg(folder)
        .spawn()
        .map(|_explorer| Opened::Folder)
}

/// Converts a wide NUL-terminated buffer, for tests of the quoting.
#[cfg(test)]
pub(crate) fn command_line(program: &Path, args: &[&OsStr]) -> OsString {
    use std::os::windows::ffi::OsStringExt as _;
    let mut line = Vec::new();
    push_arg(&mut line, program.as_os_str());
    for arg in args {
        push_arg(&mut line, arg);
    }
    OsString::from_wide(&line)
}

// --- icons -------------------------------------------------------------------

/// The size a program's icon is read in.
const ICON_SIDE: i32 = 64;

/// An icon to destroy.
struct Icon(HICON);

impl Drop for Icon {
    #[expect(unsafe_code, reason = "Win32 icon handle (D35)")]
    fn drop(&mut self) {
        // SAFETY: the handle came from PrivateExtractIconsW, is owned by this
        // value alone, and is not used afterwards.
        let _destroyed = unsafe { DestroyIcon(self.0) };
    }
}

/// A bitmap to delete.
struct Bitmap(HBITMAP);

impl Drop for Bitmap {
    #[expect(unsafe_code, reason = "Win32 bitmap handle (D35)")]
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: the handle came from GetIconInfo, whose caller owns it,
            // and it is selected into no device context.
            let _deleted = unsafe { DeleteObject(self.0.into()) };
        }
    }
}

/// A device context of the screen to release.
struct ScreenDc(HDC);

impl Drop for ScreenDc {
    #[expect(unsafe_code, reason = "Win32 device context (D35)")]
    fn drop(&mut self) {
        // SAFETY: the context came from GetDC(None) and is released once.
        let _released = unsafe { ReleaseDC(None, self.0) };
    }
}

/// The icon numbered `number` in the resources of the program at `path`, as
/// pixels with alpha. `None` where there is none, or one without alpha.
#[expect(unsafe_code, reason = "Win32 icon extraction (D35, D901)")]
pub(crate) fn icon_of(path: &Path, number: i32) -> Option<BrowserIcon> {
    // The call takes a path of MAX_PATH characters, with the NUL.
    let mut name = [0u16; 260];
    for (i, unit) in wide(path.as_os_str()).into_iter().enumerate() {
        *name.get_mut(i)? = unit;
    }
    let mut icons = [HICON::default()];
    // SAFETY: `name` is NUL-terminated and of the size the call asks for,
    // and `icons` has room for the one icon asked for.
    let got = unsafe {
        PrivateExtractIconsW(
            &name,
            number,
            ICON_SIDE,
            ICON_SIDE,
            Some(&mut icons),
            None,
            0,
        )
    };
    let [icon] = icons;
    if got == 0 || got == u32::MAX || icon.is_invalid() {
        return None;
    }
    let icon = Icon(icon);
    let mut info = ICONINFO::default();
    // SAFETY: the icon is valid, and `info` is a valid out-struct.
    unsafe { GetIconInfo(icon.0, &raw mut info) }.ok()?;
    let _mask = Bitmap(info.hbmMask);
    let colour = Bitmap(info.hbmColor);
    if colour.0.is_invalid() {
        return None;
    }
    // SAFETY: no window means the screen.
    let screen = ScreenDc(unsafe { GetDC(None) });
    let side = usize::try_from(ICON_SIDE).ok()?;
    let mut layout = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).ok()?,
            biWidth: ICON_SIDE,
            // Negative: the top row first.
            biHeight: -ICON_SIDE,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..BITMAPINFOHEADER::default()
        },
        ..BITMAPINFO::default()
    };
    let mut pixels = vec![0u8; side * side * 4];
    // SAFETY: `layout` asks for ICON_SIDE rows of ICON_SIDE pixels of four
    // bytes, which is what `pixels` holds, and has no colour table to fill
    // for 32 bits; the bitmap is selected into no device context.
    let rows = unsafe {
        GetDIBits(
            screen.0,
            colour.0,
            0,
            ICON_SIDE.unsigned_abs(),
            Some(pixels.as_mut_ptr().cast()),
            &raw mut layout,
            DIB_RGB_COLORS,
        )
    };
    let has_alpha = pixels.iter().skip(3).step_by(4).any(|&alpha| alpha != 0);
    (rows == ICON_SIDE && has_alpha).then_some(BrowserIcon::Bgra {
        width: ICON_SIDE.unsigned_abs(),
        height: ICON_SIDE.unsigned_abs(),
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use std::io;

    use windows::Win32::Security::WinLocalSystemSid;

    use super::{ACCESS_ALLOWED, OwnedSid, read_aces, well_known_sid};
    use crate::{AceFact, AceKind, Trustee};

    /// Whether nothing opens a scheme is told from what the system does not
    /// say, since only then does kyubi write a class of its own.
    #[test]
    fn a_scheme_of_nobody_is_known_as_such() {
        use crate::LinkOpener;
        let nobody = super::link_opener("kyubi-test-of-nobody");
        assert_eq!(nobody, LinkOpener::Nobody);
        assert_ne!(super::link_opener("https"), LinkOpener::Nobody);
    }

    /// A caller can tell a missing file from a refusal.
    #[test]
    fn an_error_keeps_its_kind() {
        use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND};
        for (number, kind) in [
            (ERROR_FILE_NOT_FOUND, io::ErrorKind::NotFound),
            (ERROR_ACCESS_DENIED, io::ErrorKind::PermissionDenied),
        ] {
            let e = super::win_err(&number.to_hresult().into());
            assert_eq!(e.kind(), kind);
            assert_eq!(e.raw_os_error(), i32::try_from(number.0).ok());
        }
        let other = windows::Win32::Foundation::E_UNEXPECTED;
        let e = super::win_err(&other.into());
        assert_eq!(e.raw_os_error(), Some(other.0));
    }

    /// `S-1-5-18`, `NT AUTHORITY\SYSTEM`: revision 1, one sub-authority,
    /// authority 5, sub-authority 18.
    const SYSTEM_SID: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0];
    const MASK: u32 = 0x001F_01FF;

    /// An ACL of one entry, built by hand: the ACL header, then the entry's
    /// header with `ace_size` as its size, its mask and `sid`. The ACL's
    /// `AclSize` covers exactly those bytes, whatever `ace_size` says.
    fn one_entry_acl(ace_size: u16, sid: &[u8]) -> Vec<u64> {
        let acl_size = 8 + 4 + 4 + sid.len();
        let mut bytes = vec![2, 0]; // ACL_REVISION, Sbz1
        bytes.extend(u16::try_from(acl_size).unwrap().to_le_bytes());
        bytes.extend(1u16.to_le_bytes()); // AceCount
        bytes.extend(0u16.to_le_bytes()); // Sbz2
        bytes.extend([ACCESS_ALLOWED, 0]); // AceType, AceFlags
        bytes.extend(ace_size.to_le_bytes());
        bytes.extend(MASK.to_le_bytes());
        bytes.extend_from_slice(sid);
        // u64 storage keeps the ACL aligned; the tail is zero padding.
        let mut buf = vec![0u64; acl_size.div_ceil(8)];
        for (i, b) in bytes.iter().enumerate() {
            buf[i / 8] |= u64::from(*b) << (8 * (i % 8));
        }
        buf
    }

    #[expect(unsafe_code, reason = "feeds a hand-built ACL to read_aces")]
    fn read(buf: &[u64], known: &[(Trustee, &OwnedSid)]) -> io::Result<Vec<AceFact>> {
        // SAFETY: `buf` holds the whole ACL, `AclSize` bytes and more, and
        // lives for the call.
        unsafe { read_aces(buf.as_ptr().cast(), known) }
    }

    fn assert_refused(result: io::Result<Vec<AceFact>>) {
        let err = result.expect_err("a malformed entry should be refused");
        assert_eq!(err.kind(), io::ErrorKind::InvalidData, "{err}");
    }

    #[test]
    fn a_well_formed_entry_is_read() {
        let system = well_known_sid(WinLocalSystemSid).unwrap();
        let acl = one_entry_acl(20, &SYSTEM_SID);
        let aces = read(&acl, &[(Trustee::System, &system)]).unwrap();
        assert_eq!(
            aces,
            [AceFact {
                kind: AceKind::Allow,
                flags: 0,
                mask: MASK,
                trustee: Trustee::System,
            }]
        );
    }

    #[test]
    fn an_entry_too_short_for_a_sid_is_refused() {
        // Header and mask only: the SID's bytes follow, outside the entry.
        assert_refused(read(&one_entry_acl(8, &SYSTEM_SID), &[]));
        // A SID's first bytes, but not the eight of the shortest SID.
        assert_refused(read(&one_entry_acl(12, &SYSTEM_SID), &[]));
    }

    #[test]
    fn a_sid_longer_than_its_entry_is_refused() {
        // The count says one sub-authority, but the entry ends after the
        // SID's first eight bytes.
        assert_refused(read(&one_entry_acl(16, &SYSTEM_SID), &[]));
    }

    #[test]
    fn an_entry_past_the_end_of_its_acl_is_refused() {
        assert_refused(read(&one_entry_acl(200, &SYSTEM_SID), &[]));
    }
}

// --- What a second start gives (handover.rs, D711) ---------------------------

/// How long the taking end waits before it looks at the pipe again.
const LOOK_AGAIN: Duration = Duration::from_millis(5);

/// The pipe of `place`, on this computer.
fn pipe_name(place: &MeetingPlace) -> OsString {
    format!(r"\\.\pipe\kyubi-{}", place.name).into()
}

/// How long a name is tried that something still has, such as a kyubi that
/// crashed and whose end the system has not finished.
const NAME_FREE: Duration = Duration::from_millis(500);

/// Ends the taking: afterwards the thread and its pipe are gone, and the name
/// is free for the next kyubi.
#[derive(Debug)]
pub(crate) struct TakingEnd {
    over: Arc<AtomicBool>,
    name: OsString,
    thread: Option<JoinHandle<()>>,
}

impl Drop for TakingEnd {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Release);
        let Some(thread) = self.thread.take() else {
            return;
        };
        // It waits in the system for a start to connect, so one does. With a
        // start at the pipe it looks up by itself.
        let end = Instant::now() + PATIENCE;
        while !thread.is_finished() {
            if Instant::now() >= end {
                return;
            }
            let _woken = File::options().read(true).write(true).open(&self.name);
            std::thread::park_timeout(LOOK_AGAIN);
        }
        let _ended = thread.join();
    }
}

/// Makes the pipe, which is the user's, admits the user alone and refuses
/// other computers. It has one end for others, and there is none by its name
/// before it: with one there, another program has taken the name.
#[expect(unsafe_code, reason = "Win32 named pipe (D35, D711)")]
fn make_pipe(place: &MeetingPlace, most: usize) -> io::Result<File> {
    let user = current_user_text()?;
    let sd = SecurityDescriptor::from_sddl(&format!("O:{user}D:P(A;;GA;;;{user})"))?;
    let rights = SECURITY_ATTRIBUTES {
        nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).map_err(io::Error::other)?,
        lpSecurityDescriptor: sd.0.0,
        bInheritHandle: false.into(),
    };
    let name = wide(&pipe_name(place));
    let room = u32::try_from(most).map_err(io::Error::other)?;
    // SAFETY: `name` is NUL-terminated, and it, `rights` and the descriptor in
    // it outlive the call, which copies them.
    let pipe = unsafe {
        CreateNamedPipeW(
            PCWSTR(name.as_ptr()),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            16,
            room,
            0,
            Some(&raw const rights),
        )
    };
    if pipe.is_invalid() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the handle was made above, is owned by nothing else, and is
    // closed by the file.
    Ok(unsafe { File::from_raw_handle(pipe.0) })
}

/// Waits for the next start to connect.
#[expect(unsafe_code, reason = "Win32 named pipe (D35, D711)")]
fn next_start(pipe: &File) -> io::Result<()> {
    // SAFETY: the handle is open for the call, and there is no OVERLAPPED,
    // since the pipe was made without FILE_FLAG_OVERLAPPED.
    match unsafe { ConnectNamedPipe(HANDLE(pipe.as_raw_handle()), None) } {
        Ok(()) => Ok(()),
        // It came between the last call and this one.
        Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => Ok(()),
        Err(e) => Err(win_err(&e)),
    }
}

/// Lets go of the start that is connected, so that the next one can come.
#[expect(unsafe_code, reason = "Win32 named pipe (D35, D711)")]
fn let_go(pipe: &File) {
    // SAFETY: the handle is open for the call.
    let _gone = unsafe { DisconnectNamedPipe(HANDLE(pipe.as_raw_handle())) };
}

/// How many bytes wait in `pipe`; an error once the other end has gone.
#[expect(unsafe_code, reason = "Win32 named pipe (D35, D711)")]
fn waiting(pipe: &File) -> io::Result<u32> {
    let mut bytes = 0u32;
    // SAFETY: the handle is open for the call, no buffer is given, and
    // `bytes` is a valid out-pointer.
    unsafe {
        PeekNamedPipe(
            HANDLE(pipe.as_raw_handle()),
            None,
            0,
            None,
            Some(&raw mut bytes),
            None,
        )
    }
    .map_err(|e| win_err(&e))?;
    Ok(bytes)
}

pub(crate) fn take_handed(
    place: &MeetingPlace,
    most: usize,
    mut take: impl FnMut(&[u8]) -> bool + Send + 'static,
) -> io::Result<TakingEnd> {
    let tried = Instant::now();
    let pipe = loop {
        match make_pipe(place, most) {
            Err(_) if tried.elapsed() < NAME_FREE => std::thread::park_timeout(AFTER_ERROR),
            made => break made?,
        }
    };
    let over = Arc::new(AtomicBool::new(false));
    let told = Arc::clone(&over);
    let thread = std::thread::Builder::new()
        .name("links".to_owned())
        .spawn(move || {
            while !told.load(Ordering::Acquire) {
                if next_start(&pipe).is_err() {
                    std::thread::park_timeout(AFTER_ERROR);
                }
                // One that breaks off costs only itself.
                let _served = serve(&pipe, most, &told, &mut take);
                let_go(&pipe);
            }
        })?;
    Ok(TakingEnd {
        over,
        name: pipe_name(place),
        thread: Some(thread),
    })
}

/// Reads the one message of a connection, and answers it. The rest of what it
/// sends is never read, and nothing is taken once it is `over`.
fn serve(
    mut pipe: &File,
    most: usize,
    over: &AtomicBool,
    take: &mut impl FnMut(&[u8]) -> bool,
) -> io::Result<()> {
    let end = Instant::now() + PATIENCE;
    while waiting(pipe)? == 0 {
        if Instant::now() >= end || over.load(Ordering::Acquire) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        std::thread::park_timeout(LOOK_AGAIN);
    }
    let mut given = vec![0u8; most];
    // A message longer than `most` is an error, ERROR_MORE_DATA.
    let read = pipe.read(&mut given)?;
    if over.load(Ordering::Acquire) || !take(given.get(..read).unwrap_or_default()) {
        return Ok(());
    }
    pipe.write_all(&[TAKEN])?;
    // Letting go drops what was not read, so the other end goes first.
    while waiting(pipe).is_ok() && Instant::now() < end {
        std::thread::park_timeout(LOOK_AGAIN);
    }
    Ok(())
}

/// Whether the pipe is this user's own. Another user's program that took the
/// name first cannot say so: only who may restore files can give an object an
/// owner that is not themselves.
#[expect(unsafe_code, reason = "Win32 security query (D35, D711)")]
fn is_own(pipe: &File) -> io::Result<bool> {
    let mut raw = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the handle is open for the call; the descriptor the call
    // allocates is freed by SecurityDescriptor's Drop.
    let status = unsafe {
        GetSecurityInfo(
            HANDLE(pipe.as_raw_handle()),
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            None,
            None,
            None,
            None,
            Some(&raw mut raw),
        )
    };
    status.ok().map_err(|e| win_err(&e))?;
    let sd = SecurityDescriptor(raw);
    let mut owner = PSID::default();
    let mut defaulted = windows::core::BOOL::default();
    // SAFETY: `sd` is a valid descriptor; the out-pointers are valid, and the
    // SID it returns lives as long as the descriptor.
    unsafe { GetSecurityDescriptorOwner(sd.0, &raw mut owner, &raw mut defaulted) }
        .map_err(|e| win_err(&e))?;
    if owner.is_invalid() {
        return Ok(false);
    }
    let user = current_user_sid()?;
    // SAFETY: both SIDs are valid and live: one in `sd`, one in `user`.
    Ok(unsafe { EqualSid(owner, user.psid()) }.is_ok())
}

/// Gives `process` this one's right to bring a window to the front.
#[expect(unsafe_code, reason = "Win32 foreground right (D35, D711)")]
pub(crate) fn let_come_forward(process: u32) {
    // SAFETY: the call takes one number and no pointer. It is refused where
    // this process has no such right itself.
    let _refused = unsafe { AllowSetForegroundWindow(process) };
}

/// The process that made `pipe`.
#[expect(unsafe_code, reason = "Win32 named pipe (D35, D711)")]
fn maker(pipe: &File) -> io::Result<u32> {
    let mut pid = 0u32;
    // SAFETY: the handle is open for the call and `pid` a valid out-pointer.
    unsafe { GetNamedPipeServerProcessId(HANDLE(pipe.as_raw_handle()), &raw mut pid) }
        .map_err(|e| win_err(&e))?;
    Ok(pid)
}

pub(crate) fn hand_over(place: &MeetingPlace, bytes: &[u8]) -> io::Result<()> {
    // The other end may learn who writes, and may not act as them.
    let mut pipe = File::options()
        .read(true)
        .write(true)
        .security_qos_flags(SECURITY_IDENTIFICATION.0)
        .open(pipe_name(place))?;
    if !is_own(&pipe)? {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    if let Ok(process) = maker(&pipe) {
        let_come_forward(process);
    }
    // One write is one message.
    let written = pipe.write(bytes)?;
    if written != bytes.len() {
        return Err(not_taken());
    }
    let end = Instant::now() + PATIENCE;
    while waiting(&pipe).map_err(|_gone| not_taken())? == 0 {
        if Instant::now() >= end {
            return Err(io::ErrorKind::TimedOut.into());
        }
        std::thread::park_timeout(LOOK_AGAIN);
    }
    let mut answer = [0u8; 1];
    pipe.read_exact(&mut answer)?;
    if answer == [TAKEN] {
        Ok(())
    } else {
        Err(not_taken())
    }
}

// --- Which program opens a link (D712) ---------------------------------------

/// The most characters of a command that are read.
const COMMAND_ROOM: usize = 4096;

/// What opens links of `scheme` now, as the system finds it.
#[expect(unsafe_code, reason = "Win32 association query (D35, D712)")]
pub(crate) fn link_opener(scheme: &str) -> LinkOpener {
    let scheme = wide(OsStr::new(scheme));
    let open = wide(OsStr::new("open"));
    let mut text = vec![0u16; COMMAND_ROOM];
    let Ok(mut size) = u32::try_from(text.len()) else {
        return LinkOpener::Unknown;
    };
    // SAFETY: both names are NUL-terminated and outlive the call; `text` holds
    // `size` writable characters, and `size` is a valid out-pointer.
    let found = unsafe {
        AssocQueryStringW(
            ASSOCF_NOTRUNCATE | ASSOCF_IS_PROTOCOL,
            ASSOCSTR_COMMAND,
            PCWSTR(scheme.as_ptr()),
            PCWSTR(open.as_ptr()),
            Some(PWSTR(text.as_mut_ptr())),
            &raw mut size,
        )
    };
    if found.is_ok() {
        LinkOpener::Command(wide_text(&text))
    } else if found == ERROR_NO_ASSOCIATION.to_hresult() {
        LinkOpener::Nobody
    } else {
        LinkOpener::Unknown
    }
}

/// Tells the shell that what opens what has changed, so that it looks again.
#[expect(unsafe_code, reason = "Win32 shell notice (D35, D712)")]
pub(crate) fn link_openers_changed() {
    // SAFETY: this event takes no items, and both pointers are none.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}
