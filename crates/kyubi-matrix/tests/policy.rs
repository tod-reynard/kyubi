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
//! plain one while it is off, and NP-5 is then read off that system. And of
//! onion homeservers written with a dot after them (NP-10, D822).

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

/// D822: an onion homeserver written with a dot after its name starts under
/// no policy, with either scheme, and not when a harness lists it either;
/// any other host is judged with a dot as it is without. The texts go through
/// `url_parts`, as an account's do.
#[test]
fn an_onion_homeserver_with_a_dot_after_it_never_starts() {
    let hosts = [
        "name.onion",
        "NAME.Onion",
        "sub.name.onion",
        "example.org",
        "onion.example",
    ];
    let mut started = 0;
    for (policy, scheme, host) in POLICIES
        .into_iter()
        .flat_map(|p| ["http", "https"].map(|s| (p, s)))
        .flat_map(|(p, s)| hosts.map(|h| (p, s, h)))
    {
        let proxy = match policy {
            NetworkPolicy::Proxy => Some(url("socks5h", "127.0.0.1", Some(1080))),
            NetworkPolicy::TorExternal => Some(url("socks5h", "127.0.0.1", Some(9050))),
            NetworkPolicy::Tor | NetworkPolicy::Direct => None,
        };
        let starts = |dots: &str, listed: bool| {
            let text = format!("{scheme}://{host}{dots}");
            let parts = || kyubi_matrix::account::url_parts(&text, "homeserver").expect("a URL");
            let harness = if listed { vec![parts()] } else { Vec::new() };
            policy_check(
                &parts(),
                policy,
                proxy.as_ref(),
                false,
                Environment::Plain,
                false,
                NetworkPolicy::Tor,
                &harness,
            )
            .may_start
        };
        let onion = host.to_ascii_lowercase().ends_with(".onion");
        for listed in [false, true] {
            let plain = starts("", listed);
            started += u32::from(plain);
            for dots in [".", ".."] {
                assert_eq!(
                    starts(dots, listed),
                    plain && !onion,
                    "{policy:?} {scheme}://{host}{dots}, listed: {listed}"
                );
            }
        }
    }
    // Not refused for another reason throughout.
    assert!(started > 20, "{started}");
}
