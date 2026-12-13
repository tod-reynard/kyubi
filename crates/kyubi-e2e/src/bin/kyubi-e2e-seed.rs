// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Seeds the throwaway local homeserver for kyubi's end-to-end tests and
//! writes the fixture file
//! ([testing-and-automation.md](../../docs/testing-and-automation.md#a-throwaway-local-homeserver)).
//!
//! `just e2e` and `just e2e-up` run it; it also answers the two port
//! questions the recipes ask, so the live port has one definition
//! ([`kyubi_e2e_peer::live_port`]).

#![forbid(unsafe_code)]
#![warn(dead_code_pub_in_binary)]

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Context as _;
use clap::{Parser, Subcommand};
use kyubi_e2e_peer::{Fixture, FixtureRoom, FixtureUser, Peer};

#[derive(Parser)]
#[command(
    name = "kyubi-e2e-seed",
    about = "Seed the end-to-end harness homeserver"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Register the scenario's users, create its rooms and write the fixture.
    Seed {
        /// The homeserver, `http://127.0.0.1:<port>`.
        #[arg(long)]
        homeserver: String,
        /// The server's registration token.
        #[arg(long)]
        token: String,
        /// The run ID every localpart ends with: lower-case letters and digits.
        #[arg(long)]
        run_id: String,
        /// The scenario; only `default` exists.
        #[arg(long, default_value = "default")]
        scenario: String,
        /// Where to write the fixture file.
        #[arg(long)]
        out: PathBuf,
    },
    /// Print this worktree's fixed loopback port for live sessions.
    LivePort,
    /// Print a loopback port that is free now, for one test run.
    FreePort,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::LivePort => Ok(kyubi_e2e_peer::live_port().to_string()),
        Command::FreePort => free_port(),
        Command::Seed {
            homeserver,
            token,
            run_id,
            scenario,
            out,
        } => seed(&homeserver, &token, &run_id, &scenario, &out),
    };
    match result {
        Ok(line) => {
            let _ignored = writeln!(std::io::stdout().lock(), "{line}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            let _ignored = writeln!(std::io::stderr().lock(), "kyubi-e2e-seed: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn free_port() -> anyhow::Result<String> {
    let listener =
        std::net::TcpListener::bind(("127.0.0.1", 0)).context("could not bind a loopback port")?;
    Ok(listener.local_addr()?.port().to_string())
}

fn seed(
    homeserver: &str,
    token: &str,
    run_id: &str,
    scenario: &str,
    out: &std::path::Path,
) -> anyhow::Result<String> {
    anyhow::ensure!(
        !run_id.is_empty()
            && run_id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()),
        "the run ID must be lower-case letters and digits"
    );
    anyhow::ensure!(scenario == "default", "only the `default` scenario exists");
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("could not start the tokio runtime")?;
    let fixture = runtime.block_on(seed_default(homeserver, token, run_id))?;
    fixture.write(out).context("could not write the fixture")?;
    Ok(format!(
        "{{\"seeded\":true,\"run_id\":\"{run_id}\",\"scenario\":\"{scenario}\",\"users\":{},\"rooms\":{}}}",
        fixture.users.len(),
        fixture.rooms.len()
    ))
}

/// The roles of the default scenario, in registration order: tuwunel makes
/// the first user registered a server admin, so a peer goes first and
/// `kyubi-a` and `kyubi-b`, the accounts kyubi logs in to, stay ordinary
/// users. The peers are scripted users.
const ROLES: [&str; 4] = ["peer-a", "peer-b", "kyubi-a", "kyubi-b"];

/// How many messages `peer-a` sends in `archive` after its pinned one:
/// well over what a timeline loads on opening and on one or two pages
/// more, so the pinned one stays out of the live timeline's reach.
const ARCHIVE_LATER: u32 = 150;

/// The text of the message `peer-a` pins in `archive`; the GUI tier's
/// `pins_and_the_event_panel` step names it too.
const ARCHIVE_PINNED: &str = "the archive's pinned message";

/// The default scenario: four users, all joined to the unencrypted room
/// `general`, so two kyubi accounts share a room with the scripted peers,
/// and to the space `team` and its child room `planning`; the public room
/// `lobby`, a second child of `team` that only `peer-a` has joined, for the
/// space browser to preview and join; and the encrypted room `vault`, which
/// only `peer-a` is in, for the key pool's scenario; and the encrypted
/// room `cellar`, which only `peer-b` is in, where the kyubi-ctl test
/// invites `kyubi-b` and sends encrypted from a second instance of it.
/// `team` also lists the public subspace `projects`, with its own public
/// room `roadmap`, both joined by `peer-a` alone, so the space browser has
/// a subspace to show in place; and `kyubi-b` has power level 50 in `team`,
/// the level its `m.space.child` events need, so it is the account the
/// browser offers for adding and removing a child. The room `hall` has
/// `peer-a`, its creator, and `peer-b`, a moderator at level 50; a test
/// invites a kyubi user there at its own moment (as with `vault`), for a
/// members view of several members. The room `archive`, `peer-a`'s alone,
/// holds a message `peer-a` pinned and [`ARCHIVE_LATER`] messages after
/// it, so a timeline opened there has not loaded the pinned one; `kyubi-a`
/// has power level 50 there, to pin, and a test invites it (the event
/// panel, D68). `kyubi-a` and `kyubi-b` get a
/// cross-signing identity and recovery here, and the fixture keeps their
/// recovery keys, so no kyubi instance bootstraps an identity and each
/// recovers with the key at `kyubi-ctl fixture login`.
/// Every seeding session logs out afterwards, so no user is left with a
/// device.
async fn seed_default(homeserver: &str, token: &str, run_id: &str) -> anyhow::Result<Fixture> {
    let mut users = BTreeMap::new();
    let mut peers = BTreeMap::new();
    for role in ROLES {
        let localpart = format!("{role}-{run_id}");
        let password = random_hex(16)?;
        let peer = Peer::register(homeserver, &localpart, &password, token, None)
            .await
            .with_context(|| format!("could not register the {role} user"))?;
        let user_id = peer.user_id().context("a registered peer has a user ID")?;
        users.insert(
            role.to_owned(),
            FixtureUser {
                localpart,
                user_id,
                password,
                recovery_key: None,
            },
        );
        peers.insert(role, peer);
    }
    let get = |role: &str| {
        peers
            .get(role)
            .with_context(|| format!("no {role} peer was registered"))
    };
    let user_id = |role: &str| {
        users
            .get(role)
            .map(|u: &FixtureUser| u.user_id.clone())
            .with_context(|| format!("no {role} user was registered"))
    };

    let invite = [user_id("peer-b")?, user_id("kyubi-a")?, user_id("kyubi-b")?];
    let general = get("peer-a")?
        .create_room("general", &invite)
        .await
        .context("could not create the general room")?;
    // A space, `team`, with one child room, `planning`, both joined by every
    // user, so the navigator has a space tab beside its pinned tab of rooms
    // outside any space, where `general` stays.
    let planning = get("peer-a")?
        .create_room("planning", &invite)
        .await
        .context("could not create the planning room")?;
    let lobby = get("peer-a")?
        .create_public_room("lobby")
        .await
        .context("could not create the lobby room")?;
    // A public subspace of `team` with one public room, neither joined by a
    // kyubi user, so the navigator's tabs and lists stay as they were and
    // the space browser pages it in place through account 1.
    let roadmap = get("peer-a")?
        .create_public_room("roadmap")
        .await
        .context("could not create the roadmap room")?;
    let projects = get("peer-a")?
        .create_public_space("projects", std::slice::from_ref(&roadmap))
        .await
        .context("could not create the projects space")?;
    let team = get("peer-a")?
        .create_space(
            "team",
            &invite,
            &[planning.clone(), lobby.clone(), projects.clone()],
        )
        .await
        .context("could not create the team space")?;
    // The key pool's room (D46): encrypted, with `shared` history, and
    // peer-a its only member. A test invites the kyubi users one at a time
    // (`kyubi-ctl peer peer-a invite vault <role>`), so a message sent
    // before the second is invited reaches only the first's devices.
    let vault = get("peer-a")?
        .create_encrypted_room("vault", &[])
        .await
        .context("could not create the vault room")?;
    // A second encrypted room, `peer-b`'s alone, which the key pool's
    // scenario does not touch: the kyubi-ctl test invites `kyubi-b` (as
    // the key-pool test does with `vault`, so no other test's room list
    // changes) and sends encrypted in it from its own instance.
    let cellar = get("peer-b")?
        .create_encrypted_room("cellar", &[])
        .await
        .context("could not create the cellar room")?;
    // A room of several members for the members view: `peer-a` made it,
    // `peer-b` is a moderator. No kyubi user is invited, so the navigator's
    // pinned tab still lists `general` alone; a test invites one when it
    // needs the room.
    let hall = get("peer-a")?
        .create_room("hall", &[user_id("peer-b")?])
        .await
        .context("could not create the hall room")?;
    for role in ["peer-b", "kyubi-a", "kyubi-b"] {
        for room in [&general, &planning, &team] {
            get(role)?
                .join(room)
                .await
                .with_context(|| format!("the {role} user could not join"))?;
        }
    }
    // A room whose pinned event lies beyond what a timeline loads when it
    // opens, for the event panel (D68): `peer-a` made it, and `kyubi-a` may
    // pin there (below) but is not invited, so the navigator's lists stay
    // as they were until a test invites it.
    let archive = get("peer-a")?
        .create_room("archive", &[])
        .await
        .context("could not create the archive room")?;
    get("peer-b")?
        .join(&hall)
        .await
        .context("the peer-b user could not join the hall")?;
    // `kyubi-b` may add and remove `team`'s children; `kyubi-a` may not.
    get("peer-a")?
        .set_power(&team, &user_id("kyubi-b")?, 50)
        .await
        .context("could not raise kyubi-b's power in team")?;
    get("peer-a")?
        .set_power(&hall, &user_id("peer-b")?, 50)
        .await
        .context("could not raise peer-b's power in the hall")?;
    get("peer-a")?
        .set_power(&archive, &user_id("kyubi-a")?, 50)
        .await
        .context("could not raise kyubi-a's power in the archive")?;
    // The archive's pinned message, then enough messages on top that a
    // timeline opened on the room does not load it: the actor's first
    // screen is 30 events, the room subscription's 20, and the panel asks
    // for 20 more only while its first row on screen is among the list's
    // first ten (TL-11).
    let peer_a = get("peer-a")?;
    let pinned = peer_a
        .send_text(&archive, ARCHIVE_PINNED)
        .await
        .context("could not send the archive's pinned message")?;
    peer_a
        .client()
        .get_room(&archive)
        .context("peer-a does not know the archive")?
        .pin_event(&pinned)
        .await
        .context("could not pin the archive's message")?;
    for n in 1..=ARCHIVE_LATER {
        peer_a
            .send_text(&archive, &format!("archive message {n}"))
            .await
            .context("could not send an archive message")?;
    }

    // The users kyubi logs in to get their cross-signing identity and
    // recovery from this seeding session, the plain client's way
    // (`bootstrap_cross_signing`, then `Recovery::enable`). A kyubi
    // instance then finds an identity and does not make its own, and its
    // `fixture login` recovers with the key, which signs the instance's
    // device: every instance can send encrypted under
    // `IdentityBasedStrategy`, in any order (TODO.md).
    for role in ["kyubi-a", "kyubi-b"] {
        let user = users
            .get_mut(role)
            .with_context(|| format!("no {role} user was registered"))?;
        let peer = peers
            .get(role)
            .with_context(|| format!("no {role} peer was registered"))?;
        peer.bootstrap_cross_signing(&user.password)
            .await
            .with_context(|| format!("the {role} user's cross-signing could not be set up"))?;
        let key = peer
            .enable_recovery()
            .await
            .with_context(|| format!("the {role} user's recovery could not be set up"))?;
        user.recovery_key = Some(key);
    }
    for (role, peer) in &peers {
        peer.logout()
            .await
            .with_context(|| format!("the {role} user could not log out"))?;
    }

    let joined: Vec<String> = ROLES.iter().map(|r| (*r).to_owned()).collect();
    let room = |room_id| FixtureRoom {
        room_id,
        encrypted: false,
        joined: joined.clone(),
    };
    let rooms = BTreeMap::from([
        ("general".to_owned(), room(general)),
        ("planning".to_owned(), room(planning)),
        ("team".to_owned(), room(team)),
        (
            "lobby".to_owned(),
            FixtureRoom {
                room_id: lobby,
                encrypted: false,
                joined: vec!["peer-a".to_owned()],
            },
        ),
        (
            "projects".to_owned(),
            FixtureRoom {
                room_id: projects,
                encrypted: false,
                joined: vec!["peer-a".to_owned()],
            },
        ),
        (
            "roadmap".to_owned(),
            FixtureRoom {
                room_id: roadmap,
                encrypted: false,
                joined: vec!["peer-a".to_owned()],
            },
        ),
        (
            "hall".to_owned(),
            FixtureRoom {
                room_id: hall,
                encrypted: false,
                joined: vec!["peer-a".to_owned(), "peer-b".to_owned()],
            },
        ),
        (
            "archive".to_owned(),
            FixtureRoom {
                room_id: archive,
                encrypted: false,
                joined: vec!["peer-a".to_owned()],
            },
        ),
        (
            "vault".to_owned(),
            FixtureRoom {
                room_id: vault,
                encrypted: true,
                joined: vec!["peer-a".to_owned()],
            },
        ),
        (
            "cellar".to_owned(),
            FixtureRoom {
                room_id: cellar,
                encrypted: true,
                joined: vec!["peer-b".to_owned()],
            },
        ),
    ]);

    Ok(Fixture {
        run_id: run_id.to_owned(),
        scenario: "default".to_owned(),
        homeserver: homeserver.to_owned(),
        registration_token: token.to_owned(),
        users,
        rooms,
    })
}

/// `bytes` random bytes as lower-case hex.
fn random_hex(bytes: usize) -> anyhow::Result<String> {
    let mut raw = vec![0u8; bytes];
    getrandom::fill(&mut raw).map_err(|e| anyhow::anyhow!("no randomness: {e}"))?;
    Ok(raw.iter().fold(String::new(), |mut s, b| {
        use std::fmt::Write as _;
        let _infallible = write!(s, "{b:02x}");
        s
    }))
}
