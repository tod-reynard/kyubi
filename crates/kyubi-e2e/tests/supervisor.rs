// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi_net::tor::Supervisor` when the helper dies
//! ([privacy-and-security.md, Restart](../../../docs/privacy-and-security.md#restart)),
//! with the fake helper `kyubi-fake-tor` (D44, D45): it never starts arti.
//! The decisions are `kyubi-core`'s `restart_step` (RS-1 to RS-6); these
//! tests check that the supervisor carries them out: gates close on an exit,
//! a new instance is spawned with the old port as its hint and given its
//! `configure` and every `add_client` again, gates reopen on the new port
//! only, and five quick exits make it give up.

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use kyubi_net::tor::{HelperCommand, Hop, Supervisor, TorConfig, TorDirs, TorStatus};

fn supervisor(name: &str, extra: &[&str]) -> Supervisor {
    let dir = std::env::temp_dir().join(format!("kyubi-supervisor-{name}"));
    let extra = extra.iter().map(OsString::from).collect();
    Supervisor::start(
        HelperCommand::harness(PathBuf::from(env!("CARGO_BIN_EXE_kyubi-fake-tor")), extra),
        TorDirs {
            state: dir.join("state"),
            cache: dir.join("cache"),
        },
        TorConfig::default(),
        // Gates open at once (TM-10 with a bound of 0).
        0,
    )
}

/// The helper exits once after ready and comes back on another port: the
/// lease's old gate stays shut, and the new access is on the new port.
#[tokio::test(flavor = "multi_thread")]
async fn a_helper_that_moves_ports_reopens_only_new_clients() {
    let sup = supervisor(
        "moves",
        &[
            "--report-port",
            "40001",
            "--exit-after-ready-ms",
            "300",
            "--exit-only-first",
            "--move-port",
        ],
    );
    let lease = sup.lease().expect("randomness");
    let first = tokio::time::timeout(Duration::from_secs(10), lease.ready())
        .await
        .expect("the first instance is ready")
        .expect("available");
    assert_eq!(first.endpoint.port(), 40001);
    assert!(first.gate.is_open());

    // The first instance exits; the second reports 40002 after a 1 s backoff.
    let second = tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            if let Some(access) = lease.access()
                && access.endpoint.port() != 40001
            {
                return access;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("a second instance becomes ready on a new port");
    assert_eq!(second.endpoint.port(), 40002);
    assert!(second.gate.is_open(), "the new client's gate is open");
    assert!(
        !first.gate.is_open(),
        "a client built for the old port stays shut"
    );
    assert_eq!(sup.status(), TorStatus::Ready { port: 40002 });
}

/// Five exits soon after ready make the supervisor give up, and say the
/// Tor component may be out of date (RS-3); every gate is shut.
#[tokio::test(flavor = "multi_thread")]
async fn five_quick_exits_give_up() {
    let sup = supervisor(
        "gives-up",
        &["--report-port", "40011", "--exit-after-ready-ms", "100"],
    );
    let lease = sup.lease().expect("randomness");
    // Each instance is ready before it exits, which ends the run of
    // consecutive restarts (RS-2), so every backoff is 1 s.
    let gave_up = tokio::time::timeout(Duration::from_secs(40), async {
        loop {
            if let TorStatus::GaveUp { maybe_outdated } = sup.status() {
                return maybe_outdated;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("the supervisor gives up within 40 s");
    assert!(
        gave_up,
        "code 1 soon after ready reads as an outdated helper"
    );
    assert!(lease.access().is_none(), "no gate is open after giving up");
    assert!(matches!(
        lease.ready().await,
        Err(kyubi_net::tor::TorUnavailable::GaveUp)
    ));
}

/// A helper binary that cannot be started is fed as a failed spawn (RS-7):
/// five failures give up like five exits, with the backoff doubling (1, 2,
/// 4 and 8 s, as nothing became ready in between), and the supervisor never
/// calls the Tor component out of date, which is the reading of exit code 1
/// alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_helper_that_cannot_start_gives_up_without_blaming_its_version() {
    let dir = std::env::temp_dir().join("kyubi-supervisor-no-binary");
    let sup = Supervisor::start(
        HelperCommand::harness(dir.join("no-such-helper.exe"), Vec::new()),
        TorDirs {
            state: dir.join("state"),
            cache: dir.join("cache"),
        },
        TorConfig::default(),
        0,
    );
    let lease = sup.lease().expect("randomness");
    let gave_up = tokio::time::timeout(Duration::from_secs(40), async {
        loop {
            if let TorStatus::GaveUp { maybe_outdated } = sup.status() {
                return maybe_outdated;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("the supervisor gives up within 40 s");
    assert!(!gave_up, "a failed spawn is not an outdated helper");
    assert!(lease.access().is_none(), "no gate is open after giving up");
}

/// The helper's answer about circuits reaches the account that asked, and a
/// question that the helper never answers ends with the helper.
#[tokio::test(flavor = "multi_thread")]
async fn a_question_about_circuits_is_answered_or_ends_with_the_helper() {
    let limit = Duration::from_secs(10);
    let sup = supervisor(
        "circuits",
        &[
            "--report-port",
            "40021",
            "--circuit-through",
            "192.0.2.1,192.0.2.2",
        ],
    );
    let lease = sup.lease().expect("randomness");
    let _access = lease.ready().await.expect("available");
    let circuits = tokio::time::timeout(limit, lease.circuits())
        .await
        .expect("in time")
        .expect("an answer");
    let relay = |last: u8| Hop::Relay {
        addresses: vec![[192, 0, 2, last].into()],
    };
    assert_eq!(circuits, [[relay(1), relay(2)]]);

    let sup = supervisor(
        "circuits-silent",
        &[
            "--report-port",
            "40022",
            "--exit-after-ready-ms",
            "1000",
            "--exit-only-first",
        ],
    );
    let lease = sup.lease().expect("randomness");
    let _access = lease.ready().await.expect("available");
    tokio::time::timeout(limit, lease.circuits())
        .await
        .expect("it ends with the helper")
        .expect_err("nobody answered");
}
