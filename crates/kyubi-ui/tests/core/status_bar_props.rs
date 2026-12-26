// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The status bar at the window's foot (component 109, BA-1 to BA-8, BA-10
//! and BA-11), from the sentences of
//! [D420 and D436](../../../../docs/architecture.md#decision-records) and
//! of [The status bar](../../../../docs/ui-and-keyboard.md#the-status-bar).
//! The specification functions of `kyubi_core::status_bar` were not read.

use std::iter::successors;

use kyubi_core::account_state::AccountState;
use kyubi_core::action_answer::TextKind;
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::layout::{Region, Visibility};
use kyubi_core::status_bar::{
    Tone, ViewPlace, ViewPress, bar_drawn, drawn_accounts, message_time, routes_said, state_tone,
    view_press,
};
use proptest::prelude::*;

/// Every kind of message. The `match` has no wildcard, here and below, so
/// that a new variant has to be given its place.
fn kinds() -> Vec<TextKind> {
    successors(Some(TextKind::Said), |kind| match kind {
        TextKind::Said => Some(TextKind::Refused),
        TextKind::Refused => Some(TextKind::Failed),
        TextKind::Failed => None,
    })
    .collect()
}

/// Every state of an account.
fn states() -> Vec<AccountState> {
    use AccountState as S;
    successors(Some(S::Locked), |state| match state {
        S::Locked => Some(S::Starting),
        S::Starting => Some(S::WaitingForTor),
        S::WaitingForTor => Some(S::Syncing),
        S::Syncing => Some(S::Offline),
        S::Offline => Some(S::Error),
        S::Error => Some(S::Paused),
        S::Paused => Some(S::Unsupported),
        S::Unsupported => Some(S::SoftLoggedOut),
        S::SoftLoggedOut => Some(S::SignedOut),
        S::SignedOut => Some(S::Stopped),
        S::Stopped => None,
    })
    .collect()
}

/// Every way to a homeserver.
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

/// The centre and every dock.
fn regions() -> Vec<Region> {
    successors(Some(Region::Centre), |region| match region {
        Region::Centre => Some(Region::Left),
        Region::Left => Some(Region::Right),
        Region::Right => Some(Region::Bottom),
        Region::Bottom => None,
    })
    .collect()
}

/// Every visibility of a dock.
fn visibilities() -> Vec<Visibility> {
    successors(Some(Visibility::Shown), |visibility| match visibility {
        Visibility::Shown => Some(Visibility::Hidden),
        Visibility::Hidden => Some(Visibility::AutoHide),
        Visibility::AutoHide => None,
    })
    .collect()
}

/// The words of an account's state, which the design sorts into two lists,
/// "muted" and "in the warning colour". A syncing account has no word.
fn word(state: AccountState) -> Option<&'static str> {
    match state {
        AccountState::Syncing => None,
        AccountState::Starting => Some("connecting"),
        AccountState::WaitingForTor => Some("waiting for Tor"),
        AccountState::Paused => Some("paused"),
        AccountState::Offline => Some("offline"),
        AccountState::Error => Some("sync error"),
        AccountState::Locked => Some("locked"),
        AccountState::Unsupported => Some("unsupported server"),
        AccountState::SoftLoggedOut => Some("sign in again"),
        AccountState::SignedOut => Some("signed out"),
        AccountState::Stopped => Some("stopped"),
    }
}

const MUTED: [&str; 3] = ["connecting", "waiting for Tor", "paused"];
const WARNING: [&str; 7] = [
    "offline",
    "sync error",
    "locked",
    "unsupported server",
    "sign in again",
    "signed out",
    "stopped",
];

/// How early an account is chosen: 0 with something wrong, 1 while it waits,
/// 2 while it syncs.
fn rank(state: AccountState) -> u8 {
    match word(state) {
        Some(word) if WARNING.contains(&word) => 0,
        Some(_) => 1,
        None => 2,
    }
}

/// The accounts drawn and the count of the others: a stable sort by rank,
/// cut to six and put back in the list's order.
fn sorted_and_cut(states: &[AccountState]) -> (Vec<usize>, usize) {
    let mut places: Vec<usize> = (0..states.len()).collect();
    places.sort_by_key(|place| rank(states[*place]));
    let left_out = places.split_off(places.len().min(6));
    places.sort_unstable();
    (places, left_out.len())
}

/// "60 ms for each character, at least 6 s and at most 20 s", counted up
/// character by character. "A failure has no time limit, and neither has any
/// message with `keep_messages`"; a refusal has one.
#[test]
fn a_message_stays_as_long_as_it_takes_to_read() {
    for kind in kinds() {
        let failed = match kind {
            TextKind::Failed => true,
            TextKind::Said | TextKind::Refused => false,
        };
        let mut reading = 0;
        for chars in 0..=400 {
            let time = match reading {
                0..6_000 => 6_000,
                20_001.. => 20_000,
                between => between,
            };
            let wanted = (!failed).then_some(time);
            assert_eq!(message_time(kind, chars, false), wanted, "{chars}");
            assert_eq!(message_time(kind, chars, true), None, "{chars}, kept");
            reading += 60;
        }
        // 60 times these is more than a `u32` holds, or just less.
        for chars in [
            u32::MAX,
            u32::MAX - 1,
            u32::MAX / 2,
            u32::MAX / 60,
            u32::MAX / 60 + 1,
            u32::MAX / 60 + 100,
        ] {
            let wanted = (!failed).then_some(20_000);
            assert_eq!(message_time(kind, chars, false), wanted, "{chars}");
            assert_eq!(message_time(kind, chars, true), None, "{chars}, kept");
        }
    }
}

/// The setting shows or hides the bar, and "a hidden bar is drawn while it
/// has a message".
#[test]
fn a_hidden_bar_is_drawn_for_a_message() {
    let drawn = [
        ((true, true), true),
        ((true, false), true),
        ((false, true), true),
        ((false, false), false),
    ];
    for ((shown, message), wanted) in drawn {
        assert_eq!(
            bar_drawn(shown, message),
            wanted,
            "shown {shown}, message {message}"
        );
    }
}

/// Each state's word stands in one of the design's two lists, each word of
/// the lists is some state's, and the state counts as its list says.
#[test]
fn a_state_counts_as_the_list_its_word_is_in() {
    let words: Vec<&str> = states().into_iter().filter_map(word).collect();
    assert_eq!(words.len(), MUTED.len() + WARNING.len());
    for listed in MUTED.iter().chain(&WARNING) {
        assert!(words.contains(listed), "{listed}");
    }
    for state in states() {
        let wanted = match word(state) {
            None => Tone::Fine,
            Some(word) if MUTED.contains(&word) => Tone::Waiting,
            Some(_) => Tone::Trouble,
        };
        assert_eq!(state_tone(state), wanted, "{state:?}");
    }
}

/// Every list of up to four accounts: their routes are said "once one of
/// them goes another way than directly", so not where the direct ones are
/// all there are.
#[test]
fn routes_are_said_once_one_is_not_direct() {
    let mut lists: Vec<Vec<NetworkPolicy>> = vec![Vec::new()];
    for accounts in 0..=4 {
        for list in &lists {
            assert_eq!(list.len(), accounts);
            let direct = list
                .iter()
                .filter(|policy| match policy {
                    NetworkPolicy::Direct => true,
                    NetworkPolicy::Tor | NetworkPolicy::TorExternal | NetworkPolicy::Proxy => false,
                })
                .count();
            assert_eq!(
                routes_said(list),
                direct < accounts,
                "{direct} direct of {accounts}"
            );
        }
        lists = lists
            .iter()
            .flat_map(|list| {
                policies()
                    .into_iter()
                    .map(move |p| [&list[..], &[p]].concat())
            })
            .collect();
    }
}

/// Every list of up to nine accounts that sync, wait or are in trouble, by
/// one state of each.
#[test]
fn at_most_six_accounts_are_drawn_and_those_in_trouble_first() {
    let one_a_tone = [
        AccountState::Syncing,
        AccountState::Paused,
        AccountState::Offline,
    ];
    let mut lists: Vec<Vec<AccountState>> = vec![Vec::new()];
    for accounts in 0..=9 {
        for list in &lists {
            let drawn = drawn_accounts(list);
            assert_eq!(
                (drawn.places, drawn.more),
                sorted_and_cut(list),
                "of {list:?}"
            );
        }
        if accounts < 9 {
            lists = lists
                .iter()
                .flat_map(|list| one_a_tone.iter().map(move |s| [&list[..], &[*s]].concat()))
                .collect();
        }
    }
}

/// A press while no panel shows the view opens it.
#[test]
fn a_view_without_a_panel_is_opened() {
    assert_eq!(view_press(None), ViewPress::Open);
}

/// Every place a view's panel can have, against the bullets of D436: a view
/// that is not on screen, or is in the centre, is opened or gone to; one on
/// screen in a dock is put away. A dock that hides itself, or is drawn as
/// one that does, is left, and one beside the centre is hidden, the dock the
/// view is in and no other.
#[test]
fn a_press_shows_a_view_and_puts_it_away_again() {
    for region in regions() {
        let dock = match region {
            Region::Centre => None,
            Region::Left | Region::Right | Region::Bottom => Some(region),
        };
        for visibility in visibilities() {
            for (on_screen, overlay) in [(false, false), (false, true), (true, false), (true, true)]
            {
                let place = ViewPlace {
                    region,
                    visibility,
                    on_screen,
                    overlay,
                };
                let press = view_press(Some(place));
                let Some(dock) = dock.filter(|_| on_screen) else {
                    assert_eq!(press, ViewPress::Open, "{place:?}");
                    continue;
                };
                match (visibility, overlay) {
                    (Visibility::AutoHide, _) | (Visibility::Shown, true) => {
                        assert_eq!(press, ViewPress::Leave, "{place:?}");
                    }
                    (Visibility::Shown, false) => {
                        assert_eq!(press, ViewPress::Hide(dock), "{place:?}");
                    }
                    // The layout draws no hidden dock, and the design does
                    // not say what a press does to one that is on screen
                    // all the same: only that no other dock is hidden.
                    (Visibility::Hidden, _) => {
                        let hides_another = regions()
                            .into_iter()
                            .any(|other| other != dock && press == ViewPress::Hide(other));
                        assert!(!hides_another, "{press:?} for {place:?}");
                    }
                }
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2_000, .. ProptestConfig::default() })]

    /// Longer lists of all states. The oracle, and beside it the design's
    /// own sentence: an account that does not sync is left out only where
    /// all those drawn do not sync either.
    #[test]
    fn the_accounts_that_do_not_sync_are_not_the_ones_left_out(
        list in proptest::collection::vec(proptest::sample::select(states()), 0..40),
    ) {
        let drawn = drawn_accounts(&list);
        let (places, more) = sorted_and_cut(&list);
        prop_assert_eq!(&drawn.places, &places);
        prop_assert_eq!(drawn.more, more);
        let syncs = |place: usize| word(list[place]).is_none();
        let left_out = (0..list.len()).any(|i| !drawn.places.contains(&i) && !syncs(i));
        prop_assert!(!(left_out && drawn.places.iter().any(|i| syncs(*i))));
    }
}
