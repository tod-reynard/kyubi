// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi_core::egress::isolated_slot` and `ice_kept` (component 13
//! of verification.md, EG-21 and EG-22), kept here because the verified core
//! holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! `kyubi-net` is the crate that will hold the isolated slots and hand a
//! calls module its transports. Each rule the answers are compared with is
//! written apart from the core's.

use kyubi_core::egress::{
    Destination, EgressPermit, EgressSettings, HeldSlot, IceUri, NetworkPolicy, SlotChoice, Stage,
    Transport, ice_keeps, ice_kept, isolated_slot, route,
};
use kyubi_core::key_pool::AcctId;

/// A permit for a third party after a user action, with its setting on.
fn third_party(policy: NetworkPolicy) -> EgressPermit {
    let settings = EgressSettings {
        third_party_on: true,
        require_tor: false,
        ipv4_only: false,
    };
    route(
        policy,
        Destination::ThirdParty,
        Transport::Tcp,
        Stage::Account,
        true,
        settings,
    )
    .expect("a third party is allowed when its setting is on and the user asked")
}

/// A permit for the account's homeserver.
fn homeserver(policy: NetworkPolicy) -> EgressPermit {
    let settings = EgressSettings {
        third_party_on: false,
        require_tor: false,
        ipv4_only: false,
    };
    route(
        policy,
        Destination::Homeserver,
        Transport::Tcp,
        Stage::Account,
        false,
        settings,
    )
    .expect("the homeserver is allowed")
}

/// A host as the rule written apart reads it: without its trailing dots, in
/// lower case.
fn canonical(host: &[u8]) -> Vec<u8> {
    let mut end = host.len();
    while end > 0 && host[end - 1] == b'.' {
        end -= 1;
    }
    host[..end].to_ascii_lowercase()
}

const HOSTS: [&[u8]; 9] = [
    b"example.org",
    b"EXAMPLE.org",
    b"example.org.",
    b"example.org..",
    b"other.example",
    b"tiles.example.org",
    b"[2001:db8::1]",
    b"",
    b"..",
];

/// EG-21: for every list of up to three held slots over two accounts and
/// the hosts above, and every request, the answer is the first held slot of
/// the same account and the same host, or `Open` when there is none; a host
/// that is empty without its dots gets `NoHost`.
#[test]
fn eg21_a_request_takes_the_slot_of_its_account_and_host() {
    let accounts = [AcctId::new(1), AcctId::new(2)];
    let mut entries: Vec<HeldSlot<'static>> = Vec::new();
    for acct in accounts {
        for host in HOSTS {
            // Every slot has an ID of its own, far from its place in a list.
            let id = 1000 + u64::try_from(entries.len()).expect("a small number");
            entries.push(HeldSlot { id, acct, host });
        }
    }
    let mut lists: Vec<Vec<HeldSlot<'static>>> = vec![Vec::new()];
    for first in &entries {
        lists.push(vec![*first]);
        for second in &entries {
            lists.push(vec![*first, *second]);
        }
    }
    // Some lists of three, each a list of two with one more slot.
    for third in &entries {
        lists.push(vec![entries[0], entries[9], *third]);
        lists.push(vec![entries[4], *third, entries[2]]);
    }
    for policy in [NetworkPolicy::Tor, NetworkPolicy::TorExternal] {
        let permit = third_party(policy);
        for held in &lists {
            for acct in accounts {
                for host in HOSTS {
                    let wanted = canonical(host);
                    let expected = if wanted.is_empty() {
                        SlotChoice::NoHost
                    } else {
                        held.iter()
                            .find(|slot| {
                                slot.acct.raw() == acct.raw() && canonical(slot.host) == wanted
                            })
                            .map_or(SlotChoice::Open, |slot| SlotChoice::Reuse(slot.id))
                    };
                    assert_eq!(isolated_slot(&permit, held, acct, host), expected);
                }
            }
        }
    }
}

/// EG-21: no isolated slot is used or opened under a permit whose route is
/// not the isolated one: a third party of a `proxy` or `direct` account, and
/// the homeserver under every policy, a held slot for the pair or not.
#[test]
fn eg21_no_isolated_slot_without_the_isolated_route() {
    let acct = AcctId::new(1);
    let held = [HeldSlot {
        id: 7,
        acct,
        host: b"example.org",
    }];
    let mut permits = vec![
        third_party(NetworkPolicy::Proxy),
        third_party(NetworkPolicy::Direct),
    ];
    for policy in [
        NetworkPolicy::Tor,
        NetworkPolicy::TorExternal,
        NetworkPolicy::Proxy,
        NetworkPolicy::Direct,
    ] {
        permits.push(homeserver(policy));
    }
    for permit in &permits {
        for host in HOSTS {
            assert_eq!(
                isolated_slot(permit, &held, acct, host),
                SlotChoice::NotIsolated
            );
            assert_eq!(
                isolated_slot(permit, &[], acct, host),
                SlotChoice::NotIsolated
            );
        }
    }
}

/// EG-21: a run of requests in which the shell opens a slot whenever it is
/// told to ends with one slot for each pair of an account and a host, and
/// never two.
#[test]
fn eg21_opening_when_told_keeps_one_slot_for_each_pair() {
    let permit = third_party(NetworkPolicy::Tor);
    let accounts = [AcctId::new(1), AcctId::new(2)];
    let mut held: Vec<HeldSlot<'static>> = Vec::new();
    for round in 0..3 {
        for acct in accounts {
            for host in HOSTS {
                match isolated_slot(&permit, &held, acct, host) {
                    SlotChoice::Open => {
                        assert_eq!(round, 0, "a slot is opened on the first request only");
                        let id = 500 + u64::try_from(held.len()).expect("a small number");
                        held.push(HeldSlot { id, acct, host });
                    }
                    SlotChoice::Reuse(id) => {
                        let slot = held
                            .iter()
                            .find(|slot| slot.id == id)
                            .expect("the slot named is held");
                        assert_eq!(slot.acct.raw(), acct.raw());
                        assert_eq!(canonical(slot.host), canonical(host));
                    }
                    SlotChoice::NoHost => assert_eq!(canonical(host), Vec::<u8>::new()),
                    SlotChoice::NotIsolated => panic!("the permit's route is the isolated one"),
                }
            }
        }
    }
    // Four hosts apart from spelling, for each of two accounts.
    assert_eq!(held.len(), 8);
    for (i, a) in held.iter().enumerate() {
        for b in &held[i + 1..] {
            assert!(a.acct.raw() != b.acct.raw() || canonical(a.host) != canonical(b.host));
        }
    }
}

const SCHEMES: [&[u8]; 9] = [
    b"turn", b"turns", b"TURN", b"Turns", b"stun", b"stuns", b"", b"turnx", b"http",
];

const TRANSPORTS: [Option<&[u8]>; 7] = [
    None,
    Some(b"tcp"),
    Some(b"TCP"),
    Some(b"udp"),
    Some(b""),
    Some(b"tcps"),
    Some(b"sctp"),
];

/// EG-22, the rule written apart: `turns` with no transport or with `tcp`,
/// and `turn` with `tcp`, in any ASCII case.
fn relay_over_tls_or_tcp(scheme: &[u8], transport: Option<&[u8]>) -> bool {
    let scheme = scheme.to_ascii_lowercase();
    let transport = transport.map(<[u8]>::to_ascii_lowercase);
    matches!(
        (scheme.as_slice(), transport.as_deref()),
        (b"turns", None | Some(b"tcp")) | (b"turn", Some(b"tcp"))
    )
}

/// EG-22: every scheme under every transport is kept exactly when the rule
/// says so, and of every list of up to three URIs the kept ones are named
/// by their places, each once and in order.
#[test]
fn eg22_only_relays_over_tls_or_tcp_are_kept() {
    let mut uris: Vec<IceUri<'static>> = Vec::new();
    for scheme in SCHEMES {
        for transport in TRANSPORTS {
            let uri = IceUri { scheme, transport };
            assert_eq!(ice_keeps(uri), relay_over_tls_or_tcp(scheme, transport));
            uris.push(uri);
        }
    }
    // The examples of the design's sentence.
    assert!(ice_keeps(IceUri {
        scheme: b"turns",
        transport: None
    }));
    assert!(ice_keeps(IceUri {
        scheme: b"turn",
        transport: Some(b"tcp")
    }));
    assert!(!ice_keeps(IceUri {
        scheme: b"turn",
        transport: None
    }));
    assert!(!ice_keeps(IceUri {
        scheme: b"turn",
        transport: Some(b"udp")
    }));
    assert!(!ice_keeps(IceUri {
        scheme: b"stun",
        transport: None
    }));
    // The reading: `turns` over UDP is DTLS, and is dropped.
    assert!(!ice_keeps(IceUri {
        scheme: b"turns",
        transport: Some(b"udp")
    }));

    let none: [usize; 0] = [];
    assert_eq!(ice_kept(&[]), none);
    let expected = |list: &[IceUri<'static>]| -> Vec<usize> {
        list.iter()
            .enumerate()
            .filter(|(_, uri)| relay_over_tls_or_tcp(uri.scheme, uri.transport))
            .map(|(place, _)| place)
            .collect()
    };
    assert_eq!(ice_kept(&uris), expected(&uris));
    for a in &uris {
        for b in &uris {
            let pair = [*a, *b];
            assert_eq!(ice_kept(&pair), expected(&pair));
            let triple = [*b, *a, uris[1]];
            assert_eq!(ice_kept(&triple), expected(&triple));
        }
    }
}
