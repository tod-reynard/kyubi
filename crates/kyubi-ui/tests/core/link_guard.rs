// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the guard of a setting that a link opened (component 141 of
//! verification.md, KL-9 to KL-12), written from D710 by the shell's author,
//! who is neither Verus role
//! ([D77](../../../../docs/architecture.md#decision-records)). The reference
//! keeps no guard: it looks back over everything that happened since the
//! link opened the setting.

use kyubi_core::app_link::{LinkGuard, LinkInput, guarded};
use proptest::prelude::*;

/// Something done in the editor, when, and whether it acted.
#[derive(Clone, Copy)]
struct Done {
    input: LinkInput,
    at: u64,
    acted: bool,
}

/// D710, sentence by sentence, for `input` at `now` after `past`.
fn acts(opened: u64, past: &[Done], input: LinkInput, now: u64) -> bool {
    // What a second is counted from, after the first `n` of `past`: the
    // opening, or the last key or click that did nothing.
    let from = |n: usize| {
        let mut nothing = past[..n].iter().filter(|d| !d.acted);
        nothing.next_back().map_or(opened, |d| d.at)
    };
    // The guard is over once a key or a click acted, or something was
    // chosen when the second was over.
    let over = past.iter().enumerate().any(|(n, d)| {
        d.acted && (!matches!(d.input, LinkInput::Choose) || d.at - from(n) >= 1_000)
    });
    let second = now - from(past.len()) >= 1_000;
    let pressed = past
        .iter()
        .any(|d| !d.acted && matches!(d.input, LinkInput::Key));
    match input {
        LinkInput::Choose => true,
        LinkInput::Click => over || second,
        LinkInput::Key => over || (pressed && second),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4_000))]

    #[test]
    fn a_run_goes_as_the_decision_says(
        opened in 0..10_000_u64,
        steps in prop::collection::vec(
            (0..5_u8, prop_oneof![0..1_200_u64, 998..1_003_u64, Just(0), Just(60_000)]),
            0..12,
        ),
    ) {
        let mut guard = Some(LinkGuard::opened(opened));
        let mut now = opened;
        let mut past = Vec::new();
        for (kind, gap) in steps {
            let input = match kind {
                0 => LinkInput::Choose,
                1 | 2 => LinkInput::Click,
                _ => LinkInput::Key,
            };
            now += gap;
            let answer = guarded(guard, input, now);
            prop_assert_eq!(answer.acts, acts(opened, &past, input, now));
            guard = answer.guard;
            past.push(Done { input, at: now, acted: answer.acts });
        }
    }
}

/// An editor that no link opened is never held back, and no time breaks the
/// rule.
#[test]
fn nothing_else_is_held_back_and_no_time_breaks_it() {
    for now in [0, 999, 1_000, u64::MAX] {
        for since in [0, 1, u64::MAX - 1, u64::MAX] {
            for input in [LinkInput::Choose, LinkInput::Click, LinkInput::Key] {
                let free = guarded(None, input, now);
                assert!(free.acts && free.guard.is_none());
                let first = guarded(Some(LinkGuard::opened(since)), LinkInput::Key, now);
                assert!(!first.acts);
                let _any = guarded(Some(LinkGuard::opened(since)), input, now);
            }
        }
    }
}
