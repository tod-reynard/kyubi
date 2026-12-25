// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `peer <role> <verb> <room> ...`: a scripted matrix-sdk user on the
//! harness named in the fixture file, and nowhere else
//! ([testing-and-automation.md](../../../docs/testing-and-automation.md#test-account-control)).
//!
//! Each peer keeps its state between calls in `<data root>/peers/<role>/`:
//! its session and its SQLite store, so it keeps one device and its keys,
//! as a fixture account does through the fixture credential store. Each
//! call holds a lock on that directory for its whole run, so a background
//! call and a foreground one for the same peer never open one crypto store
//! from two processes; a call that cannot take the lock within its timeout
//! fails with `Busy`.
//!
//! `verify` plays the peer's whole side of an emoji verification in one
//! call, which an agent starts in the background (with a `--timeout` of a
//! few minutes: an in-room step has needed up to 150 seconds, Q125) while
//! it drives the app's side with `do` and `snapshot`. `cross-sign`, the
//! one verb without a room, gives the peer its identity ahead of that, before
//! the app first fetches the peer's keys.

use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::Failure;

/// One `peer` call's arguments.
pub(crate) struct Call<'a> {
    pub(crate) role: &'a str,
    pub(crate) verb: &'a str,
    /// The fixture room's name; none for `cross-sign` and `reset-identity`.
    pub(crate) room: Option<&'a str>,
    pub(crate) text: Option<&'a str>,
    pub(crate) key: &'a str,
    /// The text of the thread's root, for `thread`.
    pub(crate) root: Option<&'a str>,
}

/// `peer <role> verify <room> [<other role>]`: the peer's whole side of an
/// emoji verification with another user in `<room>`
/// (`kyubi_e2e_peer::verify`). With `<other role>` the peer asks that user
/// to verify and starts SAS once they accept; without, it accepts the first
/// request in the room and the SAS the other side starts. The emoji are
/// printed to stderr as one JSON line the moment the peer sees them, before
/// it confirms, so a driver reading the background call's output can
/// compare them with the app's snapshot; the answer gives them again.
async fn verify(
    peer: &kyubi_e2e_peer::Peer,
    seeded: &kyubi_e2e_peer::Fixture,
    password: &str,
    call: &Call<'_>,
    target: &kyubi_e2e_peer::FixtureRoom,
    timeout: Duration,
) -> Result<Value, Failure> {
    use kyubi_e2e_peer::verify::{Emoji, Side, Verify};
    use std::io::Write as _;

    let side = match call.text {
        Some(other) => Side::Request(
            seeded
                .user(other)
                .ok_or_else(|| Failure::new(2, "Usage", "the fixture has no user with that role"))?
                .user_id
                .clone(),
        ),
        None => Side::Answer,
    };
    let emoji_json = |emoji: &[Emoji]| {
        emoji
            .iter()
            .map(|e| json!({ "symbol": e.symbol, "description": e.description }))
            .collect::<Vec<_>>()
    };
    let role = call.role;
    let done = Verify {
        peer,
        room: &target.room_id,
        side,
        password,
        timeout,
    }
    .run(|emoji| {
        let line = json!({ "peer": role, "emoji": emoji_json(emoji) });
        let mut err = std::io::stderr().lock();
        let _written = writeln!(err, "{line}");
        let _flushed = err.flush();
    })
    .await
    .map_err(|e| match e {
        kyubi_e2e_peer::PeerError::Timeout(what) => Failure::new(
            1,
            "Timeout",
            format!("the verification stopped waiting for {what}"),
        ),
        other => Failure::new(1, "Failed", other.to_string()),
    })?;
    Ok(json!({
        "peer": call.role,
        "verified": done.done,
        "identity_verified": done.identity_verified,
        "emoji": emoji_json(&done.emoji),
        // What the call leaves behind for the rest of the seed.
        "set_up": ["cross_signing", "direct_room"],
    }))
}

/// `peer <role> cross-sign`: gives the peer's user a cross-signing identity
/// that signs the peer's device, unless this device already holds the
/// identity's keys. It lasts for the seed, as `verify`'s does. Run it before
/// the other side first fetches the peer's keys (before it sends into a room
/// the two share), so that side never holds the device without the
/// identity, and an in-room request the peer sends later decrypts the
/// moment it arrives (Q247; `kyubi_e2e_peer::verify`).
async fn cross_sign(
    peer: &kyubi_e2e_peer::Peer,
    role: &str,
    password: &str,
) -> Result<Value, Failure> {
    let held = peer
        .client()
        .encryption()
        .cross_signing_status()
        .await
        .is_some_and(|s| s.has_master);
    if !held {
        peer.bootstrap_cross_signing(password)
            .await
            .map_err(|e| Failure::new(1, "Failed", e.to_string()))?;
    }
    Ok(json!({ "peer": role, "cross_signed": true, "created": !held }))
}

/// `peer <role> reset-identity`: replaces the identity `cross-sign` gave the
/// peer's user with a new one that signs the peer's device, as somebody
/// does who lost their devices (D870).
async fn reset_identity(
    peer: &kyubi_e2e_peer::Peer,
    role: &str,
    password: &str,
) -> Result<Value, Failure> {
    let reset = peer.reset_cross_signing(password).await;
    reset.map_err(|e| Failure::new(1, "Failed", e.to_string()))?;
    Ok(json!({ "peer": role, "identity_reset": true }))
}

/// The stack a peer call runs on. On the 1 MiB main thread Windows gives a
/// process, the debug build's `peer verify` died with a stack overflow once
/// the other side started SAS (CI run 49183117027), and `peer send` into an
/// encrypted room did right after `cross-sign` (CI run 49202663666, exit
/// `STATUS_STACK_OVERFLOW`); on this thread both passed. That matrix-sdk's
/// futures on those paths are what is deep is inferred, not traced. Rust's
/// spawned threads, where the T1a tests make the same calls, get 2 MiB by
/// default; this gives four times that.
const PEER_STACK: usize = 8 * 1024 * 1024;

/// Runs `work` on a thread of its own with [`PEER_STACK`], and waits for it.
fn on_peer_thread<T: Send>(work: impl FnOnce() -> T + Send) -> Result<T, Failure> {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("peer".to_owned())
            .stack_size(PEER_STACK)
            .spawn_scoped(scope, work)
            .map_err(|e| Failure::new(1, "Failed", format!("no thread for the peer: {e}")))?
            .join()
            .map_err(|_panicked| Failure::new(1, "Failed", "the peer's thread panicked"))
    })
}

/// The peer's directory, owner-only, and the lock held on it.
fn lock(dir: &Path, timeout: Duration) -> Result<std::fs::File, Failure> {
    let failed =
        |e: std::io::Error| Failure::new(1, "Failed", format!("the peer's directory: {e}"));
    std::fs::create_dir_all(dir).map_err(failed)?;
    kyubi_platform::set_owner_only(dir).map_err(failed)?;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("lock"))
        .map_err(failed)?;
    let started = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(std::fs::TryLockError::WouldBlock) if started.elapsed() < timeout => {
                crate::pause(100);
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                return Err(Failure::new(
                    1,
                    "Busy",
                    "another kyubi-ctl call holds this peer; wait for it",
                ));
            }
            Err(std::fs::TryLockError::Error(e)) => return Err(failed(e)),
        }
    }
}

/// One peer call's work, once its directory is locked: opens the peer's
/// session, syncs once and acts.
async fn act(
    seeded: &kyubi_e2e_peer::Fixture,
    user: &kyubi_e2e_peer::FixtureUser,
    call: &Call<'_>,
    target: Option<&kyubi_e2e_peer::FixtureRoom>,
    dir: &Path,
    timeout: Duration,
) -> Result<Value, Failure> {
    let needs_text = || {
        call.text
            .ok_or_else(|| Failure::new(2, "Usage", "this verb takes a text"))
    };
    let failed = |e: kyubi_e2e_peer::PeerError| Failure::new(1, "Failed", e.to_string());
    let timed_out = |e: kyubi_e2e_peer::PeerError| match e {
        kyubi_e2e_peer::PeerError::Timeout(_) => {
            Failure::new(1, "Timeout", "the text did not arrive in time")
        }
        other => failed(other),
    };
    let room = format!("room:{}", call.room.unwrap_or_default());
    let peer = kyubi_e2e_peer::Peer::open(&seeded.homeserver, &user.localpart, &user.password, dir)
        .await
        .map_err(failed)?;
    peer.sync_once().await.map_err(failed)?;
    let Some(target) = target else {
        return if call.verb == "reset-identity" {
            reset_identity(&peer, call.role, &user.password).await
        } else {
            cross_sign(&peer, call.role, &user.password).await
        };
    };
    let role_of = |sender: &str| {
        seeded
            .users
            .iter()
            .find(|(_, u)| u.user_id.as_str() == sender)
            .map_or_else(|| "user:unknown".to_owned(), |(r, _)| format!("user:{r}"))
    };
    match call.verb {
        "send" => {
            peer.send_text(&target.room_id, needs_text()?)
                .await
                .map_err(failed)?;
            Ok(json!({ "peer": call.role, "room": room, "sent": true }))
        }
        "wait" => {
            let (_, sender) = peer
                .wait_for_text(&target.room_id, needs_text()?, timeout)
                .await
                .map_err(timed_out)?;
            Ok(
                json!({ "peer": call.role, "room": room, "found": true, "from": role_of(sender.as_str()) }),
            )
        }
        "wait-file" => {
            let file = peer
                .wait_for_file(&target.room_id, needs_text()?, timeout)
                .await
                .map_err(timed_out)?;
            Ok(json!({
                "peer": call.role,
                "room": room,
                "found": true,
                "from": role_of(file.sender.as_str()),
                "name": file.name,
                "bytes": file.bytes.len(),
            }))
        }
        "pin" => {
            // The peer pins its room's message with that text
            // (`m.room.pinned_events`), as a room's moderator would.
            let (event, _) = peer
                .wait_for_text(&target.room_id, needs_text()?, timeout)
                .await
                .map_err(timed_out)?;
            let sdk_room = peer
                .client()
                .get_room(&target.room_id)
                .ok_or_else(|| Failure::new(1, "Failed", "the peer is not in the room"))?;
            sdk_room
                .pin_event(&event)
                .await
                .map_err(|e| Failure::new(1, "Failed", format!("the pin failed: {e}")))?;
            Ok(json!({ "peer": call.role, "room": room, "pinned": true }))
        }
        "thread" => {
            // A reply in the thread of the message with the root's
            // text, as a client that supports threads sends one.
            let root = call.root.unwrap_or_default();
            let (event, _) = peer
                .wait_for_text(&target.room_id, root, timeout)
                .await
                .map_err(timed_out)?;
            peer.send_thread_reply(&target.room_id, &event, needs_text()?)
                .await
                .map_err(failed)?;
            Ok(json!({ "peer": call.role, "room": room, "threaded": true }))
        }
        "react" => {
            let (event, _) = peer
                .wait_for_text(&target.room_id, needs_text()?, timeout)
                .await
                .map_err(timed_out)?;
            peer.react(&target.room_id, &event, call.key)
                .await
                .map_err(failed)?;
            Ok(json!({ "peer": call.role, "room": room, "reacted": true }))
        }
        "name" => {
            // The peer's display name in this room alone, by its own
            // membership event, as a per-room nickname is set.
            peer.set_room_display_name(&target.room_id, needs_text()?)
                .await
                .map_err(failed)?;
            Ok(json!({ "peer": call.role, "room": room, "named": true }))
        }
        "link" => {
            // A message whose HTML links another fixture room by its
            // ID, as a `matrix.to` link; its plain body names the room.
            let name = needs_text()?;
            let other = seeded.room(name).ok_or_else(|| {
                Failure::new(2, "Usage", "the fixture has no room with that name")
            })?;
            let body = format!("see {name}");
            let html = format!(
                "see <a href=\"https://matrix.to/#/{}\">{name}</a>",
                other.room_id
            );
            peer.send_html(&target.room_id, &body, &html)
                .await
                .map_err(failed)?;
            Ok(json!({ "peer": call.role, "room": room, "linked": true }))
        }
        "verify" => verify(&peer, seeded, &user.password, call, target, timeout)
            .await
            .map(|mut out| {
                out["room"] = json!(room);
                out
            }),
        "invite" => {
            let other = seeded.user(needs_text()?).ok_or_else(|| {
                Failure::new(2, "Usage", "the fixture has no user with that role")
            })?;
            peer.invite(&target.room_id, &other.user_id)
                .await
                .map_err(failed)?;
            Ok(json!({ "peer": call.role, "room": room, "invited": true }))
        }
        "leave" => {
            // The user leaves from this other client, as from another
            // device, which then logs out as after `join`.
            peer.leave(&target.room_id).await.map_err(failed)?;
            peer.logout().await.map_err(failed)?;
            Ok(json!({ "peer": call.role, "room": room, "left": true, "logged_out": true }))
        }
        _ => {
            peer.join(&target.room_id).await.map_err(failed)?;
            // The device this peer used goes, so the user keeps only
            // the devices it had (an app's, for a kyubi role), and so
            // does its saved state, which named that device.
            peer.logout().await.map_err(failed)?;
            Ok(json!({ "peer": call.role, "room": room, "joined": true, "logged_out": true }))
        }
    }
}

pub(crate) fn run(
    root: &Path,
    fixture_file: Option<&Path>,
    fixture: &str,
    call: &Call<'_>,
    timeout: Duration,
) -> Result<Value, Failure> {
    if !matches!(
        call.verb,
        "send"
            | "wait"
            | "wait-file"
            | "react"
            | "pin"
            | "invite"
            | "join"
            | "leave"
            | "link"
            | "thread"
            | "name"
            | "verify"
            | "cross-sign"
            | "reset-identity"
    ) {
        return Err(Failure::new(
            2,
            "Usage",
            "peer takes `send`, `wait`, `wait-file`, `react`, `pin`, `invite`, `join`, `leave`, `link`, `thread`, `name`, `verify`, `cross-sign` or `reset-identity`",
        ));
    }
    if call.verb == "thread" && call.root.is_none() {
        return Err(Failure::new(
            2,
            "Usage",
            "`thread` takes the root's text as `--root`",
        ));
    }
    let seeded = crate::load_fixture(fixture_file, fixture)?;
    let user = seeded
        .user(call.role)
        .ok_or_else(|| Failure::new(2, "Usage", "the fixture has no user with that role"))?;
    // Every verb but the two about the identity acts in a fixture room.
    let unknown = || Failure::new(2, "Usage", "the fixture has no room with that name");
    let target = match (call.verb, call.room) {
        ("cross-sign" | "reset-identity", None) => None,
        ("cross-sign" | "reset-identity", Some(_)) => {
            return Err(Failure::new(2, "Usage", "this verb takes no room"));
        }
        (_, Some(name)) => Some(seeded.room(name).ok_or_else(unknown)?),
        (_, None) => return Err(Failure::new(2, "Usage", "this verb takes a room")),
    };
    // Roles are letters, digits and '-', as the seeder writes them; anything
    // else never names a directory.
    if !call
        .role
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(Failure::new(
            2,
            "Usage",
            "a role is letters, digits, '-' and '_'",
        ));
    }
    let dir = root.join("peers").join(call.role);
    let held = lock(&dir, timeout)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| Failure::new(1, "Failed", format!("no async runtime: {e}")))?;
    let out = on_peer_thread(|| runtime.block_on(act(&seeded, user, call, target, &dir, timeout)))
        .and_then(|out| out);
    // The client and its SQLite handles close with the runtime, before
    // anything in the directory is removed.
    drop(runtime);
    if matches!(call.verb, "join" | "leave") && out.is_ok() {
        // The device is gone, so its session goes, under the lock: the next
        // call for this peer finds no session, clears whatever store is
        // left and logs in afresh.
        std::fs::remove_file(dir.join("session.json")).map_err(|e| {
            Failure::new(
                1,
                "Failed",
                format!("could not remove the peer's session: {e}"),
            )
        })?;
        let _gone = std::fs::remove_dir_all(dir.join("store"));
    }
    drop(held);
    out
}
