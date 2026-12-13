// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The fixture file `kyubi-e2e-seed` writes and the tests and `kyubi-ctl`
//! read ([testing-and-automation.md](../../docs/testing-and-automation.md#test-account-control)),
//! and the per-worktree loopback port of the live harness.
//!
//! Every user, password and room in it is synthetic, made for one run of a
//! throwaway homeserver on loopback.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use matrix_sdk::ruma::{OwnedRoomId, OwnedUserId};
use serde::{Deserialize, Serialize};

/// The root of the worktree this program serves: the nearest directory
/// above the running executable that holds this workspace (a `Cargo.toml`
/// beside `crates/kyubi-e2e-peer/`), or, for an executable outside every
/// worktree (a `CARGO_TARGET_DIR` elsewhere), the workspace this crate was
/// built in. The worktree hash, the live port and `kyubi-ctl`'s `target/`
/// derive from it, never from the current directory, so every binary of
/// one worktree agrees on them, and a binary built elsewhere (CI's, which
/// `just ctl-fetch` installs) serves the worktree it was put in.
#[must_use]
pub fn workspace_root() -> PathBuf {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        std::env::current_exe()
            .ok()
            .and_then(|exe| {
                exe.ancestors()
                    .skip(1)
                    .find(|dir| is_workspace(dir))
                    .map(Path::to_path_buf)
            })
            .unwrap_or_else(built_in)
    })
    .clone()
}

fn is_workspace(dir: &Path) -> bool {
    dir.join("Cargo.toml").is_file()
        && dir
            .join("crates")
            .join("kyubi-e2e-peer")
            .join("Cargo.toml")
            .is_file()
}

/// The workspace this crate was compiled in.
fn built_in() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest
        .ancestors()
        .nth(2)
        .unwrap_or(manifest)
        .to_path_buf()
}

/// The root's text for hashing, one spelling per directory: resolved,
/// with `/` separators and no verbatim prefix, and lowercase on Windows,
/// whose paths ignore case.
fn root_key(root: &Path) -> String {
    let resolved = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let text = resolved.to_string_lossy().replace('\\', "/");
    let text = text.strip_prefix("//?/").unwrap_or(&text);
    let text = text.trim_end_matches('/');
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text.to_owned()
    }
}

/// A short, stable hash (FNV-1a, 48 bits) of [`workspace_root`], naming
/// this worktree's harness state.
#[must_use]
pub fn worktree_hash() -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in root_key(&workspace_root()).as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{:012x}", hash & 0xffff_ffff_ffff)
}

/// The loopback port of this worktree's live homeserver (`just e2e-up`),
/// 20000 to 29999, derived from [`worktree_hash`] so that a stack started
/// again keeps the URL its stored accounts point at.
#[must_use]
pub fn live_port() -> u16 {
    let hash = u64::from_str_radix(&worktree_hash(), 16).unwrap_or(0);
    // hash % 10_000 < 10_000, so the conversion cannot fail.
    20_000 + u16::try_from(hash % 10_000).unwrap_or(0)
}

/// One seeded run of the harness homeserver.
#[derive(Clone, Serialize, Deserialize)]
pub struct Fixture {
    /// The run ID, which every synthetic localpart ends with.
    pub run_id: String,
    /// The scenario that was seeded.
    pub scenario: String,
    /// The homeserver URL, `http://127.0.0.1:<port>`.
    pub homeserver: String,
    /// The registration token, so tests can register users of their own.
    pub registration_token: String,
    /// The seeded users by role, such as `peer-a`.
    pub users: BTreeMap<String, FixtureUser>,
    /// The seeded rooms by name, such as `general`.
    pub rooms: BTreeMap<String, FixtureRoom>,
}

/// A seeded user.
#[derive(Clone, Serialize, Deserialize)]
pub struct FixtureUser {
    /// The localpart, `<role>-<run-id>`.
    pub localpart: String,
    /// The full user ID.
    pub user_id: OwnedUserId,
    /// The password.
    pub password: String,
    /// The recovery key of the user's cross-signing identity, which the
    /// seeder made for the users kyubi logs in to (`kyubi-a`, `kyubi-b`);
    /// none for the peers. `kyubi-ctl fixture login` recovers each
    /// instance's device with it, so every instance is a device the
    /// identity signed and can send encrypted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_key: Option<String>,
}

/// A seeded room.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FixtureRoom {
    /// The room ID.
    pub room_id: OwnedRoomId,
    /// Whether the room is encrypted.
    pub encrypted: bool,
    /// The roles joined to it.
    pub joined: Vec<String>,
    /// The roles invited to it who have not joined: pending invites.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub invited: Vec<String>,
    /// Whether it is a direct room (`is_direct`, in its members' `m.direct`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub direct: bool,
}

impl fmt::Debug for Fixture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Fixture")
            .field("run_id", &self.run_id)
            .field("scenario", &self.scenario)
            .field("users", &self.users.keys().collect::<Vec<_>>())
            .field("rooms", &self.rooms.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for FixtureUser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FixtureUser").finish_non_exhaustive()
    }
}

/// Reading or writing the fixture file failed.
#[derive(Debug, thiserror::Error)]
pub enum FixtureError {
    /// The file could not be read or written.
    #[error("the fixture file could not be {0}")]
    Io(&'static str, #[source] std::io::Error),
    /// The file is not a fixture.
    #[error("the fixture file is malformed")]
    Malformed(#[source] serde_json::Error),
}

impl Fixture {
    /// Reads a fixture file.
    ///
    /// # Errors
    ///
    /// When the file cannot be read or is not a fixture.
    pub fn load(path: &Path) -> Result<Self, FixtureError> {
        let text = std::fs::read_to_string(path).map_err(|e| FixtureError::Io("read", e))?;
        serde_json::from_str(&text).map_err(FixtureError::Malformed)
    }

    /// Writes the fixture file through a temporary file and a rename, so a
    /// reader never sees a partial file.
    ///
    /// # Errors
    ///
    /// When the file cannot be written.
    pub fn write(&self, path: &Path) -> Result<(), FixtureError> {
        let text = serde_json::to_string_pretty(self).map_err(FixtureError::Malformed)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| FixtureError::Io("written", e))?;
        }
        let temp = path.with_extension("json.tmp");
        std::fs::write(&temp, text).map_err(|e| FixtureError::Io("written", e))?;
        std::fs::rename(&temp, path).map_err(|e| FixtureError::Io("written", e))
    }

    /// The seeded user with `role`.
    #[must_use]
    pub fn user(&self, role: &str) -> Option<&FixtureUser> {
        self.users.get(role)
    }

    /// The seeded room called `name`.
    #[must_use]
    pub fn room(&self, name: &str) -> Option<&FixtureRoom> {
        self.rooms.get(name)
    }
}
