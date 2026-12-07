// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the module-side aggregation in `kyubi_core::custom_event`
//! (component 39 of verification.md, CE-1 to CE-13), kept in the crate of
//! the feature-module contract, whose modules the aggregation serves,
//! because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../../docs/verification.md#property-tests-in-the-shell)).
//! They check that the specification says what was meant, against rules
//! written apart with the standard library: for the edit, a filter and the
//! greatest by a key; for the row, a sort, a map of each user's first
//! reaction under each key, and a grouping.

use std::collections::BTreeMap;

use kyubi_core::custom_event::{
    EditSeen, Parent, ReactionGroup, ReactionSeen, Stamp, applied_edit, reaction_row,
};

const ROOM: u64 = 7;
const ELSEWHERE: u64 = 8;
const AUTHOR: u64 = 1;
const OTHER: u64 = 2;
const THIRD: u64 = 3;
const KIND: u64 = 40;
const THUMB: u64 = 10;
const HEART: u64 = 11;

fn parent() -> Parent {
    Parent {
        room: ROOM,
        sender: AUTHOR,
        kind: KIND,
        state: false,
        replaces: false,
        annotates: false,
        encrypted: false,
        redacted: false,
    }
}

fn at(ts: u64, id: &[u8]) -> Stamp<'_> {
    Stamp {
        pending: false,
        ts,
        id,
    }
}

/// An event still on its way. Its timestamp and ID are set high, so that a
/// rule that read them would put it in the wrong place.
fn on_its_way() -> Stamp<'static> {
    Stamp {
        pending: true,
        ts: 9,
        id: b"$z",
    }
}

fn edit(stamp: Stamp<'_>) -> EditSeen<'_> {
    EditSeen {
        stamp,
        room: ROOM,
        sender: AUTHOR,
        kind: KIND,
        state: false,
        new_content: true,
        encrypted: true,
        redacted: false,
    }
}

fn reaction(stamp: Stamp<'_>, sender: u64, key: u64) -> ReactionSeen<'_> {
    ReactionSeen {
        stamp,
        room: ROOM,
        sender,
        key,
        redacted: false,
        ignored: false,
    }
}

/// The order's key, written apart: an event still on its way after every
/// one that arrived, whatever its timestamp and ID say; then the
/// timestamp; then the ID's bytes.
fn rank<'a>(stamp: &Stamp<'a>) -> (bool, u64, &'a [u8]) {
    if stamp.pending {
        (true, 0, &[])
    } else {
        (false, stamp.ts, stamp.id)
    }
}

/// Validity, written apart from the specification's six conditions and the
/// section's three.
fn valid(parent: &Parent, own: u64, edit: &EditSeen<'_>) -> bool {
    let editable = !(parent.redacted || parent.state || parent.replaces);
    let same = edit.room == parent.room && edit.sender == parent.sender && edit.kind == parent.kind;
    let sound = !edit.state && edit.new_content && !edit.redacted;
    let sealed = edit.encrypted || !parent.encrypted;
    let ours = !edit.stamp.pending || edit.sender == own;
    editable && same && sound && sealed && ours
}

/// The edit that applies, by the rule written apart: of the valid edits
/// the greatest by the order's key, and of those with one key the one
/// given last.
fn wanted_edit(parent: &Parent, own: u64, edits: &[EditSeen<'_>]) -> Option<usize> {
    (0..edits.len())
        .filter(|&place| valid(parent, own, &edits[place]))
        .max_by_key(|&place| (rank(&edits[place].stamp), place))
}

/// Every list of up to `longest` items of `kinds`.
fn lists<T: Copy>(kinds: &[T], longest: usize) -> Vec<Vec<T>> {
    let mut all: Vec<Vec<T>> = vec![Vec::new()];
    let mut last: Vec<Vec<T>> = vec![Vec::new()];
    for _ in 0..longest {
        let mut next = Vec::new();
        for list in &last {
            for &kind in kinds {
                let mut longer = list.clone();
                longer.push(kind);
                next.push(longer);
            }
        }
        all.extend(next.iter().cloned());
        last = next;
    }
    all
}

/// Every arrangement of a list.
fn arrangements<T: Copy>(list: &[T]) -> Vec<Vec<T>> {
    if list.len() <= 1 {
        return vec![list.to_vec()];
    }
    let mut all = Vec::new();
    for first in 0..list.len() {
        let mut rest = list.to_vec();
        let head = rest.remove(first);
        for mut tail in arrangements(&rest) {
            tail.insert(0, head);
            all.push(tail);
        }
    }
    all
}

/// The stamps the lists below are built from: two timestamps, IDs of which
/// one starts another, the empty ID, and an event still on its way.
fn stamps() -> [Stamp<'static>; 6] {
    [
        at(1, b"$a"),
        at(1, b"$ab"),
        at(1, b"$b"),
        at(2, b"$a"),
        at(2, b""),
        on_its_way(),
    ]
}

/// Every kind of edit the lists below are built from: each stamp, valid
/// and with each of the conditions failing alone.
fn edit_kinds() -> Vec<EditSeen<'static>> {
    let mut all = Vec::new();
    for stamp in stamps() {
        let good = edit(stamp);
        all.push(good);
        all.push(EditSeen {
            room: ELSEWHERE,
            ..good
        });
        all.push(EditSeen {
            sender: OTHER,
            ..good
        });
        all.push(EditSeen {
            kind: KIND + 1,
            ..good
        });
        all.push(EditSeen {
            state: true,
            ..good
        });
        all.push(EditSeen {
            new_content: false,
            ..good
        });
        all.push(EditSeen {
            redacted: true,
            ..good
        });
        all.push(EditSeen {
            encrypted: false,
            ..good
        });
    }
    all
}

/// The events an edit may name: one that can be edited, clear and
/// encrypted, an annotation, and one of each kind that cannot.
fn parents() -> [Parent; 6] {
    let plain = parent();
    [
        plain,
        Parent {
            encrypted: true,
            ..plain
        },
        Parent {
            annotates: true,
            ..plain
        },
        Parent {
            redacted: true,
            ..plain
        },
        Parent {
            state: true,
            ..plain
        },
        Parent {
            replaces: true,
            ..plain
        },
    ]
}

/// CE-1 to CE-3: for every list of up to two edits of forty-eight kinds
/// and a sample of the lists of three, under every kind of event and both
/// as the event's sender and as another user, the answer is the one the
/// rule written apart gives.
#[test]
fn the_edit_is_the_rules() {
    let kinds = edit_kinds();
    let mut edits = lists(&kinds, 2);
    for (count, list) in lists(&kinds, 3).into_iter().enumerate() {
        if list.len() == 3 && count.is_multiple_of(7) {
            edits.push(list);
        }
    }
    for parent in parents() {
        for own in [AUTHOR, OTHER] {
            for list in &edits {
                assert_eq!(
                    applied_edit(&parent, own, list),
                    wanted_edit(&parent, own, list),
                    "{parent:?} {list:?}"
                );
            }
        }
    }
}

/// CE-1: each condition of a valid edit, failing alone, leaves the event's
/// own content, and the edit that meets them all applies.
#[test]
fn each_condition_alone_makes_an_edit_invalid() {
    let good = edit(at(1, b"$a"));
    assert_eq!(applied_edit(&parent(), AUTHOR, &[good]), Some(0));
    let faulty = [
        EditSeen {
            room: ELSEWHERE,
            ..good
        },
        EditSeen {
            sender: OTHER,
            ..good
        },
        EditSeen {
            kind: KIND + 1,
            ..good
        },
        EditSeen {
            state: true,
            ..good
        },
        EditSeen {
            new_content: false,
            ..good
        },
        EditSeen {
            redacted: true,
            ..good
        },
    ];
    for bad in faulty {
        assert_eq!(applied_edit(&parent(), AUTHOR, &[bad]), None, "{bad:?}");
        // An invalid edit never hides a valid one, however recent it is.
        let late = EditSeen {
            stamp: at(5, b"$z"),
            ..bad
        };
        assert_eq!(applied_edit(&parent(), AUTHOR, &[good, late]), Some(0));
        assert_eq!(applied_edit(&parent(), AUTHOR, &[late, good]), Some(1));
    }
}

/// CE-1: an edit of an encrypted event applies only when it arrived
/// encrypted itself; a clear event takes an edit of either kind.
#[test]
fn a_clear_edit_of_an_encrypted_event_is_ignored() {
    let sealed = Parent {
        encrypted: true,
        ..parent()
    };
    let clear = EditSeen {
        encrypted: false,
        ..edit(at(2, b"$b"))
    };
    let good = edit(at(1, b"$a"));
    assert_eq!(applied_edit(&sealed, AUTHOR, &[clear]), None);
    assert_eq!(applied_edit(&sealed, AUTHOR, &[good, clear]), Some(0));
    assert_eq!(applied_edit(&parent(), AUTHOR, &[good, clear]), Some(1));
}

/// CE-2: an event that is redacted, a state event or itself an edit takes
/// no edit, whatever edits name it.
#[test]
fn no_edit_of_what_cannot_be_edited() {
    let kinds = edit_kinds();
    for parent in &parents()[3..] {
        for list in lists(&kinds, 2) {
            assert_eq!(applied_edit(parent, AUTHOR, &list), None, "{parent:?}");
        }
    }
}

/// CE-3: the latest timestamp, then the larger event ID in the order of
/// its bytes, where an ID that another starts with is the smaller.
#[test]
fn the_latest_timestamp_then_the_larger_id() {
    let cases: [(&[Stamp<'static>], usize); 6] = [
        (&[at(1, b"$b"), at(2, b"$a")], 1),
        (&[at(2, b"$a"), at(1, b"$b")], 0),
        (&[at(1, b"$a"), at(1, b"$b")], 1),
        (&[at(1, b"$b"), at(1, b"$a")], 0),
        (&[at(1, b"$a"), at(1, b"$ab")], 1),
        (&[at(1, b""), at(1, b"$")], 1),
    ];
    for (given, wanted) in cases {
        let edits: Vec<EditSeen<'_>> = given.iter().map(|&stamp| edit(stamp)).collect();
        assert_eq!(applied_edit(&parent(), AUTHOR, &edits), Some(wanted));
    }
    // The same event given twice: the copy given last.
    let twice = [edit(at(1, b"$a")), edit(at(1, b"$a"))];
    assert_eq!(applied_edit(&parent(), AUTHOR, &twice), Some(1));
}

/// CE-3: when the latest edit is redacted the one before it applies again,
/// and when all are redacted the event's own content shows (the
/// specification's "Redactions of edited events").
#[test]
fn a_redacted_edit_gives_way_to_the_one_before() {
    let first = edit(at(1, b"$a"));
    let second = edit(at(2, b"$b"));
    let gone = |edit: EditSeen<'static>| EditSeen {
        redacted: true,
        ..edit
    };
    assert_eq!(applied_edit(&parent(), AUTHOR, &[first, second]), Some(1));
    assert_eq!(
        applied_edit(&parent(), AUTHOR, &[first, gone(second)]),
        Some(0)
    );
    assert_eq!(
        applied_edit(&parent(), AUTHOR, &[gone(first), gone(second)]),
        None
    );
}

/// CE-3: an edit of the account's own that is still on its way is the
/// latest, of two the one queued last, and one given as another user's is
/// not counted.
#[test]
fn an_edit_on_its_way_is_the_latest() {
    let arrived = edit(at(8, b"$y"));
    let queued = edit(on_its_way());
    assert_eq!(applied_edit(&parent(), AUTHOR, &[queued, arrived]), Some(0));
    assert_eq!(
        applied_edit(&parent(), AUTHOR, &[queued, arrived, queued]),
        Some(2)
    );
    // The account is not the event's sender: nothing of its own is on its
    // way, and what is given as such does not count.
    assert_eq!(applied_edit(&parent(), OTHER, &[queued, arrived]), Some(1));
    assert_eq!(applied_edit(&parent(), OTHER, &[queued]), None);
}

/// CE-6: the order in which edits are given decides only between edits
/// still on their way. Every arrangement of a list, and the list given
/// twice over, has an answer exactly when the list has, with the same
/// timestamp and ID, or still on its way like the list's.
#[test]
fn the_order_edits_are_given_in_does_not_decide() {
    let kinds = edit_kinds();
    let mut count = 0_usize;
    for list in lists(&kinds, 3) {
        count += 1;
        if list.len() == 3 && !count.is_multiple_of(11) {
            continue;
        }
        let found = applied_edit(&parent(), AUTHOR, &list).map(|place| rank(&list[place].stamp));
        let mut others = arrangements(&list);
        others.push([list.clone(), list.clone()].concat());
        for other in others {
            let again =
                applied_edit(&parent(), AUTHOR, &other).map(|place| rank(&other[place].stamp));
            assert_eq!(found, again, "{list:?}");
        }
    }
}

/// One group of a row as the tests compare it.
#[derive(Debug, PartialEq, Eq)]
struct Group {
    key: u64,
    places: Vec<usize>,
    mine: Option<usize>,
}

fn groups(row: &[ReactionGroup]) -> Vec<Group> {
    row.iter()
        .map(|group| Group {
            key: group.key,
            places: group.senders.clone(),
            mine: group.mine,
        })
        .collect()
}

/// Whether a reaction is counted, written apart from the specification's
/// sentences.
fn counted(parent: &Parent, own: u64, reaction: &ReactionSeen<'_>) -> bool {
    let carries = !(parent.redacted || parent.replaces || parent.annotates);
    let ours = !reaction.stamp.pending || reaction.sender == own;
    carries && reaction.room == parent.room && !reaction.redacted && !reaction.ignored && ours
}

/// The row by the rule written apart: the counted places sorted by the
/// order's key, places with one key in the order given; of each user's
/// places under one key the first; and those put into groups by key, a
/// group standing where its first place stands.
fn wanted_row(parent: &Parent, own: u64, reactions: &[ReactionSeen<'_>]) -> Vec<Group> {
    let mut places: Vec<usize> = (0..reactions.len())
        .filter(|&place| counted(parent, own, &reactions[place]))
        .collect();
    places.sort_by_key(|&place| (rank(&reactions[place].stamp), place));
    let mut first: BTreeMap<(u64, u64), usize> = BTreeMap::new();
    for &place in &places {
        first
            .entry((reactions[place].key, reactions[place].sender))
            .or_insert(place);
    }
    let mut row: Vec<Group> = Vec::new();
    for &place in &places {
        let key = reactions[place].key;
        if first[&(key, reactions[place].sender)] != place {
            continue;
        }
        if let Some(group) = row.iter_mut().find(|group| group.key == key) {
            group.places.push(place);
        } else {
            row.push(Group {
                key,
                places: vec![place],
                mine: None,
            });
        }
    }
    for group in &mut row {
        group.mine = group
            .places
            .iter()
            .copied()
            .find(|&place| reactions[place].sender == own);
    }
    row
}

/// Every kind of reaction the short lists are built from: three users, two
/// keys, five stamps, counted and with each reason not to count.
fn reaction_kinds() -> Vec<ReactionSeen<'static>> {
    let stamps = [
        at(1, b"$a"),
        at(1, b"$b"),
        at(2, b"$a"),
        at(3, b"$c"),
        on_its_way(),
    ];
    let mut all = Vec::new();
    for sender in [AUTHOR, OTHER, THIRD] {
        for key in [THUMB, HEART] {
            for stamp in stamps {
                let good = reaction(stamp, sender, key);
                all.push(good);
                all.push(ReactionSeen {
                    redacted: true,
                    ..good
                });
                all.push(ReactionSeen {
                    ignored: true,
                    ..good
                });
                all.push(ReactionSeen {
                    room: ELSEWHERE,
                    ..good
                });
            }
        }
    }
    all
}

/// The events a reaction may name: one that carries reactions and one of
/// each kind that carries none.
fn annotated() -> [Parent; 4] {
    let plain = parent();
    [
        plain,
        Parent {
            redacted: true,
            ..plain
        },
        Parent {
            replaces: true,
            ..plain
        },
        Parent {
            annotates: true,
            ..plain
        },
    ]
}

/// A fixed generator for the longer lists, so that a failure can be run
/// again.
struct Draws(u64);

impl Draws {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % u64::try_from(below).unwrap_or(1)).unwrap_or(0)
    }
}

/// Lists of four to nine reactions drawn from `kinds`.
fn longer_lists(
    kinds: &[ReactionSeen<'static>],
    how_many: usize,
) -> Vec<Vec<ReactionSeen<'static>>> {
    let mut draws = Draws(0x9E37_79B9_7F4A_7C15);
    (0..how_many)
        .map(|_| {
            let length = 4 + draws.next(6);
            (0..length)
                .map(|_| kinds[draws.next(kinds.len())])
                .collect()
        })
        .collect()
}

/// CE-7 to CE-10: for every list of up to two reactions of a hundred and
/// twenty kinds and four thousand longer lists, under every kind of event
/// and both as one of the users and as none of them, the row is the one
/// the rule written apart gives.
#[test]
fn the_row_is_the_rules() {
    let kinds = reaction_kinds();
    let mut all = lists(&kinds, 2);
    all.extend(longer_lists(&kinds, 4000));
    for parent in annotated() {
        for own in [AUTHOR, 99] {
            for list in &all {
                assert_eq!(
                    groups(&reaction_row(&parent, own, list)),
                    wanted_row(&parent, own, list),
                    "{parent:?} {list:?}"
                );
            }
        }
    }
}

/// CE-7: the row of an event that is redacted, or is itself an edit or an
/// annotation, is empty, and so is the row of an event whose reactions
/// are all redacted, from ignored users or of another room.
#[test]
fn no_row_without_a_counted_reaction() {
    let good = reaction(at(1, b"$a"), OTHER, THUMB);
    for parent in &annotated()[1..] {
        assert_eq!(reaction_row(parent, AUTHOR, &[good]).len(), 0);
    }
    let none = [
        ReactionSeen {
            redacted: true,
            ..good
        },
        ReactionSeen {
            ignored: true,
            ..good
        },
        ReactionSeen {
            room: ELSEWHERE,
            ..good
        },
        // Still on its way, and not the account's own.
        reaction(on_its_way(), OTHER, THUMB),
    ];
    assert_eq!(reaction_row(&parent(), AUTHOR, &none).len(), 0);
    assert_eq!(reaction_row(&parent(), AUTHOR, &[good]).len(), 1);
}

/// CE-8: several reactions of one user with one key count once, by the
/// earliest of them, and the same key from another user counts beside it.
#[test]
fn one_count_for_a_user_and_key() {
    let reactions = [
        reaction(at(5, b"$e"), OTHER, THUMB),
        reaction(at(3, b"$c"), OTHER, THUMB),
        reaction(at(4, b"$d"), THIRD, THUMB),
        reaction(at(6, b"$f"), OTHER, HEART),
        // The same event given twice counts once too.
        reaction(at(3, b"$c"), OTHER, THUMB),
    ];
    let row = groups(&reaction_row(&parent(), AUTHOR, &reactions));
    assert_eq!(
        row,
        [
            Group {
                key: THUMB,
                places: vec![1, 2],
                mine: None
            },
            Group {
                key: HEART,
                places: vec![3],
                mine: None
            },
        ]
    );
}

/// CE-9: the groups stand in the order of their earliest reactions, not of
/// their counts, and a reaction still on its way stands last.
#[test]
fn the_earliest_group_first() {
    let reactions = [
        reaction(on_its_way(), AUTHOR, 12),
        reaction(at(4, b"$d"), OTHER, HEART),
        reaction(at(2, b"$b"), THIRD, HEART),
        reaction(at(3, b"$c"), AUTHOR, HEART),
        reaction(at(1, b"$a"), OTHER, THUMB),
    ];
    let row = groups(&reaction_row(&parent(), AUTHOR, &reactions));
    assert_eq!(
        row,
        [
            Group {
                key: THUMB,
                places: vec![4],
                mine: None
            },
            Group {
                key: HEART,
                places: vec![2, 3, 1],
                mine: Some(3)
            },
            Group {
                key: 12,
                places: vec![0],
                mine: Some(0)
            },
        ]
    );
}

/// CE-9: a reaction that is no earlier than any counted one moves nothing.
/// Every group keeps its place, its key and its places, with at most the
/// new place after them, and at most one group is new, the last.
#[test]
fn a_later_reaction_moves_nothing() {
    let kinds = reaction_kinds();
    let mut all = lists(&kinds, 2);
    all.extend(longer_lists(&kinds, 1500));
    let mut checked = 0_usize;
    for list in all {
        let row = groups(&reaction_row(&parent(), AUTHOR, &list));
        for &added in &kinds {
            let earlier_than_one = list.iter().any(|seen| {
                counted(&parent(), AUTHOR, seen) && rank(&added.stamp) < rank(&seen.stamp)
            });
            if earlier_than_one {
                continue;
            }
            checked += 1;
            let mut longer = list.clone();
            longer.push(added);
            let after = groups(&reaction_row(&parent(), AUTHOR, &longer));
            assert!(after.len() >= row.len() && after.len() <= row.len() + 1);
            for (old, new) in row.iter().zip(&after) {
                assert_eq!(old.key, new.key);
                assert!(new.places.starts_with(&old.places), "{list:?} {added:?}");
                assert!(new.places.len() <= old.places.len() + 1);
            }
            if let Some(group) = after.get(row.len()) {
                assert_eq!(group.places, [list.len()]);
            }
        }
    }
    assert!(
        checked > 100_000,
        "only {checked} additions were of the kind"
    );
}

/// CE-10: a group names the account's own place exactly when the account
/// is one of its users, and for another account the same row names none.
#[test]
fn the_accounts_own_reaction_is_named() {
    let reactions = [
        reaction(at(1, b"$a"), OTHER, THUMB),
        reaction(at(2, b"$b"), AUTHOR, THUMB),
        reaction(at(3, b"$c"), OTHER, HEART),
    ];
    let row = groups(&reaction_row(&parent(), AUTHOR, &reactions));
    assert_eq!(row[0].mine, Some(1));
    assert_eq!(row[1].mine, None);
    let other = groups(&reaction_row(&parent(), THIRD, &reactions));
    assert_eq!(other[0].mine, None);
    assert_eq!(other[0].places, row[0].places);
}

/// A user of a group, with the timestamp and ID of the reaction that
/// counts.
type User<'a> = (u64, u64, &'a [u8]);

/// A group as its key, its users and whether the account is one of them.
type Told<'a> = (u64, Vec<User<'a>>, bool);

/// What a row says of the events, places left out.
fn told<'a>(row: &[ReactionGroup], reactions: &[ReactionSeen<'a>]) -> Vec<Told<'a>> {
    row.iter()
        .map(|group| {
            let users = group
                .senders
                .iter()
                .map(|&place| {
                    let seen = &reactions[place];
                    (seen.sender, seen.stamp.ts, seen.stamp.id)
                })
                .collect();
            (group.key, users, group.mine.is_some())
        })
        .collect()
}

/// Whether CE-12 speaks of a list: no reaction is still on its way, and
/// one event ID at one timestamp is one user's reaction with one key.
fn all_arrived_and_one_event_an_id(reactions: &[ReactionSeen<'_>]) -> bool {
    reactions.iter().all(|one| {
        !one.stamp.pending
            && reactions.iter().all(|other| {
                rank(&one.stamp) != rank(&other.stamp)
                    || (one.sender == other.sender && one.key == other.key)
            })
    })
}

/// CE-12: once all have arrived, the order in which reactions are given
/// decides nothing. Every arrangement of a short list, the reverse of a
/// longer one (a back-fill beside a live list) and the list given twice
/// over tell the same row.
#[test]
fn the_order_reactions_are_given_in_does_not_decide() {
    let kinds = reaction_kinds();
    let mut checked = 0_usize;
    let mut all = lists(&kinds, 2);
    all.extend(longer_lists(&kinds, 4000));
    for list in all {
        if !all_arrived_and_one_event_an_id(&list) {
            continue;
        }
        checked += 1;
        let found = told(&reaction_row(&parent(), AUTHOR, &list), &list);
        let mut others = if list.len() <= 4 {
            arrangements(&list)
        } else {
            let mut turned = list.clone();
            turned.reverse();
            vec![turned]
        };
        others.push([list.clone(), list.clone()].concat());
        for other in others {
            let again = told(&reaction_row(&parent(), AUTHOR, &other), &other);
            assert_eq!(found, again, "{list:?}");
        }
    }
    assert!(checked > 1000, "only {checked} lists were of the kind");
}
