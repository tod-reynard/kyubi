// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The confined process on Unix: what Linux and macOS share. The parent only
//! leaves things out; the process confines itself.

use std::ffi::OsStr;
use std::io::{self, PipeReader, PipeWriter};
use std::path::Path;
use std::process::{Child, Command, Stdio};

use super::Allowance;
#[cfg(target_os = "linux")]
use super::linux as own;
#[cfg(target_os = "macos")]
use super::macos as own;

#[derive(Debug)]
pub(super) struct Process(Child);

impl Process {
    pub(super) fn kill(&mut self) {
        // An ended process gives an error, and is reaped all the same.
        let _ended = self.0.kill();
        let _reaped = self.0.wait();
    }

    pub(super) fn runs(&mut self) -> bool {
        matches!(self.0.try_wait(), Ok(None))
    }
}

pub(super) fn spawn(
    program: &Path,
    args: &[&OsStr],
    _memory: u64,
    input: PipeReader,
    output: PipeWriter,
) -> io::Result<Process> {
    Command::new(program)
        .args(args)
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::from(input))
        .stdout(Stdio::from(output))
        .stderr(Stdio::null())
        .spawn()
        .map(Process)
}

pub(super) fn confine_self(allowance: Allowance) -> io::Result<()> {
    own::close_others()?;
    faults_end_it()?;
    limit(libc::RLIMIT_CPU, allowance.processor.as_secs().max(1))?;
    limit(libc::RLIMIT_CORE, 0)?;
    limit(libc::RLIMIT_FSIZE, 0)?;
    // macOS has the limit and does not enforce it.
    limit(libc::RLIMIT_AS, allowance.memory).or_else(|e| {
        if cfg!(target_os = "macos") {
            Ok(())
        } else {
            Err(e)
        }
    })?;
    own::confine(allowance.threads)?;
    Ok(())
}

/// Gives every signal a fault raises back to the system, which ends the
/// process. Rust's own handler asks the system for that itself and runs the
/// fault again. `seccomp` refuses the asking, so the process would fault for
/// ever (B861).
#[expect(unsafe_code, reason = "POSIX signal disposition (D850)")]
fn faults_end_it() -> io::Result<()> {
    for signal in [
        libc::SIGSEGV,
        libc::SIGBUS,
        libc::SIGILL,
        libc::SIGFPE,
        libc::SIGABRT,
        libc::SIGTRAP,
        libc::SIGSYS,
    ] {
        // SAFETY: the system's own disposition runs no code of this process.
        if unsafe { libc::signal(signal, libc::SIG_DFL) } == libc::SIG_ERR {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
type Resource = libc::__rlimit_resource_t;
#[cfg(not(target_os = "linux"))]
type Resource = libc::c_int;

/// Sets both limits of `resource`, so that the process cannot raise it.
#[expect(unsafe_code, reason = "POSIX resource limit (D850)")]
fn limit(resource: Resource, to: u64) -> io::Result<()> {
    let limits = libc::rlimit {
        rlim_cur: to,
        rlim_max: to,
    };
    // SAFETY: `limits` is a readable `rlimit` that outlives the call.
    if unsafe { libc::setrlimit(resource, &raw const limits) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[expect(unsafe_code, reason = "POSIX parent process (D850)")]
#[expect(clippy::unnecessary_wraps, reason = "Windows may not say")]
pub(super) fn parent_id() -> io::Result<u32> {
    // SAFETY: `getppid` takes nothing and always succeeds.
    Ok(unsafe { libc::getppid() }.unsigned_abs())
}

/// Whether this process may send `process` a signal or read its memory.
#[expect(unsafe_code, reason = "POSIX signal permission (D850)")]
pub(super) fn reaches(process: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(process) else {
        return false;
    };
    // SAFETY: signal 0 only asks whether a signal could be sent.
    let signals = unsafe { libc::kill(pid, 0) } == 0;
    signals || own::reads_memory(pid)
}

/// Whether memory can be mapped that is code.
#[expect(unsafe_code, reason = "POSIX mapping (D850)")]
pub(super) fn makes_code() -> bool {
    const SIZE: usize = 4096;
    // SAFETY: a new private mapping at an address the system picks touches no
    // memory in use.
    let at = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            SIZE,
            libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC,
            libc::MAP_PRIVATE | libc::MAP_ANON,
            -1,
            0,
        )
    };
    if at == libc::MAP_FAILED {
        return false;
    }
    // SAFETY: the mapping above, whole, which nothing uses.
    let _unmapped = unsafe { libc::munmap(at, SIZE) };
    true
}
