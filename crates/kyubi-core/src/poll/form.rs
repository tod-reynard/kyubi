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
use super::{DraftFault, MAX_ANSWERS, spec_blank, spec_draft_fault};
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
// The stubs read no field yet. The proved bodies do, and this goes then.
#[expect(dead_code, reason = "the bodies are stubs until they are proved")]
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
        PollForm { rows: Vec::new(), next: 0, several: false, most: None }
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
        Vec::new()
    }

    /// PO-3. Whether the row holds text; `false` for a key the form does not
    /// have. The function has no precondition and never panics.
    pub fn filled(&self, row: u64) -> (filled: bool)
        ensures
            filled == (spec_at(self@.rows, row) >= 0 && self@.rows[spec_at(self@.rows, row)].1),
            filled <==> self@.filled(row),
            filled ==> self@.has(row),
    {
        let _ = row;
        false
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
        let _ = (row, text);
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
        let _ = row;
        None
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
        let _ = (row, to);
        false
    }

    /// PO-6. The field after this one: the first answer after the question,
    /// and the next row after a row. `None` after the last, and for a key the
    /// form does not have. The function has no precondition and never panics.
    pub fn next(&self, from: PollField) -> (field: Option<PollField>)
        ensures
            field == spec_next(self@, from),
            forall|to: PollField| field == Some(to) <==> #[trigger] spec_follows(self@, from, to),
    {
        let _ = from;
        None
    }

    /// PO-6. The field before this one: the question before the first answer.
    /// `None` before the question, and for a key the form does not have. The
    /// function has no precondition and never panics.
    pub fn previous(&self, from: PollField) -> (field: Option<PollField>)
        ensures
            field == spec_previous(self@, from),
            forall|to: PollField| field == Some(to) <==> #[trigger] spec_follows(self@, to, from),
    {
        let _ = from;
        None
    }

    /// PO-9. Whether a person may choose several answers. The function has no
    /// precondition and never panics.
    pub fn several(&self) -> (several: bool)
        ensures
            several == self@.several,
    {
        false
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
        false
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
        false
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
        false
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
        0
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
        Vec::new()
    }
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
}

} // verus!
