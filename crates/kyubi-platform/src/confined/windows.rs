// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The confined process on Windows, after the design of Chromium's sandbox
//! (`docs/design/sandbox.md` in its source; no code of it is used here):
//!
//! - Its token has every group turned off, no privilege, and a restricting
//!   list with nobody on it, so no object with an access list admits it:
//!   files, the registry, sockets, other processes.
//! - Loading a program takes more than that, so its first thread wears
//!   another token until [`confine_self`] takes it off.
//! - Its job holds one process, limits its memory, ends it with the handle,
//!   and keeps it from the clipboard, other windows and the desktop.
//! - It may start no process, make no `win32k` system call, load no library
//!   from elsewhere and make no memory into code.

use std::ffi::{OsStr, c_void};
use std::io::{self, PipeReader, PipeWriter};
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_TIMEOUT};
use windows::Win32::Security::{
    CREATE_RESTRICTED_TOKEN_FLAGS, CreateRestrictedToken, DISABLE_MAX_PRIVILEGE, DuplicateTokenEx,
    GetLengthSid, GetTokenInformation, PSID, RevertToSelf, SID_AND_ATTRIBUTES,
    SecurityImpersonation, SetTokenInformation, TOKEN_ACCESS_MASK, TOKEN_ADJUST_DEFAULT,
    TOKEN_ALL_ACCESS, TOKEN_GROUPS, TOKEN_MANDATORY_LABEL, TokenGroups, TokenImpersonation,
    TokenIntegrityLevel, WinLowLabelSid, WinNullSid, WinRestrictedCodeSid, WinUntrustedLabelSid,
};
use windows::Win32::System::Diagnostics::Debug::{
    SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode,
};
use windows::Win32::System::JobObjects::{
    CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
    JOB_OBJECT_UILIMIT_DESKTOP, JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS,
    JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES, JOB_OBJECT_UILIMIT_READCLIPBOARD,
    JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOBOBJECTINFOCLASS,
    JobObjectBasicUIRestrictions, JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows::Win32::System::Memory::{
    MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc, VirtualFree,
};
use windows::Win32::System::SystemServices::{SE_GROUP_INTEGRITY, SE_GROUP_LOGON_ID};
use windows::Win32::System::Threading::{
    CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessAsUserW, DETACHED_PROCESS,
    EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess, OpenProcess, OpenProcessToken,
    PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    PROC_THREAD_ATTRIBUTE_JOB_LIST, PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, PROCESS_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOEXW,
    SetThreadToken, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
};
use windows::core::{PCWSTR, PWSTR};

use crate::windows::{AttributeList, Handle, OwnedSid, push_arg, well_known_sid, win_err};

/// The mitigations of winbase.h, `PROCESS_CREATION_MITIGATION_POLICY_*`, each
/// `ALWAYS_ON`; the `windows` crate has none of them.
const MITIGATIONS: u64 = 0x01 // DEP_ENABLE
    | 0x1 << 8 // FORCE_RELOCATE_IMAGES
    | 0x1 << 12 // HEAP_TERMINATE
    | 0x1 << 16 // BOTTOM_UP_ASLR
    | 0x1 << 20 // HIGH_ENTROPY_ASLR
    | 0x1 << 24 // STRICT_HANDLE_CHECKS
    | 0x1 << 28 // WIN32K_SYSTEM_CALL_DISABLE
    | 0x1 << 32 // EXTENSION_POINT_DISABLE
    | 0x1 << 36 // PROHIBIT_DYNAMIC_CODE
    | 0x1 << 44 // BLOCK_NON_MICROSOFT_BINARIES
    | 0x1 << 48 // FONT_DISABLE
    | 0x1 << 52 // IMAGE_LOAD_NO_REMOTE
    | 0x1 << 56 // IMAGE_LOAD_NO_LOW_LABEL
    | 0x1 << 60; // IMAGE_LOAD_PREFER_SYSTEM32

/// `PROCESS_CREATION_CHILD_PROCESS_RESTRICTED` (winbase.h).
const NO_CHILDREN: u32 = 1;

#[derive(Debug)]
pub(super) struct Process {
    process: Handle,
    /// The job ends the process when its last handle closes.
    _job: Handle,
}

#[expect(unsafe_code, reason = "Win32 handles move between threads (D850)")]
// SAFETY: a handle of a process or a job belongs to the whole process, not to
// the thread that got it, and this struct owns both of its own.
unsafe impl Send for Process {}

impl Process {
    #[expect(unsafe_code, reason = "Win32 process end (D850)")]
    pub(super) fn kill(&mut self) {
        // SAFETY: the handle is this struct's own and open. Ending an ended
        // process fails and changes nothing.
        let _ended = unsafe { TerminateProcess(self.process.0, 1) };
    }

    #[expect(unsafe_code, reason = "Win32 process state (D850)")]
    pub(super) fn runs(&mut self) -> bool {
        // SAFETY: the handle is this struct's own and open; nothing is waited
        // for.
        let state = unsafe { WaitForSingleObject(self.process.0, 0) };
        state == WAIT_TIMEOUT
    }
}

fn size_u32<T>() -> u32 {
    u32::try_from(size_of::<T>()).unwrap_or(u32::MAX)
}

// --- Tokens ------------------------------------------------------------------

#[expect(unsafe_code, reason = "Win32 token (D850)")]
fn own_token(access: TOKEN_ACCESS_MASK) -> io::Result<Handle> {
    let mut token = HANDLE::default();
    // SAFETY: the call returns a pseudo handle, which needs no closing.
    let process = unsafe { GetCurrentProcess() };
    // SAFETY: `token` is a valid out-pointer.
    unsafe { OpenProcessToken(process, access, &raw mut token) }.map_err(|e| win_err(&e))?;
    Ok(Handle(token))
}

/// The token's groups, in the buffer that holds their SIDs.
struct Groups {
    // u64 storage keeps the structure aligned.
    buf: Vec<u64>,
}

impl Groups {
    #[expect(unsafe_code, reason = "Win32 token groups (D850)")]
    fn of(token: &Handle) -> io::Result<Self> {
        let mut size = 0_u32;
        // SAFETY: no buffer is given, so only the size is written.
        let _sizing = unsafe { GetTokenInformation(token.0, TokenGroups, None, 0, &raw mut size) };
        let mut buf = vec![0_u64; (size as usize).div_ceil(8)];
        // SAFETY: `buf` holds at least `size` writable bytes.
        unsafe {
            GetTokenInformation(
                token.0,
                TokenGroups,
                Some(buf.as_mut_ptr().cast()),
                size,
                &raw mut size,
            )
        }
        .map_err(|e| win_err(&e))?;
        Ok(Self { buf })
    }

    #[expect(unsafe_code, reason = "Win32 token groups (D850)")]
    fn all(&self) -> &[SID_AND_ATTRIBUTES] {
        let groups: *const TOKEN_GROUPS = self.buf.as_ptr().cast();
        // SAFETY: the call that filled the buffer wrote a TOKEN_GROUPS there.
        let count = unsafe { (*groups).GroupCount };
        // SAFETY: as above; the address is taken, nothing is read.
        let first = unsafe { &raw const (*groups).Groups };
        // SAFETY: `GroupCount` entries follow, in the same buffer, which
        // `self` keeps.
        unsafe { std::slice::from_raw_parts(first.cast(), count as usize) }
    }
}

/// A group list entry's attribute bits that say what it is.
fn is(entry: &SID_AND_ATTRIBUTES, bits: i32) -> bool {
    let bits = bits.cast_unsigned();
    entry.Attributes & bits == bits
}

fn plain(sid: PSID) -> SID_AND_ATTRIBUTES {
    SID_AND_ATTRIBUTES {
        Sid: sid,
        Attributes: 0,
    }
}

#[expect(unsafe_code, reason = "Win32 restricted token (D850)")]
fn restricted(
    token: &Handle,
    disabled: Option<&[SID_AND_ATTRIBUTES]>,
    restricting: &[SID_AND_ATTRIBUTES],
) -> io::Result<Handle> {
    let mut made = HANDLE::default();
    let flags: CREATE_RESTRICTED_TOKEN_FLAGS = DISABLE_MAX_PRIVILEGE;
    // SAFETY: the lists and the SIDs they point to outlive the call, and
    // `made` is a valid out-pointer.
    unsafe {
        CreateRestrictedToken(
            token.0,
            flags,
            disabled,
            None,
            Some(restricting),
            &raw mut made,
        )
    }
    .map_err(|e| win_err(&e))?;
    Ok(Handle(made))
}

#[expect(unsafe_code, reason = "Win32 integrity level (D850)")]
fn set_integrity(token: &Handle, level: &OwnedSid) -> io::Result<()> {
    let label = TOKEN_MANDATORY_LABEL {
        Label: SID_AND_ATTRIBUTES {
            Sid: level.psid(),
            Attributes: SE_GROUP_INTEGRITY.cast_unsigned(),
        },
    };
    // SAFETY: the SID is valid and owned by `level`.
    let sid = unsafe { GetLengthSid(level.psid()) };
    // SAFETY: `label` is a TOKEN_MANDATORY_LABEL, whose SID outlives the call.
    unsafe {
        SetTokenInformation(
            token.0,
            TokenIntegrityLevel,
            (&raw const label).cast(),
            size_u32::<TOKEN_MANDATORY_LABEL>() + sid,
        )
    }
    .map_err(|e| win_err(&e))
}

/// The two tokens: the one the process has for good, and the one its first
/// thread wears while the program loads.
fn tokens() -> io::Result<(Handle, Handle)> {
    let own = own_token(TOKEN_ALL_ACCESS)?;
    let groups = Groups::of(&own)?;
    let user = crate::windows::current_user_sid()?;
    let low = well_known_sid(WinLowLabelSid)?;
    let null = well_known_sid(WinNullSid)?;
    let code = well_known_sid(WinRestrictedCodeSid)?;

    let mut disabled: Vec<_> = groups
        .all()
        .iter()
        .filter(|entry| !is(entry, SE_GROUP_INTEGRITY))
        .map(|entry| plain(entry.Sid))
        .collect();
    disabled.push(plain(user.psid()));
    let lasting = restricted(&own, Some(&disabled), &[plain(null.psid())])?;
    set_integrity(&lasting, &low)?;

    // The same access as the user's, from a restricted token: Windows lets a
    // restricted process wear no other kind.
    let mut restricting: Vec<_> = groups
        .all()
        .iter()
        .filter(|entry| !is(entry, SE_GROUP_INTEGRITY) || is(entry, SE_GROUP_LOGON_ID))
        .map(|entry| plain(entry.Sid))
        .collect();
    restricting.push(plain(user.psid()));
    restricting.push(plain(code.psid()));
    let first = restricted(&own, None, &restricting)?;
    set_integrity(&first, &low)?;
    Ok((lasting, worn(&first)?))
}

/// `token` as one a thread can wear.
#[expect(unsafe_code, reason = "Win32 impersonation token (D850)")]
fn worn(token: &Handle) -> io::Result<Handle> {
    let mut made = HANDLE::default();
    // SAFETY: `made` is a valid out-pointer, and no attributes are given.
    unsafe {
        DuplicateTokenEx(
            token.0,
            TOKEN_ALL_ACCESS,
            None,
            SecurityImpersonation,
            TokenImpersonation,
            &raw mut made,
        )
    }
    .map_err(|e| win_err(&e))?;
    Ok(Handle(made))
}

// --- The job -----------------------------------------------------------------

#[expect(unsafe_code, reason = "Win32 job limits (D850)")]
fn limit<T>(job: &Handle, class: JOBOBJECTINFOCLASS, limits: &T) -> io::Result<()> {
    // SAFETY: `limits` is the structure `class` names, of its size.
    unsafe {
        SetInformationJobObject(
            job.0,
            class,
            std::ptr::from_ref(limits).cast(),
            size_u32::<T>(),
        )
    }
    .map_err(|e| win_err(&e))
}

#[expect(unsafe_code, reason = "Win32 job object (D850)")]
fn job(memory: u64) -> io::Result<Handle> {
    // SAFETY: no attributes and no name are given.
    let job = unsafe { CreateJobObjectW(None, PCWSTR::null()) }.map_err(|e| win_err(&e))?;
    let job = Handle(job);
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_ACTIVE_PROCESS
        | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION
        | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
    limits.BasicLimitInformation.ActiveProcessLimit = 1;
    limits.ProcessMemoryLimit = usize::try_from(memory).unwrap_or(usize::MAX);
    limit(&job, JobObjectExtendedLimitInformation, &limits)?;
    let windows = JOBOBJECT_BASIC_UI_RESTRICTIONS {
        UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP
            | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
            | JOB_OBJECT_UILIMIT_EXITWINDOWS
            | JOB_OBJECT_UILIMIT_GLOBALATOMS
            | JOB_OBJECT_UILIMIT_HANDLES
            | JOB_OBJECT_UILIMIT_READCLIPBOARD
            | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
            | JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    };
    limit(&job, JobObjectBasicUIRestrictions, &windows)?;
    Ok(job)
}

// --- Starting ----------------------------------------------------------------

#[expect(unsafe_code, reason = "Win32 handle inheritance (D850)")]
fn inheritable(pipe: &impl AsRawHandle) -> io::Result<HANDLE> {
    let handle = HANDLE(pipe.as_raw_handle());
    // SAFETY: the handle is open for as long as `pipe` is borrowed.
    unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT) }
        .map_err(|e| win_err(&e))?;
    Ok(handle)
}

/// Sets one attribute.
///
/// # Safety
///
/// `value` must stay where it is until the process has been created.
#[expect(unsafe_code, reason = "Win32 attribute list (D850)")]
unsafe fn attribute<T: ?Sized>(list: &mut AttributeList, name: u32, value: &T) -> io::Result<()> {
    // SAFETY: the list has a free slot, and the caller keeps `value` alive.
    unsafe {
        UpdateProcThreadAttribute(
            list.ptr(),
            0,
            name as usize,
            Some(std::ptr::from_ref(value).cast::<c_void>()),
            size_of_val(value),
            None,
            None,
        )
    }
    .map_err(|e| win_err(&e))
}

/// `text` in UTF-16, with a zero behind it.
fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain(std::iter::once(0)).collect()
}

/// The variables Windows itself needs to load a program, and no other.
fn environment() -> Vec<u16> {
    let mut block = Vec::new();
    for name in ["SystemDrive", "SystemRoot"] {
        if let Some(value) = std::env::var_os(name) {
            let mut entry = std::ffi::OsString::from(name);
            entry.push("=");
            entry.push(value);
            block.extend(wide(&entry));
        }
    }
    block.push(0);
    if block.len() == 1 {
        block.push(0);
    }
    block
}

#[expect(unsafe_code, reason = "Win32 confined process creation (D850)")]
pub(super) fn spawn(
    program: &Path,
    args: &[&OsStr],
    memory: u64,
    input: PipeReader,
    output: PipeWriter,
) -> io::Result<Process> {
    let (lasting, first) = tokens()?;
    let job = job(memory)?;
    let handles = [inheritable(&input)?, inheritable(&output)?];
    let jobs = [job.0];

    let mut list = AttributeList::with_attributes(4)?;
    // SAFETY: `handles` lives until this function returns.
    unsafe { attribute(&mut list, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &handles) }?;
    // SAFETY: `jobs` lives until this function returns.
    unsafe { attribute(&mut list, PROC_THREAD_ATTRIBUTE_JOB_LIST, &jobs) }?;
    // SAFETY: a constant's promoted reference lives for ever.
    unsafe {
        attribute(
            &mut list,
            PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY,
            &MITIGATIONS,
        )
    }?;
    // SAFETY: as above.
    unsafe {
        attribute(
            &mut list,
            PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY,
            &NO_CHILDREN,
        )
    }?;

    let mut info = STARTUPINFOEXW::default();
    info.StartupInfo.cb = size_u32::<STARTUPINFOEXW>();
    info.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    info.StartupInfo.hStdInput = handles[0];
    info.StartupInfo.hStdOutput = handles[1];
    info.lpAttributeList = list.ptr();

    let application = wide(program.as_os_str());
    let mut line = Vec::new();
    push_arg(&mut line, program.as_os_str());
    for arg in args {
        push_arg(&mut line, arg);
    }
    push_arg(&mut line, OsStr::new("--parent"));
    push_arg(&mut line, OsStr::new(&std::process::id().to_string()));
    line.push(0);
    let environment = environment();
    // Not kyubi's own directory, whose handle and name it would have. Without
    // the variable Windows takes that one, as it did for this process.
    let directory = std::env::var_os("SystemRoot").map(|root| wide(&root));
    let directory = directory
        .as_ref()
        .map_or_else(PCWSTR::null, |root| PCWSTR(root.as_ptr()));
    let mut made = PROCESS_INFORMATION::default();
    // SAFETY: every pointer is valid for the call: the NUL-terminated
    // application name, the mutable NUL-terminated command line, the
    // double-NUL-terminated Unicode environment block (flagged as such), the
    // NUL-terminated directory or none, the
    // STARTUPINFOEXW (flagged) with its attribute list, and the out-struct.
    // bInheritHandles is true, which the handle list narrows to two.
    unsafe {
        CreateProcessAsUserW(
            Some(lasting.0),
            PCWSTR(application.as_ptr()),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            true,
            CREATE_SUSPENDED
                | DETACHED_PROCESS
                | CREATE_UNICODE_ENVIRONMENT
                | EXTENDED_STARTUPINFO_PRESENT,
            Some(environment.as_ptr().cast()),
            directory,
            &raw const info.StartupInfo,
            &raw mut made,
        )
    }
    .map_err(|e| win_err(&e))?;
    // From here on an early return drops the job, which ends the process.
    let thread = Handle(made.hThread);
    let process = Process {
        process: Handle(made.hProcess),
        _job: job,
    };
    // SAFETY: the thread's handle and the token are open; the thread has not
    // run yet.
    unsafe { SetThreadToken(Some(&raw const thread.0), Some(first.0)) }.map_err(|e| win_err(&e))?;
    // SAFETY: the handle is open.
    if unsafe { ResumeThread(thread.0) } == u32::MAX {
        return Err(io::Error::last_os_error());
    }
    // The process has its own copies; this side's close as they drop.
    drop((input, output));
    Ok(process)
}

// --- The process's own half --------------------------------------------------

#[expect(unsafe_code, reason = "Win32 giving up a token (D850)")]
pub(super) fn confine_self(_memory: u64, _processor: Duration) -> io::Result<()> {
    // SAFETY: the call takes a number. No dialog of Windows reports a crash.
    unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
    let untrusted = well_known_sid(WinUntrustedLabelSid)?;
    // The thread still wears its first token, which may ask for this.
    let token = own_token(TOKEN_ADJUST_DEFAULT)?;
    set_integrity(&token, &untrusted)?;
    drop(token);
    // SAFETY: the call takes nothing.
    unsafe { RevertToSelf() }.map_err(|e| win_err(&e))
}

// --- What it can still reach -------------------------------------------------

pub(super) fn parent_id() -> io::Result<u32> {
    // Windows keeps no parent worth asking for; the parent says who it is.
    std::env::args()
        .skip_while(|arg| arg != "--parent")
        .nth(1)
        .and_then(|id| id.parse().ok())
        .ok_or_else(|| io::ErrorKind::NotFound.into())
}

/// Whether this process can open `process` even to ask its name.
#[expect(unsafe_code, reason = "Win32 process access (D850)")]
pub(super) fn reaches(process: u32) -> bool {
    // SAFETY: the call takes numbers only.
    unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) }
        .map(Handle)
        .is_ok()
}

/// Whether memory can be had that is code.
#[expect(unsafe_code, reason = "Win32 memory (D850)")]
pub(super) fn makes_code() -> bool {
    // SAFETY: new memory at an address Windows picks touches none in use.
    let at = unsafe { VirtualAlloc(None, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) };
    if at.is_null() {
        return false;
    }
    // SAFETY: the memory above, which nothing uses.
    let _freed = unsafe { VirtualFree(at, 0, MEM_RELEASE) };
    true
}
