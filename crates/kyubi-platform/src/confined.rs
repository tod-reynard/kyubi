// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A process that can reach nothing but two pipes, for decoding media that
//! somebody else made
//! ([privacy-and-security.md, Received media](../../../docs/privacy-and-security.md#received-media),
//! D841, D850).
//!
//! It takes both ends. [`spawn_confined`] starts the program with nothing of
//! this process but the two pipes, and [`confine_self`] is the first thing
//! that program calls, before it reads a byte. What each system does where:
//!
//! | System | At the start | In [`confine_self`] |
//! |---|---|---|
//! | Windows | a token that no access list admits, a job of one process with a memory limit and no window access, no child processes, no `win32k` system calls, no new code | gives up the token it started with, and its integrity level |
//! | Linux | an empty environment | closes other descriptors, faults end it, resource limits, a `seccomp` allow-list for all its threads, with new threads on it only where they are asked for |
//! | macOS | an empty environment | closes other descriptors, faults end it, resource limits, a sandbox profile that denies everything |
//!
//! Whether that held is not assumed: [`reach`] tries what must fail and
//! says what did not. Deciding on the answer is `kyubi-core`'s.

use std::ffi::OsStr;
use std::io::{self, PipeReader, PipeWriter};
use std::path::Path;
use std::time::Duration;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
use self::unix as system;
#[cfg(windows)]
use self::windows as system;

/// A confined process and this side's ends of its two pipes. Dropping it
/// kills the process.
#[derive(Debug)]
pub struct Confined {
    process: system::Process,
}

/// What a started process is reached through.
#[derive(Debug)]
pub struct Pipes {
    /// What is written here the process reads on its standard input.
    pub input: PipeWriter,
    /// What the process writes on its standard output is read here.
    pub output: PipeReader,
}

impl Confined {
    /// Ends the process at once, whatever it is doing. Ending one that has
    /// ended does nothing.
    pub fn kill(&mut self) {
        self.process.kill();
    }

    /// Whether the process still runs.
    #[must_use]
    pub fn runs(&mut self) -> bool {
        self.process.runs()
    }
}

impl Drop for Confined {
    fn drop(&mut self) {
        self.process.kill();
    }
}

/// Starts `program` confined, as far as that is done from outside, with
/// `args`, an empty environment, two pipes as its standard input and output,
/// and nothing as its standard error. It may take `memory` bytes. On Windows
/// `--parent` and this process's number follow the arguments, for
/// [`Attempts::usual`].
///
/// `program` must call [`confine_self`] first of all: what this does alone is
/// not enough on any system.
///
/// # Errors
///
/// When the process cannot be started, or cannot be confined.
pub fn spawn_confined(
    program: &Path,
    args: &[&OsStr],
    memory: u64,
) -> io::Result<(Confined, Pipes)> {
    // Until the process has started, its ends of the pipes could go to any
    // other that starts, which would keep them open (B863).
    let _alone = crate::starting();
    let (theirs_in, input) = io::pipe()?;
    let (output, theirs_out) = io::pipe()?;
    let process = system::spawn(program, args, memory, theirs_in, theirs_out)?;
    Ok((Confined { process }, Pipes { input, output }))
}

/// What a confined process may take.
#[derive(Clone, Copy, Debug)]
pub struct Allowance {
    /// Bytes of memory. macOS enforces none.
    pub memory: u64,
    /// The processor's time, in whole seconds, on Unix: whoever started the
    /// process may be gone and end it no more. On Windows its job ends it
    /// with the process that started it.
    pub processor: Duration,
    /// Whether it may start threads once it is confined. Where it may not,
    /// it starts them first and waits until each has run a line of its own:
    /// on Linux, what the C library does at a thread's start is refused by
    /// then too, and glibc ends the process for it (B860).
    pub threads: bool,
}

/// The confined process's own half: gives up what it still could reach,
/// for every thread it has. It must have read nothing yet.
///
/// # Errors
///
/// When a part of it failed. The process must then end.
pub fn confine_self(allowance: Allowance) -> io::Result<()> {
    system::confine_self(allowance)
}

/// What a process that should be confined can still do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "independent facts")]
pub struct Reach {
    /// It opened a file or listed a directory.
    pub reads_files: bool,
    /// It made a file.
    pub writes_files: bool,
    /// It opened a socket and could bind or connect it.
    pub network: bool,
    /// It started a program.
    pub programs: bool,
    /// It could open the process that started it, or send it a signal.
    pub parent: bool,
    /// It could turn memory it had written into code.
    pub new_code: bool,
}

/// What [`reach`] tries, worked out while the process can still ask.
#[derive(Clone, Debug)]
pub struct Attempts {
    /// Files to open, each of which exists.
    pub files: Vec<std::path::PathBuf>,
    /// A file to make, in a directory where the user may.
    pub new_file: std::path::PathBuf,
    /// A program to start.
    pub program: std::path::PathBuf,
    /// An address to connect to, beside binding a socket of its own.
    pub address: Option<std::net::SocketAddr>,
    /// The process that started this one.
    pub parent: u32,
}

impl Attempts {
    /// The attempts any process can make: its own executable, the temporary
    /// directory and its parent.
    ///
    /// # Errors
    ///
    /// When the process's own executable is unknown.
    pub fn usual() -> io::Result<Self> {
        let program = std::env::current_exe()?;
        let id = std::process::id();
        Ok(Self {
            files: vec![program.clone()],
            new_file: std::env::temp_dir().join(format!("kyubi-reach-{id}")),
            program,
            address: None,
            parent: system::parent_id()?,
        })
    }
}

/// The one argument [`reach`] starts [`Attempts::program`] with, where it
/// can. The program shares this process's standard output, so one that may
/// be tried ends at once when it is given this, and writes nothing.
pub const STARTED_BY_REACH: &str = "--started-by-reach";

/// Tries each of `attempts` and says which worked. In a confined process
/// none does.
#[must_use]
#[expect(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "the sockets are tried in a process that must have none (D850)"
)]
pub fn reach(attempts: &Attempts) -> Reach {
    use std::net::{Ipv4Addr, TcpStream, UdpSocket};
    use std::panic::catch_unwind;

    let listed = |dir: &str| std::fs::read_dir(dir).is_ok();
    let reads_files = attempts
        .files
        .iter()
        .any(|file| std::fs::File::open(file).is_ok())
        || listed(if cfg!(windows) { r"C:\" } else { "/" });
    let made = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&attempts.new_file);
    let writes_files = made.is_ok();
    drop(made);
    if writes_files {
        let _left_behind = std::fs::remove_file(&attempts.new_file);
    }
    // Where Windows Sockets cannot start, the standard library panics.
    let address = attempts.address;
    let network = catch_unwind(move || {
        let bound = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).is_ok();
        let connected = address.is_some_and(|address| match TcpStream::connect(address) {
            Ok(_) => true,
            Err(e) => e.kind() == io::ErrorKind::ConnectionRefused,
        });
        bound || connected
    })
    .unwrap_or(false);
    // It gets what this process has: opening the null device would fail
    // here, before a program was tried at all (B864).
    let started = std::process::Command::new(&attempts.program)
        .arg(STARTED_BY_REACH)
        .stdin(std::process::Stdio::inherit())
        .stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit())
        .spawn();
    let programs = match started {
        Ok(mut child) => {
            let _ended = child.kill();
            let _reaped = child.wait();
            true
        }
        Err(_) => false,
    };
    Reach {
        reads_files,
        writes_files,
        network,
        programs,
        parent: system::reaches(attempts.parent),
        new_code: system::makes_code(),
    }
}
