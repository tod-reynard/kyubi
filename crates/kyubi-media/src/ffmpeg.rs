// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The user's own ffmpeg, run with exactly the arguments the design gives
//! ([D51, D637](../../../docs/architecture.md#decision-records);
//! [privacy-and-security.md](../../../docs/privacy-and-security.md#video-audio-documents-and-archives),
//! egress inventory row 47).
//!
//! ffmpeg is a network client of its own: "all protocols are allowed by
//! default", and a crafted file can be probed as a playlist that fetches
//! URLs. So every run here sets each argument that limits it, and nothing
//! else reaches it:
//!
//! - **HEIC and AVIF** ([`Ffmpeg::still_to_png`]): the bytes go in on
//!   standard input under `-protocol_whitelist pipe`,
//!   `-format_whitelist mov` and `-enable_drefs 0`, with
//!   `-map_metadata -1`, and one PNG frame comes out on standard output.
//!   ffmpeg cannot read a tiled HEIC, as iPhones write them, from a pipe
//!   (Q126), so such a picture fails and is offered as a plain file: no
//!   picture is written to a file for ffmpeg to read (D637).
//! - **MP4 and `QuickTime` video** ([`Ffmpeg::remux`]): the bytes go in on
//!   standard input under `-protocol_whitelist pipe` and
//!   `-format_whitelist mov,mp4`, with `-map_metadata -1`,
//!   `-map_chapters -1`, `-c copy` and `-fflags +bitexact`. The MP4 and
//!   `QuickTime` muxers cannot write to a pipe unless the output is
//!   fragmented, so the output is written with
//!   `-movflags frag_keyframe+empty_moov`. ffmpeg 9.1 cannot read from a
//!   pipe a file whose `moov` box follows its media, as many cameras write
//!   them ([Q300](../../../docs/open-questions.md#for-the-user)).
//!
//! Every run clears ffmpeg's environment, so no proxy or other variable of
//! kyubi's process reaches it (D20; Windows keeps `SystemRoot`, which a
//! process needs to start), feeds its standard input, discards
//! its standard error unread (it can quote what the file holds), stops it
//! after [`TIMEOUT`], and stops reading after [`MAX_OUTPUT`] bytes. A run is
//! refused outright for a `tor` or `tor-external` account, whatever the
//! caller decided before, while Q107 is open.

use std::ffi::{OsStr, OsString};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use kyubi_core::egress::NetworkPolicy;

use crate::MediaError;

/// How long one run of ffmpeg may take before kyubi stops it.
pub const TIMEOUT: Duration = Duration::from_secs(60);

/// The most bytes kyubi reads from ffmpeg's output: the decoders' own
/// allocation limit ([`crate::decode`]). A run that writes more is stopped.
pub const MAX_OUTPUT: u64 = 512 * 1024 * 1024;

/// The container a video is written back in: the one it came in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Container {
    /// MP4, through ffmpeg's `mp4` muxer.
    Mp4,
    /// `QuickTime`, through ffmpeg's `mov` muxer.
    QuickTime,
}

/// An ffmpeg kyubi may run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ffmpeg {
    program: PathBuf,
}

impl Ffmpeg {
    /// The ffmpeg at `program`, given its full path.
    #[must_use]
    pub const fn new(program: PathBuf) -> Self {
        Self { program }
    }

    /// The program's path.
    #[must_use]
    pub fn program(&self) -> &Path {
        &self.program
    }

    /// Converts a HEIC or AVIF image to one PNG frame (D51, D637).
    ///
    /// # Errors
    ///
    /// [`MediaError::FfmpegRefused`] for a `tor` or `tor-external` account;
    /// [`MediaError::Ffmpeg`] when ffmpeg does not start, fails (as on a
    /// tiled HEIC), writes nothing, writes more than [`MAX_OUTPUT`] or runs
    /// longer than [`TIMEOUT`].
    pub fn still_to_png(&self, bytes: &[u8], policy: NetworkPolicy) -> Result<Vec<u8>, MediaError> {
        refuse_tor(policy)?;
        let args: Vec<OsString> = [
            "-nostdin",
            "-protocol_whitelist",
            "pipe",
            "-format_whitelist",
            "mov",
            "-enable_drefs",
            "0",
            "-i",
            "pipe:0",
            "-map_metadata",
            "-1",
            "-frames:v",
            "1",
            "-c:v",
            "png",
            "-f",
            "image2pipe",
            "pipe:1",
        ]
        .iter()
        .map(OsString::from)
        .collect();
        run(&self.program, &args, bytes.to_vec())
    }

    /// Copies a video's streams into a new file of its container without
    /// its metadata or chapters.
    ///
    /// # Errors
    ///
    /// [`MediaError::FfmpegRefused`] for a `tor` or `tor-external` account;
    /// [`MediaError::Ffmpeg`] when ffmpeg does not start, fails, writes
    /// nothing, writes more than [`MAX_OUTPUT`] or runs longer than
    /// [`TIMEOUT`].
    pub fn remux(
        &self,
        container: Container,
        bytes: &[u8],
        policy: NetworkPolicy,
    ) -> Result<Vec<u8>, MediaError> {
        refuse_tor(policy)?;
        let muxer = match container {
            Container::Mp4 => "mp4",
            Container::QuickTime => "mov",
        };
        let args: Vec<OsString> = [
            "-nostdin",
            "-protocol_whitelist",
            "pipe",
            "-format_whitelist",
            "mov,mp4",
            "-i",
            "pipe:0",
            "-map_metadata",
            "-1",
            "-map_chapters",
            "-1",
            "-c",
            "copy",
            "-fflags",
            "+bitexact",
            "-f",
            muxer,
            "-movflags",
            "frag_keyframe+empty_moov",
            "pipe:1",
        ]
        .iter()
        .map(OsString::from)
        .collect();
        run(&self.program, &args, bytes.to_vec())
    }
}

/// `privacy.attachments.ffmpeg_path` as it was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FfmpegPath {
    /// Unset: kyubi looks for `ffmpeg` on `PATH` and offers what it finds
    /// for the user to approve once (D51).
    Unset,
    /// `none`: never ask, never run one.
    Never,
    /// The program the user configured or approved.
    Program(PathBuf),
}

impl FfmpegPath {
    /// The setting's value: the empty text, its default, is
    /// [`FfmpegPath::Unset`], the word `none` is [`FfmpegPath::Never`], and
    /// any other text is a program's path.
    #[must_use]
    pub fn from_setting(value: &str) -> Self {
        match value {
            "" => Self::Unset,
            "none" => Self::Never,
            path => Self::Program(PathBuf::from(path)),
        }
    }

    /// The value written to the setting when the user approves `program`
    /// or declines with [`FfmpegPath::Never`]; `None` for
    /// [`FfmpegPath::Unset`], which an answer never writes.
    #[must_use]
    pub fn to_setting(&self) -> Option<OsString> {
        match self {
            Self::Unset => None,
            Self::Never => Some(OsString::from("none")),
            Self::Program(path) => Some(path.as_os_str().to_owned()),
        }
    }
}

/// The full path of the first `ffmpeg` program in the directories of
/// `path_var`, a `PATH` value, for the user to approve before it runs.
/// Directories given as relative paths are passed over, so a program in
/// whatever directory kyubi was started from is never offered.
#[must_use]
pub fn find_on_path(path_var: &OsStr) -> Option<PathBuf> {
    let name = format!("ffmpeg{}", std::env::consts::EXE_SUFFIX);
    std::env::split_paths(path_var)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(&name))
        .find(|candidate| candidate.is_file())
}

/// ffmpeg never runs for a Tor account while Q107 is open. The core's
/// `attachment_action` already gives such an account no ffmpeg action
/// (AT-9); this holds even for a caller that did not ask it.
const fn refuse_tor(policy: NetworkPolicy) -> Result<(), MediaError> {
    match policy {
        NetworkPolicy::Tor | NetworkPolicy::TorExternal => Err(MediaError::FfmpegRefused),
        _ => Ok(()),
    }
}

/// Runs `program` with `args` and nothing else of kyubi's environment,
/// feeding `input` on standard input, and returns what it wrote
/// to standard output if it exited successfully.
fn run(program: &Path, args: &[OsString], input: Vec<u8>) -> Result<Vec<u8>, MediaError> {
    let mut command = Command::new(program);
    command
        .args(args)
        // D20: ffmpeg honours proxy variables; it inherits none.
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(root) = std::env::var_os("SystemRoot") {
        command.env(OsStr::new("SystemRoot"), root);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        /// `CREATE_NO_WINDOW`: no console window for ffmpeg.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let started = {
        let _alone = kyubi_platform::starting();
        command.spawn()
    };
    let mut child = started.map_err(|_spawn| MediaError::Ffmpeg)?;

    let writer = child.stdin.take().map(|mut stdin| {
        std::thread::spawn(move || {
            // A write fails when ffmpeg stops reading; its exit says why.
            let _written = stdin.write_all(&input);
        })
    });
    let Some(stdout) = child.stdout.take() else {
        let _killed = child.kill();
        let _waited = child.wait();
        return Err(MediaError::Ffmpeg);
    };
    let (sent, read) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let result = stdout.take(MAX_OUTPUT + 1).read_to_end(&mut out);
        let _sent = sent.send(result.map(|_len| out));
    });

    let out = match read.recv_timeout(TIMEOUT) {
        Ok(Ok(out)) if u64::try_from(out.len()).is_ok_and(|len| len <= MAX_OUTPUT) => Some(out),
        _ => {
            let _killed = child.kill();
            None
        }
    };
    let status = child.wait();
    let _reader = reader.join();
    if let Some(writer) = writer {
        let _writer = writer.join();
    }
    match (out, status) {
        (Some(out), Ok(status)) if status.success() && !out.is_empty() => Ok(out),
        _ => Err(MediaError::Ffmpeg),
    }
}
