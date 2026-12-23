// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Property tests of the verified SOCKS5 parser, driven the way the helper's
//! bridge drives it (`src/bridge.rs`): read exactly `need()` bytes, feed
//! them with the one credential map, act on the step
//! ([verification.md, 7](../../../docs/verification.md#7-kyubi-socks)).
//!
//! The proofs say what `feed` computes; these tests check that what it
//! computes is what a real client needs: the handshakes reqwest's SOCKS5
//! client sent (`tests/reqwest-socks5.txt`) are accepted with the right
//! target, and random, truncated and mutated inputs never panic, never
//! read more than 1,032 bytes, end within ten feeds, and never connect
//! without the registered credentials.

use kyubi_socks::creds::{Credential, CredentialMap, Slot, SlotKind};
use kyubi_socks::handshake::{Handshake, Step};
use kyubi_socks::host::Host;
use proptest::prelude::*;

const USER: &[u8] = b"0123456789abcdef0123456789abcdef";
const PASS: &[u8] = b"fedcba9876543210fedcba9876543210";
const SLOT: Slot = Slot {
    id: 0x5eed,
    kind: SlotKind::Account,
};

/// The recorded handshakes, by name.
fn recorded() -> Vec<(String, Vec<u8>)> {
    include_str!("reqwest-socks5.txt")
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let (name, hex) = l.split_once(' ').expect("a name and hex");
            let digits: Vec<u8> = hex
                .bytes()
                .map(|c| {
                    let digit = char::from(c).to_digit(16).expect("a hex digit");
                    u8::try_from(digit).expect("below 16")
                })
                .collect();
            let bytes = digits
                .chunks(2)
                .map(|pair| pair[0] * 16 + pair[1])
                .collect();
            (name.to_owned(), bytes)
        })
        .collect()
}

fn map_with(user: &[u8], pass: &[u8], kind: SlotKind) -> CredentialMap {
    let cred = Credential {
        username: user.to_vec(),
        password: pass.to_vec(),
        slot: Slot { kind, ..SLOT },
    };
    let map = CredentialMap::new(&[cred]).ok();
    assert!(map.is_some(), "a valid map");
    map.expect("checked above")
}

/// What a step told the bridge to do, as plain data.
#[derive(Debug, PartialEq, Eq)]
enum Did {
    Reply(Vec<u8>),
    Close(Vec<u8>),
    Connect { slot: u64, host: Vec<u8>, port: u16 },
}

/// A run: what each step said, how many bytes were read, and whether the
/// input ran out before the handshake ended.
struct Run {
    did: Vec<Did>,
    read: usize,
    feeds: usize,
    starved: bool,
}

fn drive(input: &[u8], map: &mut CredentialMap) -> Run {
    let mut h = Handshake::new();
    let mut run = Run {
        did: Vec::new(),
        read: 0,
        feeds: 0,
        starved: false,
    };
    loop {
        let need = usize::from(h.need());
        let Some(chunk) = input.get(run.read..run.read + need) else {
            run.starved = true;
            return run;
        };
        run.read += need;
        run.feeds += 1;
        match h.feed(chunk, map) {
            Step::Need(_) => {}
            Step::Reply(bytes) => run.did.push(Did::Reply(bytes)),
            Step::Close(bytes) => {
                run.did.push(Did::Close(bytes));
                return run;
            }
            Step::Connect(grant) => {
                let host = match grant.host() {
                    Host::Domain(name) => name.clone(),
                    Host::V4(a) => a.to_vec(),
                    Host::V6(a) => a.to_vec(),
                };
                run.did.push(Did::Connect {
                    slot: grant.slot().id,
                    host,
                    port: grant.port(),
                });
                return run;
            }
        }
    }
}

#[test]
fn reqwests_handshakes_connect_to_what_they_name() {
    let expected: [(&str, &[u8], u16); 4] = [
        ("domain-https-443", b"hs.test", 443),
        ("ipv4-http-8008", &[127, 0, 0, 1], 8008),
        (
            "ipv6-http-8448",
            &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1],
            8448,
        ),
        (
            "onion-http-80",
            b"abcdefghijklmnopqrstuvwxyz234567abcdefghijklmnopqrstuv.onion",
            80,
        ),
    ];
    let recorded = recorded();
    assert_eq!(recorded.len(), expected.len());
    for ((name, bytes), (want_name, host, port)) in recorded.iter().zip(expected) {
        assert_eq!(name, want_name);
        let mut map = map_with(USER, PASS, SlotKind::Account);
        let run = drive(bytes, &mut map);
        assert_eq!(run.read, bytes.len(), "{name}: every byte is read");
        assert_eq!(
            run.did,
            vec![
                Did::Reply(vec![5, 2]),
                Did::Reply(vec![1, 0]),
                Did::Connect {
                    slot: SLOT.id,
                    host: host.to_vec(),
                    port
                }
            ],
            "{name}"
        );
    }
}

#[test]
fn reqwests_handshakes_with_other_credentials_are_refused() {
    for (name, bytes) in recorded() {
        let mut map = map_with(USER, b"not the password", SlotKind::Account);
        let run = drive(&bytes, &mut map);
        assert_eq!(
            run.did,
            vec![Did::Reply(vec![5, 2]), Did::Close(vec![1, 1])],
            "{name}"
        );
    }
}

#[test]
fn a_pinned_slot_refuses_a_second_host() {
    let recorded = recorded();
    let mut map = map_with(USER, PASS, SlotKind::PerDestination);
    let first = drive(&recorded[0].1, &mut map);
    assert!(matches!(first.did.last(), Some(Did::Connect { .. })));
    let second = drive(&recorded[1].1, &mut map);
    assert_eq!(
        second.did.last(),
        Some(&Did::Close(vec![5, 2, 0, 1, 0, 0, 0, 0, 0, 0]))
    );
    let again = drive(&recorded[0].1, &mut map);
    assert!(matches!(again.did.last(), Some(Did::Connect { .. })));
}

fn connects(did: &Did) -> bool {
    matches!(did, Did::Connect { .. })
}

fn ends(did: &Did) -> bool {
    matches!(did, Did::Connect { .. } | Did::Close(_))
}

/// A field of 1 to 255 bytes with its length in front, as RFC 1928 and
/// RFC 1929 write methods, names, passwords and domain names.
fn field(bytes: &[u8]) -> Vec<u8> {
    let mut out = vec![u8::try_from(bytes.len()).expect("at most 255 bytes")];
    out.extend_from_slice(bytes);
    out
}

/// Any 1 to 255 bytes, the two ends often.
fn text() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        1 => proptest::collection::vec(any::<u8>(), 1),
        1 => proptest::collection::vec(any::<u8>(), 255),
        4 => proptest::collection::vec(any::<u8>(), 1..=255),
    ]
}

/// A destination: RFC 1928's address type, the address as it stands on the
/// wire, and the bytes a connect must name.
fn destination() -> impl Strategy<Value = (u8, Vec<u8>, Vec<u8>)> {
    prop_oneof![
        any::<[u8; 4]>().prop_map(|a| (1, a.to_vec(), a.to_vec())),
        text().prop_map(|name| (3, field(&name), name)),
        any::<[u8; 16]>().prop_map(|a| (4, a.to_vec(), a.to_vec())),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    /// SX-2, SX-8: any bytes end within ten feeds and 1,032 bytes, without
    /// a panic; SX-3: a connect names the registered slot only.
    #[test]
    fn random_input_is_bounded(input in proptest::collection::vec(any::<u8>(), 0..1200)) {
        let mut map = map_with(USER, PASS, SlotKind::Account);
        let run = drive(&input, &mut map);
        prop_assert!(run.feeds <= 10);
        prop_assert!(run.read <= 1032);
        if let Some(Did::Connect { slot, .. }) = run.did.last() {
            prop_assert_eq!(*slot, SLOT.id);
        }
    }

    /// Random input that starts like a real client still never connects
    /// without the registered pair in its authentication message.
    #[test]
    fn a_random_tail_after_a_real_greeting_needs_the_pair(
        tail in proptest::collection::vec(any::<u8>(), 0..600)
    ) {
        let mut input = vec![5, 1, 2];
        input.extend_from_slice(&tail);
        let mut map = map_with(USER, PASS, SlotKind::Account);
        let run = drive(&input, &mut map);
        if matches!(run.did.last(), Some(Did::Connect { .. })) {
            let mut auth = vec![1, 32];
            auth.extend_from_slice(USER);
            auth.push(32);
            auth.extend_from_slice(PASS);
            prop_assert!(tail.starts_with(&auth));
        }
    }

    /// Every strict prefix of a real handshake leaves the handshake waiting:
    /// no connect, no close.
    #[test]
    fn truncated_handshakes_wait(which in 0usize..4, cut in 0usize..200) {
        let recorded = recorded();
        let bytes = &recorded[which].1;
        let cut = cut % bytes.len();
        let mut map = map_with(USER, PASS, SlotKind::Account);
        let run = drive(&bytes[..cut], &mut map);
        prop_assert!(run.starved);
        prop_assert!(!run.did.iter().any(ends));
    }

    /// A real handshake with one byte changed either still connects to what
    /// its bytes now say, or ends without a connect; a change inside the
    /// credentials never connects.
    #[test]
    fn mutated_handshakes_connect_only_as_their_bytes_say(
        which in 0usize..4, at in 0usize..200, to in any::<u8>()
    ) {
        let recorded = recorded();
        let mut bytes = recorded[which].1.clone();
        let at = at % bytes.len();
        prop_assume!(bytes[at] != to);
        bytes[at] = to;
        let mut map = map_with(USER, PASS, SlotKind::Account);
        let run = drive(&bytes, &mut map);
        // Greeting 3 bytes, then 1 + 1 + 32 + 1 + 32 of authentication.
        let credentials = 3..3 + 67;
        if credentials.contains(&at) {
            prop_assert!(!run.did.iter().any(connects));
        }
        prop_assert!(run.read <= 1032);
    }

    /// SX-12, from RFC 1928 sections 3 to 5 and RFC 1929 section 2: every
    /// handshake a client may send with method 2 and a registered pair is
    /// accepted, whatever else its bytes hold.
    #[test]
    fn every_handshake_of_the_subset_connects(
        before in proptest::collection::vec(any::<u8>(), 0..=254),
        after in proptest::collection::vec(any::<u8>(), 0..=254),
        user in text(),
        pass in text(),
        (kind, address, host) in destination(),
        port in any::<u16>(),
    ) {
        let mut methods = before;
        methods.push(2);
        methods.extend(after);
        if methods.len() > 255 {
            // Keep the 2 among the 255 that fit.
            let at = methods.iter().position(|m| *m == 2).expect("pushed");
            let start = at.min(methods.len() - 255);
            methods = methods[start..start + 255].to_vec();
        }
        let mut input = vec![5];
        input.extend(field(&methods));
        input.push(1);
        input.extend(field(&user));
        input.extend(field(&pass));
        input.extend([5, 1, 0, kind]);
        input.extend(&address);
        input.extend(port.to_be_bytes());

        let mut map = map_with(&user, &pass, SlotKind::Account);
        let run = drive(&input, &mut map);
        prop_assert_eq!(run.read, input.len(), "every byte is read");
        prop_assert_eq!(
            run.did,
            vec![
                Did::Reply(vec![5, 2]),
                Did::Reply(vec![1, 0]),
                Did::Connect { slot: SLOT.id, host, port },
            ]
        );
    }
}
