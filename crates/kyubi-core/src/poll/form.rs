// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The form in which a poll is written: its answer fields, where the keys
//! go, and how many answers a person may choose.
//!
//! Component 181 of [verification.md](../../../../docs/verification.md),
//! properties PO-1 to PO-10 (D1050). The dialog keeps one [`PollForm`], and
//! beside it the text fields themselves, each under the key of its row. It
//! tells the form of every change of a field ([`PollForm::write`]) and draws
//! [`PollForm::rows`] after each call.
//!
//! The form never sees a text again after `write`: it keeps whether a row
//! holds one, which is that the text is not blank as PL-17 has it. Whether
//! the poll can be sent stays [`check_poll_draft`](super::check_poll_draft)'s
//! to say; `lemma_po8_only_two_faults` says what it can still find.
#[cfg(verus_only)]
use super::{DraftFault, spec_blank, spec_draft_fault};
use super::{MAX_ANSWERS, blank};
use vstd::prelude::*;

verus! {

/// PO-1. Where the row with this key stands, from 0, or -1 when the form has
/// none.
pub closed spec fn spec_at(rows: Seq<(u64, bool)>, row: u64) -> int
    decreases rows.len(),
{
    if rows.len() == 0 {
        -1
    } else if rows.last().0 == row {
        rows.len() - 1
    } else {
        spec_at(rows.drop_last(), row)
    }
}

/// PO-7. The keys of the rows that hold text, in their order.
pub closed spec fn spec_filled_keys(rows: Seq<(u64, bool)>) -> Seq<u64>
    decreases rows.len(),
{
    if rows.len() == 0 {
        Seq::empty()
    } else if rows.last().1 {
        spec_filled_keys(rows.drop_last()).push(rows.last().0)
    } else {
        spec_filled_keys(rows.drop_last())
    }
}

/// PO-5. Where the last row that holds text stands, or -1 when none does.
pub closed spec fn spec_last_filled(rows: Seq<(u64, bool)>) -> int
    decreases rows.len(),
{
    if rows.len() == 0 {
        -1
    } else if rows.last().1 {
        rows.len() - 1
    } else {
        spec_last_filled(rows.drop_last())
    }
}

/// PO-2. The rows without the empty ones at the end that are too many: while
/// there are more than two and the last two are both empty, the last goes, or
/// the one before it where the last is the row `kept`.
pub closed spec fn spec_dropped(rows: Seq<(u64, bool)>, kept: Option<u64>) -> Seq<(u64, bool)>
    decreases rows.len(),
{
    if rows.len() > 2 && !rows.last().1 && !rows[rows.len() - 2].1 {
        if kept == Some(rows.last().0) {
            spec_dropped(rows.remove(rows.len() - 2), kept)
        } else {
            spec_dropped(rows.drop_last(), kept)
        }
    } else {
        rows
    }
}

/// PO-2. The form with the empty rows it lacks at its end, each under the
/// next key: up to two rows, and one more after a last row that holds text,
/// up to 20. A form whose keys have run out gets none.
pub closed spec fn spec_padded(form: PollFormModel) -> PollFormModel
    decreases MAX_ANSWERS - form.rows.len(),
{
    let wanted = form.rows.len() < 2 || (form.rows.last().1 && form.rows.len() < MAX_ANSWERS);
    if wanted && form.next < u64::MAX {
        spec_padded(
            PollFormModel {
                rows: form.rows.push((form.next, false)),
                next: (form.next + 1) as u64,
                ..form
            },
        )
    } else {
        form
    }
}

/// PO-2. The form with these rows and its end put in order: what is too many
/// is dropped, but never the row `kept`, and then what is lacking is added.
pub closed spec fn spec_tidied(
    form: PollFormModel,
    rows: Seq<(u64, bool)>,
    kept: Option<u64>,
) -> PollFormModel {
    spec_padded(PollFormModel { rows: spec_dropped(rows, kept), ..form })
}

/// PO-1, PO-2, PO-9. What every form is, between any two calls.
pub closed spec fn spec_sound(form: PollFormModel) -> bool {
    &&& form.rows.len() <= MAX_ANSWERS
    &&& forall|i: int, j: int|
        0 <= i < j < form.rows.len() ==> (#[trigger] form.rows[i]).0 != (#[trigger] form.rows[j]).0
    &&& forall|i: int| 0 <= i < form.rows.len() ==> (#[trigger] form.rows[i]).0 < form.next
    &&& form.rows.len() > 2 ==> form.rows.last().1 || form.rows[form.rows.len() - 2].1
    &&& form.next < u64::MAX ==> form.rows.len() >= 2
    &&& form.next < u64::MAX && form.rows.len() < MAX_ANSWERS ==> !form.rows.last().1
    &&& form.most matches Some(most) ==> form.several && most >= 2
}

/// PO-3. The form after the text of a row was changed to one that is blank
/// or not.
pub closed spec fn spec_written(form: PollFormModel, row: u64, filled: bool) -> PollFormModel {
    let at = spec_at(form.rows, row);
    if at < 0 {
        form
    } else {
        spec_tidied(form, form.rows.update(at, (row, filled)), Some(row))
    }
}

/// PO-4. The form after a row was taken out.
pub closed spec fn spec_removed(form: PollFormModel, row: u64) -> PollFormModel {
    let at = spec_at(form.rows, row);
    if at < 0 {
        form
    } else {
        spec_tidied(form, form.rows.remove(at), None)
    }
}

/// PO-4. The row that the keys go to when a row is taken out: the one that
/// stood before it, or the first where there was none; and the last where
/// that one went with the end.
pub closed spec fn spec_keys_go(form: PollFormModel, row: u64) -> Option<u64> {
    let at = spec_at(form.rows, row);
    let after = spec_removed(form, row).rows;
    if at < 0 || after.len() == 0 {
        None
    } else if at == 0 {
        Some(after[0].0)
    } else if at <= after.len() {
        Some(after[at - 1].0)
    } else {
        Some(after.last().0)
    }
}

/// PO-5. The place a row goes to that is asked to go to `to`: not past that
/// of the last row that holds text.
pub closed spec fn spec_goal(form: PollFormModel, to: int) -> int {
    if to <= spec_last_filled(form.rows) {
        to
    } else {
        spec_last_filled(form.rows)
    }
}

/// PO-5. Whether a row moves: it holds text, and it stands elsewhere.
pub closed spec fn spec_moves(form: PollFormModel, row: u64, to: int) -> bool {
    let at = spec_at(form.rows, row);
    at >= 0 && form.rows[at].1 && at != spec_goal(form, to)
}

/// PO-5. The form after a row was asked to go to a place.
pub closed spec fn spec_placed(form: PollFormModel, row: u64, to: int) -> PollFormModel {
    if spec_moves(form, row, to) {
        spec_tidied(
            form,
            form.rows.remove(spec_at(form.rows, row)).insert(spec_goal(form, to), (row, true)),
            None,
        )
    } else {
        form
    }
}

/// PO-6. The field after this one.
pub closed spec fn spec_next(form: PollFormModel, from: PollField) -> Option<PollField> {
    let at = match from {
        PollField::Question => -1,
        PollField::Answer(row) => spec_at(form.rows, row),
    };
    if from is Answer && at < 0 {
        None
    } else if at + 1 < form.rows.len() {
        Some(PollField::Answer(form.rows[at + 1].0))
    } else {
        None
    }
}

/// PO-6. The field before this one.
pub closed spec fn spec_previous(form: PollFormModel, from: PollField) -> Option<PollField> {
    match from {
        PollField::Question => None,
        PollField::Answer(row) => {
            let at = spec_at(form.rows, row);
            if at < 0 {
                None
            } else if at == 0 {
                Some(PollField::Question)
            } else {
                Some(PollField::Answer(form.rows[at - 1].0))
            }
        },
    }
}

/// PO-8. How many answers the form has.
pub closed spec fn spec_count(form: PollFormModel) -> int {
    spec_filled_keys(form.rows).len() as int
}

/// PO-8. Whether a number is in force: one was set, and it is lower than the
/// answers there are.
pub closed spec fn spec_in_force(form: PollFormModel) -> bool {
    form.several && form.most is Some && form.most->0 < spec_count(form)
}

/// PO-8. How many answers a person may choose: one; or where several, as many
/// as there are, or the number in force. Never less than one.
pub closed spec fn spec_may_choose(form: PollFormModel) -> int {
    if !form.several || spec_count(form) == 0 {
        1
    } else if spec_in_force(form) {
        form.most->0 as int
    } else {
        spec_count(form)
    }
}

/// PO-9. Whether the number can go down: several may be chosen, and more
/// than two.
pub closed spec fn spec_may_fewer(form: PollFormModel) -> bool {
    form.several && spec_may_choose(form) > 2
}

/// PO-9. The form after "fewer".
pub closed spec fn spec_fewer(form: PollFormModel) -> PollFormModel {
    if spec_may_fewer(form) {
        PollFormModel { most: Some((spec_may_choose(form) - 1) as u64), ..form }
    } else {
        form
    }
}

/// PO-9. The form after "more": a number that reaches the answers there are
/// is forgotten.
pub closed spec fn spec_more(form: PollFormModel) -> PollFormModel {
    if !spec_in_force(form) {
        form
    } else if form.most->0 + 1 < spec_count(form) {
        PollFormModel { most: Some((form.most->0 + 1) as u64), ..form }
    } else {
        PollFormModel { most: None, ..form }
    }
}

/// PO-9. The form after the tick for several answers was turned over.
pub closed spec fn spec_toggled(form: PollFormModel) -> PollFormModel {
    PollFormModel { several: !form.several, most: None, ..form }
}

// ---------------------------------------------------------------------------
// The same rules in other terms, for the second statements.
// ---------------------------------------------------------------------------
/// PO-2. Whether `after` is `before` but for its end: they are the same as
/// far as both go, and what one has beyond that is empty, in `after` under
/// keys from `next` up.
pub closed spec fn spec_same_but_for_the_end(
    before: Seq<(u64, bool)>,
    after: Seq<(u64, bool)>,
    next: u64,
) -> bool {
    &&& forall|i: int| 0 <= i < before.len() && i < after.len() ==> #[trigger] after[i] == before[i]
    &&& forall|i: int| after.len() <= i < before.len() ==> !(#[trigger] before[i]).1
    &&& forall|i: int|
        before.len() <= i < after.len() ==> !(#[trigger] after[i]).1 && after[i].0 >= next
}

/// PO-6. Whether one field comes straight after another, the question first
/// and then the rows in their order.
pub closed spec fn spec_follows(form: PollFormModel, first: PollField, second: PollField) -> bool {
    exists|i: int|
        0 <= i < form.rows.len() && second == PollField::Answer((#[trigger] form.rows[i]).0)
            && first == if i == 0 {
            PollField::Question
        } else {
            PollField::Answer(form.rows[i - 1].0)
        }
}

impl PollFormModel {
    /// Whether the form has a row with this key.
    pub closed spec fn has(self, row: u64) -> bool {
        exists|i: int| 0 <= i < self.rows.len() && (#[trigger] self.rows[i]).0 == row
    }

    /// Whether the row with this key holds text.
    pub closed spec fn filled(self, row: u64) -> bool {
        self.rows.contains((row, true))
    }

    /// Whether one row stands somewhere before another.
    pub closed spec fn before(self, first: u64, second: u64) -> bool {
        exists|i: int, j: int|
            0 <= i < j < self.rows.len() && (#[trigger] self.rows[i]).0 == first && (
            #[trigger] self.rows[j]).0 == second
    }
}

// ---------------------------------------------------------------------------
// The types.
// ---------------------------------------------------------------------------
/// A field of the form.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PollField {
    /// The poll's question.
    Question,
    /// The answer field of the row with this key.
    Answer(u64),
}

/// What a [`PollForm`] stands for.
#[verifier::ext_equal]
pub ghost struct PollFormModel {
    /// The answer fields in their order: the key of each, and whether it
    /// holds text.
    pub rows: Seq<(u64, bool)>,
    /// The next key a row gets. Every key given so far is lower.
    pub next: u64,
    /// Whether a person may choose several answers.
    pub several: bool,
    /// The number of answers that was set, if one was.
    pub most: Option<u64>,
}

/// The form of a poll that is being written. A row is one answer field and
/// is named by a key, which no other row of the same form ever has.
pub struct PollForm {
    rows: Vec<(u64, bool)>,
    next: u64,
    several: bool,
    most: Option<u64>,
}

impl View for PollForm {
    type V = PollFormModel;

    closed spec fn view(&self) -> PollFormModel {
        PollFormModel { rows: self.rows@, next: self.next, several: self.several, most: self.most }
    }
}

impl PollForm {
    #[verifier::type_invariant]
    closed spec fn inv(&self) -> bool {
        spec_sound(self@)
    }

    /// PO-1. An empty form: two empty rows, and one answer to choose. The
    /// function has no precondition and never panics.
    #[expect(
        clippy::new_without_default,
        reason = "a form is begun by name, where the dialog opens or is emptied"
    )]
    pub fn new() -> (form: PollForm)
        ensures
            form@.rows == seq![(0u64, false), (1u64, false)],
            form@.next == 2,
            !form@.several,
            form@.most is None,
    {
        PollForm { rows: vec![(0, false), (1, false)], next: 2, several: false, most: None }
    }

    /// PO-1, PO-2. The keys of all answer fields, in their order. The
    /// function has no precondition and never panics.
    ///
    /// There are 2 to 20, the last is empty unless there are 20, and the last
    /// two are not both empty where there are more than two. Only a form that
    /// has given out 2^64 - 1 keys, which none does, may have fewer rows.
    pub fn rows(&self) -> (rows: Vec<u64>)
        ensures
            rows@ == self@.rows.map_values(|row: (u64, bool)| row.0),
            // PO-1. In literal terms.
            rows@.len() <= 20,
            self@.next < u64::MAX ==> rows@.len() >= 2,
            forall|i: int, j: int|
                0 <= i < j < rows@.len() ==> #[trigger] rows@[i] != #[trigger] rows@[j],
            forall|i: int| 0 <= i < rows@.len() ==> #[trigger] rows@[i] < self@.next,
            forall|row: u64| rows@.contains(row) <==> #[trigger] self@.has(row),
            // PO-2.
            self@.next < u64::MAX && rows@.len() < 20 ==> !self@.filled(rows@.last()),
            rows@.len() > 2 ==> self@.filled(rows@.last()) || self@.filled(rows@[rows@.len() - 2]),
    {
        proof {
            use_type_invariant(self);
        }
        let mut keys: Vec<u64> = Vec::new();
        let mut at: usize = 0;
        while at < self.rows.len()
            invariant
                at <= self.rows@.len(),
                keys@ == self.rows@.take(at as int).map_values(|row: (u64, bool)| row.0),
            decreases self.rows@.len() - at,
        {
            keys.push(self.rows[at].0);
            at += 1;
        }
        proof {
            let rows = self@.rows;
            assert forall|row: u64| keys@.contains(row) <==> #[trigger] self@.has(row) by {
                if keys@.contains(row) {
                    let i = choose|i: int| 0 <= i < keys@.len() && keys@[i] == row;
                    assert(rows[i].0 == row);
                }
                if self@.has(row) {
                    let i = choose|i: int| 0 <= i < rows.len() && (#[trigger] rows[i]).0 == row;
                    assert(keys@[i] == row);
                }
            }
            if rows.len() > 0 {
            }
            if rows.len() > 1 {
                lemma_filled_where_it_stands(self@, rows.len() - 2);
            }
        }
        keys
    }

    /// PO-3. Whether the row holds text; `false` for a key the form does not
    /// have. The function has no precondition and never panics.
    pub fn filled(&self, row: u64) -> (filled: bool)
        ensures
            filled == (spec_at(self@.rows, row) >= 0 && self@.rows[spec_at(self@.rows, row)].1),
            filled <==> self@.filled(row),
            filled ==> self@.has(row),
    {
        proof {
            use_type_invariant(self);
            lemma_at(self@.rows, row);
            if self@.has(row) {
                lemma_filled_where_it_stands(self@, spec_at(self@.rows, row));
            }
        }
        match position(self.rows.as_slice(), row) {
            Some(at) => self.rows[at].1,
            None => false,
        }
    }

    /// PO-3. The text of the row is now `text`. The row holds text unless it
    /// is blank (PL-17). Then the end is put in order, and the row that was
    /// written in is never the one that goes. Nothing changes for a key the
    /// form does not have. The function has no precondition and never panics.
    pub fn write(&mut self, row: u64, text: &str)
        ensures
            final(self)@ == spec_written(
                old(self)@,
                row,
                !spec_blank(vstd::utf8::encode_utf8(text@)),
            ),
            // PO-3. The row itself.
            !old(self)@.has(row) ==> final(self)@ == old(self)@,
            final(self)@.has(row) <==> old(self)@.has(row),
            old(self)@.has(row) ==> (final(self)@.filled(row) <==> !spec_blank(
                vstd::utf8::encode_utf8(text@),
            )),
            // The other rows. None that holds text goes, none comes that does,
            // and those that stay keep their order.
            forall|other: u64| #[trigger]
                final(self)@.filled(other) && other != row ==> old(self)@.filled(other),
            forall|other: u64| #[trigger]
                old(self)@.filled(other) && other != row ==> final(self)@.filled(other),
            forall|a: u64, b: u64| #[trigger]
                old(self)@.before(a, b) ==> final(self)@.before(a, b) || !final(self)@.has(a)
                    || !final(self)@.has(b),
            // With text in the row no row goes, and with none in it none comes.
            !spec_blank(vstd::utf8::encode_utf8(text@)) ==> forall|other: u64| #[trigger]
                old(self)@.has(other) ==> final(self)@.has(other),
            spec_blank(vstd::utf8::encode_utf8(text@)) ==> forall|other: u64| #[trigger]
                final(self)@.has(other) ==> old(self)@.has(other),
            // PO-1. A row that comes has a key no row had.
            forall|other: u64| #[trigger]
                final(self)@.has(other) && !old(self)@.has(other) ==> other >= old(self)@.next,
            final(self)@.next >= old(self)@.next,
            // PO-9.
            final(self)@.several == old(self)@.several,
            final(self)@.most == old(self)@.most,
    {
        let filled = !blank(text.as_bytes());
        proof {
            use_type_invariant(&*self);
            lemma_written(self@, row, filled);
        }
        if let Some(at) = position(self.rows.as_slice(), row) {
            let mut form = PollForm::new();
            core::mem::swap(&mut form, self);
            let mut rows = form.rows;
            rows[at] = (row, filled);
            *self = tidied(rows, Some(row), form.next, form.several, form.most);
        }
    }

    /// PO-4. Takes the row out, whether it holds text or not, puts the end in
    /// order, and answers with the row that the keys go to, which the form
    /// has afterwards: the one before it, or for the first the one that is
    /// first then. `None`, and nothing changes, for a key the form does not
    /// have. The function has no precondition and never panics.
    pub fn remove(&mut self, row: u64) -> (keys: Option<u64>)
        ensures
            final(self)@ == spec_removed(old(self)@, row),
            keys == spec_keys_go(old(self)@, row),
            // PO-4. The row is gone, and nothing else but at the end.
            !old(self)@.has(row) ==> final(self)@ == old(self)@ && keys is None,
            !final(self)@.has(row),
            old(self)@.has(row) ==> exists|i: int|
                0 <= i < old(self)@.rows.len() && (#[trigger] old(self)@.rows[i]).0 == row
                    && spec_same_but_for_the_end(
                    old(self)@.rows.remove(i),
                    final(self)@.rows,
                    old(self)@.next,
                ),
            // The row the keys go to.
            old(self)@.has(row) && final(self)@.next < u64::MAX ==> keys is Some,
            keys matches Some(to) ==> final(self)@.has(to),
            forall|i: int|
                0 < i < old(self)@.rows.len() && (#[trigger] old(self)@.rows[i]).0 == row
                    && final(self)@.has(old(self)@.rows[i - 1].0) ==> keys == Some(
                    old(self)@.rows[i - 1].0,
                ),
            forall|i: int|
                0 < i < old(self)@.rows.len() && (#[trigger] old(self)@.rows[i]).0 == row
                    && !final(self)@.has(old(self)@.rows[i - 1].0) && final(self)@.rows.len() > 0
                    ==> keys == Some(final(self)@.rows.last().0),
            old(self)@.rows.len() > 0 && old(self)@.rows[0].0 == row && final(self)@.rows.len() > 0
                ==> keys == Some(final(self)@.rows[0].0),
            // PO-1, PO-9.
            final(self)@.next >= old(self)@.next,
            final(self)@.several == old(self)@.several,
            final(self)@.most == old(self)@.most,
    {
        proof {
            use_type_invariant(&*self);
            lemma_removed(self@, row);
        }
        let at = position(self.rows.as_slice(), row)?;
        let mut form = PollForm::new();
        core::mem::swap(&mut form, self);
        let mut rows = form.rows;
        rows.remove(at);
        *self = tidied(rows, None, form.next, form.several, form.most);
        let count = self.rows.len();
        if count == 0 {
            None
        } else if at == 0 {
            Some(self.rows[0].0)
        } else if at <= count {
            Some(self.rows[at - 1].0)
        } else {
            Some(self.rows[count - 1].0)
        }
    }

    /// PO-5. Moves a row that holds text to the place `to`, from 0, among all
    /// rows, or to that of the last row that holds text where `to` is past
    /// it. The others keep their order, and the end is put in order. Answers
    /// whether the order changed: `false`, and nothing changes, for a key the
    /// form does not have, for an empty row, and where the row stands there
    /// already. The function has no precondition and never panics.
    pub fn place(&mut self, row: u64, to: usize) -> (moved: bool)
        ensures
            final(self)@ == spec_placed(old(self)@, row, to as int),
            moved == spec_moves(old(self)@, row, to as int),
            // PO-5. Whether it moves.
            !moved ==> final(self)@ == old(self)@,
            moved ==> old(self)@.filled(row) && final(self)@.rows != old(self)@.rows,
            // Where it goes: to the place named, as long as a row that holds
            // text stands there or behind it, and else behind all of those.
            old(self)@.filled(row) && (exists|j: int|
                to <= j < old(self)@.rows.len() && (#[trigger] old(self)@.rows[j]).1) ==> to
                < final(self)@.rows.len() && final(self)@.rows[to as int] == (row, true),
            old(self)@.filled(row) && !(exists|j: int|
                to <= j < old(self)@.rows.len() && (#[trigger] old(self)@.rows[j]).1) ==> forall|
                other: u64,
            | #[trigger]
                final(self)@.filled(other) ==> !final(self)@.before(row, other),
            // The others: the same texts, in the same order, and none new.
            forall|other: u64|
                #![trigger final(self)@.filled(other)]
                #![trigger old(self)@.filled(other)]
                final(self)@.filled(other) <==> old(self)@.filled(other),
            forall|other: u64| #[trigger] final(self)@.has(other) ==> old(self)@.has(other),
            forall|a: u64, b: u64| #[trigger]
                old(self)@.before(a, b) && a != row && b != row ==> final(self)@.before(a, b)
                    || !final(self)@.has(a) || !final(self)@.has(b),
            // PO-1, PO-9.
            final(self)@.next == old(self)@.next,
            final(self)@.several == old(self)@.several,
            final(self)@.most == old(self)@.most,
    {
        proof {
            use_type_invariant(&*self);
            lemma_placed(self@, row, to as int);
            lemma_last_filled(self@.rows);
        }
        let Some(at) = position(self.rows.as_slice(), row) else {
            return false;
        };
        if !self.rows[at].1 {
            return false;
        }
        let goal = goal_of(self.rows.as_slice(), to);
        if at == goal {
            return false;
        }
        let mut form = PollForm::new();
        core::mem::swap(&mut form, self);
        let mut rows = form.rows;
        rows.remove(at);
        rows.insert(goal, (row, true));
        *self = tidied(rows, None, form.next, form.several, form.most);
        true
    }

    /// PO-6. The field after this one: the first answer after the question,
    /// and the next row after a row. `None` after the last, and for a key the
    /// form does not have. The function has no precondition and never panics.
    pub fn next(&self, from: PollField) -> (field: Option<PollField>)
        ensures
            field == spec_next(self@, from),
            forall|to: PollField| field == Some(to) <==> #[trigger] spec_follows(self@, from, to),
    {
        proof {
            use_type_invariant(self);
            assert forall|to: PollField|
                spec_next(self@, from) == Some(to) <==> #[trigger] spec_follows(
                    self@,
                    from,
                    to,
                ) by {
                lemma_follows(self@, from, to);
            }
        }
        let after = match from {
            PollField::Question => 0,
            PollField::Answer(row) => position(self.rows.as_slice(), row)? + 1,
        };
        if after < self.rows.len() {
            Some(PollField::Answer(self.rows[after].0))
        } else {
            None
        }
    }

    /// PO-6. The field before this one: the question before the first answer.
    /// `None` before the question, and for a key the form does not have. The
    /// function has no precondition and never panics.
    pub fn previous(&self, from: PollField) -> (field: Option<PollField>)
        ensures
            field == spec_previous(self@, from),
            forall|to: PollField| field == Some(to) <==> #[trigger] spec_follows(self@, to, from),
    {
        proof {
            use_type_invariant(self);
            assert forall|to: PollField|
                spec_previous(self@, from) == Some(to) <==> #[trigger] spec_follows(
                    self@,
                    to,
                    from,
                ) by {
                lemma_follows(self@, to, from);
            }
        }
        match from {
            PollField::Question => None,
            PollField::Answer(row) => {
                let at = position(self.rows.as_slice(), row)?;
                if at == 0 {
                    Some(PollField::Question)
                } else {
                    Some(PollField::Answer(self.rows[at - 1].0))
                }
            },
        }
    }

    /// PO-9. Whether a person may choose several answers. The function has no
    /// precondition and never panics.
    pub fn several(&self) -> (several: bool)
        ensures
            several == self@.several,
    {
        self.several
    }

    /// PO-9. Turns the tick for several answers over. A number that was set
    /// is forgotten, so ticked anew it is as many as there are. The function
    /// has no precondition and never panics.
    pub fn toggle_several(&mut self)
        ensures
            final(self)@ == spec_toggled(old(self)@),
            final(self)@.several != old(self)@.several,
            final(self)@.several && spec_count(old(self)@) > 0 ==> spec_may_choose(final(self)@)
                == spec_count(old(self)@),
            final(self)@.rows == old(self)@.rows,
            final(self)@.next == old(self)@.next,
    {
        proof {
            use_type_invariant(&*self);
        }
        // The number goes first: it is there only with the tick.
        self.most = None;
        self.several = !self.several;
    }

    /// PO-9. Whether the number can go up: several may be chosen, and a
    /// number below that of the answers is in force. The function has no
    /// precondition and never panics.
    pub fn may_more(&self) -> (may: bool)
        ensures
            may == spec_in_force(self@),
            // By what is sent.
            may <==> self@.several && spec_may_choose(self@) < spec_count(self@),
    {
        proof {
            use_type_invariant(self);
        }
        match self.most {
            Some(most) => self.several && most < count(self.rows.as_slice()),
            None => false,
        }
    }

    /// PO-9. One more may be chosen. At the number of the answers there are,
    /// it is as many as there are again. Nothing changes unless `may_more`.
    /// The function has no precondition and never panics.
    pub fn more(&mut self)
        ensures
            final(self)@ == spec_more(old(self)@),
            old(self)@.several && spec_may_choose(old(self)@) < spec_count(old(self)@)
                ==> spec_may_choose(final(self)@) == spec_may_choose(old(self)@) + 1,
            !(old(self)@.several && spec_may_choose(old(self)@) < spec_count(old(self)@))
                ==> final(self)@ == old(self)@,
            old(self)@.several && spec_may_choose(old(self)@) + 1 == spec_count(old(self)@)
                ==> final(self)@.most is None,
            final(self)@.several == old(self)@.several,
            final(self)@.rows == old(self)@.rows,
            final(self)@.next == old(self)@.next,
    {
        proof {
            use_type_invariant(&*self);
        }
        if let Some(most) = self.most {
            let answers = count(self.rows.as_slice());
            if self.several && most < answers {
                self.most = if most + 1 < answers {
                    Some(most + 1)
                } else {
                    None
                };
            }
        }
    }

    /// PO-9. Whether the number can go down: several may be chosen, and more
    /// than two. The function has no precondition and never panics.
    pub fn may_fewer(&self) -> (may: bool)
        ensures
            may == spec_may_fewer(self@),
            may ==> self@.several && spec_count(self@) >= 3,
            self@.several && self@.most is None && spec_count(self@) >= 3 ==> may,
            self@.most == Some(2u64) ==> !may,
    {
        proof {
            use_type_invariant(self);
        }
        self.several && self.max_selections() > 2
    }

    /// PO-9. One less may be chosen than now, and never less than two.
    /// Nothing changes unless `may_fewer`. The function has no precondition
    /// and never panics.
    pub fn fewer(&mut self)
        ensures
            final(self)@ == spec_fewer(old(self)@),
            old(self)@.several && spec_may_choose(old(self)@) >= 3 ==> spec_may_choose(final(self)@)
                == spec_may_choose(old(self)@) - 1 && spec_may_choose(final(self)@) >= 2,
            !old(self)@.several || spec_may_choose(old(self)@) < 3 ==> final(self)@ == old(self)@,
            final(self)@.several == old(self)@.several,
            final(self)@.rows == old(self)@.rows,
            final(self)@.next == old(self)@.next,
    {
        proof {
            use_type_invariant(&*self);
        }
        let chosen = self.max_selections();
        if self.several && chosen > 2 {
            self.most = Some(chosen - 1);
        }
    }

    /// PO-8. Whether a person may choose as many answers as there are now.
    /// A number that was set and only waits for more answers does not show
    /// here. The function has no precondition and never panics.
    pub fn is_any(&self) -> (any: bool)
        ensures
            any == (self@.several && !spec_in_force(self@)),
            self@.several && self@.most is None ==> any,
            any && spec_count(self@) > 0 ==> spec_may_choose(self@) == spec_count(self@),
            self@.several && !any ==> spec_may_choose(self@) < spec_count(self@),
            !self@.several ==> !any,
    {
        self.several && !self.may_more()
    }

    /// PO-8. How many answers a person may choose, as it is sent: 1 unless
    /// several may be chosen, then as many as there are or the lower number
    /// that was set, and 1 while there is no answer. The function has no
    /// precondition and never panics.
    pub fn max_selections(&self) -> (most: u64)
        ensures
            most == spec_may_choose(self@),
            // PO-8. In literal terms.
            most >= 1,
            spec_count(self@) >= 1 ==> most <= spec_count(self@),
            !self@.several ==> most == 1,
            self@.several && self@.most is None && spec_count(self@) >= 1 ==> most == spec_count(
                self@,
            ),
            self@.most matches Some(set) ==> most <= set && (most == set || most == spec_count(
                self@,
            ) || spec_count(self@) == 0),
    {
        proof {
            use_type_invariant(self);
        }
        let answers = count(self.rows.as_slice());
        if !self.several || answers == 0 {
            return 1;
        }
        match self.most {
            Some(most) if most < answers => most,
            _ => answers,
        }
    }

    /// PO-7. The keys of the rows that are answers, those that hold text, in
    /// their order. The function has no precondition and never panics.
    pub fn answers(&self) -> (answers: Vec<u64>)
        ensures
            answers@ == spec_filled_keys(self@.rows),
            answers@.len() == spec_count(self@),
            answers@.len() <= 20,
            // PO-7. Exactly the rows that hold text, as they stand.
            forall|row: u64| #[trigger] answers@.contains(row) <==> self@.filled(row),
            forall|i: int, j: int|
                0 <= i < j < answers@.len() ==> #[trigger] self@.before(answers@[i], answers@[j]),
    {
        proof {
            use_type_invariant(self);
            lemma_filled_keys(self@);
        }
        let mut keys: Vec<u64> = Vec::new();
        let mut at: usize = 0;
        while at < self.rows.len()
            invariant
                at <= self.rows@.len(),
                keys@ == spec_filled_keys(self.rows@.take(at as int)),
            decreases self.rows@.len() - at,
        {
            assert(self.rows@.take(at + 1).drop_last() =~= self.rows@.take(at as int));
            let (key, filled) = self.rows[at];
            if filled {
                keys.push(key);
            }
            at += 1;
        }
        assert(self.rows@.take(at as int) =~= self.rows@);
        keys
    }
}

// ---------------------------------------------------------------------------
// What the functions above are made of.
// ---------------------------------------------------------------------------
/// Where the row with this key stands.
fn position(rows: &[(u64, bool)], row: u64) -> (at: Option<usize>)
    ensures
        at matches Some(i) ==> i < rows@.len() && i == spec_at(rows@, row),
        at is None ==> spec_at(rows@, row) == -1,
{
    let mut left = rows.len();
    assert(rows@.take(left as int) =~= rows@);
    while left > 0
        invariant
            left <= rows@.len(),
            spec_at(rows@.take(left as int), row) == spec_at(rows@, row),
        decreases left,
    {
        assert(rows@.take(left as int).drop_last() =~= rows@.take(left - 1));
        left -= 1;
        if rows[left].0 == row {
            return Some(left);
        }
    }
    None
}

/// The place a row goes to that is asked to go to `to`.
fn goal_of(rows: &[(u64, bool)], to: usize) -> (goal: usize)
    requires
        spec_last_filled(rows@) >= 0,
    ensures
        goal == if to <= spec_last_filled(rows@) {
            to as int
        } else {
            spec_last_filled(rows@)
        },
{
    let mut last = rows.len();
    assert(rows@.take(last as int) =~= rows@);
    while last > 0 && !rows[last - 1].1
        invariant
            last <= rows@.len(),
            spec_last_filled(rows@.take(last as int)) == spec_last_filled(rows@),
        decreases last,
    {
        assert(rows@.take(last as int).drop_last() =~= rows@.take(last - 1));
        last -= 1;
    }
    if to < last {
        to
    } else {
        last - 1
    }
}

/// How many rows hold text.
fn count(rows: &[(u64, bool)]) -> (count: u64)
    requires
        rows@.len() <= MAX_ANSWERS,
    ensures
        count == spec_filled_keys(rows@).len(),
        count <= rows@.len(),
{
    let mut count: u64 = 0;
    let mut at: usize = 0;
    while at < rows.len()
        invariant
            rows@.len() <= MAX_ANSWERS,
            at <= rows@.len(),
            count <= at,
            count == spec_filled_keys(rows@.take(at as int)).len(),
        decreases rows@.len() - at,
    {
        assert(rows@.take(at + 1).drop_last() =~= rows@.take(at as int));
        if rows[at].1 {
            count += 1;
        }
        at += 1;
    }
    assert(rows@.take(at as int) =~= rows@);
    count
}

/// The form with these rows, its end put in order.
fn tidied(
    rows: Vec<(u64, bool)>,
    kept: Option<u64>,
    next: u64,
    several: bool,
    most: Option<u64>,
) -> (form: PollForm)
    requires
        spec_given(rows@, next),
        most matches Some(most) ==> several && most >= 2,
    ensures
        form@ == spec_tidied(PollFormModel { rows: rows@, next, several, most }, rows@, kept),
{
    let ghost given = PollFormModel { rows: rows@, next, several, most };
    proof {
        lemma_tidied(given, kept);
    }
    let mut rows = rows;
    while rows.len() > 2 && !rows[rows.len() - 1].1 && !rows[rows.len() - 2].1
        invariant
            spec_dropped(rows@, kept) == spec_dropped(given.rows, kept),
        ensures
            rows@ == spec_dropped(given.rows, kept),
        decreases rows@.len(),
    {
        let last = rows.len() - 1;
        let out = match kept {
            Some(key) if key == rows[last].0 => last - 1,
            _ => last,
        };
        assert(rows@.remove(last as int) =~= rows@.drop_last());
        rows.remove(out);
    }
    let mut next = next;
    while next < u64::MAX && (rows.len() < 2 || (rows.len() < MAX_ANSWERS && rows[rows.len()
        - 1].1))
        invariant
            spec_padded(PollFormModel { rows: rows@, next, several, most }) == spec_tidied(
                given,
                given.rows,
                kept,
            ),
        ensures
            spec_tidied(given, given.rows, kept) == (PollFormModel {
                rows: rows@,
                next,
                several,
                most,
            }),
        decreases MAX_ANSWERS - rows@.len(),
    {
        rows.push((next, false));
        next += 1;
    }
    PollForm { rows, next, several, most }
}

// ---------------------------------------------------------------------------
// Steps of the proofs.
// ---------------------------------------------------------------------------
/// PO-1. At most 20 rows, each under a key of its own that was given before.
spec fn spec_given(rows: Seq<(u64, bool)>, next: u64) -> bool {
    &&& rows.len() <= MAX_ANSWERS
    &&& forall|i: int, j: int|
        0 <= i < j < rows.len() ==> (#[trigger] rows[i]).0 != (#[trigger] rows[j]).0
    &&& forall|i: int| 0 <= i < rows.len() ==> (#[trigger] rows[i]).0 < next
}

proof fn lemma_at(rows: Seq<(u64, bool)>, row: u64)
    ensures
        -1 <= spec_at(rows, row) < rows.len(),
        spec_at(rows, row) >= 0 ==> rows[spec_at(rows, row)].0 == row,
        spec_at(rows, row) < 0 ==> forall|i: int|
            0 <= i < rows.len() ==> (#[trigger] rows[i]).0 != row,
    decreases rows.len(),
{
    if rows.len() > 0 && rows.last().0 != row {
        lemma_at(rows.drop_last(), row);
        assert forall|i: int| spec_at(rows, row) < 0 && 0 <= i < rows.len() implies (
        #[trigger] rows[i]).0 != row by {
            if i < rows.len() - 1 {
                assert(rows.drop_last()[i] == rows[i]);
            }
        }
    }
}

/// The row that stands at `at` is found there.
proof fn lemma_at_is(rows: Seq<(u64, bool)>, next: u64, at: int)
    requires
        spec_given(rows, next),
        0 <= at < rows.len(),
    ensures
        spec_at(rows, rows[at].0) == at,
{
    lemma_at(rows, rows[at].0);
}

proof fn lemma_last_filled(rows: Seq<(u64, bool)>)
    ensures
        -1 <= spec_last_filled(rows) < rows.len(),
        spec_last_filled(rows) >= 0 ==> rows[spec_last_filled(rows)].1,
        forall|i: int| spec_last_filled(rows) < i < rows.len() ==> !(#[trigger] rows[i]).1,
    decreases rows.len(),
{
    if rows.len() > 0 && !rows.last().1 {
        lemma_last_filled(rows.drop_last());
        assert forall|i: int| spec_last_filled(rows) < i < rows.len() implies !(
        #[trigger] rows[i]).1 by {
            if i < rows.len() - 1 {
                assert(rows.drop_last()[i] == rows[i]);
            }
        }
    }
}

/// A row holds text exactly where it stands with it.
proof fn lemma_filled_where_it_stands(form: PollFormModel, at: int)
    requires
        spec_given(form.rows, form.next),
        0 <= at < form.rows.len(),
    ensures
        form.filled(form.rows[at].0) <==> form.rows[at].1,
        form.has(form.rows[at].0),
{
    if form.filled(form.rows[at].0) {
        let i = choose|i: int| 0 <= i < form.rows.len() && form.rows[i] == (form.rows[at].0, true);
        assert(form.rows[i].0 == form.rows[at].0);
    }
    if form.rows[at].1 {
        assert(form.rows[at] == (form.rows[at].0, true));
    }
}

/// PO-7. The keys of the rows that hold text, by the rows.
proof fn lemma_filled_keys(form: PollFormModel)
    ensures
        spec_filled_keys(form.rows).len() <= form.rows.len(),
        forall|row: u64| #[trigger] spec_filled_keys(form.rows).contains(row) <==> form.filled(row),
        forall|i: int, j: int|
            0 <= i < j < spec_filled_keys(form.rows).len() ==> #[trigger] form.before(
                spec_filled_keys(form.rows)[i],
                spec_filled_keys(form.rows)[j],
            ),
    decreases form.rows.len(),
{
    let rows = form.rows;
    let keys = spec_filled_keys(rows);
    if rows.len() > 0 {
        let less = PollFormModel { rows: rows.drop_last(), ..form };
        let fewer = spec_filled_keys(less.rows);
        lemma_filled_keys(less);
        assert forall|row: u64| #[trigger] keys.contains(row) <==> form.filled(row) by {
            if keys.contains(row) {
                let i = choose|i: int| 0 <= i < keys.len() && keys[i] == row;
                if i < fewer.len() {
                    assert(fewer.contains(fewer[i]));
                    assert(less.filled(row));
                    let p = choose|p: int| 0 <= p < less.rows.len() && less.rows[p] == (row, true);
                    assert(rows[p] == (row, true));
                } else {
                    assert(rows[rows.len() - 1] == (row, true));
                }
            }
            if form.filled(row) {
                let p = choose|p: int| 0 <= p < rows.len() && rows[p] == (row, true);
                if p < rows.len() - 1 {
                    assert(less.rows[p] == (row, true));
                    assert(less.filled(row));
                    assert(fewer.contains(row));
                    let i = choose|i: int| 0 <= i < fewer.len() && fewer[i] == row;
                    assert(keys[i] == row);
                } else {
                    assert(keys[keys.len() - 1] == row);
                }
            }
        }
        assert forall|i: int, j: int| 0 <= i < j < keys.len() implies #[trigger] form.before(
            keys[i],
            keys[j],
        ) by {
            if j < fewer.len() {
                assert(less.before(fewer[i], fewer[j]));
                let (p, q) = choose|p: int, q: int|
                    0 <= p < q < less.rows.len() && (#[trigger] less.rows[p]).0 == fewer[i] && (
                    #[trigger] less.rows[q]).0 == fewer[j];
                assert(rows[p].0 == keys[i] && rows[q].0 == keys[j]);
            } else {
                assert(fewer.contains(fewer[i]));
                let p = choose|p: int| 0 <= p < less.rows.len() && less.rows[p] == (fewer[i], true);
                assert(rows[p].0 == keys[i] && rows[rows.len() - 1].0 == keys[j]);
            }
        }
    }
}

/// PO-2. What is left when the end is dropped: the first `cut.0` rows, and
/// behind them the one that stood at `cut.1`, where that is the row kept.
proof fn lemma_dropped(rows: Seq<(u64, bool)>, kept: Option<u64>) -> (cut: (int, int))
    ensures
        0 <= cut.0 <= rows.len(),
        forall|i: int| cut.0 <= i < rows.len() ==> !(#[trigger] rows[i]).1,
        spec_dropped(rows, kept) == if cut.1 < 0 {
            rows.take(cut.0)
        } else {
            rows.take(cut.0).push(rows[cut.1])
        },
        cut.1 >= 0 ==> cut.0 <= cut.1 < rows.len() && kept == Some(rows[cut.1].0),
        rows.len() >= 2 ==> spec_dropped(rows, kept).len() >= 2,
        spec_dropped(rows, kept).len() > 2 ==> spec_dropped(rows, kept).last().1 || spec_dropped(
            rows,
            kept,
        )[spec_dropped(rows, kept).len() - 2].1,
        spec_dropped(rows, kept) == rows || (rows.len() > 2 && !spec_dropped(rows, kept).last().1),
        forall|i: int|
            0 <= i < rows.len() && kept == Some((#[trigger] rows[i]).0) ==> i < cut.0 || cut.1 >= 0,
    decreases rows.len(),
{
    let last = rows.len() - 1;
    if rows.len() > 2 && !rows.last().1 && !rows[last - 1].1 {
        if kept == Some(rows.last().0) {
            let less = rows.remove(last - 1);
            let cut = lemma_dropped(less, kept);
            assert(less[last - 1] == rows[last]);
            assert forall|i: int| cut.0 <= i < rows.len() implies !(#[trigger] rows[i]).1 by {
                if i < last - 1 {
                    assert(less[i] == rows[i]);
                }
            }
            if cut.0 == less.len() {
                assert(less.take(cut.0) =~= rows.take(last - 1).push(rows[last]));
                (last - 1, last)
            } else {
                assert(less.take(cut.0) =~= rows.take(cut.0));
                if cut.1 == last - 1 {
                    (cut.0, last)
                } else {
                    cut
                }
            }
        } else {
            let less = rows.drop_last();
            let cut = lemma_dropped(less, kept);
            assert(less.take(cut.0) =~= rows.take(cut.0));
            assert forall|i: int|
                0 <= i < rows.len() && kept == Some((#[trigger] rows[i]).0) implies i < cut.0
                || cut.1 >= 0 by {
                assert(less[i] == rows[i]);
            }
            cut
        }
    } else {
        assert(rows.take(rows.len() as int) =~= rows);
        (rows.len() as int, -1)
    }
}

/// PO-2. What comes when the end is padded: empty rows under the next keys.
proof fn lemma_padded(form: PollFormModel)
    requires
        form.rows.len() <= MAX_ANSWERS,
    ensures
        ({
            let after = spec_padded(form);
            &&& form.rows.len() <= after.rows.len() <= MAX_ANSWERS
            &&& forall|i: int| 0 <= i < form.rows.len() ==> #[trigger] after.rows[i] == form.rows[i]
            &&& forall|i: int|
                form.rows.len() <= i < after.rows.len() ==> #[trigger] after.rows[i] == (
                    (form.next + i - form.rows.len()) as u64,
                    false,
                )
            &&& after.next == form.next + after.rows.len() - form.rows.len()
            &&& after.several == form.several && after.most == form.most
            &&& after.next < u64::MAX ==> after.rows.len() >= 2
            &&& after.next < u64::MAX && after.rows.len() < MAX_ANSWERS ==> !after.rows.last().1
            &&& (form.rows.len() > 2 ==> form.rows.last().1 || form.rows[form.rows.len() - 2].1)
                ==> after.rows.len() > 2 ==> after.rows.last().1 || after.rows[after.rows.len()
                - 2].1
        }),
    decreases MAX_ANSWERS - form.rows.len(),
{
    let wanted = form.rows.len() < 2 || (form.rows.last().1 && form.rows.len() < MAX_ANSWERS);
    if wanted && form.next < u64::MAX {
        let more = PollFormModel {
            rows: form.rows.push((form.next, false)),
            next: (form.next + 1) as u64,
            ..form
        };
        lemma_padded(more);
        let after = spec_padded(form);
        assert forall|i: int| 0 <= i < form.rows.len() implies #[trigger] after.rows[i]
            == form.rows[i] by {}
        assert(after.rows[form.rows.len() as int] == more.rows[form.rows.len() as int]);
    }
}

/// Where the row that is at `i` afterwards stood: `cut` is what
/// `lemma_dropped` gives.
spec fn spec_from(cut: (int, int), i: int) -> int {
    if i < cut.0 {
        i
    } else {
        cut.1
    }
}

/// PO-2. Whether `after` is what is left of `rows`, `left` of them, and
/// empty rows under new keys behind it.
spec fn spec_cut(
    rows: Seq<(u64, bool)>,
    after: Seq<(u64, bool)>,
    next: u64,
    cut: (int, int),
    left: int,
) -> bool {
    &&& 0 <= cut.0 <= rows.len()
    &&& cut.1 >= 0 ==> cut.0 <= cut.1 < rows.len()
    &&& left == cut.0 + if cut.1 < 0 {
        0int
    } else {
        1
    }
    &&& left <= after.len()
    &&& forall|i: int| cut.0 <= i < rows.len() ==> !(#[trigger] rows[i]).1
    &&& forall|i: int| 0 <= i < left ==> #[trigger] after[i] == rows[spec_from(cut, i)]
    &&& forall|i: int| left <= i < after.len() ==> !(#[trigger] after[i]).1 && after[i].0 >= next
}

/// PO-1, PO-2. The rows after their end was put in order, one by one.
proof fn lemma_tidied_rows(form: PollFormModel, kept: Option<u64>) -> (r: ((int, int), int))
    requires
        spec_given(form.rows, form.next),
        form.most matches Some(most) ==> form.several && most >= 2,
    ensures
        ({
            let after = spec_tidied(form, form.rows, kept);
            &&& spec_sound(after)
            &&& after.next >= form.next && after.several == form.several && after.most == form.most
            &&& spec_cut(form.rows, after.rows, form.next, r.0, r.1)
            &&& r.0.1 >= 0 ==> kept == Some(form.rows[r.0.1].0)
            &&& forall|i: int|
                0 <= i < form.rows.len() && kept == Some((#[trigger] form.rows[i]).0) ==> i < r.0.0
                    || r.0.1 >= 0
            &&& form.next == u64::MAX || (form.rows.len() >= 2 && (!form.rows.last().1
                || form.rows.len() == MAX_ANSWERS)) ==> after.next == form.next && after.rows.len()
                == r.1
            &&& r.1 < form.rows.len() ==> after.rows.len() == r.1
        }),
{
    let rows = form.rows;
    let left = spec_dropped(rows, kept);
    let cut = lemma_dropped(rows, kept);
    let mid = PollFormModel { rows: left, ..form };
    lemma_padded(mid);
    let after = spec_tidied(form, rows, kept);
    assert forall|i: int| 0 <= i < left.len() implies #[trigger] after.rows[i] == rows[spec_from(
        cut,
        i,
    )] by {
        assert(after.rows[i] == mid.rows[i]);
    }
    assert forall|i: int, j: int| 0 <= i < j < after.rows.len() implies (#[trigger] after.rows[i]).0
        != (#[trigger] after.rows[j]).0 by {
        if j < left.len() {
            assert(rows[spec_from(cut, i)].0 != rows[spec_from(cut, j)].0);
        }
    }
    (cut, left.len() as int)
}

/// PO-2, PO-3. What cutting the end does, by keys.
proof fn lemma_cut_by_keys(form: PollFormModel, after: PollFormModel, cut: (int, int), left: int)
    requires
        spec_given(form.rows, form.next),
        spec_cut(form.rows, after.rows, form.next, cut, left),
    ensures
        forall|i: int|
            0 <= i < form.rows.len() && (#[trigger] form.rows[i]).1 ==> i < after.rows.len()
                && after.rows[i] == form.rows[i],
        forall|row: u64| #[trigger] after.filled(row) <==> form.filled(row),
        forall|row: u64| #[trigger] after.has(row) ==> form.has(row) || row >= form.next,
        after.rows.len() == left ==> forall|row: u64| #[trigger] after.has(row) ==> form.has(row),
        forall|a: u64, b: u64| #[trigger]
            form.before(a, b) && after.has(a) && after.has(b) ==> after.before(a, b),
{
    let rows = form.rows;
    assert forall|i: int| 0 <= i < rows.len() && (#[trigger] rows[i]).1 implies i < after.rows.len()
        && after.rows[i] == rows[i] by {
        assert(i < cut.0);
    }
    assert forall|row: u64| #[trigger] after.filled(row) <==> form.filled(row) by {
        if after.filled(row) {
            let i = choose|i: int| 0 <= i < after.rows.len() && after.rows[i] == (row, true);
            assert(rows[spec_from(cut, i)] == (row, true));
        }
        if form.filled(row) {
            let i = choose|i: int| 0 <= i < rows.len() && rows[i] == (row, true);
            assert(after.rows[i] == (row, true));
        }
    }
    assert forall|row: u64| #[trigger] after.has(row) implies form.has(row) || (row >= form.next
        && after.rows.len() > left) by {
        let i = choose|i: int| 0 <= i < after.rows.len() && (#[trigger] after.rows[i]).0 == row;
        if i < left {
            assert(rows[spec_from(cut, i)].0 == row);
        }
    }
}

/// PO-1 to PO-3. What putting the end of given rows in order does to them:
/// `form` has the rows as they are before it.
proof fn lemma_tidied(form: PollFormModel, kept: Option<u64>)
    requires
        spec_given(form.rows, form.next),
        form.most matches Some(most) ==> form.several && most >= 2,
    ensures
        ({
            let after = spec_tidied(form, form.rows, kept);
            &&& spec_sound(after)
            &&& after.next >= form.next && after.several == form.several && after.most
                == form.most
            // A row that holds text stays where it stands, and none comes.
            &&& forall|i: int|
                0 <= i < form.rows.len() && (#[trigger] form.rows[i]).1 ==> i < after.rows.len()
                    && after.rows[i] == form.rows[i]
            &&& forall|row: u64| #[trigger] after.filled(row) <==> form.filled(row)
            &&& forall|row: u64| #[trigger] after.has(row) ==> form.has(row) || row >= form.next
            &&& forall|a: u64, b: u64| #[trigger]
                form.before(a, b) && after.has(a) && after.has(b) ==> after.before(a, b)
            &&& forall|row: u64|
                kept == Some(row) && #[trigger] form.has(row) ==> after.has(
                    row,
                )
            // An end that lacks nothing gets nothing.
            &&& form.next == u64::MAX || (form.rows.len() >= 2 && (!form.rows.last().1
                || form.rows.len() == MAX_ANSWERS)) ==> after.next == form.next && forall|row: u64|
             #[trigger]
                after.has(row) ==> form.has(row)
            &&& kept is None ==> spec_same_but_for_the_end(form.rows, after.rows, form.next)
        }),
{
    let rows = form.rows;
    let after = spec_tidied(form, rows, kept);
    let (cut, left) = lemma_tidied_rows(form, kept);
    lemma_cut_by_keys(form, after, cut, left);
    assert forall|row: u64| kept == Some(row) && #[trigger] form.has(row) implies after.has(
        row,
    ) by {
        let i = choose|i: int| 0 <= i < rows.len() && (#[trigger] rows[i]).0 == row;
        let p = if i < cut.0 {
            i
        } else {
            cut.0
        };
        assert(after.rows[p] == rows[spec_from(cut, p)]);
    }
}

/// PO-3. The clauses of [`PollForm::write`].
proof fn lemma_written(form: PollFormModel, row: u64, filled: bool)
    requires
        spec_sound(form),
    ensures
        ({
            let after = spec_written(form, row, filled);
            let at = spec_at(form.rows, row);
            &&& form.has(row) <==> at >= 0
            &&& at >= 0 ==> spec_given(form.rows.update(at, (row, filled)), form.next)
            &&& after.has(row) <==> form.has(row)
            &&& form.has(row) ==> (after.filled(row) <==> filled)
            &&& forall|other: u64| #[trigger]
                after.filled(other) && other != row ==> form.filled(other)
            &&& forall|other: u64| #[trigger]
                form.filled(other) && other != row ==> after.filled(other)
            &&& forall|a: u64, b: u64| #[trigger]
                form.before(a, b) ==> after.before(a, b) || !after.has(a) || !after.has(b)
            &&& filled ==> forall|other: u64| #[trigger] form.has(other) ==> after.has(other)
            &&& !filled ==> forall|other: u64| #[trigger] after.has(other) ==> form.has(other)
            &&& forall|other: u64| #[trigger]
                after.has(other) && !form.has(other) ==> other >= form.next
            &&& after.next >= form.next && after.several == form.several && after.most == form.most
        }),
{
    let at = spec_at(form.rows, row);
    lemma_at(form.rows, row);
    if at >= 0 {
        let rows = form.rows.update(at, (row, filled));
        let mid = PollFormModel { rows, ..form };
        let after = spec_written(form, row, filled);
        assert(form.rows[at].0 == row);
        lemma_tidied(mid, Some(row));
        assert forall|other: u64| #[trigger] mid.has(other) <==> form.has(other) by {
            if mid.has(other) {
                let i = choose|i: int| 0 <= i < rows.len() && (#[trigger] rows[i]).0 == other;
                assert(form.rows[i].0 == other);
            }
            if form.has(other) {
                let i = choose|i: int| 0 <= i < rows.len() && (#[trigger] form.rows[i]).0 == other;
                assert(rows[i].0 == other);
            }
        }
        assert forall|other: u64| other != row implies (#[trigger] mid.filled(other)
            <==> form.filled(other)) by {
            if mid.filled(other) {
                let i = choose|i: int| 0 <= i < rows.len() && rows[i] == (other, true);
                assert(form.rows[i] == (other, true));
            }
            if form.filled(other) {
                let i = choose|i: int| 0 <= i < rows.len() && form.rows[i] == (other, true);
                assert(rows[i] == (other, true));
            }
        }
        lemma_filled_where_it_stands(mid, at);
        assert forall|a: u64, b: u64| #[trigger] form.before(a, b) implies mid.before(a, b) by {
            let (i, j) = choose|i: int, j: int|
                0 <= i < j < form.rows.len() && (#[trigger] form.rows[i]).0 == a && (
                #[trigger] form.rows[j]).0 == b;
            assert(rows[i].0 == a && rows[j].0 == b);
        }
        assert forall|other: u64| #[trigger] form.has(other) && filled implies after.has(other) by {
            // Nothing is dropped.
            assert(spec_dropped(rows, Some(row)) == rows);
            lemma_padded(mid);
            let i = choose|i: int| 0 <= i < rows.len() && (#[trigger] form.rows[i]).0 == other;
            assert(after.rows[i] == rows[i]);
        }
    }
}

/// PO-4. The clauses of [`PollForm::remove`].
proof fn lemma_removed(form: PollFormModel, row: u64)
    requires
        spec_sound(form),
    ensures
        ({
            let after = spec_removed(form, row);
            let keys = spec_keys_go(form, row);
            let at = spec_at(form.rows, row);
            &&& form.has(row) <==> at >= 0
            &&& at >= 0 ==> spec_given(form.rows.remove(at), form.next)
            &&& !after.has(row)
            &&& form.has(row) ==> exists|i: int|
                0 <= i < form.rows.len() && (#[trigger] form.rows[i]).0 == row
                    && spec_same_but_for_the_end(form.rows.remove(i), after.rows, form.next)
            &&& form.has(row) && after.next < u64::MAX ==> keys is Some
            &&& keys matches Some(to) ==> after.has(to)
            &&& forall|i: int|
                0 < i < form.rows.len() && (#[trigger] form.rows[i]).0 == row && after.has(
                    form.rows[i - 1].0,
                ) ==> keys == Some(form.rows[i - 1].0)
            &&& forall|i: int|
                0 < i < form.rows.len() && (#[trigger] form.rows[i]).0 == row && !after.has(
                    form.rows[i - 1].0,
                ) && after.rows.len() > 0 ==> keys == Some(after.rows.last().0)
            &&& form.rows.len() > 0 && form.rows[0].0 == row && after.rows.len() > 0 ==> keys
                == Some(after.rows[0].0)
            &&& after.next >= form.next && after.several == form.several && after.most == form.most
        }),
{
    let at = spec_at(form.rows, row);
    lemma_at(form.rows, row);
    if at >= 0 {
        let rows = form.rows.remove(at);
        let mid = PollFormModel { rows, ..form };
        let after = spec_removed(form, row);
        assert(form.rows[at].0 == row);
        lemma_tidied(mid, None);
        assert(!mid.has(row));
        assert(spec_same_but_for_the_end(form.rows.remove(at), after.rows, form.next));
        if at > 0 {
            assert(rows[at - 1] == form.rows[at - 1]);
        }
    }
}

/// PO-5. The clauses of [`PollForm::place`].
proof fn lemma_placed(form: PollFormModel, row: u64, to: int)
    requires
        spec_sound(form),
        0 <= to,
    ensures
        ({
            let after = spec_placed(form, row, to);
            let moved = spec_moves(form, row, to);
            let at = spec_at(form.rows, row);
            &&& moved ==> spec_given(
                form.rows.remove(at).insert(spec_goal(form, to), (row, true)),
                form.next,
            )
            &&& moved ==> form.filled(row) && after.rows != form.rows
            &&& form.filled(row) && (exists|j: int|
                to <= j < form.rows.len() && (#[trigger] form.rows[j]).1) ==> to < after.rows.len()
                && after.rows[to] == (row, true)
            &&& form.filled(row) && !(exists|j: int|
                to <= j < form.rows.len() && (#[trigger] form.rows[j]).1) ==> forall|other: u64|
             #[trigger]
                after.filled(other) ==> !after.before(row, other)
            &&& forall|other: u64|
                #![trigger after.filled(other)]
                #![trigger form.filled(other)]
                after.filled(other) <==> form.filled(other)
            &&& forall|other: u64| #[trigger] after.has(other) ==> form.has(other)
            &&& forall|a: u64, b: u64| #[trigger]
                form.before(a, b) && a != row && b != row ==> after.before(a, b) || !after.has(a)
                    || !after.has(b)
            &&& after.next == form.next && after.several == form.several && after.most == form.most
        }),
{
    let at = spec_at(form.rows, row);
    let last = spec_last_filled(form.rows);
    let goal = spec_goal(form, to);
    let after = spec_placed(form, row, to);
    lemma_at(form.rows, row);
    lemma_last_filled(form.rows);
    if form.filled(row) {
        let i = choose|i: int| 0 <= i < form.rows.len() && form.rows[i] == (row, true);
        assert(form.rows[i].0 == row);
        assert(i == at);
    }
    if spec_moves(form, row, to) {
        let rows = form.rows.remove(at).insert(goal, (row, true));
        let mid = PollFormModel { rows, ..form };
        assert(rows[goal] == (row, true));
        lemma_placed_given(form, row, to);
        lemma_lifted(form, at, goal);
        lemma_tidied(mid, None);
        assert(after.rows[goal] == (row, true));
        assert(form.rows[goal].0 != row);
        if form.rows.len() > 0 && last < form.rows.len() - 1 {
            assert(rows.last() == form.rows.last());
        }
    }
}

/// PO-5. A row that is lifted out at `at` and put in at `goal`, by keys.
proof fn lemma_lifted(form: PollFormModel, at: int, goal: int)
    requires
        spec_given(form.rows, form.next),
        0 <= at < form.rows.len(),
        0 <= goal < form.rows.len(),
    ensures
        ({
            let mid = PollFormModel {
                rows: form.rows.remove(at).insert(goal, form.rows[at]),
                ..form
            };
            &&& forall|other: u64| #[trigger] mid.has(other) ==> form.has(other)
            &&& forall|other: u64| #[trigger] mid.filled(other) <==> form.filled(other)
            &&& forall|a: u64, b: u64| #[trigger]
                form.before(a, b) && a != form.rows[at].0 && b != form.rows[at].0 ==> mid.before(
                    a,
                    b,
                )
        }),
{
    let row = form.rows[at].0;
    let less = form.rows.remove(at);
    let rows = less.insert(goal, form.rows[at]);
    let mid = PollFormModel { rows, ..form };
    // Where each row but the one that moves comes from, and goes to.
    let from = |i: int|
        {
            let k = if i < goal {
                i
            } else {
                i - 1
            };
            if k < at {
                k
            } else {
                k + 1
            }
        };
    let dest = |i: int|
        {
            let k = if i < at {
                i
            } else {
                i - 1
            };
            if k < goal {
                k
            } else {
                k + 1
            }
        };
    assert(rows[goal] == form.rows[at]);
    assert forall|i: int| 0 <= i < rows.len() && i != goal implies #[trigger] rows[i]
        == form.rows[from(i)] && from(i) != at by {}
    assert forall|i: int| 0 <= i < form.rows.len() && i != at implies #[trigger] form.rows[i]
        == rows[dest(i)] && dest(i) != goal by {}
    assert forall|other: u64| #[trigger] mid.has(other) implies form.has(other) by {
        let i = choose|i: int| 0 <= i < rows.len() && (#[trigger] rows[i]).0 == other;
        if i != goal {
            assert(form.rows[from(i)].0 == other);
        } else {
            assert(form.rows[at].0 == other);
        }
    }
    assert forall|other: u64| #[trigger] mid.filled(other) <==> form.filled(other) by {
        if mid.filled(other) {
            let i = choose|i: int| 0 <= i < rows.len() && rows[i] == (other, true);
        }
        if form.filled(other) {
            let i = choose|i: int| 0 <= i < form.rows.len() && form.rows[i] == (other, true);
            if i != at {
                assert(rows[dest(i)] == (other, true));
            }
        }
    }
}

/// PO-5. The rows with the one at `at` and the one after it exchanged.
spec fn spec_swapped(rows: Seq<(u64, bool)>, at: int) -> Seq<(u64, bool)> {
    rows.update(at, rows[at + 1]).update(at + 1, rows[at])
}

/// PO-5. A row lifted out and put in one place on, and back.
proof fn lemma_swapped(rows: Seq<(u64, bool)>, next: u64, at: int)
    requires
        spec_given(rows, next),
        0 <= at,
        at + 1 < rows.len(),
    ensures
        spec_given(spec_swapped(rows, at), next),
        rows.remove(at).insert(at + 1, rows[at]) == spec_swapped(rows, at),
        spec_swapped(rows, at).remove(at + 1).insert(at, rows[at]) == rows,
{
}

/// PO-5. A row that is lifted out and put in elsewhere leaves the keys as
/// they were.
proof fn lemma_placed_given(form: PollFormModel, row: u64, to: int)
    requires
        spec_sound(form),
        0 <= to,
        spec_moves(form, row, to),
    ensures
        spec_given(
            form.rows.remove(spec_at(form.rows, row)).insert(spec_goal(form, to), (row, true)),
            form.next,
        ),
{
    let at = spec_at(form.rows, row);
    lemma_at(form.rows, row);
    lemma_last_filled(form.rows);
    let less = form.rows.remove(at);
    assert forall|i: int| 0 <= i < less.len() implies (#[trigger] less[i]).0 < form.next
        && less[i].0 != row by {}
}

/// PO-6. The field after, the one before, and one straight after another.
proof fn lemma_follows(form: PollFormModel, first: PollField, second: PollField)
    requires
        spec_sound(form),
    ensures
        spec_next(form, first) == Some(second) <==> spec_follows(form, first, second),
        spec_previous(form, second) == Some(first) <==> spec_follows(form, first, second),
{
    if let PollField::Answer(row) = first {
        lemma_at(form.rows, row);
    }
    if let PollField::Answer(row) = second {
        lemma_at(form.rows, row);
    }
    if spec_next(form, first) == Some(second) {
        let at = match first {
            PollField::Question => -1,
            PollField::Answer(row) => spec_at(form.rows, row),
        };
        assert(second == PollField::Answer(form.rows[at + 1].0));
    }
    if spec_previous(form, second) == Some(first) {
        let at = spec_at(form.rows, second->Answer_0);
        assert(second == PollField::Answer(form.rows[at].0));
    }
}

/// PO-2. Rows whose end is in order stay as they are.
proof fn lemma_in_order(form: PollFormModel, rows: Seq<(u64, bool)>, kept: Option<u64>)
    requires
        rows.len() > 2 ==> rows.last().1 || rows[rows.len() - 2].1,
        form.next == u64::MAX || (rows.len() >= 2 && (rows.len() >= MAX_ANSWERS || !rows.last().1)),
    ensures
        spec_tidied(form, rows, kept) == (PollFormModel { rows, ..form }),
{
}

// ---------------------------------------------------------------------------
// The properties, a second time.
// ---------------------------------------------------------------------------
/// PO-1, PO-2. Putting the end in order makes a sound form of any rows with
/// keys of their own that were given before, and leaves a sound form alone,
/// whichever row is kept.
pub proof fn lemma_po2_the_end_in_order(
    form: PollFormModel,
    rows: Seq<(u64, bool)>,
    kept: Option<u64>,
)
    requires
        spec_sound(form),
        rows.len() <= 20,
        forall|i: int, j: int|
            0 <= i < j < rows.len() ==> (#[trigger] rows[i]).0 != (#[trigger] rows[j]).0,
        forall|i: int| 0 <= i < rows.len() ==> (#[trigger] rows[i]).0 < form.next,
    ensures
        spec_sound(spec_tidied(form, rows, kept)),
        kept is None ==> spec_same_but_for_the_end(
            rows,
            spec_tidied(form, rows, kept).rows,
            form.next,
        ),
        spec_tidied(form, form.rows, kept) == form,
{
    lemma_tidied(PollFormModel { rows, ..form }, kept);
    lemma_in_order(form, form.rows, kept);
}

/// A form with these rows, for the values below: one answer to choose.
pub closed spec fn spec_with_rows(rows: Seq<(u64, bool)>, next: u64) -> PollFormModel {
    PollFormModel { rows, next, several: false, most: None }
}

/// PO-2, PO-3. What writing does, in values.
pub proof fn lemma_po3_written_in_values()
    ensures
// The first text in a new form: the second row is still there for it.

        spec_written(spec_with_rows(seq![(0, false), (1, false)], 2), 0, true) == spec_with_rows(
            seq![(0, true), (1, false)],
            2,
        ),
        // A text in the last row: an empty one comes.
        spec_written(spec_with_rows(seq![(0, true), (1, false)], 2), 1, true) == spec_with_rows(
            seq![(0, true), (1, true), (2, false)],
            3,
        ),
        // Its text goes again: the empty one after it goes, not the row itself.
        spec_written(spec_with_rows(seq![(0, true), (1, true), (2, false)], 3), 1, false)
            == spec_with_rows(seq![(0, true), (1, false)], 3),
        // An answer in the middle is emptied: its row stays.
        spec_written(spec_with_rows(seq![(0, true), (1, true), (2, false)], 3), 0, false)
            == spec_with_rows(seq![(0, false), (1, true), (2, false)], 3),
        // The last answer is emptied behind an empty row: both others go.
        spec_written(
            spec_with_rows(seq![(0, true), (1, false), (2, true), (3, false)], 4),
            2,
            false,
        ) == spec_with_rows(seq![(0, true), (2, false)], 4),
        // Two rows stay in any case.
        spec_written(spec_with_rows(seq![(0, false), (1, true), (2, false)], 3), 1, false)
            == spec_with_rows(seq![(0, false), (1, false)], 3),
        // A key the form does not have.
        spec_written(spec_with_rows(seq![(0, true), (1, false)], 2), 7, true) == spec_with_rows(
            seq![(0, true), (1, false)],
            2,
        ),
{
    assert(spec_written(spec_with_rows(seq![(0, false), (1, false)], 2), 0, true) == spec_with_rows(
        seq![(0, true), (1, false)],
        2,
    )) by (compute);
    assert(spec_written(spec_with_rows(seq![(0, true), (1, false)], 2), 1, true) == spec_with_rows(
        seq![(0, true), (1, true), (2, false)],
        3,
    )) by (compute);
    assert(spec_written(spec_with_rows(seq![(0, true), (1, true), (2, false)], 3), 1, false)
        == spec_with_rows(seq![(0, true), (1, false)], 3)) by (compute);
    assert(spec_written(spec_with_rows(seq![(0, true), (1, true), (2, false)], 3), 0, false)
        == spec_with_rows(seq![(0, false), (1, true), (2, false)], 3)) by (compute);
    assert(spec_written(
        spec_with_rows(seq![(0, true), (1, false), (2, true), (3, false)], 4),
        2,
        false,
    ) == spec_with_rows(seq![(0, true), (2, false)], 4)) by (compute);
    assert(spec_written(spec_with_rows(seq![(0, false), (1, true), (2, false)], 3), 1, false)
        == spec_with_rows(seq![(0, false), (1, false)], 3)) by (compute);
    assert(spec_written(spec_with_rows(seq![(0, true), (1, false)], 2), 7, true) == spec_with_rows(
        seq![(0, true), (1, false)],
        2,
    )) by (compute);
}

/// PO-2, PO-3. The twentieth row has none after it.
pub proof fn lemma_po2_twenty_rows(form: PollFormModel, row: u64)
    requires
        spec_sound(form),
        form.next < u64::MAX,
        row == form.rows.last().0,
        !form.rows.last().1,
    ensures
        form.rows.len() == 20 ==> spec_written(form, row, true).rows == form.rows.update(
            19,
            (row, true),
        ),
        form.rows.len() < 20 ==> spec_written(form, row, true).rows == form.rows.update(
            form.rows.len() - 1,
            (row, true),
        ).push((form.next, false)),
{
    let last = form.rows.len() - 1;
    lemma_at_is(form.rows, form.next, last);
    let rows = form.rows.update(last, (row, true));
    if form.rows.len() < 20 {
        let more = PollFormModel {
            rows: rows.push((form.next, false)),
            next: (form.next + 1) as u64,
            ..form
        };
        assert(spec_padded(more) == more);
    } else {
    }
}

/// PO-4. What taking out does, in values, and where the keys go.
pub proof fn lemma_po4_removed_in_values()
    ensures
        ({
            let form = spec_with_rows(seq![(0, true), (1, true), (2, true), (3, false)], 4);
            &&& spec_removed(form, 1) == spec_with_rows(seq![(0, true), (2, true), (3, false)], 4)
            &&& spec_keys_go(form, 1) == Some(0u64)
            &&& spec_removed(form, 0) == spec_with_rows(seq![(1, true), (2, true), (3, false)], 4)
            &&& spec_keys_go(form, 0) == Some(
                1u64,
            )
            // The empty last row: another comes in its place.
            &&& spec_removed(form, 3) == spec_with_rows(
                seq![(0, true), (1, true), (2, true), (4, false)],
                5,
            )
            &&& spec_keys_go(form, 3) == Some(2u64)
            &&& spec_removed(form, 9) == form
            &&& spec_keys_go(form, 9) is None
        }),
        ({
            // Two rows stay in any case.
            let form = spec_with_rows(seq![(0, true), (1, false)], 2);
            &&& spec_removed(form, 0) == spec_with_rows(seq![(1, false), (2, false)], 3)
            &&& spec_keys_go(form, 0) == Some(1u64)
        }),
        ({
            // The row before it goes with the end: the keys go to the last.
            let form = spec_with_rows(
                seq![(0, true), (1, false), (2, false), (3, true), (4, false)],
                5,
            );
            &&& spec_removed(form, 3) == spec_with_rows(seq![(0, true), (1, false)], 5)
            &&& spec_keys_go(form, 3) == Some(1u64)
        }),
{
    assert(({
        let form = spec_with_rows(seq![(0, true), (1, true), (2, true), (3, false)], 4);
        &&& spec_removed(form, 1) == spec_with_rows(seq![(0, true), (2, true), (3, false)], 4)
        &&& spec_keys_go(form, 1) == Some(0u64)
        &&& spec_removed(form, 0) == spec_with_rows(seq![(1, true), (2, true), (3, false)], 4)
        &&& spec_keys_go(form, 0) == Some(1u64)
        &&& spec_removed(form, 3) == spec_with_rows(
            seq![(0, true), (1, true), (2, true), (4, false)],
            5,
        )
        &&& spec_keys_go(form, 3) == Some(2u64)
        &&& spec_removed(form, 9) == form
        &&& spec_keys_go(form, 9) is None
    })) by (compute);
    assert(({
        let form = spec_with_rows(seq![(0, true), (1, false)], 2);
        &&& spec_removed(form, 0) == spec_with_rows(seq![(1, false), (2, false)], 3)
        &&& spec_keys_go(form, 0) == Some(1u64)
    })) by (compute);
    assert(({
        let form = spec_with_rows(
            seq![(0, true), (1, false), (2, false), (3, true), (4, false)],
            5,
        );
        &&& spec_removed(form, 3) == spec_with_rows(seq![(0, true), (1, false)], 5)
        &&& spec_keys_go(form, 3) == Some(1u64)
    })) by (compute);
}

/// PO-5. What moving does, in values.
pub proof fn lemma_po5_placed_in_values()
    ensures
        ({
            let form = spec_with_rows(seq![(0, true), (1, true), (2, true), (3, false)], 4);
            &&& spec_placed(form, 0, 2) == spec_with_rows(
                seq![(1, true), (2, true), (0, true), (3, false)],
                4,
            )
            &&& spec_placed(form, 2, 0) == spec_with_rows(
                seq![(2, true), (0, true), (1, true), (3, false)],
                4,
            )
            // Past the last answer: behind it, and before the empty row.
            &&& spec_placed(form, 0, 3) == spec_placed(form, 0, 2)
            &&& spec_placed(form, 0, 100) == spec_placed(form, 0, 2)
            &&& spec_moves(form, 0, 1) && spec_moves(form, 0, 3)
            &&& !spec_moves(form, 2, 3) && !spec_moves(
                form,
                1,
                1,
            )
            // An empty row, and a key the form does not have.
            &&& !spec_moves(form, 3, 0) && !spec_moves(form, 9, 0)
        }),
        ({
            // The last answer moves before an empty row, and one of two goes.
            let form = spec_with_rows(seq![(0, true), (1, false), (2, true), (3, false)], 4);
            spec_placed(form, 2, 0) == spec_with_rows(seq![(2, true), (0, true), (1, false)], 4)
        }),
{
    assert(({
        let form = spec_with_rows(seq![(0, true), (1, true), (2, true), (3, false)], 4);
        &&& spec_placed(form, 0, 2) == spec_with_rows(
            seq![(1, true), (2, true), (0, true), (3, false)],
            4,
        )
        &&& spec_placed(form, 2, 0) == spec_with_rows(
            seq![(2, true), (0, true), (1, true), (3, false)],
            4,
        )
        &&& spec_placed(form, 0, 3) == spec_placed(form, 0, 2)
        &&& spec_placed(form, 0, 100) == spec_placed(form, 0, 2)
        &&& spec_moves(form, 0, 1) && spec_moves(form, 0, 3)
        &&& !spec_moves(form, 2, 3) && !spec_moves(form, 1, 1)
        &&& !spec_moves(form, 3, 0) && !spec_moves(form, 9, 0)
    })) by (compute);
    assert(({
        let form = spec_with_rows(seq![(0, true), (1, false), (2, true), (3, false)], 4);
        spec_placed(form, 2, 0) == spec_with_rows(seq![(2, true), (0, true), (1, false)], 4)
    })) by (compute);
}

/// PO-5. A row moved one place and back stands where it stood, as "answer
/// down" and "answer up" do, where the row it changes places with holds text.
pub proof fn lemma_po5_down_and_up_again(form: PollFormModel, at: int)
    requires
        spec_sound(form),
        0 <= at,
        at + 1 < form.rows.len(),
        form.rows[at].1,
        form.rows[at + 1].1,
    ensures
        spec_moves(form, form.rows[at].0, at + 1),
        spec_placed(form, form.rows[at].0, at + 1).rows[at] == form.rows[at + 1],
        spec_placed(spec_placed(form, form.rows[at].0, at + 1), form.rows[at].0, at) == form,
{
    let row = form.rows[at].0;
    let rows = spec_swapped(form.rows, at);
    let down = PollFormModel { rows, ..form };
    lemma_swapped(form.rows, form.next, at);
    lemma_at_is(form.rows, form.next, at);
    lemma_last_filled(form.rows);
    lemma_in_order(form, rows, None);
    assert(spec_placed(form, row, at + 1) == down);
    lemma_at_is(rows, form.next, at + 1);
    lemma_last_filled(rows);
    lemma_in_order(down, form.rows, None);
}

/// PO-6. The fields in a row, in values, and the way back.
pub proof fn lemma_po6_the_way_through(form: PollFormModel, first: PollField, second: PollField)
    requires
        spec_sound(form),
    ensures
        spec_next(form, first) == Some(second) <==> spec_previous(form, second) == Some(first),
        ({
            let two = spec_with_rows(seq![(5, true), (3, false)], 6);
            &&& spec_next(two, PollField::Question) == Some(PollField::Answer(5))
            &&& spec_next(two, PollField::Answer(5)) == Some(PollField::Answer(3))
            &&& spec_next(two, PollField::Answer(3)) is None
            &&& spec_next(two, PollField::Answer(4)) is None
            &&& spec_previous(two, PollField::Question) is None
            &&& spec_previous(two, PollField::Answer(5)) == Some(PollField::Question)
            &&& spec_previous(two, PollField::Answer(4)) is None
        }),
{
    lemma_follows(form, first, second);
    assert({
        let two = spec_with_rows(seq![(5, true), (3, false)], 6);
        &&& spec_next(two, PollField::Question) == Some(PollField::Answer(5))
        &&& spec_next(two, PollField::Answer(5)) == Some(PollField::Answer(3))
        &&& spec_next(two, PollField::Answer(3)) is None
        &&& spec_next(two, PollField::Answer(4)) is None
        &&& spec_previous(two, PollField::Question) is None
        &&& spec_previous(two, PollField::Answer(5)) == Some(PollField::Question)
        &&& spec_previous(two, PollField::Answer(4)) is None
    }) by (compute);
}

/// PO-8. What PL-17 can find in a poll that the form gives: its question is
/// blank, or it has no answer. `texts` are the texts of the rows of
/// `answers`, none of which is blank, as `write` was told of each.
pub proof fn lemma_po8_only_two_faults(form: PollFormModel, question: Seq<u8>, texts: Seq<Seq<u8>>)
    requires
        spec_sound(form),
        texts.len() == spec_filled_keys(form.rows).len(),
        forall|i: int| 0 <= i < texts.len() ==> !spec_blank(#[trigger] texts[i]),
    ensures
        0 <= spec_may_choose(form) <= u64::MAX,
        ({
            let fault = spec_draft_fault(question, texts, spec_may_choose(form) as u64);
            &&& fault is None || fault == Some(DraftFault::NoQuestion) || fault == Some(
                DraftFault::NoAnswers,
            )
            &&& fault is None <==> !spec_blank(question) && texts.len() > 0
        }),
{
    lemma_filled_keys(form);
}

/// PO-8, PO-9. How many may be chosen of five answers, in values, as the
/// number and the answers change.
pub proof fn lemma_po8_the_number_in_values()
    ensures
        ({
            let five = spec_with_rows(
                seq![(0, true), (1, true), (2, true), (3, true), (4, true), (5, false)],
                6,
            );
            let any = spec_toggled(five);
            let four = spec_fewer(any);
            let three = spec_fewer(four);
            let two = spec_fewer(three);
            &&& spec_may_choose(five) == 1
            &&& spec_may_choose(any) == 5 && !spec_in_force(any)
            &&& spec_may_choose(four) == 4 && spec_in_force(four)
            &&& spec_may_choose(three) == 3
            &&& spec_may_choose(two) == 2 && !spec_may_fewer(two) && spec_fewer(two)
                == two
            // Up again, to as many as there are.
            &&& spec_may_choose(spec_more(three)) == 4 && spec_in_force(spec_more(three))
            &&& spec_more(four) == any
            &&& spec_more(any)
                == any
            // A sixth answer: as many as there are is six, a number stays.
            &&& spec_may_choose(spec_written(any, 5, true)) == 6
            &&& spec_may_choose(spec_written(four, 5, true))
                == 4
            // Four answers: the number set is all of them, and is not
            // forgotten. Three, and five again.
            &&& spec_may_choose(spec_removed(four, 0)) == 4
            &&& !spec_in_force(spec_removed(four, 0))
            &&& spec_may_choose(spec_removed(spec_removed(four, 0), 1)) == 3
            &&& spec_may_choose(spec_written(spec_removed(four, 0), 5, true)) == 4
            &&& spec_in_force(
                spec_written(spec_removed(four, 0), 5, true),
            )
            // One answer or several, and back: the number is forgotten.
            &&& spec_may_choose(spec_toggled(three)) == 1
            &&& spec_toggled(spec_toggled(three)) == any
        }),
{
    assert(({
        let five = spec_with_rows(
            seq![(0, true), (1, true), (2, true), (3, true), (4, true), (5, false)],
            6,
        );
        let any = spec_toggled(five);
        let four = spec_fewer(any);
        let three = spec_fewer(four);
        let two = spec_fewer(three);
        &&& spec_may_choose(five) == 1
        &&& spec_may_choose(any) == 5 && !spec_in_force(any)
        &&& spec_may_choose(four) == 4 && spec_in_force(four)
        &&& spec_may_choose(three) == 3
        &&& spec_may_choose(two) == 2 && !spec_may_fewer(two) && spec_fewer(two) == two
        &&& spec_may_choose(spec_more(three)) == 4 && spec_in_force(spec_more(three))
        &&& spec_more(four) == any
        &&& spec_more(any) == any
        &&& spec_may_choose(spec_written(any, 5, true)) == 6
        &&& spec_may_choose(spec_written(four, 5, true)) == 4
        &&& spec_may_choose(spec_removed(four, 0)) == 4
        &&& !spec_in_force(spec_removed(four, 0))
        &&& spec_may_choose(spec_removed(spec_removed(four, 0), 1)) == 3
        &&& spec_may_choose(spec_written(spec_removed(four, 0), 5, true)) == 4
        &&& spec_in_force(spec_written(spec_removed(four, 0), 5, true))
        &&& spec_may_choose(spec_toggled(three)) == 1
        &&& spec_toggled(spec_toggled(three)) == any
    })) by (compute);
}

} // verus!
