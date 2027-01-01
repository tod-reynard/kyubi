// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An encrypted log file (`KYL1`; D74, D635;
//! [the plan](../../../docs/plans/on-device-data-security.md#61-on-disk-log-format-kyl1-framed-aead-stream)).
//!
//! The header, all numbers little-endian:
//!
//! | Offset | Size | Field |
//! |---|---|---|
//! | 0 | 4 | `KYL1` |
//! | 4 | 1 | version, 1 |
//! | 5 | 1 | mode, 1: a key derived from the state key |
//! | 6 | 2 | zero |
//! | 8 | 32 | random, new for each file |
//!
//! Then frames, each with a head of 37 bytes: its kind (1 for records, 2 for
//! the last), the length of what follows the head, its number from 0 on, and
//! a random nonce. What follows is sealed with XChaCha20-Poly1305; the
//! header and the frame's kind, number and length are its associated data, so
//! no frame can be moved within a file or into another. What may be read is
//! the core's (`log_file`, LE-1 to LE-5, LE-10).

use std::fmt;
use std::fs::File;
use std::io::{self, Read as _, Write as _};
use std::path::Path;

use chacha20poly1305::aead::{Aead as _, Generate as _, KeyInit as _, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use kyubi_core::log_file::{
    FRAME_DATA, FRAME_HEAD_BYTES, FRAME_LAST, FrameHead, FrameRefusal, FrameStep, LOG_HEADER_BYTES,
    LogEnd, LogFileKind, LogReader, log_file_kind,
};
use kyubi_platform::secret_mem::SecretKey;
use zeroize::Zeroizing;

use super::StateKey;

/// What an encrypted log file starts with: the format, its version and mode,
/// and two bytes that are zero.
const MAGIC: &[u8; 8] = b"KYL1\x01\x01\0\0";
const RANDOM_LEN: usize = 32;
const HEADER_LEN: usize = MAGIC.len() + RANDOM_LEN;
const NONCE_LEN: usize = 24;
const HEAD_LEN: usize = 1 + 4 + 8 + NONCE_LEN;
const _: () = assert!(HEAD_LEN as u64 == FRAME_HEAD_BYTES, "the core's head");
const _: () = assert!(HEADER_LEN == LOG_HEADER_BYTES, "the core's header");

/// The most text one frame takes, well below the longest frame.
const TEXT_IN_A_FRAME: usize = 256 * 1024;

/// The key of every log file of an installation, from which each file's own
/// comes.
#[derive(Clone)]
pub struct LogKey(SecretKey);

impl fmt::Debug for LogKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LogKey(..)")
    }
}

impl LogKey {
    /// The key that goes with an installation's state key.
    #[must_use]
    pub fn of(state: &StateKey) -> Self {
        let key = Zeroizing::new(blake3::derive_key("kyubi log root v1", state.as_bytes()));
        Self(SecretKey::copied(&key))
    }

    fn cipher(&self, header: &[u8; HEADER_LEN]) -> XChaCha20Poly1305 {
        let key = Zeroizing::new(*blake3::keyed_hash(&self.0, header).as_bytes());
        XChaCha20Poly1305::new((&*key).into())
    }
}

/// What a frame's seal covers beside its text.
fn associated(header: &[u8; HEADER_LEN], head: FrameHead) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_LEN + 1 + 8 + 4);
    out.extend_from_slice(header);
    out.push(head.kind);
    out.extend_from_slice(&head.seq.to_le_bytes());
    out.extend_from_slice(&head.len.to_le_bytes());
    out
}

/// A log file being written.
pub struct LogWriter {
    file: File,
    header: [u8; HEADER_LEN],
    cipher: XChaCha20Poly1305,
    next: u64,
    written: u64,
}

impl fmt::Debug for LogWriter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LogWriter")
            .field("next", &self.next)
            .field("written", &self.written)
            .finish_non_exhaustive()
    }
}

impl LogWriter {
    /// Begins a new file at `path`, readable by its owner alone on Unix.
    ///
    /// # Errors
    ///
    /// When there is a file already, no randomness, or the disk fails.
    pub fn begin(path: &Path, key: &LogKey) -> io::Result<Self> {
        let mut header = [0u8; HEADER_LEN];
        let (magic, random) = header.split_at_mut(MAGIC.len());
        magic.copy_from_slice(MAGIC);
        getrandom::fill(random).map_err(|_rng| io::Error::other("no randomness"))?;
        let mut options = File::options();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(path)?;
        file.write_all(&header)?;
        Ok(Self {
            file,
            cipher: key.cipher(&header),
            header,
            next: 0,
            written: HEADER_LEN as u64,
        })
    }

    /// How long the file is.
    #[must_use]
    pub fn written(&self) -> u64 {
        self.written
    }

    /// Adds `lines`, each without its line end, in as many frames as they
    /// need. A line is never cut.
    ///
    /// # Errors
    ///
    /// When the disk fails. The file ends in the middle of a frame then, and
    /// must not be written on.
    pub fn add(&mut self, lines: &[String]) -> io::Result<()> {
        let mut text = Zeroizing::new(String::new());
        for line in lines {
            if !text.is_empty() && text.len() + line.len() >= TEXT_IN_A_FRAME {
                self.frame(FRAME_DATA, text.as_bytes())?;
                text.clear();
            }
            text.push_str(line);
            text.push('\n');
        }
        if text.is_empty() {
            return Ok(());
        }
        self.frame(FRAME_DATA, text.as_bytes())
    }

    /// Writes the last frame and has the disk keep the file.
    ///
    /// # Errors
    ///
    /// When the disk fails.
    pub fn close(mut self) -> io::Result<()> {
        self.frame(FRAME_LAST, &[])?;
        self.file.sync_all()
    }

    fn frame(&mut self, kind: u8, text: &[u8]) -> io::Result<()> {
        let nonce = XNonce::try_generate().map_err(|_rng| io::Error::other("no randomness"))?;
        let head = FrameHead {
            kind,
            len: u32::try_from(text.len() + 16).map_err(io::Error::other)?,
            seq: self.next,
        };
        let sealed = self
            .cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: text,
                    aad: &associated(&self.header, head),
                },
            )
            .map_err(|_aead| io::Error::other("the records were not sealed"))?;
        // In one write, so that a crash of kyubi's leaves whole frames.
        let mut out = Vec::with_capacity(HEAD_LEN + sealed.len());
        out.push(head.kind);
        out.extend_from_slice(&head.len.to_le_bytes());
        out.extend_from_slice(&head.seq.to_le_bytes());
        out.extend_from_slice(nonce.as_slice());
        out.extend_from_slice(&sealed);
        self.file.write_all(&out)?;
        self.next += 1;
        self.written += out.len() as u64;
        Ok(())
    }
}

/// A log file could not be read.
#[derive(Debug, thiserror::Error)]
pub enum LogReadError {
    /// The file could not be read.
    #[error("the log file could not be read")]
    Io(#[from] io::Error),
    /// It is an encrypted log file of a version or mode this kyubi does not
    /// know, or cut short inside its header.
    #[error("the log file is of another version of Kyubi, or damaged")]
    Header,
    /// A frame does not open: another installation's file, or a changed one.
    #[error("the log file is not of this installation, or was changed")]
    Closed,
    /// A frame is not what comes next (LE-2 to LE-4).
    #[error("the log file was changed: {}", what(*.0))]
    Refused(FrameRefusal),
    /// A frame's records are no text.
    #[error("the log file is damaged")]
    Text,
}

fn what(refusal: FrameRefusal) -> &'static str {
    match refusal {
        FrameRefusal::AfterTheLast => "it goes on after its end",
        FrameRefusal::Kind => "a part of it is of no known kind",
        FrameRefusal::Number => "a part of it is missing or out of order",
        FrameRefusal::Length => "a part of it has an impossible length",
    }
}

/// What the file at `path` is, by the core's answer for its first bytes
/// (LE-10).
///
/// # Errors
///
/// When the file cannot be read.
pub fn kind(path: &Path) -> io::Result<LogFileKind> {
    let mut start = Vec::new();
    File::open(path)?
        .take(LOG_HEADER_BYTES as u64)
        .read_to_end(&mut start)?;
    Ok(log_file_kind(&start))
}

/// Reads the log file at `path` with `key`: gives each frame's lines to
/// `take`, once its seal opened, and answers how the file ends.
///
/// # Errors
///
/// Any [`LogReadError`]; what came before it was given to `take`.
pub fn read(path: &Path, key: &LogKey, mut take: impl FnMut(&str)) -> Result<LogEnd, LogReadError> {
    let mut file = File::open(path)?;
    // The length now: a kyubi that runs may be writing on.
    let mut left = file.metadata()?.len();
    let mut start = Vec::with_capacity(HEADER_LEN);
    (&mut file)
        .take(HEADER_LEN as u64)
        .read_to_end(&mut start)?;
    if log_file_kind(&start) != LogFileKind::Known {
        return Err(LogReadError::Header);
    }
    let header: [u8; HEADER_LEN] = start.try_into().map_err(|_short| LogReadError::Header)?;
    left -= HEADER_LEN as u64;
    let cipher = key.cipher(&header);
    let mut file = io::BufReader::new(file);
    let mut reader = LogReader::start();
    loop {
        let mut head = None;
        let mut nonce = [0u8; NONCE_LEN];
        if left >= FRAME_HEAD_BYTES {
            let mut raw = [0u8; HEAD_LEN];
            file.read_exact(&mut raw)?;
            head = split_head(&raw, &mut nonce);
        }
        let ticket = match reader.frame(left, head) {
            FrameStep::Take(ticket) => ticket,
            FrameStep::End(end) => return Ok(end),
            FrameStep::Refuse(why) => return Err(LogReadError::Refused(why)),
        };
        let Some(head) = head else {
            return Err(LogReadError::Header);
        };
        let mut sealed = vec![0u8; ticket.bytes() as usize];
        file.read_exact(&mut sealed)?;
        left -= FRAME_HEAD_BYTES + u64::from(ticket.bytes());
        let text = cipher
            .decrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: &sealed,
                    aad: &associated(&header, head),
                },
            )
            .map(Zeroizing::new)
            .map_err(|_aead| LogReadError::Closed)?;
        reader = ticket.opened();
        let lines = std::str::from_utf8(&text).map_err(|_utf8| LogReadError::Text)?;
        // The last frame has none.
        if !lines.is_empty() {
            take(lines);
        }
    }
}

/// The parts of a frame's head, its nonce put into `nonce`.
fn split_head(raw: &[u8; HEAD_LEN], nonce: &mut [u8; NONCE_LEN]) -> Option<FrameHead> {
    let (&[kind], rest) = raw.split_first_chunk::<1>()?;
    let (len, rest) = rest.split_first_chunk::<4>()?;
    let (seq, rest) = rest.split_first_chunk::<8>()?;
    nonce.copy_from_slice(rest.first_chunk::<NONCE_LEN>()?);
    Some(FrameHead {
        kind,
        len: u32::from_le_bytes(*len),
        seq: u64::from_le_bytes(*seq),
    })
}

#[cfg(test)]
mod tests;
