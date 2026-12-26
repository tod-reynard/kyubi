// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The page encryption of an account's databases, asked for before matrix-sdk
//! opens them (D630; `kyubi_sqlite`).

use std::ffi::OsStr;
use std::path::Path;
use std::sync::Arc;

use kyubi_sqlite::{Databases, Moved, OpenError, Outcome, PageKey};

use super::{AccountDirs, BuildError};
use crate::log_events;
use crate::storage::StoreKey;

/// What the stores of a client need for as long as they open databases: once
/// the last clone is dropped, nothing in this process can open them.
#[derive(Clone)]
pub(super) struct Held {
    _both: Arc<[Databases; 2]>,
}

/// Makes the databases of an account ready to be opened with its key, and
/// moves those an earlier kyubi left that are not encrypted. The first start
/// after that one takes as long as copying them does.
pub(super) async fn open(dirs: &AccountDirs, store_key: &StoreKey) -> Result<Held, BuildError> {
    let (sdk, cache) = (dirs.sdk.clone(), dirs.cache.clone());
    let key = PageKey::derive(store_key.as_bytes());
    let span = tracing::Span::current();
    let work = move || {
        let _in = span.entered();
        // `<data>/accounts` and `<cache>/accounts`: no database of any
        // account opens without its key.
        let roots = [sdk.parent().and_then(Path::parent), cache.parent()];
        for root in roots.into_iter().flatten() {
            kyubi_sqlite::guard(root)?;
        }
        // Both directories are made before anything is moved. The account may
        // be removed while that goes on, and they are not to come back then.
        let both = [
            kyubi_sqlite::open(&sdk, &key)?,
            kyubi_sqlite::open(&cache, &key)?,
        ];
        let mut shut = false;
        for databases in &both {
            for moved in databases.move_existing()? {
                tell(moved);
                shut |= matches!(moved.outcome, Outcome::Shut(_));
            }
        }
        Ok((both, shut))
    };
    let (both, shut) = tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| OpenError::Directory("opened", Arc::new(std::io::Error::other(e))))
        .flatten()
        .map_err(BuildError::Databases)?;
    if shut {
        return Err(BuildError::DatabaseShut);
    }
    Ok(Held {
        _both: Arc::new(both),
    })
}

fn tell(moved: &Moved) {
    let (outcome, error) = match moved.outcome {
        Outcome::Encrypted => ("encrypted", None),
        Outcome::Kept(e) => ("kept", Some(e)),
        Outcome::Shut(e) => ("shut", e),
    };
    log_events::ended!(
        matches!(moved.outcome, Outcome::Encrypted), info | warn,
        name: log_events::ACCOUNT_DATABASE_MOVED,
        store = store_name(&moved.file),
        outcome,
        reason = error.map_or("none", |e| e.word()),
        code = error.map_or(0, |e| e.code())
    );
}

/// Which of matrix-sdk's stores a file is, or the message index (D890).
fn store_name(file: &OsStr) -> &'static str {
    match file.to_str() {
        Some("matrix-sdk-state.sqlite3") => "state",
        Some("matrix-sdk-crypto.sqlite3") => "crypto",
        Some("matrix-sdk-event-cache.sqlite3") => "events",
        Some("matrix-sdk-media.sqlite3") => "media",
        Some(super::message_index::table::FILE) => "search",
        _ => "other",
    }
}
