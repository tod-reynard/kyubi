// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi_core::network::policy_check` under
//! `network.tor.detect_environment` (component 13 of verification.md, NP-9),
//! kept here because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! The account's client is built only after `policy_check` allows it
//! (`kyubi_matrix::account`), so this crate is its caller. The rule the
//! answers are compared with is written apart from the core's: the system
//! kyubi runs on is the one the markers name while detection is on and a
//! plain one while it is off, and NP-5 is then read off that system.

use kyubi_core::egress::NetworkPolicy;
use kyubi_core::network::{Environment, UrlParts, env_in_force, policy_check};

const POLICIES: [NetworkPolicy; 4] = [
    NetworkPolicy::Tor,
    NetworkPolicy::TorExternal,
    NetworkPolicy::Proxy,
    NetworkPolicy::Direct,
];

const SYSTEMS: [Environment; 3] = [Environment::Plain, Environment::Tails, Environment::Whonix];

fn url(scheme: &str, host: &str, port: Option<u16>) -> UrlParts {
    UrlParts {
        scheme: scheme.to_owned(),
        host: host.to_owned(),
        port,
    }
}

/// NP-9: with detection off every answer is the one for a plain system,
/// whatever the markers say, and with it on the markers decide as NP-5 says.
#[test]
fn np9_the_markers_count_only_while_detection_is_on() {
    // Each homeserver with whether it is an onion service.
    let homeservers = [
        (url("https", "example.org", None), false),
        (url("http", "abcdefghijklmnop.onion", None), true),
    ];
    let socks = url("socks5h", "127.0.0.1", Some(9050));
    for (homeserver, onion) in &homeservers {
        let onion = *onion;
        for policy in POLICIES {
            for default_policy in POLICIES {
                for require_tor in [false, true] {
                    for env in SYSTEMS {
                        for detect in [false, true] {
                            let answer = policy_check(
                                homeserver,
                                policy,
                                Some(&socks),
                                require_tor,
                                env,
                                detect,
                                default_policy,
                                &[],
                            );
                            // The rule, written apart.
                            let special = detect && env != Environment::Plain;
                            let tor_only = onion || require_tor;
                            assert_eq!(answer.allowed.tor, !special);
                            assert!(answer.allowed.tor_external);
                            assert_eq!(answer.allowed.proxy, !tor_only);
                            assert_eq!(answer.allowed.direct, !tor_only);
                            assert_eq!(
                                answer.refusals.tor_over_tor,
                                special && policy == NetworkPolicy::Tor
                            );
                            let default_allowed = match default_policy {
                                NetworkPolicy::Tor => !special,
                                NetworkPolicy::TorExternal => true,
                                NetworkPolicy::Proxy | NetworkPolicy::Direct => !tor_only,
                            };
                            let preselected = if special {
                                NetworkPolicy::TorExternal
                            } else if default_allowed {
                                default_policy
                            } else {
                                NetworkPolicy::Tor
                            };
                            assert_eq!(answer.preselection, preselected);

                            // Off is a plain system under either value.
                            if !detect {
                                for plain_detect in [false, true] {
                                    let plain = policy_check(
                                        homeserver,
                                        policy,
                                        Some(&socks),
                                        require_tor,
                                        Environment::Plain,
                                        plain_detect,
                                        default_policy,
                                        &[],
                                    );
                                    assert_eq!(answer, plain);
                                }
                            }
                            // The same answer to any other code that asks.
                            let system = env_in_force(env, detect);
                            assert_eq!(system != Environment::Plain, special);
                            if detect {
                                assert_eq!(system, env);
                            }
                        }
                    }
                }
            }
        }
    }
}

/// NP-9: on Tails with detection off a `tor` account may start, which with
/// detection on is refused as Tor over Tor; nothing else of the answer
/// moves.
#[test]
fn np9_detection_off_allows_the_tor_policy_on_tails() {
    let homeserver = url("https", "example.org", None);
    let on = policy_check(
        &homeserver,
        NetworkPolicy::Tor,
        None,
        false,
        Environment::Tails,
        true,
        NetworkPolicy::Direct,
        &[],
    );
    assert!(!on.may_start);
    assert!(on.refusals.tor_over_tor);
    assert_eq!(on.preselection, NetworkPolicy::TorExternal);

    let off = policy_check(
        &homeserver,
        NetworkPolicy::Tor,
        None,
        false,
        Environment::Tails,
        false,
        NetworkPolicy::Direct,
        &[],
    );
    assert!(off.may_start);
    assert!(!off.refusals.tor_over_tor);
    assert_eq!(off.preselection, NetworkPolicy::Direct);
    assert_eq!(off.homeserver_accepted, on.homeserver_accepted);
}
