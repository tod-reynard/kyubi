// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the edges of `kyubi_core::account_state` that the user and the
//! actor's own events take (component 18 of verification.md, AS-9 to
//! AS-15), kept here because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell))
//! and this crate's actor is to take them. Each table is written from
//! accounts-and-crypto.md's States diagram and from section 18's prose,
//! apart from the specification. No actor steps these edges yet.

use kyubi_core::account_state::{
    AccountState, BridgeReport, SignInAgain, SyncReport, after_bridge, after_pause, after_resume,
    after_server_check, after_sign_in, after_stop, after_sync, after_sync_response,
    after_unknown_token, after_unlock, at_restore, sign_in_again,
};
use kyubi_core::egress::NetworkPolicy;

const STATES: [AccountState; 11] = [
    AccountState::Locked,
    AccountState::Starting,
    AccountState::WaitingForTor,
    AccountState::Syncing,
    AccountState::Offline,
    AccountState::Error,
    AccountState::Paused,
    AccountState::Unsupported,
    AccountState::SoftLoggedOut,
    AccountState::SignedOut,
    AccountState::Stopped,
];

const POLICIES: [NetworkPolicy; 4] = [
    NetworkPolicy::Tor,
    NetworkPolicy::TorExternal,
    NetworkPolicy::Proxy,
    NetworkPolicy::Direct,
];

const REPORTS: [SyncReport; 5] = [
    SyncReport::Idle,
    SyncReport::Running,
    SyncReport::Offline,
    SyncReport::Error,
    SyncReport::Terminated,
];

/// The states in which an account syncs or sends, or is about to (AS-2),
/// listed here apart from the specification.
fn live(state: AccountState) -> bool {
    matches!(
        state,
        AccountState::Starting
            | AccountState::WaitingForTor
            | AccountState::Syncing
            | AccountState::Offline
            | AccountState::Error
    )
}

fn signed_out(state: AccountState) -> bool {
    matches!(state, AccountState::SoftLoggedOut | AccountState::SignedOut)
}

/// One event of the wider machine, for the runs below.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Edge {
    Sync(SyncReport),
    Response,
    Token(bool),
    Stop,
    Unlocked,
    Bridge(NetworkPolicy, BridgeReport),
    Pause,
    Resume(bool),
    ServerCheck(bool),
    SignedIn(bool),
}

fn step(state: AccountState, edge: Edge) -> AccountState {
    match edge {
        Edge::Sync(report) => after_sync(state, report),
        Edge::Response => after_sync_response(state),
        Edge::Token(soft_logout) => after_unknown_token(state, soft_logout),
        Edge::Stop => after_stop(state),
        Edge::Unlocked => after_unlock(state),
        Edge::Bridge(policy, report) => after_bridge(state, policy, report),
        Edge::Pause => after_pause(state),
        Edge::Resume(keys) => after_resume(state, keys),
        Edge::ServerCheck(supported) => after_server_check(state, supported),
        Edge::SignedIn(same_device) => after_sign_in(state, same_device),
    }
}

/// Every edge, with the bridge reports of the policies given.
fn edges(policies: &[NetworkPolicy]) -> Vec<Edge> {
    let mut all: Vec<Edge> = REPORTS.into_iter().map(Edge::Sync).collect();
    all.extend([
        Edge::Response,
        Edge::Token(true),
        Edge::Token(false),
        Edge::Stop,
        Edge::Unlocked,
        Edge::Pause,
        Edge::Resume(true),
        Edge::Resume(false),
        Edge::ServerCheck(true),
        Edge::ServerCheck(false),
        Edge::SignedIn(true),
        Edge::SignedIn(false),
    ]);
    for policy in policies {
        all.push(Edge::Bridge(*policy, BridgeReport::Down));
        all.push(Edge::Bridge(*policy, BridgeReport::Ready));
    }
    all
}

/// Whether an edge is one of the user's three that may start an account.
fn users_start(edge: Edge) -> bool {
    matches!(edge, Edge::Unlocked | Edge::Resume(_) | Edge::SignedIn(_))
}

/// What a walk of the runs hands to its caller: the run so far, the state
/// before its last edge, that edge and the state after it.
type Visit<'a> = dyn FnMut(&[Edge], AccountState, Edge, AccountState) + 'a;

/// Calls `visit` with every run of up to `depth` edges from `state`.
fn runs(
    state: AccountState,
    all: &[Edge],
    depth: usize,
    path: &mut Vec<Edge>,
    visit: &mut Visit<'_>,
) {
    if depth == 0 {
        return;
    }
    for edge in all {
        let next = step(state, *edge);
        path.push(*edge);
        visit(path, state, *edge, next);
        runs(next, all, depth - 1, path, visit);
        path.pop();
    }
}

/// AS-9: a registry entry that is not enabled starts paused, whatever its
/// keys; an enabled one starts locked without its keys and starting with
/// them.
#[test]
fn as9_an_account_starts_paused_locked_or_starting() {
    assert_eq!(at_restore(false, false), AccountState::Paused);
    assert_eq!(at_restore(false, true), AccountState::Paused);
    assert_eq!(at_restore(true, false), AccountState::Locked);
    assert_eq!(at_restore(true, true), AccountState::Starting);
}

/// AS-10: an unlock starts a locked account and changes no other state.
#[test]
fn as10_an_unlock_moves_only_a_locked_account() {
    for state in STATES {
        let want = if state == AccountState::Locked {
            AccountState::Starting
        } else {
            state
        };
        assert_eq!(after_unlock(state), want, "{state:?}");
    }
}

/// AS-11: only a `tor` account is moved by a bridge report. `Down` sends
/// the five states that sync or send to `WaitingForTor`, `Ready` sends
/// `WaitingForTor` to `Starting`, and nothing else changes.
#[test]
fn as11_bridge_reports_move_only_a_tor_account() {
    for state in STATES {
        for policy in POLICIES {
            let down = after_bridge(state, policy, BridgeReport::Down);
            let ready = after_bridge(state, policy, BridgeReport::Ready);
            if policy == NetworkPolicy::Tor {
                let want_down = if live(state) {
                    AccountState::WaitingForTor
                } else {
                    state
                };
                let want_ready = if state == AccountState::WaitingForTor {
                    AccountState::Starting
                } else {
                    state
                };
                assert_eq!(down, want_down, "{state:?} down");
                assert_eq!(ready, want_ready, "{state:?} ready");
                assert!(
                    !matches!(
                        down,
                        AccountState::Starting
                            | AccountState::Syncing
                            | AccountState::Offline
                            | AccountState::Error
                    ),
                    "{state:?}: a tor account whose bridge is down reaches nothing"
                );
            } else {
                assert_eq!(down, state, "{state:?} under {policy:?}");
                assert_eq!(ready, state, "{state:?} under {policy:?}");
            }
            assert_eq!(
                live(down),
                live(state),
                "{state:?}: no report starts or stops"
            );
            assert_eq!(
                live(ready),
                live(state),
                "{state:?}: no report starts or stops"
            );
        }
    }
}

/// AS-12: a pause gives `Paused`, except for a signed-out account, and
/// never a state that syncs or sends; a resume moves a paused account
/// alone, to `Starting` with its keys and to `Locked` without them.
#[test]
fn as12_pause_and_resume() {
    for state in STATES {
        let paused = after_pause(state);
        if signed_out(state) {
            assert_eq!(paused, state, "{state:?}: a pause does not hide a sign-out");
        } else {
            assert_eq!(paused, AccountState::Paused, "{state:?}");
        }
        assert!(!live(paused), "{state:?}: a paused account sends nothing");
        for keys in [false, true] {
            let resumed = after_resume(state, keys);
            if state == AccountState::Paused {
                assert_eq!(resumed, at_restore(true, keys), "resume with keys={keys}");
            } else {
                assert_eq!(
                    resumed, state,
                    "{state:?}: a resume moves a paused account alone"
                );
            }
        }
    }
    assert_eq!(
        after_resume(AccountState::Paused, true),
        AccountState::Starting
    );
    assert_eq!(
        after_resume(AccountState::Paused, false),
        AccountState::Locked
    );
}

/// AS-13: a server without what kyubi requires makes an account that syncs
/// or sends `Unsupported`; every other state, and every answer that the
/// server has it, changes nothing.
#[test]
fn as13_an_unsupported_server_stops_an_account_that_syncs_or_sends() {
    for state in STATES {
        assert_eq!(
            after_server_check(state, true),
            state,
            "{state:?} supported"
        );
        let want = if live(state) {
            AccountState::Unsupported
        } else {
            state
        };
        let got = after_server_check(state, false);
        assert_eq!(got, want, "{state:?} unsupported");
        assert!(!live(got), "{state:?}");
    }
}

/// AS-14: the table of who signs in again, written from the diagram's two
/// edges and from the "log in again" action of a locked account.
#[test]
fn as14_who_signs_in_again() {
    for state in STATES {
        for same_device in [false, true] {
            let want = match (state, same_device) {
                (AccountState::SoftLoggedOut, true) => SignInAgain::Resumes,
                (AccountState::SignedOut | AccountState::Locked, _) => SignInAgain::Replaces,
                _ => SignInAgain::Refused,
            };
            assert_eq!(
                sign_in_again(state, same_device),
                want,
                "{state:?} {same_device}"
            );
            let next = after_sign_in(state, same_device);
            if want == SignInAgain::Refused {
                assert_eq!(next, state, "{state:?}: a refused login changes nothing");
            } else {
                assert_eq!(next, AccountState::Starting, "{state:?}");
            }
            if live(state) {
                assert_eq!(want, SignInAgain::Refused, "{state:?} is signed in already");
            }
        }
    }
}

/// AS-15: over every run of four edges from every state, only the user's
/// unlock, resume and login lead from a state that does not sync or send
/// to one that does, each from its own states and always to `Starting`; a
/// signed-out account leaves the signed-out states only by a login; and a
/// paused account leaves `Paused` only by a resume, a rejected token or a
/// stop.
#[test]
fn as15_only_the_user_starts_an_account() {
    let all = edges(&POLICIES);
    let mut steps = 0_u32;
    for start in STATES {
        runs(
            start,
            &all,
            4,
            &mut Vec::new(),
            &mut |path, state, edge, next| {
                steps += 1;
                if !live(state) && live(next) {
                    assert!(users_start(edge), "{path:?} from {start:?}");
                    assert_eq!(next, AccountState::Starting, "{path:?} from {start:?}");
                    match edge {
                        Edge::Unlocked => assert_eq!(state, AccountState::Locked),
                        Edge::Resume(keys) => assert!(keys && state == AccountState::Paused),
                        _ => assert!(
                            signed_out(state) || state == AccountState::Locked,
                            "{path:?} from {start:?}"
                        ),
                    }
                }
                if signed_out(state) && !matches!(edge, Edge::SignedIn(_)) {
                    assert!(signed_out(next), "{path:?} from {start:?}");
                }
                if state == AccountState::Paused && next != AccountState::Paused {
                    assert!(
                        matches!(edge, Edge::Resume(_) | Edge::Token(_) | Edge::Stop),
                        "{path:?} from {start:?}"
                    );
                }
                // D107: only a sync response ends an outage, and a Tor
                // account waiting for its bridge hears neither a report nor
                // a response.
                if matches!(state, AccountState::Offline | AccountState::Error)
                    && next == AccountState::Syncing
                {
                    assert_eq!(edge, Edge::Response, "{path:?} from {start:?}");
                }
                if state == AccountState::WaitingForTor
                    && matches!(edge, Edge::Sync(_) | Edge::Response)
                {
                    assert_eq!(next, state, "{path:?} from {start:?}");
                }
            },
        );
    }
    assert!(steps > 3_000_000, "the runs were walked: {steps}");
}

/// AS-15: a run that holds none of the user's three starts never starts an
/// account that does not sync or send.
#[test]
fn as15_a_run_without_the_user_never_starts() {
    let all: Vec<Edge> = edges(&POLICIES)
        .into_iter()
        .filter(|edge| !users_start(*edge))
        .collect();
    for start in STATES.into_iter().filter(|state| !live(*state)) {
        runs(start, &all, 4, &mut Vec::new(), &mut |path, _, _, next| {
            assert!(!live(next), "{path:?} from {start:?}");
        });
    }
}

/// AS-15: under a policy other than `tor`, an account that starts where
/// AS-9 says never waits for Tor, over every run of four edges.
#[test]
fn as15_only_a_tor_account_waits_for_tor() {
    let others = [
        NetworkPolicy::TorExternal,
        NetworkPolicy::Proxy,
        NetworkPolicy::Direct,
    ];
    let all = edges(&others);
    for start in [
        at_restore(false, true),
        at_restore(true, false),
        at_restore(true, true),
    ] {
        runs(start, &all, 4, &mut Vec::new(), &mut |path, _, _, next| {
            assert_ne!(next, AccountState::WaitingForTor, "{path:?} from {start:?}");
        });
    }
}

/// The module's rule for a step that answers `Starting`: asked next with
/// the gate's state, a `tor` account whose bridge is down waits, and with
/// the service's own state after the bridge is ready it is `Syncing` again
/// without a new report of the service.
#[test]
fn a_tor_account_passes_through_its_bridge_on_every_start() {
    let tor = NetworkPolicy::Tor;
    let started = after_resume(AccountState::Paused, true);
    assert_eq!(started, AccountState::Starting);
    let waiting = after_bridge(started, tor, BridgeReport::Down);
    assert_eq!(waiting, AccountState::WaitingForTor);
    let ready = after_bridge(waiting, tor, BridgeReport::Ready);
    assert_eq!(ready, AccountState::Starting);
    // The gate closed again before the step was taken: asked with the
    // gate's state now, the account waits again.
    assert_eq!(
        after_bridge(ready, tor, BridgeReport::Down),
        AccountState::WaitingForTor
    );
    // A helper that came back on its old port: the service still runs and
    // reports nothing new, so the actor reads its state again.
    let syncing = after_sync(ready, SyncReport::Running);
    assert_eq!(syncing, AccountState::Syncing);
    let lost = after_bridge(syncing, tor, BridgeReport::Down);
    let back = after_bridge(lost, tor, BridgeReport::Ready);
    assert_eq!(after_sync(back, SyncReport::Running), AccountState::Syncing);
}

/// Late events change nothing: an unlock, a resume, a bridge report and a
/// server's answer that arrive after a sign-out or a stop leave the state
/// as it is.
#[test]
fn late_events_start_nothing() {
    for state in [
        AccountState::SoftLoggedOut,
        AccountState::SignedOut,
        AccountState::Stopped,
    ] {
        assert_eq!(after_unlock(state), state);
        assert_eq!(after_resume(state, true), state);
        assert_eq!(after_server_check(state, false), state);
        for report in [BridgeReport::Down, BridgeReport::Ready] {
            assert_eq!(after_bridge(state, NetworkPolicy::Tor, report), state);
        }
    }
}
