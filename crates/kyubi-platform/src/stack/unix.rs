// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! On Unix a thread walks its own stack, in the handler of a signal that the
//! asking thread sends it.
//!
//! The handler does only what a handler may: it writes to statics without a
//! lock and allocates nothing. The unwinder of the system's C library looks up
//! the loaded libraries under a lock that the same thread may take twice.

use std::ffi::{CStr, c_int, c_void};
use std::io;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::{MOST_CALLS, Place, file_name};

/// The signal: ignored where nothing handles it, so one that comes too late or
/// too early does no harm.
const SIGNAL: c_int = libc::SIGURG;

/// How long a thread has to begin its answer. A thread that runs or waits
/// answers within microseconds; one inside the system may not at all. It is
/// short beside the clock's tick of a second, so that the time spent here
/// doesn't look to the clock as if it had not run (`kyubi_core::freeze`).
const PATIENCE: Duration = Duration::from_millis(300);

/// How long between two looks at the answer.
const LOOK: Duration = Duration::from_millis(1);

/// Nobody asks.
const IDLE: u8 = 0;
/// A thread is asked and has not begun.
const ASKED: u8 = 1;
/// The handler is writing.
const WRITING: u8 = 2;
/// The answer is there.
const ANSWERED: u8 = 3;

/// Which of these holds.
static STATE: AtomicU8 = AtomicU8::new(IDLE);
/// Where the thread was when the signal came.
static AT: AtomicUsize = AtomicUsize::new(0);
/// How many of [`CALLS`] come before the thread's own: the handler, and how the
/// system called it.
static BEFORE: AtomicUsize = AtomicUsize::new(0);
/// How many of [`CALLS`] are of this answer.
static LENGTH: AtomicUsize = AtomicUsize::new(0);
/// The addresses, the handler's own included.
static CALLS: [AtomicUsize; ROOM] = [const { AtomicUsize::new(0) }; ROOM];
/// Room for the handler's own calls besides the thread's.
const ROOM: usize = MOST_CALLS + 16;

/// One question at a time.
static ASKING: Mutex<()> = Mutex::new(());

/// A thread of this process.
#[derive(Debug)]
pub(super) struct Thread {
    #[cfg(target_os = "linux")]
    id: libc::pid_t,
    #[cfg(not(target_os = "linux"))]
    id: libc::pthread_t,
}

impl Thread {
    /// The calling thread, with the handler installed.
    #[expect(unsafe_code, reason = "POSIX signal handler (D35, D1160)")]
    pub(super) fn this() -> io::Result<Self> {
        // SAFETY: `sigaction` is a plain C struct, for which zeroes are a
        // value: no flags, an empty mask and the default action.
        let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
        action.sa_sigaction = answer as extern "C" fn(_, _, _) as usize;
        // Calls of the system that the signal interrupts go on by themselves
        // where the system can do that.
        action.sa_flags = libc::SA_SIGINFO | libc::SA_RESTART;
        // SAFETY: `action` is whole, its handler has the signature that
        // SA_SIGINFO asks for, and the old action may be left unasked.
        let status = unsafe { libc::sigaction(SIGNAL, &raw const action, std::ptr::null_mut()) };
        if status != 0 {
            return Err(io::Error::last_os_error());
        }
        #[cfg(target_os = "linux")]
        // SAFETY: takes nothing and cannot fail.
        let id = unsafe { libc::gettid() };
        #[cfg(not(target_os = "linux"))]
        // SAFETY: takes nothing and cannot fail.
        let id = unsafe { libc::pthread_self() };
        Ok(Self { id })
    }

    /// Sends the thread the signal.
    #[expect(unsafe_code, reason = "POSIX signal to one thread (D35, D1160)")]
    fn signal(&self) -> io::Result<()> {
        #[cfg(target_os = "linux")]
        {
            // The number of a thread that is over names none, or another of
            // this process, whose stack is as good to walk; `pthread_kill`
            // would read the memory of one that is over.
            //
            // SAFETY: takes nothing and cannot fail.
            let process = unsafe { libc::getpid() };
            // SAFETY: takes three numbers.
            let status = unsafe { libc::syscall(libc::SYS_tgkill, process, self.id, SIGNAL) };
            if status == 0 {
                Ok(())
            } else {
                Err(io::Error::last_os_error())
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            // SAFETY: macOS looks the thread up in the list of those that run
            // before it reads anything of it, and answers ESRCH for others.
            match unsafe { libc::pthread_kill(self.id, SIGNAL) } {
                0 => Ok(()),
                error => Err(io::Error::from_raw_os_error(error)),
            }
        }
    }

    /// [`super::Watched::calls`].
    pub(super) fn calls(&self) -> io::Result<Vec<usize>> {
        let _one = ASKING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // A handler that was given up while it wrote may be writing still.
        if STATE.load(Ordering::Acquire) == WRITING {
            return Err(io::ErrorKind::TimedOut.into());
        }
        STATE.store(ASKED, Ordering::Release);
        if let Err(error) = self.signal() {
            STATE.store(IDLE, Ordering::Release);
            return Err(error);
        }
        let asked = Instant::now();
        while STATE.load(Ordering::Acquire) != ANSWERED {
            if asked.elapsed() > PATIENCE {
                // So that an answer which begins later is none.
                let _unless_begun =
                    STATE.compare_exchange(ASKED, IDLE, Ordering::AcqRel, Ordering::Acquire);
                return Err(io::ErrorKind::TimedOut.into());
            }
            std::thread::park_timeout(LOOK);
        }
        let length = LENGTH.load(Ordering::Relaxed).min(ROOM);
        let all: Vec<usize> = CALLS
            .iter()
            .take(length)
            .map(|call| call.load(Ordering::Relaxed))
            .collect();
        let at = AT.load(Ordering::Relaxed);
        STATE.store(IDLE, Ordering::Release);
        // What comes before the place the signal found the thread at is the
        // handler. The unwinder of macOS may pass over that place, and go on
        // with the call around it.
        if let Some(first) = all.iter().position(|&call| call == at) {
            return Ok(all.into_iter().skip(first).take(MOST_CALLS).collect());
        }
        let before = BEFORE.load(Ordering::Relaxed);
        Ok(std::iter::once(at)
            .filter(|&at| at != 0)
            .chain(all.into_iter().skip(before))
            .take(MOST_CALLS)
            .collect())
    }
}

/// The handler: writes down the calls of the thread it runs on.
#[expect(unsafe_code, reason = "the handler of a POSIX signal (D35, D1160)")]
extern "C" fn answer(_signal: c_int, _info: *mut libc::siginfo_t, context: *mut c_void) {
    if STATE
        .compare_exchange(ASKED, WRITING, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    let (at, stack) = interrupted_at(context);
    AT.store(at, Ordering::Relaxed);
    // The code that was interrupted may be about to read it.
    let error = last_error();
    // SAFETY: this thread's own, which lives as long as the thread.
    let before = unsafe { error.read() };
    let mut length = 0;
    let mut handlers = 0;
    // SAFETY: what it asks for is that no other thread does the same through
    // `backtrace`'s lock where its parts share state. On Unix a walk shares
    // none: it is the C library's unwinder, on this thread's own stack.
    unsafe {
        backtrace::trace_unsynchronized(|frame| {
            if let Some(call) = CALLS.get(length) {
                call.store(frame.ip().addr(), Ordering::Relaxed);
                length += 1;
                // The handler runs on the thread's own stack, which grows
                // downwards, so what belongs to it lies lower.
                if frame.sp().addr() < stack {
                    handlers = length;
                }
            }
            length < ROOM
        });
    }
    // SAFETY: as above.
    unsafe { error.write(before) };
    BEFORE.store(handlers, Ordering::Relaxed);
    LENGTH.store(length, Ordering::Relaxed);
    STATE.store(ANSWERED, Ordering::Release);
}

/// Where the calling thread's `errno` is.
#[expect(unsafe_code, reason = "the address of `errno` (D35, D1160)")]
fn last_error() -> *mut c_int {
    #[cfg(target_os = "linux")]
    // SAFETY: takes nothing and cannot fail.
    unsafe {
        libc::__errno_location()
    }
    #[cfg(target_os = "macos")]
    // SAFETY: takes nothing and cannot fail.
    unsafe {
        libc::__error()
    }
}

/// The address the thread goes on at after the handler, and where its stack
/// ended when the signal came.
#[expect(
    unsafe_code,
    reason = "the context a POSIX handler is given (D35, D1160)"
)]
fn interrupted_at(context: *mut c_void) -> (usize, usize) {
    let context = context.cast::<libc::ucontext_t>();
    // SAFETY: with SA_SIGINFO the third argument is the thread's `ucontext_t`,
    // which lives as long as the handler runs.
    let machine = unsafe { &(*context).uc_mcontext };
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    let (at, stack) = (
        machine.gregs[libc::REG_RIP as usize].cast_unsigned(),
        machine.gregs[libc::REG_RSP as usize].cast_unsigned(),
    );
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    let (at, stack) = (machine.pc, machine.sp);
    #[cfg(target_os = "macos")]
    // SAFETY: on macOS the field points to the registers, which live as long.
    let registers = unsafe { &(**machine).__ss };
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    let (at, stack) = (registers.__pc, registers.__sp);
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    let (at, stack) = (registers.__rip, registers.__rsp);
    (
        usize::try_from(at).unwrap_or(0),
        usize::try_from(stack).unwrap_or(0),
    )
}

/// [`super::place`].
#[expect(unsafe_code, reason = "POSIX query of the loaded files (D35, D1160)")]
pub(super) fn place(address: usize) -> Option<Place> {
    // SAFETY: `Dl_info` is four pointers, for which zeroes are a value.
    let mut info: libc::Dl_info = unsafe { std::mem::zeroed() };
    // SAFETY: the address is only compared with those of the loaded files, and
    // `info` is writable.
    let found = unsafe { libc::dladdr(std::ptr::without_provenance(address), &raw mut info) };
    if found == 0 || info.dli_fname.is_null() {
        return None;
    }
    // SAFETY: a name that `dladdr` filled in is a C string of the loader's,
    // which lives as long as the file is loaded: kyubi unloads none.
    let name = unsafe { CStr::from_ptr(info.dli_fname) };
    Some(Place {
        module: file_name(Path::new(&*name.to_string_lossy()))?,
        offset: address.checked_sub(info.dli_fbase.addr())?,
    })
}
