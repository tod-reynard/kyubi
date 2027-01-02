// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of component 218 (PB-1 to PB-6): every input of
//! `kyubi_core::person_block`, against D1301's sentences, read from the
//! record and not from the specification functions (D77).

use kyubi_core::identity_change::{Answer, Seen, Settlement, Standing, settle};
use kyubi_core::person::{BlockAct, Local};
use kyubi_core::person_block::{offers_block, person_button, settled_by_block};

const STANDINGS: [Standing; 4] = [
    Standing::Fine,
    Standing::Reset,
    Standing::Broken,
    Standing::Lapsed,
];

/// Fails to build when a standing is added that the list lacks.
const fn listed(standing: Standing) -> usize {
    match standing {
        Standing::Fine => 0,
        Standing::Reset => 1,
        Standing::Broken => 2,
        Standing::Lapsed => 3,
    }
}

/// Every account, in the profile or gone, the person's or not, and with the
/// facts that count for nothing here all true and all false.
fn accounts() -> Vec<Local> {
    (0..8_u8)
        .map(|bits| Local {
            gone: bits & 1 != 0,
            itself: bits & 2 != 0,
            online: bits & 4 != 0,
            same_server: bits & 4 != 0,
            follows: bits & 4 != 0,
        })
        .collect()
}

/// Every profile of up to three accounts.
fn profiles() -> Vec<Vec<Local>> {
    let mut profiles = vec![Vec::new()];
    let mut longest = profiles.clone();
    for _ in 0..3 {
        longest = longest
            .iter()
            .flat_map(|profile: &Vec<Local>| {
                accounts().into_iter().map(|account| {
                    let mut profile = profile.clone();
                    profile.push(account);
                    profile
                })
            })
            .collect();
        profiles.extend(longest.iter().cloned());
    }
    profiles
}

/// The facts of a profile that count, for a message.
fn told(profile: &[Local]) -> Vec<(bool, bool)> {
    let facts = profile.iter().map(|account| (account.gone, account.itself));
    facts.collect()
}

/// "The user's own accounts are not blocked": whether the person is one of
/// those that stand in the profile.
fn of_the_profile(profile: &[Local]) -> bool {
    let mut standing = profile.iter().filter(|account| !account.gone);
    standing.any(|account| account.itself)
}

/// "One button for all of them, which sets the block or lifts it", none for
/// the account's own user, and a block that is there can always be lifted.
#[test]
fn the_button_lifts_what_is_set_and_blocks_no_own_account() {
    for profile in profiles() {
        for blocked in [false, true] {
            assert_eq!(person_button(true, &profile, blocked), None);
        }
        assert_eq!(
            person_button(false, &profile, true),
            Some(BlockAct::Lift),
            "{:?}",
            told(&profile)
        );
        let sets = (!of_the_profile(&profile)).then_some(BlockAct::Set);
        let says = person_button(false, &profile, false);
        assert_eq!(says, sets, "{:?}", told(&profile));
    }
}

/// "For a reset and for a broken identity", "not for a lapsed one", and not
/// for another account of the profile.
#[test]
fn the_warning_offers_the_block_for_another_identity_of_a_stranger() {
    for profile in profiles() {
        for (at, standing) in STANDINGS.into_iter().enumerate() {
            assert_eq!(listed(standing), at);
            let changed = [false, true, true, false][at];
            assert_eq!(
                offers_block(standing, &profile),
                changed && !of_the_profile(&profile),
                "{standing:?} {:?}",
                told(&profile)
            );
        }
    }
}

/// "The change is settled as OK or Go on without verifying does", and
/// "nothing is done where the identity is no longer the one that was shown".
#[test]
fn a_block_settles_the_change_that_was_shown() {
    for shown in STANDINGS {
        for now in STANDINGS {
            for key in [7, 8] {
                let (was, is) = (
                    Seen {
                        key: 7,
                        standing: shown,
                    },
                    Seen { key, standing: now },
                );
                let does = settled_by_block(was, is);
                let (wanted, answer) = match (shown, now, key) {
                    (Standing::Reset, Standing::Reset, 7) => {
                        (Settlement::Remember, Answer::Dismiss)
                    }
                    (Standing::Broken, Standing::Broken, 7) => (Settlement::Withdraw, Answer::GoOn),
                    _ => {
                        assert_eq!(does, Settlement::Nothing, "{was:?} {is:?}");
                        continue;
                    }
                };
                assert_eq!(does, wanted);
                assert_eq!(does, settle(answer, was, is));
            }
        }
    }
}
