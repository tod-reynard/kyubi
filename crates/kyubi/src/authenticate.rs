// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How a command such as `kyubi logs` or `kyubi config edit` gets at the installation's keys (D74,
//! D635): as the app does, from the keyring without a question, or with the
//! passphrase. The passphrase is typed on the terminal, which does not show
//! it, or read from an open file; never from an argument, which every
//! program of the user can read.

use std::ffi::OsString;
use std::io::{self, Read as _};
use std::path::PathBuf;
use std::sync::Arc;

use kyubi_core::dirs::RootSource;
use kyubi_core::storage::PassphraseStart;
use kyubi_matrix::storage::{KeyFileError, KeyFiles, PassphraseStore, SecretStore, Unlocking};
use zeroize::Zeroizing;

use crate::{Dirs, For, Secrets, build_kind, choose_secrets, folders, key_storage, load_settings};

/// Where a command takes the passphrase from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct KeySource {
    /// `--passphrase-fd <n>`: the open file that holds it, instead of the
    /// terminal.
    passphrase_fd: Option<u32>,
    /// `--key-file <path>`, once for each.
    key_files: Vec<PathBuf>,
}

impl KeySource {
    /// Takes `arg` and its value if it is one of these options.
    pub(crate) fn take(
        &mut self,
        arg: &str,
        rest: &mut impl Iterator<Item = OsString>,
    ) -> Result<bool, String> {
        match arg {
            "--passphrase-fd" => {
                let number = rest
                    .next()
                    .and_then(|n| n.to_str()?.parse().ok())
                    .ok_or("--passphrase-fd needs the number of an open file")?;
                self.passphrase_fd = Some(number);
            }
            "--key-file" => {
                let path = rest.next().ok_or("--key-file needs a file")?;
                self.key_files.push(PathBuf::from(path));
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Whether the passphrase is read from standard input, to its end.
    pub(crate) fn takes_standard_input(&self) -> bool {
        self.passphrase_fd == Some(0)
    }
}

/// The longest passphrase read from an open file.
const LONGEST: u64 = 64 * 1024;

/// How often a passphrase is asked for on the terminal.
const TRIES: usize = 3;

/// Opens the store with the keys of the installation at `dirs`.
///
/// # Errors
///
/// Why not, for the terminal.
pub(crate) fn open(
    source: RootSource,
    dirs: &Dirs,
    harness: Option<&[String]>,
    from: &KeySource,
) -> Result<Arc<dyn SecretStore>, String> {
    if !dirs.data.try_exists().unwrap_or(true) {
        return Err("Kyubi has stored nothing here yet; start it first".to_owned());
    }
    if harness.is_none() {
        let _findings = folders::check(dirs)?;
    }
    let wanted = key_storage(&load_settings(&dirs.config)?)?;
    let (secrets, _nothing) =
        choose_secrets(build_kind(), source, dirs, harness, wanted, For::Reading)?;
    let ask = match secrets {
        Secrets::Open(store, _) => return Ok(store),
        Secrets::Passphrase(ask) => ask,
    };
    match ask {
        PassphraseStart::AskExisting => {}
        PassphraseStart::AskNew => {
            return Err("there are no keys here yet; start Kyubi first".to_owned());
        }
        PassphraseStart::Refuse => {
            return Err("the keyring with the keys did not open".to_owned());
        }
    }
    let key_files = KeyFiles::read(&from.key_files).map_err(|e| e.to_string())?;
    let with = |passphrase: &str| {
        let with = Unlocking {
            passphrase,
            key_files: &key_files,
        };
        PassphraseStore::open(&dirs.data, with)
    };
    if let Some(fd) = from.passphrase_fd {
        let passphrase = read_fd(fd).map_err(|e| format!("no passphrase was read: {e}"))?;
        return with(&passphrase)
            .map(|store| Arc::new(store) as _)
            .map_err(|e| e.to_string());
    }
    let mut tries = 1;
    loop {
        let typed = rpassword::prompt_password("Passphrase: ")
            .map(Zeroizing::new)
            .map_err(|e| {
                format!("no passphrase was read: {e}; without a terminal, use --passphrase-fd")
            })?;
        match with(&typed) {
            Ok(store) => return Ok(Arc::new(store)),
            Err(KeyFileError::Closed) if tries < TRIES => tries += 1,
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// Reads the passphrase from the open file `fd`, without the line end that
/// `echo` and most password managers add.
fn read_fd(fd: u32) -> io::Result<Zeroizing<String>> {
    // The whole room at once: a string that grew would leave copies behind.
    let mut text = Zeroizing::new(String::with_capacity(4096));
    if fd == 0 {
        let _read = io::stdin().take(LONGEST).read_to_string(&mut text)?;
    } else if cfg!(unix) {
        let file = std::fs::File::open(format!("/dev/fd/{fd}"))?;
        let _read = file.take(LONGEST).read_to_string(&mut text)?;
    } else {
        return Err(io::Error::other(
            "only standard input, --passphrase-fd 0, can be read on this system",
        ));
    }
    let end = text.trim_end_matches(['\r', '\n']).len();
    text.truncate(end);
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn taken(words: &[&str]) -> Result<KeySource, String> {
        let mut from = KeySource::default();
        let mut it = words.iter().map(OsString::from);
        while let Some(word) = it.next() {
            assert!(
                from.take(word.to_str().expect("text"), &mut it)?,
                "{word:?}"
            );
        }
        Ok(from)
    }

    #[test]
    fn the_options() {
        let from = taken(&["--key-file", "a", "--passphrase-fd", "3", "--key-file", "b"]);
        let from = from.expect("they parse");
        assert_eq!(from.passphrase_fd, Some(3));
        assert_eq!(from.key_files, [PathBuf::from("a"), PathBuf::from("b")]);
        let _refused = taken(&["--passphrase-fd", "secret"]).expect_err("no number");
        let _refused = taken(&["--key-file"]).expect_err("no file");
        let none = KeySource::default().take("--passphrase", &mut std::iter::empty());
        assert_eq!(none, Ok(false), "a passphrase is no argument");
    }

    /// The line end goes, spaces stay.
    #[cfg(unix)]
    #[test]
    fn a_passphrase_from_an_open_file() {
        use std::os::fd::AsRawFd as _;
        let path = std::env::temp_dir().join(format!("kyubi-fd-{}", std::process::id()));
        std::fs::write(&path, " seven paper cranes \r\n").expect("written");
        let file = std::fs::File::open(&path).expect("opened");
        let fd = u32::try_from(file.as_raw_fd()).expect("a number");
        let read = read_fd(fd).expect("read");
        std::fs::remove_file(path).expect("removed");
        assert_eq!(read.as_str(), " seven paper cranes ");
    }
}
