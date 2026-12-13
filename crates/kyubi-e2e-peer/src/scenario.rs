// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The harness's scenarios, `e2e/scenarios/<name>.toml`, and the seeder
//! that makes one on a running homeserver and returns its fixture
//! ([testing-and-automation.md](../../docs/testing-and-automation.md#a-throwaway-local-homeserver)).
//! `kyubi-e2e-seed` (for `just e2e` and `just e2e-up`) and
//! `kyubi-ctl fixture load --seed` both seed through [`seed`].
//!
//! A scenario file lists `[[users]]` in registration order and `[[rooms]]`
//! in creation order:
//!
//! ```toml
//! [[users]]
//! role = "peer-a"          # the localpart is `<role>-<run-id>`
//! [[users]]
//! role = "kyubi-a"
//! recovery = true          # a cross-signing identity and recovery
//!
//! [[rooms]]
//! name = "general"         # the room's name and its fixture key
//! creator = "peer-a"
//! kind = "room"            # room, public, space, public-space or direct
//! encrypted = false        # room only; direct rooms are always encrypted
//! invite = ["kyubi-a"]     # invited when the room is made
//! join = ["kyubi-a"]       # of those invited, the ones who join
//! children = []            # spaces: rooms listed before this one
//! power = { kyubi-a = 50 } # power levels the creator sets
//! pinned = "a message"     # sent first by the creator and pinned
//! messages = 3             # then "<name> message <n>" for n in 1..=3
//! ```
//!
//! A `public` room or space takes no invite (anyone may join it). A `direct`
//! room invites exactly one user, as `is_direct`, and that user marks it in
//! their own `m.direct` when they join. Messages go only to unencrypted
//! rooms: the seeding sessions log out, so no device would be left that
//! holds the keys of an encrypted one. Every key is checked, so a misspelled
//! one fails the seed rather than being ignored.
//!
//! The seeder registers the users in order (tuwunel makes the first user of
//! a server its admin, so a scenario lists a peer first), creates the rooms
//! in order, then has the invited users join, sets power levels, sends the
//! messages, sets up recovery for the users that ask for it, and logs every
//! seeding session out, so no fixture user is left with a device.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use matrix_sdk::ruma::{OwnedRoomId, OwnedUserId};

use crate::{Fixture, FixtureRoom, FixtureUser, Peer, PeerError};

/// A scenario could not be read or seeded. Messages name scenario roles,
/// room names and steps, which are aliases from the scenario file, never a
/// Matrix identifier or a server name.
#[derive(Debug, thiserror::Error)]
pub enum ScenarioError {
    /// The name is not lower-case letters, digits and `-`.
    #[error("a scenario name is lower-case letters, digits and '-'")]
    BadName,
    /// No file `e2e/scenarios/<name>.toml` exists.
    #[error("there is no scenario file e2e/scenarios/{0}.toml")]
    NoFile(String),
    /// The file could not be read.
    #[error("the scenario file could not be read")]
    Read(#[source] std::io::Error),
    /// The file is not TOML.
    #[error("the scenario file is not TOML")]
    Toml(#[source] toml_edit::TomlError),
    /// The file is TOML but not a scenario: what is wrong with it.
    #[error("the scenario is invalid: {0}")]
    Invalid(String),
    /// The run ID is not lower-case letters and digits.
    #[error("the run ID must be lower-case letters and digits")]
    BadRunId,
    /// No randomness for a password or a run ID.
    #[error("no randomness is available")]
    Random,
    /// A seeding step failed: the step, with the role or room it was for.
    #[error("seeding failed at {step}")]
    Seed {
        /// The step and its role or room, such as `join general (kyubi-a)`.
        step: String,
        /// The peer's error.
        #[source]
        source: PeerError,
    },
}

/// One seeded user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserSpec {
    /// The role, such as `peer-a`; the localpart is `<role>-<run-id>`.
    pub role: String,
    /// Whether the seeding session sets up a cross-signing identity and
    /// recovery, whose key the fixture keeps.
    pub recovery: bool,
}

/// What kind of room a [`RoomSpec`] makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomKind {
    /// A private room (the `private_chat` preset).
    Room,
    /// A public room anyone may join.
    Public,
    /// A private space.
    Space,
    /// A public space anyone may join and page.
    PublicSpace,
    /// An encrypted direct room with one invited user.
    Direct,
}

/// One seeded room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomSpec {
    /// The room's name, and its key in the fixture.
    pub name: String,
    /// The role that creates it.
    pub creator: String,
    /// Its kind.
    pub kind: RoomKind,
    /// Whether a `room` is encrypted (with `shared` history).
    pub encrypted: bool,
    /// The roles invited when it is made.
    pub invite: Vec<String>,
    /// The invited roles that join it.
    pub join: Vec<String>,
    /// For a space, the names of its children, each an earlier room.
    pub children: Vec<String>,
    /// Power levels the creator gives roles.
    pub power: Vec<(String, i32)>,
    /// A message the creator sends first and pins.
    pub pinned: Option<String>,
    /// How many messages the creator sends after it.
    pub messages: u32,
}

/// A scenario: users and rooms, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scenario {
    /// The scenario's name.
    pub name: String,
    /// The users, in registration order.
    pub users: Vec<UserSpec>,
    /// The rooms, in creation order.
    pub rooms: Vec<RoomSpec>,
}

/// The directory of the scenario files of the worktree this program serves.
#[must_use]
pub fn scenarios_dir() -> PathBuf {
    crate::workspace_root().join("e2e").join("scenarios")
}

/// Whether `name` is a scenario name: lower-case letters, digits and `-`,
/// so it never names a path outside the scenarios directory.
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl Scenario {
    /// Reads `<dir>/<name>.toml`.
    ///
    /// # Errors
    ///
    /// When the name is not a scenario name, the file is missing or
    /// unreadable, or it is not a valid scenario.
    pub fn read(dir: &Path, name: &str) -> Result<Self, ScenarioError> {
        if !valid_name(name) {
            return Err(ScenarioError::BadName);
        }
        let path = dir.join(format!("{name}.toml"));
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(ScenarioError::NoFile(name.to_owned()));
            }
            Err(e) => return Err(ScenarioError::Read(e)),
        };
        Self::parse(name, &text)
    }

    /// Parses a scenario file's text and checks that every role and room it
    /// names exists where it is used.
    ///
    /// # Errors
    ///
    /// When the text is not TOML or not a valid scenario.
    pub fn parse(name: &str, text: &str) -> Result<Self, ScenarioError> {
        let doc: toml_edit::DocumentMut = text.parse().map_err(ScenarioError::Toml)?;
        for (key, _) in doc.iter() {
            if !matches!(key, "users" | "rooms") {
                return Err(invalid(format!("unknown key `{key}`")));
            }
        }
        let tables = |key: &str| -> Result<Vec<&toml_edit::Table>, ScenarioError> {
            match doc.get(key) {
                None => Ok(Vec::new()),
                Some(item) => item
                    .as_array_of_tables()
                    .map(|a| a.iter().collect())
                    .ok_or_else(|| invalid(format!("`{key}` is not an array of tables"))),
            }
        };
        let users = tables("users")?
            .into_iter()
            .map(user_spec)
            .collect::<Result<Vec<_>, _>>()?;
        let rooms = tables("rooms")?
            .into_iter()
            .map(room_spec)
            .collect::<Result<Vec<_>, _>>()?;
        let scenario = Self {
            name: name.to_owned(),
            users,
            rooms,
        };
        scenario.check()?;
        Ok(scenario)
    }

    /// Every role, room and combination of keys the seeder relies on.
    fn check(&self) -> Result<(), ScenarioError> {
        if self.users.is_empty() {
            return Err(invalid("a scenario has at least one user".to_owned()));
        }
        let mut roles: Vec<&str> = Vec::new();
        for user in &self.users {
            if !valid_name(&user.role) {
                return Err(invalid(format!(
                    "the role `{}` is not lower-case letters, digits and '-'",
                    user.role
                )));
            }
            if roles.contains(&user.role.as_str()) {
                return Err(invalid(format!("the role `{}` is listed twice", user.role)));
            }
            roles.push(&user.role);
        }
        let known = |role: &str, room: &str| {
            if roles.contains(&role) {
                Ok(())
            } else {
                Err(invalid(format!("`{room}` names the unknown role `{role}`")))
            }
        };
        let mut earlier: Vec<&str> = Vec::new();
        for room in &self.rooms {
            let name = room.name.as_str();
            if name.is_empty() || earlier.contains(&name) {
                return Err(invalid(format!(
                    "the room name `{name}` is empty or listed twice"
                )));
            }
            known(&room.creator, name)?;
            for role in room.invite.iter().chain(&room.join) {
                known(role, name)?;
            }
            for (role, _) in &room.power {
                known(role, name)?;
            }
            if room.invite.contains(&room.creator) {
                return Err(invalid(format!("`{name}` invites its own creator")));
            }
            if let Some(role) = room.join.iter().find(|r| !room.invite.contains(r))
                && !matches!(room.kind, RoomKind::Public | RoomKind::PublicSpace)
            {
                return Err(invalid(format!(
                    "in `{name}`, `{role}` joins without an invite"
                )));
            }
            if matches!(room.kind, RoomKind::Public | RoomKind::PublicSpace)
                && !room.invite.is_empty()
            {
                return Err(invalid(format!("the public `{name}` takes no invite")));
            }
            if room.kind == RoomKind::Direct && room.invite.len() != 1 {
                return Err(invalid(format!(
                    "the direct room `{name}` invites exactly one user"
                )));
            }
            if room.encrypted && room.kind != RoomKind::Room {
                return Err(invalid(format!(
                    "`{name}`: only a `room` takes `encrypted` (a direct room always is)"
                )));
            }
            let encrypted = room.encrypted || room.kind == RoomKind::Direct;
            if encrypted && (room.pinned.is_some() || room.messages > 0) {
                return Err(invalid(format!(
                    "the encrypted `{name}` takes no messages: no seeding device stays to hold their keys"
                )));
            }
            let is_space = matches!(room.kind, RoomKind::Space | RoomKind::PublicSpace);
            if !room.children.is_empty() && !is_space {
                return Err(invalid(format!("`{name}` has children but is not a space")));
            }
            if let Some(child) = room
                .children
                .iter()
                .find(|c| !earlier.contains(&c.as_str()))
            {
                return Err(invalid(format!(
                    "the child `{child}` of `{name}` is not a room listed before it"
                )));
            }
            earlier.push(name);
        }
        Ok(())
    }
}

fn invalid(what: String) -> ScenarioError {
    ScenarioError::Invalid(what)
}

/// Fails on any key of `table` that is not in `allowed`.
fn only_keys(table: &toml_edit::Table, allowed: &[&str], what: &str) -> Result<(), ScenarioError> {
    match table.iter().find(|(key, _)| !allowed.contains(key)) {
        Some((key, _)) => Err(invalid(format!("unknown key `{key}` in {what}"))),
        None => Ok(()),
    }
}

fn string(table: &toml_edit::Table, key: &str, what: &str) -> Result<String, ScenarioError> {
    table
        .get(key)
        .and_then(toml_edit::Item::as_str)
        .map(str::to_owned)
        .ok_or_else(|| invalid(format!("{what} needs the string `{key}`")))
}

fn optional_string(
    table: &toml_edit::Table,
    key: &str,
    what: &str,
) -> Result<Option<String>, ScenarioError> {
    match table.get(key) {
        None => Ok(None),
        Some(item) => item
            .as_str()
            .map(|s| Some(s.to_owned()))
            .ok_or_else(|| invalid(format!("`{key}` in {what} is not a string"))),
    }
}

fn flag(table: &toml_edit::Table, key: &str, what: &str) -> Result<bool, ScenarioError> {
    match table.get(key) {
        None => Ok(false),
        Some(item) => item
            .as_bool()
            .ok_or_else(|| invalid(format!("`{key}` in {what} is not true or false"))),
    }
}

fn strings(table: &toml_edit::Table, key: &str, what: &str) -> Result<Vec<String>, ScenarioError> {
    let Some(item) = table.get(key) else {
        return Ok(Vec::new());
    };
    let not_strings = || invalid(format!("`{key}` in {what} is not a list of strings"));
    item.as_array()
        .ok_or_else(not_strings)?
        .iter()
        .map(|v| v.as_str().map(str::to_owned).ok_or_else(not_strings))
        .collect()
}

fn user_spec(table: &toml_edit::Table) -> Result<UserSpec, ScenarioError> {
    only_keys(table, &["role", "recovery"], "a user")?;
    let role = string(table, "role", "a user")?;
    let recovery = flag(table, "recovery", "a user")?;
    Ok(UserSpec { role, recovery })
}

fn room_spec(table: &toml_edit::Table) -> Result<RoomSpec, ScenarioError> {
    only_keys(
        table,
        &[
            "name",
            "creator",
            "kind",
            "encrypted",
            "invite",
            "join",
            "children",
            "power",
            "pinned",
            "messages",
        ],
        "a room",
    )?;
    let name = string(table, "name", "a room")?;
    let what = format!("the room `{name}`");
    let creator = string(table, "creator", &what)?;
    let kind = match optional_string(table, "kind", &what)?.as_deref() {
        None | Some("room") => RoomKind::Room,
        Some("public") => RoomKind::Public,
        Some("space") => RoomKind::Space,
        Some("public-space") => RoomKind::PublicSpace,
        Some("direct") => RoomKind::Direct,
        Some(other) => return Err(invalid(format!("{what} has the unknown kind `{other}`"))),
    };
    let power = match table.get("power") {
        None => Vec::new(),
        Some(item) => {
            let not_levels = || invalid(format!("`power` in {what} is not a table of levels"));
            item.as_table_like()
                .ok_or_else(not_levels)?
                .iter()
                .map(|(role, level)| {
                    let level = level
                        .as_integer()
                        .and_then(|l| i32::try_from(l).ok())
                        .ok_or_else(not_levels)?;
                    Ok((role.to_owned(), level))
                })
                .collect::<Result<Vec<_>, ScenarioError>>()?
        }
    };
    let messages = match table.get("messages") {
        None => 0,
        Some(item) => item
            .as_integer()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| invalid(format!("`messages` in {what} is not a count")))?,
    };
    Ok(RoomSpec {
        creator,
        kind,
        encrypted: flag(table, "encrypted", &what)?,
        invite: strings(table, "invite", &what)?,
        join: strings(table, "join", &what)?,
        children: strings(table, "children", &what)?,
        power,
        pinned: optional_string(table, "pinned", &what)?,
        messages,
        name,
    })
}

/// `bytes` random bytes as lower-case hex.
///
/// # Errors
///
/// When no randomness is available.
pub fn random_hex(bytes: usize) -> Result<String, ScenarioError> {
    let mut raw = vec![0u8; bytes];
    getrandom::fill(&mut raw).map_err(|_e| ScenarioError::Random)?;
    Ok(raw.iter().fold(String::new(), |mut s, b| {
        use std::fmt::Write as _;
        let _infallible = write!(s, "{b:02x}");
        s
    }))
}

/// A new run ID: eight lower-case hex digits, as `just e2e` makes them.
///
/// # Errors
///
/// When no randomness is available.
pub fn new_run_id() -> Result<String, ScenarioError> {
    random_hex(4)
}

fn step(what: String) -> impl FnOnce(PeerError) -> ScenarioError {
    move |source| ScenarioError::Seed { step: what, source }
}

/// Seeds `scenario` on `homeserver`, registering with `token`, every
/// localpart ending in `-<run_id>`, and returns its fixture.
///
/// # Errors
///
/// When the run ID is not lower-case letters and digits, or a step fails.
pub async fn seed(
    scenario: &Scenario,
    homeserver: &str,
    token: &str,
    run_id: &str,
) -> Result<Fixture, ScenarioError> {
    if run_id.is_empty()
        || !run_id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    {
        return Err(ScenarioError::BadRunId);
    }
    // `check` made every role and room used below known; a lookup that
    // misses anyway is a seeding error, not a panic.
    let mut users: BTreeMap<String, FixtureUser> = BTreeMap::new();
    let mut peers: BTreeMap<String, Peer> = BTreeMap::new();
    for user in &scenario.users {
        let localpart = format!("{}-{run_id}", user.role);
        let password = random_hex(16)?;
        let peer = Peer::register(homeserver, &localpart, &password, token, None)
            .await
            .map_err(step(format!("register ({})", user.role)))?;
        let user_id = peer
            .user_id()
            .ok_or_else(|| step(format!("register ({})", user.role))(PeerError::NoSession))?;
        users.insert(
            user.role.clone(),
            FixtureUser {
                localpart,
                user_id,
                password,
                recovery_key: None,
            },
        );
        peers.insert(user.role.clone(), peer);
    }
    let peer = |role: &str| {
        peers
            .get(role)
            .ok_or_else(|| step(format!("a peer for {role}"))(PeerError::NoSession))
    };
    let user_id = |role: &str| -> Result<OwnedUserId, ScenarioError> {
        users
            .get(role)
            .map(|u| u.user_id.clone())
            .ok_or_else(|| step(format!("a user for {role}"))(PeerError::NoSession))
    };

    let mut room_ids: BTreeMap<String, OwnedRoomId> = BTreeMap::new();
    for room in &scenario.rooms {
        let creator = peer(&room.creator)?;
        let invite = room
            .invite
            .iter()
            .map(|r| user_id(r))
            .collect::<Result<Vec<_>, _>>()?;
        let children = room
            .children
            .iter()
            .map(|c| {
                room_ids
                    .get(c)
                    .cloned()
                    .ok_or_else(|| step(format!("child {c}"))(PeerError::UnknownRoom))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let made = match room.kind {
            RoomKind::Room if room.encrypted => {
                creator.create_encrypted_room(&room.name, &invite).await
            }
            RoomKind::Room => creator.create_room(&room.name, &invite).await,
            RoomKind::Public => creator.create_public_room(&room.name).await,
            RoomKind::Space => creator.create_space(&room.name, &invite, &children).await,
            RoomKind::PublicSpace => creator.create_public_space(&room.name, &children).await,
            RoomKind::Direct => match invite.first() {
                Some(other) => creator.create_direct_room(&room.name, other).await,
                None => Err(PeerError::NoSession),
            },
        };
        let id = made.map_err(step(format!("create {}", room.name)))?;
        room_ids.insert(room.name.clone(), id);
    }
    let room_id = |name: &str| {
        room_ids
            .get(name)
            .cloned()
            .ok_or_else(|| step(format!("room {name}"))(PeerError::UnknownRoom))
    };

    for room in &scenario.rooms {
        let id = room_id(&room.name)?;
        for role in &room.join {
            let joiner = peer(role)?;
            let what = || format!("join {} ({role})", room.name);
            joiner.join(&id).await.map_err(step(what()))?;
            if room.kind == RoomKind::Direct {
                // The SDK marks a direct invite in `m.direct` on join only if
                // the joining client had synced the invite; a seeding session
                // has not, so it marks the room itself, as the client would.
                joiner.mark_direct(&id).await.map_err(step(what()))?;
            }
        }
    }
    for room in &scenario.rooms {
        let id = room_id(&room.name)?;
        let creator = peer(&room.creator)?;
        for (role, level) in &room.power {
            creator
                .set_power(&id, &user_id(role)?, *level)
                .await
                .map_err(step(format!("power {} ({role})", room.name)))?;
        }
        if let Some(text) = &room.pinned {
            let what = || format!("pin {}", room.name);
            let event = creator.send_text(&id, text).await.map_err(step(what()))?;
            creator.pin(&id, &event).await.map_err(step(what()))?;
        }
        for n in 1..=room.messages {
            creator
                .send_text(&id, &format!("{} message {n}", room.name))
                .await
                .map_err(step(format!("send {}", room.name)))?;
        }
    }

    // The users that ask for recovery get their cross-signing identity and
    // recovery from this seeding session, the plain client's way
    // (`bootstrap_cross_signing`, then `Recovery::enable`). A kyubi instance
    // then finds an identity and does not make its own, and its `fixture
    // login` recovers with the key, which signs the instance's device: every
    // instance can send encrypted under `IdentityBasedStrategy`, in any order.
    for spec in scenario.users.iter().filter(|u| u.recovery) {
        let what = || format!("recovery ({})", spec.role);
        let user = users
            .get_mut(&spec.role)
            .ok_or_else(|| step(what())(PeerError::NoSession))?;
        let seeding = peers
            .get(&spec.role)
            .ok_or_else(|| step(what())(PeerError::NoSession))?;
        seeding
            .bootstrap_cross_signing(&user.password)
            .await
            .map_err(step(what()))?;
        user.recovery_key = Some(seeding.enable_recovery().await.map_err(step(what()))?);
    }
    for (role, seeding) in &peers {
        seeding
            .logout()
            .await
            .map_err(step(format!("logout ({role})")))?;
    }

    let mut rooms = BTreeMap::new();
    for room in &scenario.rooms {
        let mut joined = vec![room.creator.clone()];
        joined.extend(room.join.iter().cloned());
        let invited = room
            .invite
            .iter()
            .filter(|r| !room.join.contains(r))
            .cloned()
            .collect();
        rooms.insert(
            room.name.clone(),
            FixtureRoom {
                room_id: room_id(&room.name)?,
                encrypted: room.encrypted || room.kind == RoomKind::Direct,
                joined,
                invited,
                direct: room.kind == RoomKind::Direct,
            },
        );
    }
    Ok(Fixture {
        run_id: run_id.to_owned(),
        scenario: scenario.name.clone(),
        homeserver: homeserver.to_owned(),
        registration_token: token.to_owned(),
        users,
        rooms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Scenario, ScenarioError> {
        Scenario::parse("test", text)
    }

    fn reason(text: &str) -> String {
        match parse(text) {
            Err(ScenarioError::Invalid(what)) => what,
            other => panic!("expected an invalid scenario, got {other:?}"),
        }
    }

    const USERS: &str =
        "[[users]]\nrole = \"peer-a\"\n[[users]]\nrole = \"kyubi-a\"\nrecovery = true\n";

    #[test]
    fn a_room_with_every_key_parses() {
        let text = format!(
            "{USERS}[[rooms]]\nname = \"one\"\ncreator = \"peer-a\"\n\
             [[rooms]]\nname = \"two\"\ncreator = \"peer-a\"\nkind = \"space\"\n\
             invite = [\"kyubi-a\"]\njoin = [\"kyubi-a\"]\nchildren = [\"one\"]\n\
             power = {{ kyubi-a = 50 }}\npinned = \"hi\"\nmessages = 3\n"
        );
        let scenario = parse(&text).expect("a valid scenario");
        assert_eq!(scenario.users.len(), 2);
        assert!(scenario.users[1].recovery && !scenario.users[0].recovery);
        assert_eq!(scenario.rooms[0].kind, RoomKind::Room);
        let two = &scenario.rooms[1];
        assert_eq!(two.kind, RoomKind::Space);
        assert_eq!(two.children, ["one"]);
        assert_eq!(two.power, [("kyubi-a".to_owned(), 50)]);
        assert_eq!(two.pinned.as_deref(), Some("hi"));
        assert_eq!(two.messages, 3);
    }

    #[test]
    fn a_misspelled_key_fails() {
        let text =
            format!("{USERS}[[rooms]]\nname = \"one\"\ncreator = \"peer-a\"\ninvites = []\n");
        assert!(reason(&text).contains("invites"));
        assert!(reason("[[user]]\nrole = \"peer-a\"\n").contains("user"));
    }

    #[test]
    fn unknown_roles_children_and_joins_without_an_invite_fail() {
        let room =
            |rest: &str| format!("{USERS}[[rooms]]\nname = \"one\"\ncreator = \"peer-a\"\n{rest}");
        assert!(reason(&room("invite = [\"peer-z\"]\n")).contains("peer-z"));
        assert!(reason(&room("join = [\"kyubi-a\"]\n")).contains("without an invite"));
        assert!(reason(&room("kind = \"space\"\nchildren = [\"one\"]\n")).contains("child"));
        assert!(reason(&room("children = [\"x\"]\n")).contains("not a space"));
        assert!(reason(&room("kind = \"public\"\ninvite = [\"kyubi-a\"]\n")).contains("public"));
        assert!(reason(&room("kind = \"direct\"\n")).contains("exactly one"));
        assert!(reason(&room("kind = \"hall\"\n")).contains("hall"));
    }

    #[test]
    fn an_encrypted_room_takes_no_messages() {
        let room =
            |rest: &str| format!("{USERS}[[rooms]]\nname = \"one\"\ncreator = \"peer-a\"\n{rest}");
        assert!(reason(&room("encrypted = true\nmessages = 1\n")).contains("encrypted"));
        assert!(
            reason(&room(
                "kind = \"direct\"\ninvite = [\"kyubi-a\"]\npinned = \"x\"\n"
            ))
            .contains("encrypted")
        );
        assert!(reason(&room("kind = \"public\"\nencrypted = true\n")).contains("only a `room`"));
    }

    #[test]
    fn names_outside_the_directory_are_refused() {
        let dir = Path::new(".");
        for name in ["", "../x", "Default", "a/b", "a.b"] {
            assert!(matches!(
                Scenario::read(dir, name),
                Err(ScenarioError::BadName)
            ));
        }
    }

    /// The repository's own scenario files parse and hold what the tests
    /// and the design name: `default` with the rooms the GUI tier uses, and
    /// `rooms` with direct rooms, an encrypted room, the 500-message room
    /// and a pending invite.
    #[test]
    fn the_repositorys_scenarios_parse() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../e2e/scenarios");
        let default = Scenario::read(&dir, "default").expect("default.toml");
        let roles: Vec<&str> = default.users.iter().map(|u| u.role.as_str()).collect();
        assert_eq!(roles, ["peer-a", "peer-b", "kyubi-a", "kyubi-b"]);
        let names: Vec<&str> = default.rooms.iter().map(|r| r.name.as_str()).collect();
        for room in [
            "general", "planning", "team", "lobby", "projects", "roadmap", "hall", "archive",
            "vault", "cellar",
        ] {
            assert!(names.contains(&room), "default lacks {room}");
        }
        let archive = default
            .rooms
            .iter()
            .find(|r| r.name == "archive")
            .expect("archive");
        assert_eq!(archive.messages, 150);
        assert!(archive.pinned.is_some());

        let rooms = Scenario::read(&dir, "rooms").expect("rooms.toml");
        let find = |name: &str| {
            rooms
                .rooms
                .iter()
                .find(|r| r.name == name)
                .unwrap_or_else(|| panic!("rooms lacks {name}"))
        };
        assert_eq!(find("chat").kind, RoomKind::Direct);
        assert_eq!(find("note").kind, RoomKind::Direct);
        assert!(find("secrets").encrypted);
        assert_eq!(find("history").messages, 500);
        let invitation = find("invitation");
        assert!(invitation.join.is_empty() && !invitation.invite.is_empty());
    }
}
