// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the draft's mentions and of `escape` in `kyubi_core::composer`
//! (component 32 of verification.md, SL-6 to SL-11), kept in the shell that
//! will consume them because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! They check that the specification says what was meant. An edit is
//! checked against a draft written as cells, each byte marked with the
//! mention it belongs to, where the rule of ui-and-keyboard.md ("deleted as
//! a unit, kept in place by edits around it") is a splice of the cells.
//! `escape` is checked against the order in the Composer table, over every
//! way a press can leave the composer's state. `enter` and `secondary-enter`
//! (SL-12, SL-13) are checked against the Composer table, by neither Verus
//! role (D77).

use kyubi_core::composer::{
    CompletionMenu, ComposerState, DraftEdit, EditFault, EnterKey, EnterStep, EscapeStep, Mention,
    TypedInto, TypedOutside, Writes, edit_mentions, enter_step, escape_step, typed_into,
};

/// A draft as cells: each byte with the number of the mention it is part
/// of, if any.
type Cells = Vec<Option<u32>>;

/// The cells of a draft of `len` bytes with these mentions, each numbered
/// by its place.
fn cells_of(len: usize, mentions: &[Mention]) -> Cells {
    let mut cells = vec![None; len];
    for (number, mention) in (0_u32..).zip(mentions) {
        for cell in &mut cells[mention.start..mention.end] {
            *cell = Some(number);
        }
    }
    cells
}

/// The mentions of a draft written as cells: each longest run of one
/// mention's cells.
fn mentions_of(cells: &Cells) -> Vec<Mention> {
    let mut found = Vec::new();
    let mut start = 0;
    while start < cells.len() {
        let mut end = start + 1;
        while end < cells.len() && cells[end] == cells[start] {
            end += 1;
        }
        if cells[start].is_some() {
            found.push(Mention { start, end });
        }
        start = end;
    }
    found
}

/// Every mention list of a draft of `len` bytes: mentions that are not
/// empty, in order, none sharing a byte with another.
fn mention_lists(len: usize) -> Vec<Vec<Mention>> {
    fn grow(from: usize, len: usize, so_far: &mut Vec<Mention>, all: &mut Vec<Vec<Mention>>) {
        all.push(so_far.clone());
        for start in from..len {
            for end in start + 1..=len {
                so_far.push(Mention { start, end });
                grow(end, len, so_far, all);
                so_far.pop();
            }
        }
    }
    let mut all = Vec::new();
    grow(0, len, &mut Vec::new(), &mut all);
    all
}

/// Whether the offset `at` lies between two cells of one mention.
fn splits_a_mention(cells: &Cells, at: usize) -> bool {
    at > 0 && at < cells.len() && cells[at].is_some() && cells[at - 1] == cells[at]
}

/// The rule over cells: an end of the edit that would split a mention moves
/// out to that mention's bound (an insertion goes behind the mention), and
/// the cells in between are replaced by the new ones.
fn spliced(cells: &Cells, edit: DraftEdit, fresh: u32) -> (usize, usize, Cells) {
    let (mut start, mut end) = (edit.start, edit.end);
    if start == end {
        while splits_a_mention(cells, end) {
            end += 1;
        }
        start = end;
    } else {
        while splits_a_mention(cells, start) {
            start -= 1;
        }
        while splits_a_mention(cells, end) {
            end += 1;
        }
    }
    let mut after = cells[..start].to_vec();
    after.extend(std::iter::repeat_n(
        edit.mention.then_some(fresh),
        edit.inserted,
    ));
    after.extend_from_slice(&cells[end..]);
    (start, end, after)
}

/// Every edit of a draft of `len` bytes that puts in up to two bytes, as
/// text and as a mention.
fn edits(len: usize) -> Vec<DraftEdit> {
    let mut all = Vec::new();
    for start in 0..=len {
        for end in start..=len {
            for inserted in 0..=2 {
                all.push(DraftEdit {
                    start,
                    end,
                    inserted,
                    mention: false,
                });
                if inserted > 0 {
                    all.push(DraftEdit {
                        start,
                        end,
                        inserted,
                        mention: true,
                    });
                }
            }
        }
    }
    all
}

/// SL-6 to SL-9: every edit of every draft of up to six bytes does to the
/// mentions what the splice of the draft's cells does, and is carried out
/// where the splice is made.
#[test]
fn an_edit_is_a_splice_of_the_drafts_cells() {
    for len in 0..=6 {
        for mentions in mention_lists(len) {
            let cells = cells_of(len, &mentions);
            assert_eq!(
                mentions_of(&cells),
                mentions,
                "the model reads its own cells"
            );
            for edit in edits(len) {
                let (start, end, after) = spliced(&cells, edit, 100);
                let done = edit_mentions(len, &mentions, edit)
                    .unwrap_or_else(|fault| panic!("{mentions:?} {edit:?}: {fault:?}"));
                assert_eq!(
                    (done.start, done.end, done.len),
                    (start, end, after.len()),
                    "{mentions:?} {edit:?}"
                );
                assert_eq!(done.mentions, mentions_of(&after), "{mentions:?} {edit:?}");
            }
        }
    }
}

/// SL-7, SL-9: no mention is cut, and an edit that would split none is
/// carried out as given.
#[test]
fn a_mention_is_taken_whole_or_left_whole() {
    for len in 0..=6 {
        for mentions in mention_lists(len) {
            for edit in edits(len) {
                let done = edit_mentions(len, &mentions, edit).expect("an edit of the draft");
                for mention in &mentions {
                    let before = mention.end <= done.start;
                    let behind = done.end <= mention.start;
                    let within = done.start <= mention.start && mention.end <= done.end;
                    assert!(before || behind || within, "{mentions:?} {edit:?}");
                    if within && !before && !behind {
                        assert!(edit.start < edit.end, "an insertion takes no mention");
                    }
                }
                let splits = |at: usize| mentions.iter().any(|m| m.start < at && at < m.end);
                if !splits(edit.start) && !splits(edit.end) {
                    assert_eq!((done.start, done.end), (edit.start, edit.end));
                }
                if edit.start < edit.end {
                    assert!(done.start <= edit.start && edit.end <= done.end);
                } else {
                    assert_eq!(done.start, done.end, "an insertion stays one");
                }
            }
        }
    }
}

/// SL-8: the design's cases, in a draft of ten bytes with a mention at 2
/// to 5 and one at 5 to 8.
#[test]
fn the_designs_cases() {
    let mentions = [Mention { start: 2, end: 5 }, Mention { start: 5, end: 8 }];
    let edit = |start, end, inserted| DraftEdit {
        start,
        end,
        inserted,
        mention: false,
    };
    // Typing before a mention moves both with their text.
    let done = edit_mentions(10, &mentions, edit(1, 1, 3)).expect("an insertion");
    assert_eq!(
        done.mentions,
        [Mention { start: 5, end: 8 }, Mention { start: 8, end: 11 }]
    );
    // Typing between two mentions that touch moves the second alone.
    let done = edit_mentions(10, &mentions, edit(5, 5, 1)).expect("an insertion");
    assert_eq!(
        done.mentions,
        [Mention { start: 2, end: 5 }, Mention { start: 6, end: 9 }]
    );
    // Backspace at a mention's end deletes the mention as a unit.
    let done = edit_mentions(10, &mentions, edit(4, 5, 0)).expect("a deletion");
    assert_eq!((done.start, done.end, done.len), (2, 5, 7));
    assert_eq!(done.mentions, [Mention { start: 2, end: 5 }]);
    // An insertion inside a mention is made behind it.
    let done = edit_mentions(10, &mentions, edit(3, 3, 2)).expect("an insertion");
    assert_eq!((done.start, done.end), (5, 5));
    assert_eq!(
        done.mentions,
        [Mention { start: 2, end: 5 }, Mention { start: 7, end: 10 }]
    );
    // A chosen completion replaces the typed text with a mention.
    let chosen = DraftEdit {
        start: 8,
        end: 10,
        inserted: 4,
        mention: true,
    };
    let done = edit_mentions(10, &mentions, chosen).expect("a completion");
    assert_eq!(done.len, 12);
    assert_eq!(done.mentions.last(), Some(&Mention { start: 8, end: 12 }));
    // Typing after the last mention moves nothing.
    let done = edit_mentions(10, &mentions, edit(8, 8, 1)).expect("an insertion");
    assert_eq!(done.mentions, mentions);
}

/// SL-6: what is not carried out, and why, the first fault first.
#[test]
fn faults_come_in_their_order() {
    let plain = DraftEdit {
        start: 0,
        end: 0,
        inserted: 1,
        mention: false,
    };
    let bad_lists: [&[Mention]; 5] = [
        &[Mention { start: 1, end: 1 }],
        &[Mention { start: 2, end: 1 }],
        &[Mention { start: 3, end: 5 }],
        &[Mention { start: 0, end: 2 }, Mention { start: 1, end: 3 }],
        &[Mention { start: 2, end: 3 }, Mention { start: 0, end: 1 }],
    ];
    for mentions in bad_lists {
        assert_eq!(
            edit_mentions(4, mentions, plain).err(),
            Some(EditFault::Mentions)
        );
        // The mentions are judged before the edit's range.
        let inverted = DraftEdit {
            start: 3,
            end: 2,
            ..plain
        };
        assert_eq!(
            edit_mentions(4, mentions, inverted).err(),
            Some(EditFault::Mentions)
        );
    }
    let one = [Mention { start: 0, end: 2 }];
    for (start, end) in [(3, 2), (0, 5), (5, 5)] {
        let out = DraftEdit {
            start,
            end,
            inserted: 0,
            mention: true,
        };
        assert_eq!(edit_mentions(4, &one, out).err(), Some(EditFault::Range));
    }
    let empty = DraftEdit {
        start: 2,
        end: 4,
        inserted: 0,
        mention: true,
    };
    assert_eq!(
        edit_mentions(4, &one, empty).err(),
        Some(EditFault::EmptyMention)
    );
    // A draft as long as a `usize` counts takes no more text, and still
    // takes a replacement of the same length.
    let whole = [Mention {
        start: 0,
        end: usize::MAX,
    }];
    let more = DraftEdit {
        start: usize::MAX,
        end: usize::MAX,
        inserted: 1,
        mention: false,
    };
    assert_eq!(
        edit_mentions(usize::MAX, &whole, more).err(),
        Some(EditFault::TooLong)
    );
    let swap = DraftEdit {
        start: 5,
        end: 6,
        inserted: usize::MAX,
        mention: true,
    };
    let done = edit_mentions(usize::MAX, &whole, swap).expect("the same length");
    assert_eq!(
        (done.start, done.end, done.len),
        (0, usize::MAX, usize::MAX)
    );
    assert_eq!(done.mentions, whole);
}

const STATES: [ComposerState; 8] = {
    const fn state(completing: bool, editing: bool, replying: bool) -> ComposerState {
        ComposerState {
            completing,
            editing,
            replying,
        }
    }
    [
        state(false, false, false),
        state(false, false, true),
        state(false, true, false),
        state(false, true, true),
        state(true, false, false),
        state(true, false, true),
        state(true, true, false),
        state(true, true, true),
    ]
};

/// SL-10: the Composer table's order, "close the completion menu, cancel
/// the pending reply or edit, leave the composer".
#[test]
fn escape_does_the_first_thing_there_is() {
    for state in STATES {
        let wanted = if state.completing {
            EscapeStep::CloseMenu
        } else if state.editing {
            EscapeStep::CancelEdit
        } else if state.replying {
            EscapeStep::CancelReply
        } else {
            EscapeStep::Leave
        };
        assert_eq!(escape_step(state), wanted, "{state:?}");
    }
}

/// What a step can leave when the shell carries it out: what it names is
/// gone, and nothing that the order puts before it is open.
fn left_by(before: ComposerState, step: EscapeStep) -> Vec<ComposerState> {
    STATES
        .into_iter()
        .filter(|after| match step {
            EscapeStep::CloseMenu => !after.completing,
            EscapeStep::CancelEdit => !after.completing && !after.editing,
            EscapeStep::CancelReply => !after.completing && !after.editing && !after.replying,
            EscapeStep::Leave => *after == before,
        })
        .collect()
}

/// SL-11: whatever was open and whatever each step leaves, the fourth press
/// at the latest leaves the composer, and three presses are needed when a
/// menu is open over an edit whose earlier draft has a reply target.
#[test]
fn four_presses_leave_the_composer() {
    fn presses_at_most(state: ComposerState) -> usize {
        let step = escape_step(state);
        if step == EscapeStep::Leave {
            return 1;
        }
        1 + left_by(state, step)
            .into_iter()
            .map(presses_at_most)
            .max()
            .expect("a step leaves some state")
    }
    for state in STATES {
        assert!(presses_at_most(state) <= 4, "{state:?}");
    }
    let all_open = ComposerState {
        completing: true,
        editing: true,
        replying: true,
    };
    assert_eq!(presses_at_most(all_open), 4);
}

/// SL-12 and SL-13, written by neither Verus role (D77) from
/// ui-and-keyboard.md's Composer table ("send; with `completing`, accept
/// the completion" for `enter`, "send" for `secondary-enter`) and its row
/// of what kyubi-core decides ("accept the selected completion while a
/// completion menu is open, otherwise send; `secondary-enter` always
/// sends"): both keys with no menu, and with every menu of up to three
/// entries and every selection, a place past the end included.
///
/// Left out, as Q271 has no answer: `enter` on a menu with no selected
/// entry, and on a menu whose selection is a place past its end, which the
/// menu does not hold. The design's rule assumes a selected entry.
#[test]
fn sl12_enter_accepts_the_selected_completion_and_otherwise_sends() {
    assert_eq!(enter_step(EnterKey::Enter, None), EnterStep::Send);
    assert_eq!(enter_step(EnterKey::SecondaryEnter, None), EnterStep::Send);
    let mut accepted = 0;
    let mut left_to_q271 = 0;
    for entries in 0..=3 {
        let selections = std::iter::once(None).chain((0..=entries + 1).map(Some));
        for selected in selections {
            let menu = Some(CompletionMenu { entries, selected });
            // `secondary-enter` always sends, whatever the menu holds.
            assert_eq!(
                enter_step(EnterKey::SecondaryEnter, menu),
                EnterStep::Send,
                "{menu:?}"
            );
            match selected {
                Some(entry) if entry < entries => {
                    assert_eq!(
                        enter_step(EnterKey::Enter, menu),
                        EnterStep::Accept { entry },
                        "{menu:?}"
                    );
                    accepted += 1;
                }
                // No selected entry the menu holds: Q271.
                _ => left_to_q271 += 1,
            }
        }
    }
    // 1 + 2 + 3 selected entries; 3 + 3 + 3 + 3 menus left to Q271.
    assert_eq!((accepted, left_to_q271), (6, 12));
}

/// SL-14 and SL-15 over every input, from ui-and-keyboard.md's paragraph on
/// typing through: "into the message field of the room or thread in view",
/// "from a dock that of the panel beside it", "never where a dialog, a menu
/// or a question has the keyboard".
#[test]
fn typed_text_goes_to_the_composer_in_view_alone() {
    let places = [Writes::Open, Writes::Closed, Writes::Nothing];
    let mut counted = [0_u32; 4];
    for bits in 0..32_u8 {
        let [types_through, taken, blank, docked, beside_taken] =
            [1, 2, 4, 8, 16].map(|bit| bits & bit != 0);
        for focused in places {
            for beside in places {
                let typed = TypedOutside {
                    types_through,
                    taken,
                    blank,
                    focused,
                    docked,
                    beside,
                    beside_taken,
                };
                // The panel whose messages are in view from the focused one.
                let (own, place) = if focused == Writes::Nothing && docked {
                    (false, beside)
                } else {
                    (true, focused)
                };
                let heard = types_through && !taken && !blank && (own || !beside_taken);
                let wanted = match place {
                    _ if !heard => TypedInto::Nowhere,
                    Writes::Open if own => TypedInto::Focused,
                    Writes::Open => TypedInto::Beside,
                    Writes::Closed => TypedInto::Refused,
                    Writes::Nothing => TypedInto::Nowhere,
                };
                assert_eq!(typed_into(typed), wanted, "{typed:?}");
                counted[match wanted {
                    TypedInto::Focused => 0,
                    TypedInto::Beside => 1,
                    TypedInto::Refused => 2,
                    TypedInto::Nowhere => 3,
                }] += 1;
            }
        }
    }
    assert_eq!(counted, [12, 1, 13, 262]);
}
