// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The picture of an account's Tor circuit (component 227, TR-1 to TR-10),
//! every input against tables written from the sentences of
//! [D1350 and D1351](../../../../docs/architecture.md#decision-records) and
//! the prose of
//! [section 227](../../../../docs/verification.md#227-what-the-picture-of-a-tor-circuit-says).
//! Its author proved the component and had read its specification functions,
//! so this is not yet the independent check that D77 asks for.

use std::collections::VecDeque;
use std::iter::successors;

use kyubi_core::account_state::AccountState;
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::tor_circuit::{Answer, Hop, Said, Stop, StopKind, asks_now, said, stops};

/// Every kind of hop. The `match` has no wildcard, here and below, so that a
/// new variant has to be given its place.
fn hops() -> Vec<Hop> {
    successors(Some(Hop::Relay), |hop| match hop {
        Hop::Relay => Some(Hop::Bridge),
        Hop::Bridge => Some(Hop::Onion),
        Hop::Onion => None,
    })
    .collect()
}

/// Every network policy.
fn policies() -> Vec<NetworkPolicy> {
    use NetworkPolicy as P;
    successors(Some(P::Tor), |policy| match policy {
        P::Tor => Some(P::TorExternal),
        P::TorExternal => Some(P::Proxy),
        P::Proxy => Some(P::Direct),
        P::Direct => None,
    })
    .collect()
}

/// Every state of an account, with whether it can have a connection: not
/// while it is "locked, paused, stopped, waiting for Tor" (D1350), and in
/// every other one it still has its client.
fn states() -> Vec<(AccountState, bool)> {
    use AccountState as S;
    successors(Some((S::Locked, false)), |(state, _)| match state {
        S::Locked => Some((S::Starting, true)),
        S::Starting => Some((S::WaitingForTor, false)),
        S::WaitingForTor => Some((S::Syncing, true)),
        S::Syncing => Some((S::Offline, true)),
        S::Offline => Some((S::Error, true)),
        S::Error => Some((S::Paused, false)),
        S::Paused => Some((S::Unsupported, true)),
        S::Unsupported => Some((S::SoftLoggedOut, true)),
        S::SoftLoggedOut => Some((S::SignedOut, true)),
        S::SignedOut => Some((S::Stopped, false)),
        S::Stopped => None,
    })
    .collect()
}

/// Everything a page can say, with whether it comes from the helper.
fn sayings() -> Vec<(Said, bool)> {
    successors(Some((Said::Nothing, false)), |(says, _)| match says {
        Said::Nothing => Some((Said::Unseen, false)),
        Said::Unseen => Some((Said::NotConnected, false)),
        Said::NotConnected => Some((Said::Asking, true)),
        Said::Asking => Some((Said::NoneInUse, true)),
        Said::NoneInUse => Some((Said::Circuits, true)),
        Said::Circuits => None,
    })
    .collect()
}

/// Every list of up to nine hops.
fn lists() -> Vec<Vec<Hop>> {
    let mut all = vec![Vec::new()];
    let mut longest = all.clone();
    for _ in 0..9 {
        longest = longest
            .iter()
            .flat_map(|list: &Vec<Hop>| {
                hops().into_iter().map(|hop| {
                    let mut longer = list.clone();
                    longer.push(hop);
                    longer
                })
            })
            .collect();
        all.extend(longest.iter().cloned());
    }
    all
}

/// The picture of a list, read from its two ends: what the onion service
/// chose comes off the back, then the first relay or the bridge off the
/// front and the last relay off the back, and what is left are the relays
/// between.
fn picture(list: &[Hop]) -> Option<Vec<Stop>> {
    if list.len() > 8 {
        return None;
    }
    let mut rest: VecDeque<(usize, Hop)> = list.iter().copied().enumerate().collect();
    let service = rest.pop_back_if(|(_, hop)| *hop == Hop::Onion);
    let (first, entry) = rest.pop_front()?;
    let (last, end) = rest.pop_back()?;
    let entry = match entry {
        Hop::Relay => StopKind::Entry,
        Hop::Bridge => StopKind::Bridge,
        Hop::Onion => return None,
    };
    if end != Hop::Relay || rest.iter().any(|(_, hop)| *hop != Hop::Relay) {
        return None;
    }
    let of = |kind, hop| Stop {
        kind,
        hop: Some(hop),
    };
    let alone = |kind| Stop { kind, hop: None };
    let mut drawn = vec![alone(StopKind::Computer), of(entry, first)];
    drawn.extend(rest.iter().map(|(place, _)| of(StopKind::Middle, *place)));
    if let Some((behind, _)) = service {
        drawn.push(of(StopKind::Meeting, last));
        drawn.push(of(StopKind::OnionRelays, behind));
        drawn.push(alone(StopKind::Homeserver { onion: true }));
    } else {
        drawn.push(of(StopKind::Exit, last));
        drawn.push(alone(StopKind::Homeserver { onion: false }));
    }
    Some(drawn)
}

/// TR-1 to TR-4: every list of up to nine hops has the picture the reader
/// gives it, or none.
#[test]
fn every_list_has_its_picture() {
    let lists = lists();
    assert_eq!(lists.len(), 29_524);
    let mut drawn = 0;
    for list in &lists {
        let shown = stops(list);
        assert_eq!(shown, picture(list), "{list:?}");
        drawn += usize::from(shown.is_some());
    }
    // A relay or a bridge first, in two to eight hops without an onion
    // service and in three to eight with one: 2 * 7 + 2 * 6.
    assert_eq!(drawn, 26);
}

/// TR-5 to TR-7, TR-9: what the page says, for every policy and state, and no
/// answer or one about the run before, this one and the next.
#[test]
fn the_page_says_what_d1350_says() {
    let run = 5;
    let mut answers = vec![None];
    for about in [4, 5, 6] {
        for circuits in [0, 1, usize::MAX] {
            for age_ms in [0, 10_000, 10_001, u64::MAX] {
                answers.push(Some(Answer {
                    run: about,
                    circuits,
                    age_ms,
                }));
            }
        }
    }
    let mut seen = [0; 6];
    for policy in policies() {
        for (state, connects) in states() {
            for unsettled in [false, true] {
                for answer in &answers {
                    // "What an earlier actor of the account used is never
                    // shown", nor "an answer older than ten seconds".
                    let now = answer.filter(|last| last.run == run && last.age_ms < 10_001);
                    let expected = match (policy, connects && !unsettled, now) {
                        (NetworkPolicy::Direct | NetworkPolicy::Proxy, _, _) => Said::Nothing,
                        (NetworkPolicy::TorExternal, _, _) => Said::Unseen,
                        (NetworkPolicy::Tor, false, _) => Said::NotConnected,
                        (NetworkPolicy::Tor, true, None) => Said::Asking,
                        (NetworkPolicy::Tor, true, Some(Answer { circuits: 0, .. })) => {
                            Said::NoneInUse
                        }
                        (NetworkPolicy::Tor, true, Some(_)) => Said::Circuits,
                    };
                    let says = said(policy, state, unsettled, run, *answer);
                    assert_eq!(
                        says, expected,
                        "{policy:?} {state:?} {unsettled} {answer:?}"
                    );
                    let place = sayings().iter().position(|(other, _)| *other == says);
                    seen[place.expect("a page says one of these")] += 1;
                }
            }
        }
    }
    // Counted by hand, in the order of `sayings`: 37 answers, 11 states
    // settled or not. Two policies say nothing and one cannot see. Under
    // `tor` all 11 unsettled states and 4 settled ones are not connected; in
    // the other 7, two answers say none in use, four say circuits and 31 are
    // no answer about now.
    assert_eq!(seen, [1_628, 814, 555, 217, 14, 28]);
}

/// TR-8, TR-10: when the page asks, for everything it can say.
#[test]
fn the_helper_is_asked_when_it_is_due() {
    // How long ago the last question left, and whether the next is due where
    // that one was answered and where it is still out.
    let times = [
        (None, true, true),
        (Some(0), false, false),
        (Some(2_999), false, false),
        (Some(3_000), true, false),
        (Some(9_999), true, false),
        (Some(10_000), true, true),
        (Some(u64::MAX), true, true),
    ];
    for (says, from_helper) in sayings() {
        for (since_ms, answered, unanswered) in times {
            for (out, due) in [(false, answered), (true, unanswered)] {
                let on_screen = asks_now(says, true, since_ms, out);
                assert_eq!(on_screen, from_helper && due, "{says:?} {since_ms:?} {out}");
                let unwatched = asks_now(says, false, since_ms, out);
                assert!(!unwatched, "{says:?} {since_ms:?} {out}");
            }
        }
    }
}
