// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::message_edit` (component 93 of
//! verification.md, ME-1 to ME-8, ME-11 and ME-12; D77), kept in the shell
//! that calls it because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! The tests of editing and deleting (ME-1 to ME-8) were written by the
//! implementer of the composer's edits, by neither Verus role, from the
//! bullets of D250. The tests of forwarding (ME-11 and ME-12), from
//! `forwards` on, were written by an agent that wrote neither the spec nor
//! the proof and read neither, from D252 and the prose of section 93. Each
//! test quotes the words it holds the core to. What holds a room's sends
//! back (ME-10) is tested in `kyubi-matrix`, `tests/held_by.rs`.
//!
//! Each list of inputs is built through a `match` with no wildcard, so that
//! a new value does not compile until it is listed. Tested here, verified
//! in `kyubi-core`.

use kyubi_core::message_edit::{
    Deletion, EditDraft, Forwarded, MessageKind, Mode, Placed, Standing, Submit, begin_edit,
    deletion, edit_draft, end_edit, forwarded_as, last_editable, may_edit, place_forward,
    submit_edit,
};
use proptest::prelude::*;

const BOTH: [bool; 2] = [false, true];

/// Every kind of message.
fn kinds() -> Vec<MessageKind> {
    let next = |kind| match kind {
        MessageKind::Text => Some(MessageKind::Emote),
        MessageKind::Emote => Some(MessageKind::Media),
        MessageKind::Media => Some(MessageKind::Other),
        MessageKind::Other => None,
    };
    std::iter::successors(Some(MessageKind::Text), |kind| next(*kind)).collect()
}

/// Everywhere a message can stand with the homeserver.
fn standings() -> Vec<Standing> {
    let next = |standing| match standing {
        Standing::Held => Some(Standing::Sending),
        Standing::Sending => Some(Standing::Failed),
        Standing::Failed => None,
    };
    std::iter::successors(Some(Standing::Held), |standing| next(*standing)).collect()
}

/// "The account's own text messages and emotes, and the captions of its own
/// files [...] while the account's own client reads them. Not [...] a
/// message that failed to send."
#[test]
fn only_own_messages_that_did_not_fail_are_edited() {
    let mut edited = Vec::new();
    for own in BOTH {
        for readable in BOTH {
            for kind in kinds() {
                for standing in standings() {
                    if may_edit(own, readable, kind, standing) {
                        assert!(own && readable, "somebody else's, or not read");
                        edited.push((kind, standing));
                    }
                }
            }
        }
    }
    let expected = [
        (MessageKind::Text, Standing::Held),
        (MessageKind::Text, Standing::Sending),
        (MessageKind::Emote, Standing::Held),
        (MessageKind::Emote, Standing::Sending),
        (MessageKind::Media, Standing::Held),
        (MessageKind::Media, Standing::Sending),
    ];
    assert_eq!(edited, expected);
}

/// "`up` in an empty composer edits the account's latest message that can be
/// edited": over every list of up to eight rows, the oldest first.
#[test]
fn up_takes_the_latest_message_that_can_be_edited() {
    for len in 0..=8_u32 {
        for bits in 0..1_u32 << len {
            let rows: Vec<bool> = (0..len).map(|at| bits >> at & 1 == 1).collect();
            assert_eq!(last_editable(&rows), rows.iter().rposition(|row| *row));
        }
    }
}

/// "The message's `body`, where sending that would give the formatting the
/// message has; else the Markdown kyubi writes from its formatting, on the
/// same condition; else `body`", and "a message that hides text [...] is
/// never opened from a `body` that does not hide it: where neither draft
/// gives the message again, the edit is refused".
#[test]
fn an_edit_starts_from_a_draft_that_hides_what_the_message_hides() {
    for hides in BOTH {
        for body_same in BOTH {
            for rebuilt_same in BOTH {
                let expected = if body_same {
                    EditDraft::Body
                } else if rebuilt_same {
                    EditDraft::Rebuilt
                } else if hides {
                    EditDraft::Refused
                } else {
                    EditDraft::Body
                };
                let draft = edit_draft(hides, body_same, rebuilt_same);
                assert!(draft == expected, "{hides} {body_same} {rebuilt_same}");
                // What it is for: nothing hidden is shown.
                let gives_it_again = match draft {
                    EditDraft::Body => body_same,
                    EditDraft::Rebuilt => rebuilt_same,
                    EditDraft::Refused => true,
                };
                assert!(!hides || gives_it_again);
            }
        }
    }
}

/// "An edit that changes nothing is not sent, and one emptied of its text
/// asks to delete the message. Emptying a caption takes the caption away."
#[test]
fn an_edit_that_changes_nothing_is_not_sent() {
    for kind in kinds() {
        for blank in BOTH {
            for unchanged in BOTH {
                let answer = submit_edit(kind, blank, unchanged);
                let expected = match kind {
                    // No edit of one opens.
                    MessageKind::Other => Submit::Leave,
                    _ if unchanged => Submit::Leave,
                    MessageKind::Text | MessageKind::Emote if blank => Submit::AskDelete,
                    MessageKind::Text | MessageKind::Emote | MessageKind::Media => Submit::Send,
                };
                assert!(answer == expected, "{blank} {unchanged}");
            }
        }
    }
}

/// "The account's own messages, where the room lets it redact, and other
/// people's where its power level allows. [...] A message that has not
/// reached the homeserver is dropped from the send queue instead."
#[test]
fn a_message_is_deleted_by_the_right_that_fits_it() {
    for own in BOTH {
        for deletable in BOTH {
            for standing in standings() {
                for may_own in BOTH {
                    for may_others in BOTH {
                        let on_the_server = match standing {
                            Standing::Held => true,
                            Standing::Sending | Standing::Failed => false,
                        };
                        let right = if own { may_own } else { may_others };
                        let expected = match (deletable, on_the_server) {
                            (true, true) if right => Deletion::Redact,
                            (true, false) if own => Deletion::Discard,
                            _ => Deletion::No,
                        };
                        let answer = deletion(own, deletable, standing, may_own, may_others);
                        assert!(answer == expected, "{own} {deletable} {right}");
                    }
                }
            }
        }
    }
}

/// What a user does with the composer.
#[derive(Clone, Debug)]
enum Step {
    /// Types this in place of what is there.
    Write(String),
    /// Edits a row, which puts its text in the composer.
    Edit(u64),
    /// Sends the edit or cancels it.
    End,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        "[a-c]{0,3}".prop_map(Step::Write),
        (0..4_u64).prop_map(Step::Edit),
        Just(Step::End),
    ]
}

proptest! {
    /// "An edit puts the composer's draft [...] aside. Sending the edit, or
    /// `escape`, brings them back. Going from one edit straight to another
    /// keeps the first draft aside, not the unfinished edit": a composer
    /// driven through any run of steps shows what one that remembers the
    /// last text written outside an edit shows.
    #[test]
    fn the_first_draft_comes_back(steps in prop::collection::vec(step(), 0..40)) {
        let mut mode = Mode::Message;
        let mut text = String::new();
        // The model: the draft, apart from the edit.
        let mut draft = String::new();
        let mut editing = None;
        for step in steps {
            match step {
                Step::Write(new) => {
                    if editing.is_none() {
                        draft.clone_from(&new);
                    }
                    text = new;
                }
                Step::Edit(row) => {
                    mode = begin_edit(mode, row, std::mem::take(&mut text));
                    text = format!("message {row}");
                    editing = Some(row);
                }
                Step::End => {
                    let (after, back) = end_edit(mode);
                    mode = after;
                    prop_assert_eq!(back.is_some(), editing.is_some());
                    if let Some(back) = back {
                        text = back;
                    }
                    editing = None;
                }
            }
            let row = match &mode {
                Mode::Message => None,
                Mode::Edit { row, .. } => Some(*row),
            };
            prop_assert_eq!(row, editing);
            if editing.is_none() {
                prop_assert_eq!(&text, &draft);
            }
        }
    }
}

/// Everything a message can be forwarded as, a file with and without its
/// caption.
fn forwards() -> Vec<Forwarded> {
    let next = |what: &Forwarded| match what {
        Forwarded::File { caption: false } => Some(Forwarded::File { caption: true }),
        Forwarded::File { caption: true } => Some(Forwarded::Text),
        Forwarded::Text => Some(Forwarded::Elsewhere),
        Forwarded::Elsewhere => Some(Forwarded::Nothing),
        Forwarded::Nothing => None,
    };
    std::iter::successors(Some(Forwarded::File { caption: false }), next).collect()
}

/// Everything that can stand in the way in the panel a message is forwarded
/// to: an open edit, a text on its way, another review.
fn panels() -> Vec<(bool, bool, bool)> {
    let mut panels = Vec::new();
    for editing in BOTH {
        for waits in BOTH {
            for reviewing in BOTH {
                panels.push((editing, waits, reviewing));
            }
        }
    }
    panels
}

/// ME-11, all sixteen inputs. "A message with a file goes as the file, with
/// its caption where it has one and never with its file name as one; any
/// other message as its text. Polls, stickers, state events and
/// undecryptable messages are not forwarded", and "a message that another
/// local account's key opened is not forwarded from this account's panel.
/// The refusal says to forward it from the panel of an account that read it
/// itself" (D252). A pooled row that shows no message "could not be
/// forwarded from that account either", so it gives nothing (section 93).
#[test]
fn a_message_is_forwarded_as_its_file_or_its_text() {
    for message in BOTH {
        for file in BOTH {
            for captioned in BOTH {
                for pooled in BOTH {
                    let expected = match (message, pooled, file, captioned) {
                        // A poll, a sticker, a state event, or not decrypted.
                        (false, true | false, true | false, true | false) => Forwarded::Nothing,
                        // Read with another account's key, whatever it holds.
                        (true, true, true | false, true | false) => Forwarded::Elsewhere,
                        // A file whose text is its caption.
                        (true, false, true, true) => Forwarded::File { caption: true },
                        // A file whose text is only its name.
                        (true, false, true, false) => Forwarded::File { caption: false },
                        // No file, so there is nothing to be a caption of.
                        (true, false, false, true | false) => Forwarded::Text,
                    };
                    let answer = forwarded_as(message, file, captioned, pooled);
                    assert!(
                        answer == expected,
                        "message {message}, file {file}, captioned {captioned}, pooled {pooled}"
                    );
                }
            }
        }
    }
}

/// ME-12 for a text. It goes "into the composer", "behind a draft"; "an open
/// edit, a message still on its way and another review are in the way, and
/// the status line names which" (D252). Of these "an open review does not
/// hinder" a text, and the answer "names the edit where both hold" (section
/// 93).
#[test]
fn a_forwarded_text_waits_for_the_composer_alone() {
    for reviewing in BOTH {
        let placed = |editing, waits| place_forward(Forwarded::Text, editing, waits, reviewing);
        assert!(placed(false, false) == Placed::Draft, "{reviewing}");
        assert!(placed(false, true) == Placed::Waits, "{reviewing}");
        assert!(placed(true, false) == Placed::Editing, "{reviewing}");
        assert!(placed(true, true) == Placed::Editing, "{reviewing}");
    }
}

/// ME-12 for a file. It goes "into the attachment review" (D252), "exactly
/// where none is open; an edit or a waiting message does not hinder it", and
/// one with a caption is treated as one without (section 93).
#[test]
fn a_forwarded_file_waits_for_the_review_alone() {
    for caption in BOTH {
        for editing in BOTH {
            for waits in BOTH {
                let placed = |reviewing| {
                    place_forward(Forwarded::File { caption }, editing, waits, reviewing)
                };
                assert!(
                    placed(false) == Placed::Review,
                    "{caption} {editing} {waits}"
                );
                assert!(
                    placed(true) == Placed::Reviewing,
                    "{caption} {editing} {waits}"
                );
            }
        }
    }
}

/// ME-12, every input: "`Elsewhere` and `Nothing` place nothing" (section
/// 93), and nothing else is dropped without a word: a text or a file is put
/// somewhere, or "the status line names" what is in the way (D252).
#[test]
fn only_what_cannot_be_forwarded_is_placed_nowhere() {
    let mut inputs = 0;
    for (editing, waits, reviewing) in panels() {
        for what in forwards() {
            let forwarded = match what {
                Forwarded::File { caption: _ } | Forwarded::Text => true,
                Forwarded::Elsewhere | Forwarded::Nothing => false,
            };
            let answer = place_forward(what, editing, waits, reviewing);
            assert!(
                (answer != Placed::Nothing) == forwarded,
                "{editing} {waits} {reviewing}"
            );
            inputs += 1;
        }
    }
    assert_eq!(inputs, 40);
}

/// Both together, from the row to the panel: "a text into the composer, a
/// file into the attachment review" (D252). "A message with a file reaches
/// the review and never the composer, one without a file the other way
/// round, what stands in the way of the one changes no answer about the
/// other, and a pooled message reaches neither" (section 93).
#[test]
fn a_file_never_reaches_the_composer_nor_a_text_the_review() {
    for message in BOTH {
        for file in BOTH {
            for captioned in BOTH {
                for pooled in BOTH {
                    for (editing, waits, reviewing) in panels() {
                        let place = |editing, waits, reviewing| {
                            let what = forwarded_as(message, file, captioned, pooled);
                            place_forward(what, editing, waits, reviewing)
                        };
                        let answer = place(editing, waits, reviewing);
                        let says = format!(
                            "message {message}, file {file}, captioned {captioned}, \
                             pooled {pooled}; {editing} {waits} {reviewing}"
                        );
                        // Whose answer it is: the composer's, the review's or
                        // neither's.
                        let (composer, review) = match answer {
                            Placed::Draft | Placed::Editing | Placed::Waits => (true, false),
                            Placed::Review | Placed::Reviewing => (false, true),
                            Placed::Nothing => (false, false),
                        };
                        let read_here = message && !pooled;
                        assert!(composer == (read_here && !file), "{says}");
                        assert!(review == (read_here && file), "{says}");
                        // The other place changes nothing.
                        if file {
                            assert!(answer == place(false, false, reviewing), "{says}");
                        } else {
                            assert!(answer == place(editing, waits, false), "{says}");
                        }
                    }
                }
            }
        }
    }
}
