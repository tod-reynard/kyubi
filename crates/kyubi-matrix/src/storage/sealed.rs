// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sealed files: one document under XChaCha20-Poly1305 with a fresh random
//! 24-byte nonce on every write (D32;
//! [privacy-and-security.md](../../../docs/privacy-and-security.md#kyubis-state-files)).
//!
//! The layout is `KYS1`, the nonce, then the ciphertext with its tag. The
//! associated data is the file's [`Purpose`], so a sealed file moved into
//! another file's place does not open. Files are replaced by writing a
//! temporary file beside them and renaming it.

use std::borrow::Cow;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use chacha20poly1305::aead::{Aead as _, Generate as _, KeyInit as _, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use zeroize::Zeroizing;

/// The four bytes every sealed file starts with: the format's version.
const MAGIC: &[u8; 4] = b"KYS1";
/// The nonce length of XChaCha20-Poly1305.
const NONCE_LEN: usize = 24;

/// What a sealed file holds; its label is the associated data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// `<data>/accounts.enc`, under the state key.
    Registry,
    /// `<data>/exits.enc`, under the state key (D1391).
    Exits,
    /// `<data>/session/windows.enc`, under the state key.
    WindowLayouts,
    /// `<data>/accounts/<acct-id>/session.enc`, under the account's store
    /// key.
    Session,
    /// The thread memory, a custom value in the account's SDK state store,
    /// under the account's store key: the store keeps custom values as given
    /// (matrix-sdk-sqlite 0.20.0 `set_custom_value`).
    ThreadMemory,
    /// The account's drafts, another such custom value (D412).
    Drafts,
    /// How often the account sent each reaction, another such custom value
    /// (D516).
    ReactionUses,
    /// The timed mutes of the account and its rooms (D340), a custom value
    /// in the account's SDK state store, under the account's store key.
    Mutes,
    /// The rooms whose state is encrypted, and which events were read there
    /// (D1090).
    EncryptedState,
    /// The verifications that are owed (D873), another such custom value.
    OwedVerifications,
    /// What Kyubi itself knows of the account's keys (D1414), a custom value
    /// in the account's key store.
    TrustRecord,
    /// The rooms the account was put out of (D438), another such custom
    /// value.
    PutOut,
    /// The offers of older messages an account remembers (D1101), in its
    /// SDK state store.
    HistoryOffers,
    /// What an account noted of the history it shared ahead (D1105), and the
    /// sessions of each upload, other such custom values.
    HistoryAhead,
    /// Which rooms this device joined itself and whose invitations to spaces
    /// it accepted (D1107), another such custom value.
    OwnJoins,
    /// When a room's messages came in (D709), such a custom value for each
    /// room: the room's name, hashed under the account's store key, is in
    /// the label, so that one room's does not open in another's place.
    Arrivals([u8; 32]),
    /// What the homeserver last said of a space's rooms (D1440), such a custom
    /// value for each space, labelled in the same way.
    SpaceList([u8; 32]),
    /// The bans from rooms the account's client had never heard of (D439),
    /// another such custom value.
    OtherBans,
    /// The account's messages that somebody else deleted (D1081), another
    /// such custom value.
    OwnDeleted,
    /// The rooms whose member list was fetched whole (D1271), another such
    /// custom value.
    MemberLists,
    /// `<data>/accounts/<acct-id>/rooms.enc`, under the account's store key.
    RoomSettings,
    /// `<data>/accounts/<acct-id>/settings.enc` of this account, under the
    /// state key, which all accounts share: the `acct-id` is in the label, so
    /// that one account's file does not open in another's place.
    AccountSettings(super::secrets::AcctId),
}

impl Purpose {
    fn label(self) -> Cow<'static, [u8]> {
        let label: &[u8] = match self {
            Self::Registry => b"kyubi accounts.enc v1",
            Self::Exits => b"kyubi exits.enc v1",
            Self::WindowLayouts => b"kyubi session/windows.enc v1",
            Self::Session => b"kyubi session.enc v1",
            Self::ThreadMemory => b"kyubi thread memory v1",
            Self::Drafts => b"kyubi drafts v1",
            Self::ReactionUses => b"kyubi reaction uses v1",
            Self::Mutes => b"kyubi mutes v1",
            Self::EncryptedState => b"kyubi encrypted state v1",
            Self::OwedVerifications => b"kyubi owed verifications v1",
            Self::TrustRecord => b"kyubi trust record v1",
            Self::PutOut => b"kyubi put out v1",
            Self::HistoryOffers => b"kyubi history offers v1",
            Self::HistoryAhead => b"kyubi history ahead v1",
            Self::OwnJoins => b"kyubi own joins v1",
            Self::OtherBans => b"kyubi other bans v1",
            Self::OwnDeleted => b"kyubi own deleted v1",
            Self::MemberLists => b"kyubi member lists v1",
            Self::RoomSettings => b"kyubi rooms.enc v1",
            Self::Arrivals(room) => {
                let mut label = b"kyubi arrivals v1 ".to_vec();
                label.extend(room);
                return label.into();
            }
            Self::SpaceList(space) => {
                let mut label = b"kyubi space list v1 ".to_vec();
                label.extend(space);
                return label.into();
            }
            Self::AccountSettings(acct) => {
                return format!("kyubi settings.enc v1 {acct}").into_bytes().into();
            }
        };
        label.into()
    }
}

/// Sealing or opening failed.
#[derive(Debug, thiserror::Error)]
pub enum SealError {
    /// The file does not open under this key: another key, another
    /// purpose, a truncated file or tampering.
    #[error("the sealed file does not open under this key")]
    Unreadable,
    /// The OS random number generator failed.
    #[error("no randomness for the nonce")]
    Random,
    /// The file could not be read or written.
    #[error("the sealed file could not be {0}")]
    Io(&'static str, #[source] std::io::Error),
}

/// Seals `plaintext` under `key` for `purpose`, with a fresh nonce.
///
/// # Errors
///
/// [`SealError::Random`] when the OS gives no randomness.
pub fn seal(key: &[u8; 32], purpose: Purpose, plaintext: &[u8]) -> Result<Vec<u8>, SealError> {
    let cipher = XChaCha20Poly1305::new(key.into());
    let nonce = XNonce::try_generate().map_err(|_rng| SealError::Random)?;
    let ciphertext = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: plaintext,
                aad: &purpose.label(),
            },
        )
        .map_err(|_aead| SealError::Unreadable)?;
    let mut out = Vec::with_capacity(MAGIC.len() + NONCE_LEN + ciphertext.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(nonce.as_slice());
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Opens a file [`seal`] made.
///
/// # Errors
///
/// [`SealError::Unreadable`] when it does not open under `key` for
/// `purpose`.
pub fn open(
    key: &[u8; 32],
    purpose: Purpose,
    sealed: &[u8],
) -> Result<Zeroizing<Vec<u8>>, SealError> {
    let rest = sealed.strip_prefix(MAGIC).ok_or(SealError::Unreadable)?;
    let (nonce, ciphertext) = rest
        .split_at_checked(NONCE_LEN)
        .ok_or(SealError::Unreadable)?;
    let nonce = XNonce::try_from(nonce).map_err(|_len| SealError::Unreadable)?;
    let cipher = XChaCha20Poly1305::new(key.into());
    cipher
        .decrypt(
            &nonce,
            Payload {
                msg: ciphertext,
                aad: &purpose.label(),
            },
        )
        .map(Zeroizing::new)
        .map_err(|_aead| SealError::Unreadable)
}

/// Seals `plaintext` and replaces the file at `path` with it atomically.
///
/// # Errors
///
/// When sealing or writing fails.
pub fn write_sealed(
    path: &Path,
    key: &[u8; 32],
    purpose: Purpose,
    plaintext: &[u8],
) -> Result<(), SealError> {
    let sealed = seal(key, purpose, plaintext)?;
    write_atomically(path, &sealed).map_err(|e| SealError::Io("written", e))
}

/// Reads and opens the sealed file at `path`; `None` when it does not
/// exist.
///
/// # Errors
///
/// [`SealError::Unreadable`] when it exists but does not open; an I/O
/// error when it cannot be read.
pub fn read_sealed(
    path: &Path,
    key: &[u8; 32],
    purpose: Purpose,
) -> Result<Option<Zeroizing<Vec<u8>>>, SealError> {
    match std::fs::read(path) {
        Ok(bytes) => open(key, purpose, &bytes).map(Some),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(SealError::Io("read", e)),
    }
}

/// Writes `bytes` to a temporary file beside `path`, flushes it to disk and
/// renames it over `path`, so a reader sees the old file or the new one,
/// never a partial one. The parent directory is created if needed. The new
/// name is flushed too, as far as the drive does that; whoever deletes what
/// the file stands for asks for it by itself (`flush_name`).
///
/// # Errors
///
/// When a step fails; the temporary file is then removed.
pub fn write_atomically(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| std::io::Error::other("the path has no parent directory"))?;
    std::fs::create_dir_all(dir)?;
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::other("the path has no file name"))?;
    let mut temp_name = name.to_owned();
    temp_name.push(format!(".tmp-{}", uuid::Uuid::new_v4().simple()));
    let temp = dir.join(temp_name);
    let result = (|| {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        // The owner's alone: a file sealed under a passphrase can be guessed
        // at by whoever can read it.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp, path)?;
        // Not a failure: the file is in its place, for every reader.
        let _tried = flush_name(path);
        Ok(())
    })();
    if result.is_err() {
        let _removed = std::fs::remove_file(&temp);
    }
    result
}

/// Has the disk hold that `file` is there under its name, before anything is
/// deleted that it stands for: after a power cut a file that was only renamed
/// may be gone. A drive that knows no such order has nothing more to give and
/// is no failure.
///
/// # Errors
///
/// When the disk says that it failed.
pub(super) fn flush_name(file: &Path) -> std::io::Result<()> {
    use std::io::ErrorKind;
    match kyubi_sqlite::flush_directory(file) {
        Err(e) if matches!(e.kind(), ErrorKind::Unsupported | ErrorKind::InvalidInput) => Ok(()),
        flushed => flushed,
    }
}

/// The prefix of the names of `file`'s set-aside copies, before their
/// numbers.
fn rejected_prefix(file: &Path) -> Option<String> {
    let name = file.file_name()?.to_str()?;
    Some(format!("{name}.rejected-"))
}

/// The numbers of `file`'s set-aside copies.
pub(super) fn rejected_numbers(file: &Path) -> std::io::Result<Vec<u32>> {
    let (Some(dir), Some(prefix)) = (file.parent(), rejected_prefix(file)) else {
        return Ok(Vec::new());
    };
    let mut numbers = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let name = entry?.file_name();
        if let Some(n) = name
            .to_str()
            .and_then(|n| n.strip_prefix(&prefix))
            .and_then(|n| n.parse::<u32>().ok())
        {
            numbers.push(n);
        }
    }
    Ok(numbers)
}

/// The path of `file`'s set-aside copy `n`.
pub(super) fn rejected_copy(file: &Path, n: u32) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(format!(".rejected-{n}"));
    PathBuf::from(name)
}

/// Renames `file` to `<name>.rejected-<n>` beside it, as
/// [`aside_plan`](super::windows::aside_plan) numbers it, and deletes the
/// oldest copies beyond `kept`. Answers the copy's path, or `None` when there
/// was no file to set aside. The copy stays sealed.
///
/// # Errors
///
/// When the directory cannot be listed, no number is left, or the rename
/// fails; a copy that cannot be deleted is left.
pub(super) fn set_aside(file: &Path, kept: u32) -> std::io::Result<Option<PathBuf>> {
    if !file.exists() {
        return Ok(None);
    }
    let plan = super::windows::aside_plan(&rejected_numbers(file)?, kept)
        .ok_or_else(|| std::io::Error::other("no number is left for a set-aside copy"))?;
    let aside = rejected_copy(file, plan.next);
    std::fs::rename(file, &aside)?;
    for old in plan.delete {
        let _removed = std::fs::remove_file(rejected_copy(file, old));
    }
    Ok(Some(aside))
}

#[cfg(test)]
mod tests {
    use super::{Purpose, SealError, open, seal};

    const KEY: [u8; 32] = [7; 32];

    #[test]
    fn a_sealed_document_opens_under_its_key_and_purpose() {
        let sealed = seal(&KEY, Purpose::Registry, b"{\"accounts\":[]}").unwrap();
        assert!(sealed.starts_with(b"KYS1"));
        let opened = open(&KEY, Purpose::Registry, &sealed).unwrap();
        assert_eq!(opened.as_slice(), b"{\"accounts\":[]}");
    }

    #[test]
    fn every_seal_uses_a_fresh_nonce() {
        let a = seal(&KEY, Purpose::Registry, b"same").unwrap();
        let b = seal(&KEY, Purpose::Registry, b"same").unwrap();
        assert_ne!(a.get(4..28), b.get(4..28));
        assert_ne!(a, b);
    }

    #[test]
    fn another_key_another_purpose_or_a_flipped_bit_does_not_open() {
        let sealed = seal(&KEY, Purpose::Registry, b"secret").unwrap();
        assert!(matches!(
            open(&[8; 32], Purpose::Registry, &sealed),
            Err(SealError::Unreadable)
        ));
        assert!(matches!(
            open(&KEY, Purpose::WindowLayouts, &sealed),
            Err(SealError::Unreadable)
        ));
        let mut tampered = sealed.clone();
        if let Some(last) = tampered.last_mut() {
            *last ^= 1;
        }
        assert!(matches!(
            open(&KEY, Purpose::Registry, &tampered),
            Err(SealError::Unreadable)
        ));
        assert!(matches!(
            open(&KEY, Purpose::Registry, sealed.get(..20).unwrap()),
            Err(SealError::Unreadable)
        ));
    }

    #[test]
    fn the_plaintext_does_not_appear_in_the_sealed_bytes() {
        let sealed = seal(&KEY, Purpose::Registry, b"homeserver.example.org").unwrap();
        assert!(!sealed.windows(b"example".len()).any(|w| w == b"example"));
    }
}
