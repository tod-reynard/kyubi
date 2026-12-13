// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T1a: the harness's own tools against the throwaway tuwunel
//! ([testing-and-automation.md](../../../docs/testing-and-automation.md#test-account-control)).
//! `kyubi-ctl fixture load --seed` seeds the `rooms` scenario
//! (`e2e/scenarios/rooms.toml`) beside the default one `just e2e` seeded,
//! and `kyubi-ctl peer` keeps a peer's device in its peer store between
//! calls.
//!
//! Like the rest of T1a these are `#[ignore]`d. `just e2e` runs them with
//! the fixture in `KYUBI_E2E_FIXTURE` and the `kyubi-ctl` binary, which
//! `cargo nextest run --workspace` builds for `kyubi-ctl`'s own tests, in
//! `KYUBI_E2E_CTL`. Without either a test fails; it never passes vacuously.
//! Each test seeds its own copy of `rooms`, under its own run ID, into a
//! fixture file of its own, so no other test's users or rooms change.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use kyubi_e2e_peer::{Fixture, Peer};
use matrix_sdk::RoomState;
use serde_json::Value;

fn fixture_path() -> PathBuf {
    std::env::var_os("KYUBI_E2E_FIXTURE")
        .map(PathBuf::from)
        .expect("KYUBI_E2E_FIXTURE should name the fixture file `just e2e` wrote")
}

fn ctl_exe() -> PathBuf {
    std::env::var_os("KYUBI_E2E_CTL")
        .map(PathBuf::from)
        .expect("KYUBI_E2E_CTL should name the kyubi-ctl binary `just e2e` built")
}

/// Runs `kyubi-ctl` and returns its exit code and its JSON answer.
fn ctl(args: &[&str]) -> (i32, Value) {
    let out = Command::new(ctl_exe())
        .args(args)
        .output()
        .expect("kyubi-ctl should start");
    let text = String::from_utf8_lossy(&out.stdout);
    let answer = serde_json::from_str::<Value>(text.trim());
    assert!(
        answer.is_ok(),
        "kyubi-ctl {args:?} answered no JSON: {text}; stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    (
        out.status.code().unwrap_or(-1),
        answer.expect("the answer is JSON"),
    )
}

/// A copy of the run's fixture in a directory of the test's own, so the
/// seed writes over the copy and never over the file other tests read.
fn fixture_copy(test: &str) -> (PathBuf, Fixture) {
    let running = Fixture::load(&fixture_path()).expect("the fixture file should load");
    let dir = std::env::temp_dir().join(format!("kyubi-e2e-{test}-{}", running.run_id));
    let _gone = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the test's directory");
    let copy = dir.join("fixture.json");
    std::fs::copy(fixture_path(), &copy).expect("the fixture copies");
    (copy, running)
}

/// Seeds `rooms` through `kyubi-ctl fixture load --seed` into `file` and
/// returns its answer and the fixture it wrote.
fn seed_rooms(file: &Path) -> (Value, Fixture) {
    let file_arg = file.to_str().expect("a UTF-8 temporary path");
    let (code, answer) = ctl(&[
        "--fixture-file",
        file_arg,
        "fixture",
        "load",
        "rooms",
        "--seed",
    ]);
    assert_eq!(code, 0, "{answer}");
    let seeded = Fixture::load(file).expect("the seeded fixture file should load");
    (answer, seeded)
}

/// `fixture load rooms --seed` seeds the scenario on the running stack
/// under a run ID of its own, answers by alias only, and leaves direct
/// rooms, an encrypted room, a room of 500 messages and a pending invite,
/// as kyubi-a's own client sees them. A second `fixture load rooms` without
/// `--seed` then only checks.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver and kyubi-ctl; run it through `just e2e`"]
async fn fixture_load_seeds_the_rooms_scenario_beside_the_running_one() {
    let (file, running) = fixture_copy("load");
    let (answer, seeded) = seed_rooms(&file);

    assert_eq!(answer["scenario"], "rooms", "{answer}");
    assert_eq!(answer["seeded"], true, "{answer}");
    assert_eq!(seeded.scenario, "rooms");
    assert_ne!(seeded.run_id, running.run_id, "a new seed has a new run ID");
    assert_eq!(seeded.homeserver, running.homeserver);
    // The answer names users and rooms by alias: no password, recovery key,
    // user ID, room ID or server name.
    let text = answer.to_string();
    for user in seeded.users.values() {
        assert!(!text.contains(&user.password), "{text}");
        assert!(!text.contains(user.user_id.as_str()), "{text}");
        if let Some(key) = &user.recovery_key {
            assert!(!text.contains(key.as_str()), "{text}");
        }
    }
    for room in seeded.rooms.values() {
        assert!(!text.contains(room.room_id.as_str()), "{text}");
    }
    assert!(
        !text.contains("hs.test") && !text.contains("127.0.0.1"),
        "{text}"
    );
    let refs: Vec<&str> = answer["rooms"]
        .as_array()
        .expect("the answer lists rooms")
        .iter()
        .filter_map(|r| r["ref"].as_str())
        .collect();
    for room in [
        "room:chat",
        "room:note",
        "room:secrets",
        "room:history",
        "room:invitation",
    ] {
        assert!(refs.contains(&room), "{answer}");
    }

    let room = |name: &str| {
        seeded
            .room(name)
            .unwrap_or_else(|| panic!("the fixture has {name}"))
            .clone()
    };
    assert!(room("chat").direct && room("chat").encrypted);
    assert!(room("secrets").encrypted && !room("secrets").direct);
    assert_eq!(room("invitation").invited, ["kyubi-a"]);
    assert_eq!(room("invitation").joined, ["peer-b"]);
    assert!(
        seeded.users["kyubi-a"].recovery_key.is_some(),
        "kyubi-a has recovery"
    );

    // What kyubi-a's own client sees.
    let user = &seeded.users["kyubi-a"];
    let kyubi_a = Peer::login(&seeded.homeserver, &user.localpart, &user.password, None)
        .await
        .expect("kyubi-a logs in");
    kyubi_a.sync_once().await.expect("kyubi-a syncs");
    let client = kyubi_a.client();
    let chat = client
        .get_room(&room("chat").room_id)
        .expect("kyubi-a knows chat");
    assert_eq!(chat.state(), RoomState::Joined);
    assert!(
        chat.is_direct().await.expect("is_direct reads"),
        "chat is in kyubi-a's m.direct"
    );
    assert!(
        chat.latest_encryption_state()
            .await
            .expect("the encryption state reads")
            .is_encrypted()
    );
    let secrets = client
        .get_room(&room("secrets").room_id)
        .expect("kyubi-a knows secrets");
    assert_eq!(secrets.state(), RoomState::Joined);
    assert!(
        secrets
            .latest_encryption_state()
            .await
            .expect("the encryption state reads")
            .is_encrypted()
    );
    assert!(!secrets.is_direct().await.expect("is_direct reads"));
    let invitation = client
        .get_room(&room("invitation").room_id)
        .expect("kyubi-a knows its invite");
    assert_eq!(invitation.state(), RoomState::Invited);
    assert_eq!(
        kyubi_a
            .count_texts(&room("history").room_id, "history message ")
            .await
            .expect("kyubi-a pages history"),
        500
    );
    // kyubi-b is not in kyubi-a's direct room.
    assert!(client.get_room(&room("note").room_id).is_none());
    kyubi_a.logout().await.expect("kyubi-a logs out");

    // Without --seed, `load` checks the file and seeds nothing.
    let file_arg = file.to_str().expect("a UTF-8 temporary path");
    let (code, checked) = ctl(&["--fixture-file", file_arg, "fixture", "load", "rooms"]);
    assert_eq!(code, 0, "{checked}");
    assert_eq!(checked["seeded"], false, "{checked}");
    assert_eq!(checked["run_id"], seeded.run_id.as_str(), "{checked}");
    let (code, other) = ctl(&["--fixture-file", file_arg, "fixture", "load", "default"]);
    assert_eq!(code, 3, "the file now holds rooms, not default: {other}");
    assert_eq!(other["error"]["kind"], "NoHarness", "{other}");

    let _gone = std::fs::remove_dir_all(file.parent().expect("the test's directory"));
}

/// Where `kyubi-ctl --fixture <f> --instance <i>` keeps that instance's
/// root: `<per-user local data>/kyubi-ctl/fixtures/<worktree hash>/<f>-<i>`,
/// as the `directories` crate places it for kyubi-ctl.
fn instance_root(fixture: &str, instance: &str) -> PathBuf {
    let data = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    }
    .expect("a per-user data directory");
    data.join("kyubi-ctl")
        .join("fixtures")
        .join(kyubi_e2e_peer::worktree_hash())
        .join(format!("{fixture}-{instance}"))
}

/// A peer driven through `kyubi-ctl peer` keeps one device across calls in
/// its peer store (`<root>/peers/<role>/`), and a call that finds the
/// store locked waits and then fails with `Busy` instead of opening it a
/// second time.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver and kyubi-ctl; run it through `just e2e`"]
async fn the_peer_store_keeps_one_device_between_calls() {
    let (file, _running) = fixture_copy("store");
    let (_answer, seeded) = seed_rooms(&file);
    let instance = format!("store-{}", seeded.run_id);
    let root = instance_root("rooms", &instance);
    let file_arg = file.to_str().expect("a UTF-8 temporary path");
    let peer = |verb: &str, text: &str, timeout: &str| {
        ctl(&[
            "--fixture-file",
            file_arg,
            "--fixture",
            "rooms",
            "--instance",
            &instance,
            "peer",
            "peer-a",
            verb,
            "history",
            text,
            "--timeout",
            timeout,
        ])
    };

    let (code, sent) = peer("send", "from the store, once", "60s");
    assert_eq!(code, 0, "{sent}");
    assert_eq!(sent["sent"], true, "{sent}");
    let store = root.join("peers").join("peer-a");
    assert!(
        store.join("session.json").is_file(),
        "the first call saved the peer's session in its store"
    );
    let (code, sent) = peer("send", "from the store, twice", "60s");
    assert_eq!(code, 0, "{sent}");

    // While another holder has the lock, a call waits out its timeout and
    // fails with Busy.
    let lock = std::fs::OpenOptions::new()
        .write(true)
        .open(store.join("lock"))
        .expect("the peer's lock file exists");
    lock.try_lock().expect("the test takes the free lock");
    let (code, busy) = peer("send", "never sent", "1s");
    assert_eq!(code, 1, "{busy}");
    assert_eq!(busy["error"]["kind"], "Busy", "{busy}");
    lock.unlock().expect("the test releases the lock");
    drop(lock);

    let (code, found) = peer("wait", "from the store, twice", "60s");
    assert_eq!(code, 0, "{found}");
    assert_eq!(found["found"], true, "{found}");
    assert_eq!(found["from"], "user:peer-a", "{found}");

    // Three calls, one device: the seeding session logged out, so peer-a's
    // devices are the store's and this check's own.
    let user = &seeded.users["peer-a"];
    let check = Peer::login(&seeded.homeserver, &user.localpart, &user.password, None)
        .await
        .expect("peer-a logs in to check");
    let devices = check
        .client()
        .devices()
        .await
        .expect("the device list reads")
        .devices;
    assert_eq!(
        devices.len(),
        2,
        "the store's device and the check's: the calls shared one device"
    );
    check.logout().await.expect("the check logs out");
    // "never sent" never reached the room.
    let texts = tokio::time::timeout(Duration::from_secs(60), async {
        let reader = &seeded.users["kyubi-a"];
        let kyubi_a = Peer::login(
            &seeded.homeserver,
            &reader.localpart,
            &reader.password,
            None,
        )
        .await
        .expect("kyubi-a logs in");
        kyubi_a.sync_once().await.expect("kyubi-a syncs");
        let never = kyubi_a
            .count_texts(&seeded.rooms["history"].room_id, "never sent")
            .await
            .expect("kyubi-a pages history");
        kyubi_a.logout().await.expect("kyubi-a logs out");
        never
    })
    .await;
    assert_eq!(texts.ok(), Some(0), "the busy call sent nothing");

    let _gone = std::fs::remove_dir_all(&root);
    let _gone = std::fs::remove_dir_all(file.parent().expect("the test's directory"));
}
