// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The POSIX calls, through `libc` (D35). Every `unsafe` block holds one
//! operation and says why it is sound; nothing here decides policy.

use std::ffi::CStr;
use std::io::{self, Read as _, Write as _};
use std::net::Shutdown;
use std::os::fd::AsRawFd as _;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::time::Instant;

use crate::handover::{AFTER_ERROR, MeetingPlace, PATIENCE, TAKEN, not_taken};
use crate::{FolderFacts, Owner, Rights};

/// The longest host name read: POSIX's `HOST_NAME_MAX` is 64 on Linux and
/// 255 on macOS and the BSDs, without the NUL.
const HOST_NAME_BUF: usize = 256;

/// The largest buffer `getpwuid_r` is given before kyubi gives up: an
/// entry's strings, all together.
const PASSWD_BUF_MAX: usize = 1 << 20;

/// The text of a byte buffer up to its first NUL, or all of it.
fn c_text(buf: &[u8]) -> String {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(buf.get(..end).unwrap_or_default()).into_owned()
}

/// Whose `dir` is, and its mode bits.
#[expect(unsafe_code, reason = "POSIX user query (D35)")]
pub(crate) fn folder_facts(dir: &Path) -> io::Result<FolderFacts> {
    use std::os::unix::fs::MetadataExt as _;
    let about = std::fs::metadata(dir)?;
    // SAFETY: takes nothing and cannot fail.
    let user = unsafe { libc::geteuid() };
    let owner = match about.uid() {
        uid if uid == user => Owner::CurrentUser,
        0 => Owner::System,
        _ => Owner::Other,
    };
    Ok(FolderFacts {
        owner,
        rights: Rights::Mode(about.mode() & 0o7777),
        volume_keeps_rights: true,
    })
}

/// The host name, from `gethostname`.
#[expect(unsafe_code, reason = "POSIX host name query (D35)")]
pub(crate) fn host_name() -> io::Result<String> {
    let mut buf = vec![0u8; HOST_NAME_BUF + 1];
    // SAFETY: `buf` holds `buf.len()` writable bytes, and the call writes at
    // most that many. A name it cut short may lack its NUL; `c_text` reads
    // to the buffer's end then.
    let status = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) };
    if status != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(c_text(&buf))
}

/// The effective user's name, from its entry in the user database.
#[expect(unsafe_code, reason = "POSIX user database query (D35)")]
pub(crate) fn user_name() -> io::Result<String> {
    // SAFETY: `geteuid` takes nothing and always succeeds.
    let uid = unsafe { libc::geteuid() };
    let mut size = 1024usize;
    loop {
        let mut buf = vec![0u8; size];
        let mut entry = std::mem::MaybeUninit::<libc::passwd>::uninit();
        let mut found: *mut libc::passwd = std::ptr::null_mut();
        // SAFETY: `entry` is a writable `passwd`, `buf` holds `buf.len()`
        // writable bytes for the entry's strings, and `found` is a valid
        // out-pointer; the call writes nothing beyond them.
        let status = unsafe {
            libc::getpwuid_r(
                uid,
                entry.as_mut_ptr(),
                buf.as_mut_ptr().cast(),
                buf.len(),
                &raw mut found,
            )
        };
        if status == libc::ERANGE && size < PASSWD_BUF_MAX {
            size *= 2;
            continue;
        }
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status));
        }
        if found.is_null() {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
        // SAFETY: on success `found` points at `entry`, which the call
        // filled in.
        let name = unsafe { (*found).pw_name };
        if name.is_null() {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
        // SAFETY: `name` is a NUL-terminated string the call wrote into
        // `buf`, which lives until the end of this iteration.
        let text = unsafe { CStr::from_ptr(name) };
        return Ok(text.to_string_lossy().into_owned());
    }
}

/// Sets an open file's extended attribute `name` to `value`.
#[cfg(target_os = "macos")]
#[expect(unsafe_code, reason = "macOS extended attribute call (D35)")]
pub(crate) fn set_attribute(file: &std::fs::File, name: &CStr, value: &[u8]) -> io::Result<()> {
    // SAFETY: `file` is open for the call, `name` is NUL-terminated, and
    // `value` holds `value.len()` readable bytes; the call keeps none of
    // them. Position and options are 0, as for any plain attribute.
    let status = unsafe {
        libc::fsetxattr(
            file.as_raw_fd(),
            name.as_ptr(),
            value.as_ptr().cast(),
            value.len(),
            0,
            0,
        )
    };
    if status != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// New memory of `len` bytes, all zero, at a page boundary, which is never
/// given back; and whether the system keeps it out of its page file. On Linux
/// it is also left out of dumps, and a child process gets zeros for it.
#[expect(unsafe_code, reason = "POSIX memory locking (D35, D639)")]
pub(crate) fn locked_pages(len: usize) -> io::Result<(NonNull<u8>, bool)> {
    // SAFETY: a new private mapping of no file, wherever the system has room,
    // touches no memory that is in use.
    let memory = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            len,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANON,
            -1,
            0,
        )
    };
    if memory == libc::MAP_FAILED {
        return Err(io::Error::last_os_error());
    }
    let start = NonNull::new(memory.cast::<u8>()).ok_or(io::ErrorKind::OutOfMemory)?;
    // SAFETY: the `len` bytes at `memory` were mapped above.
    let locked = unsafe { libc::mlock(memory, len) } == 0;
    #[cfg(target_os = "linux")]
    for advice in [libc::MADV_DONTDUMP, libc::MADV_WIPEONFORK] {
        // SAFETY: as above, and neither advice changes the bytes here. A
        // kernel that knows one of them not refuses it, which changes nothing.
        let _refused = unsafe { libc::madvise(memory, len, advice) };
    }
    Ok((start, locked))
}

/// Keeps this process from leaving a core dump. On Linux the limit is one
/// byte and not none: the kernel ignores a limit of zero where a program such
/// as systemd-coredump takes the dumps, and gives up a dump whose limit is
/// one (`fs/coredump.c`, read at v6.12); a file of one byte is too small for
/// it to begin.
#[expect(unsafe_code, reason = "POSIX resource limit (D632)")]
pub(crate) fn no_core_dumps() -> io::Result<()> {
    let bytes = libc::rlim_t::from(cfg!(target_os = "linux"));
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `limit` is a writable `rlimit`.
    if unsafe { libc::getrlimit(libc::RLIMIT_CORE, &raw mut limit) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // A limit may always be lowered, and never raised again.
    let bytes = bytes.min(limit.rlim_max);
    let lowered = libc::rlimit {
        rlim_cur: bytes,
        rlim_max: bytes,
    };
    // SAFETY: `lowered` is a readable `rlimit`.
    if unsafe { libc::setrlimit(libc::RLIMIT_CORE, &raw const lowered) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Has the kernel refuse the user's other programs this process's memory and
/// the rest of its `/proc` entry.
#[cfg(target_os = "linux")]
#[expect(unsafe_code, reason = "Linux process attribute (D632)")]
pub(crate) fn refuse_others() -> io::Result<()> {
    let unused: libc::c_ulong = 0;
    // SAFETY: PR_SET_DUMPABLE takes one number and no pointer.
    let status = unsafe { libc::prctl(libc::PR_SET_DUMPABLE, unused, unused, unused, unused) };
    if status != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Has the kernel refuse a debugger from now on.
#[cfg(target_os = "macos")]
#[expect(unsafe_code, reason = "macOS process attribute (D632)")]
pub(crate) fn refuse_others() -> io::Result<()> {
    // SAFETY: PT_DENY_ATTACH reads neither the address nor the data.
    let status = unsafe { libc::ptrace(libc::PT_DENY_ATTACH, 0, std::ptr::null_mut(), 0) };
    if status != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The BSDs have no call for it that kyubi uses.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(crate) fn refuse_others() -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

// --- What a second start gives (handover.rs, D711) ---------------------------

/// The user this process acts as.
#[expect(unsafe_code, reason = "POSIX user query (D35)")]
fn own_user() -> libc::uid_t {
    // SAFETY: takes nothing and cannot fail.
    unsafe { libc::geteuid() }
}

/// The user at the other end of `stream`, as of when it connected or began to
/// listen.
#[cfg(target_os = "linux")]
#[expect(unsafe_code, reason = "Linux peer credentials (D35, D711)")]
fn other_user(stream: &UnixStream) -> io::Result<libc::uid_t> {
    let mut who = libc::ucred {
        pid: 0,
        uid: libc::uid_t::MAX,
        gid: libc::gid_t::MAX,
    };
    let mut size = libc::socklen_t::try_from(size_of::<libc::ucred>()).map_err(io::Error::other)?;
    // SAFETY: the socket is open for the call; `who` is a writable `ucred`
    // whose size is in `size`, which is a valid out-pointer too.
    let status = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut who).cast(),
            &raw mut size,
        )
    };
    if status != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(who.uid)
}

/// As on Linux, by the call the BSDs and macOS have for it.
#[cfg(not(target_os = "linux"))]
#[expect(unsafe_code, reason = "BSD peer credentials (D35, D711)")]
fn other_user(stream: &UnixStream) -> io::Result<libc::uid_t> {
    let mut user = libc::uid_t::MAX;
    let mut group = libc::gid_t::MAX;
    // SAFETY: the socket is open for the call, and both out-pointers are valid.
    let status = unsafe { libc::getpeereid(stream.as_raw_fd(), &raw mut user, &raw mut group) };
    if status != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(user)
}

/// Whether the other end of `stream` is the same user's.
fn is_own(stream: &UnixStream) -> bool {
    other_user(stream).is_ok_and(|user| user == own_user())
}

/// The rights of everybody but the owner, in a mode.
const OTHERS: u32 = 0o077;

/// The places of the socket: those folders of `place` that are the user's and
/// that nobody else can enter.
fn sockets(place: &MeetingPlace) -> impl Iterator<Item = PathBuf> + '_ {
    let private = |dir: &&PathBuf| {
        dir.is_absolute()
            && folder_facts(dir).is_ok_and(|facts| {
                facts.owner == Owner::CurrentUser
                    && matches!(facts.rights, Rights::Mode(mode) if mode & OTHERS == 0)
            })
    };
    let named = |dir: &PathBuf| dir.join(format!("kyubi-{}.sock", place.name));
    place.folders.iter().filter(private).map(named)
}

/// The socket's file, removed when nothing is taken any more.
#[derive(Debug)]
pub(crate) struct TakingEnd(PathBuf);

impl Drop for TakingEnd {
    fn drop(&mut self) {
        let _gone = std::fs::remove_file(&self.0);
    }
}

/// Listens at `path`, where a kyubi that crashed may have left its socket.
/// Anything else that stands there stays.
fn listen(path: &Path) -> io::Result<UnixListener> {
    use std::os::unix::fs::FileTypeExt as _;
    match std::fs::symlink_metadata(path) {
        Ok(there) if there.file_type().is_socket() => std::fs::remove_file(path)?,
        Ok(_) => return Err(io::ErrorKind::AlreadyExists.into()),
        Err(_not_there) => {}
    }
    UnixListener::bind(path)
}

pub(crate) fn take_handed(
    place: &MeetingPlace,
    most: usize,
    mut take: impl FnMut(&[u8]) -> bool + Send + 'static,
) -> io::Result<TakingEnd> {
    let mut why = io::Error::new(io::ErrorKind::NotFound, "no folder of the user's own");
    for path in sockets(place) {
        let listener = match listen(&path) {
            Ok(listener) => listener,
            Err(e) => {
                why = e;
                continue;
            }
        };
        let end = TakingEnd(path);
        std::thread::Builder::new()
            .name("links".to_owned())
            .spawn(move || {
                for stream in listener.incoming() {
                    match stream {
                        Ok(stream) if is_own(&stream) => {
                            // One that breaks off costs only itself.
                            let _served = serve(&stream, most, &mut take);
                        }
                        Ok(_another_user) => {}
                        Err(_) => std::thread::park_timeout(AFTER_ERROR),
                    }
                }
            })?;
        return Ok(end);
    }
    Err(why)
}

/// Reads one connection to its end, and answers it.
fn serve(
    mut stream: &UnixStream,
    most: usize,
    take: &mut impl FnMut(&[u8]) -> bool,
) -> io::Result<()> {
    let end = Instant::now() + PATIENCE;
    let given = read_until(stream, most, end)?;
    if take(&given) {
        stream.set_write_timeout(Some(PATIENCE))?;
        stream.write_all(&[TAKEN])?;
    }
    Ok(())
}

/// All that comes before the other end stops writing: an error where that is
/// more than `most` bytes, or not over at `end`.
fn read_until(mut stream: &UnixStream, most: usize, end: Instant) -> io::Result<Vec<u8>> {
    let mut given = Vec::new();
    let mut part = [0u8; 1024];
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        match stream.set_read_timeout(Some(left)) {
            // macOS refuses it once neither end writes any more. What has
            // come is still there to be read, and no read waits then.
            Err(e) if cfg!(target_os = "macos") && e.kind() == io::ErrorKind::InvalidInput => {}
            set => set?,
        }
        match stream.read(&mut part) {
            Ok(0) => return Ok(given),
            Ok(n) => given.extend_from_slice(part.get(..n).unwrap_or_default()),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
        if given.len() > most {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
}

/// Nothing: what lets a window come forward is in the environment here, which
/// a process that is started inherits.
pub(crate) fn let_come_forward(_process: u32) {}

pub(crate) fn hand_over(place: &MeetingPlace, bytes: &[u8]) -> io::Result<()> {
    let mut why = io::Error::from(io::ErrorKind::NotFound);
    for path in sockets(place) {
        let mut stream = match UnixStream::connect(&path) {
            Ok(stream) => stream,
            Err(e) => {
                why = e;
                continue;
            }
        };
        if !is_own(&stream) {
            why = io::ErrorKind::PermissionDenied.into();
            continue;
        }
        stream.set_write_timeout(Some(PATIENCE))?;
        stream.write_all(bytes)?;
        stream.shutdown(Shutdown::Write)?;
        // It is let have the time of one connection before this one.
        let answer = read_until(&stream, 1, Instant::now() + PATIENCE * 2)?;
        return if answer == [TAKEN] {
            Ok(())
        } else {
            Err(not_taken())
        };
    }
    Err(why)
}
