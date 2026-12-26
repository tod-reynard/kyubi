// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Taking a device's name away: what is read, what is sent, and what is said
//! of the end.
//!
//! Component 5 of [verification.md](../../../../../docs/verification.md),
//! properties DN-19 (the permit), DN-20 and DN-21
//! ([D545](../../../../../docs/architecture.md#decision-records)). A server
//! keeps a blank name where it is told to keep one, which can be told from no
//! name, so the blank one is the last resort: kyubi reads the device first,
//! sends a rename without a name, reads again, and sends the empty name only
//! if a name still stands.
//!
//! The account's actor asks [`removal_permit`] with the dialog's
//! [`RemovalAsk`] and gives the permit to [`RemovalPermit::begin`]. From then
//! on it holds one [`RemovalStep`] at a time and does what it says:
//!
//! | Step | What the actor does | Then |
//! |---|---|---|
//! | `Read` | `GET /devices/{deviceId}`, once | [`RemovalRead::answered`] |
//! | `Send` | `PUT /devices/{deviceId}`, once, with [`RemovalRequest::display_name`] | [`RemovalRequest::over`] |
//! | `End` | tells the dialog the [`RemovalOutcome`] | |
//!
//! Each step is used up by its answer, can be made only here and cannot be
//! copied, so there is no answer that does not fit and no request twice. How
//! a request ended is not asked: refused, taken or without an answer, the
//! next step is a read, and only what a read finds is believed.
//!
//! No name enters: [`name_found`] tells no name, the empty one and any other
//! apart.
use super::RemovalAsk;
#[cfg(verus_only)]
use super::spec_blank;
use crate::key_pool::AcctId;
use vstd::prelude::*;

verus! {

/// What a read of the device found for its name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NameFound {
    /// No name: the field is missing or `null`.
    Absent,
    /// The empty name.
    Empty,
    /// A name of at least one character, white space alone among them.
    Named,
}

/// How a removal ended: what the last read showed, and no more.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RemovalOutcome {
    /// The device has no name.
    NoName {
        /// Whether it had none, or an empty one, before anything was sent:
        /// then nothing was.
        already: bool,
    },
    /// The device has an empty name.
    EmptyName {
        /// Whether it had it before anything was sent: then nothing was.
        already: bool,
    },
    /// Both requests went out, and a name still stands.
    StillNamed,
    /// The device could not be read, and nothing was sent.
    NotSent,
    /// A request went out, and the read after it failed: the name may be gone
    /// or not.
    Unknown,
}

/// A step of a removal, as the specification reads it.
pub ghost enum RemovalModel {
    /// The read before anything is sent.
    FirstRead,
    /// The rename without a name.
    SendNoName,
    /// The read after it.
    SecondRead,
    /// The rename to the empty name.
    SendEmpty,
    /// The read after that.
    LastRead,
    /// The end.
    End(RemovalOutcome),
}

/// DN-20. What a device's name is to a removal.
pub closed spec fn spec_name_found(name: Option<Seq<char>>) -> NameFound {
    match name {
        None => NameFound::Absent,
        Some(text) => if text.len() == 0 {
            NameFound::Empty
        } else {
            NameFound::Named
        },
    }
}

/// DN-20, DN-21. The step after a read that found `found`, or failed.
pub closed spec fn spec_after_read(step: RemovalModel, found: Option<NameFound>) -> RemovalModel {
    let first = step is FirstRead;
    match found {
        None => RemovalModel::End(
            if first {
                RemovalOutcome::NotSent
            } else {
                RemovalOutcome::Unknown
            },
        ),
        Some(NameFound::Absent) => RemovalModel::End(RemovalOutcome::NoName { already: first }),
        Some(NameFound::Empty) => RemovalModel::End(RemovalOutcome::EmptyName { already: first }),
        Some(NameFound::Named) => match step {
            RemovalModel::FirstRead => RemovalModel::SendNoName,
            RemovalModel::SecondRead => RemovalModel::SendEmpty,
            _ => RemovalModel::End(RemovalOutcome::StillNamed),
        },
    }
}

/// DN-20. The step after a request: the read that follows it.
pub closed spec fn spec_after_request(step: RemovalModel) -> RemovalModel {
    if step is SendNoName {
        RemovalModel::SecondRead
    } else {
        RemovalModel::LastRead
    }
}

/// How many steps a removal can still take after this one.
spec fn spec_steps_left(step: RemovalModel) -> nat {
    match step {
        RemovalModel::FirstRead => 5,
        RemovalModel::SendNoName => 4,
        RemovalModel::SecondRead => 3,
        RemovalModel::SendEmpty => 2,
        RemovalModel::LastRead => 1,
        RemovalModel::End(_) => 0,
    }
}

/// DN-20, DN-21. All the steps from `step` to the end, in their order, on a
/// device whose reads give `reads` one after the other: `None` for one that
/// fails, as one past the end of `reads` does.
spec fn spec_steps_from(step: RemovalModel, reads: Seq<Option<NameFound>>) -> Seq<RemovalModel>
    decreases spec_steps_left(step),
{
    match step {
        RemovalModel::End(_) => seq![step],
        RemovalModel::SendNoName | RemovalModel::SendEmpty => seq![step] + spec_steps_from(
            spec_after_request(step),
            reads,
        ),
        _ => if reads.len() == 0 {
            seq![step, spec_after_read(step, None)]
        } else {
            seq![step] + spec_steps_from(spec_after_read(step, reads[0]), reads.drop_first())
        },
    }
}

/// DN-20, DN-21. All the steps of a removal, from its first read on.
pub closed spec fn spec_removal(reads: Seq<Option<NameFound>>) -> Seq<RemovalModel> {
    spec_steps_from(RemovalModel::FirstRead, reads)
}

/// DN-21. Whether an outcome says that the name is gone.
pub closed spec fn spec_name_gone(outcome: RemovalOutcome) -> bool {
    match outcome {
        RemovalOutcome::NoName { .. } | RemovalOutcome::EmptyName { .. } => true,
        RemovalOutcome::StillNamed | RemovalOutcome::NotSent | RemovalOutcome::Unknown => false,
    }
}

/// The permission to take the name of an account's device away. Only
/// [`removal_permit`] makes one, from the user's own answer to the dialog's
/// question, and it cannot be copied. [`RemovalPermit::begin`] uses it up.
pub struct RemovalPermit {
    /// The account it was given to. It is ghost state, erased from the built
    /// code; the underscore tells rustc the field is unread there on purpose.
    _acct: Ghost<AcctId>,
}

/// Which read of a removal it is.
enum Place {
    First,
    Second,
    Last,
}

/// One read of the device, not carried out yet. Only a removal makes one, and
/// its answer uses it up.
pub struct RemovalRead {
    place: Place,
}

impl View for RemovalRead {
    type V = RemovalModel;

    closed spec fn view(&self) -> RemovalModel {
        match self.place {
            Place::First => RemovalModel::FirstRead,
            Place::Second => RemovalModel::SecondRead,
            Place::Last => RemovalModel::LastRead,
        }
    }
}

/// One rename of the device, not sent yet. Only a removal makes one, and its
/// end uses it up. The rename to the empty name is the only empty name kyubi
/// sends.
pub struct RemovalRequest {
    empty: bool,
}

impl View for RemovalRequest {
    type V = RemovalModel;

    closed spec fn view(&self) -> RemovalModel {
        if self.empty {
            RemovalModel::SendEmpty
        } else {
            RemovalModel::SendNoName
        }
    }
}

/// What a removal does next.
pub enum RemovalStep {
    /// Read the device, and answer the read.
    Read(RemovalRead),
    /// Send this rename, and say when it is over.
    Send(RemovalRequest),
    /// Nothing: it is over, and this is what is said of it.
    End(RemovalOutcome),
}

impl View for RemovalStep {
    type V = RemovalModel;

    closed spec fn view(&self) -> RemovalModel {
        match self {
            RemovalStep::Read(read) => read@,
            RemovalStep::Send(request) => request@,
            RemovalStep::End(outcome) => RemovalModel::End(*outcome),
        }
    }
}

/// DN-20. What a read of the device found, from the name the server gave:
/// none, the empty one, or a name. White space alone is a name: it is there,
/// and is taken away like any other. No precondition, no panic.
pub fn name_found(name: Option<&str>) -> (found: NameFound)
    ensures
        found == spec_name_found(
            match name {
                Some(text) => Some(text@),
                None => None,
            },
        ),
        found is Absent <==> name is None,
        found is Empty <==> (name matches Some(text) && text@.len() == 0),
        found is Named <==> (name matches Some(text) && text@.len() > 0),
{
    NameFound::Named
}

/// DN-19. Decides whether `actor` takes its device's name away, as the user
/// answered in the dialog of the ask's account: exactly when that is the same
/// account. The ask is used up. No precondition, no panic.
pub fn removal_permit(ask: RemovalAsk, actor: AcctId) -> (answer: Option<RemovalPermit>)
    ensures
        answer is Some <==> ask.spec_acct() == actor,
        answer matches Some(permit) ==> permit.spec_acct() == actor,
{
    None
}

impl RemovalPermit {
    /// The account the permit was given to.
    pub closed spec fn spec_acct(&self) -> AcctId {
        self._acct@
    }

    /// DN-20. Begins the removal, with a read. The permit is used up.
    pub fn begin(self) -> (step: RemovalStep)
        ensures
            step is Read,
            step@ is FirstRead,
    {
        RemovalStep::End(RemovalOutcome::Unknown)
    }
}

impl RemovalRead {
    /// The read is over. `found` is what [`name_found`] says of the name the
    /// server gave, and `None` when the read failed, however it did.
    ///
    /// - DN-20: where no name stands, the removal ends. A name found by the
    ///   first read has the rename without a name sent, one found by the
    ///   second the rename to the empty name, and one found by the third
    ///   nothing. A read that failed has nothing sent.
    /// - DN-21: the end says what this read found, and whether that was so
    ///   before anything was sent; after a read that failed, that nothing was
    ///   sent, or that the end is not known.
    ///
    /// No precondition, no panic.
    pub fn answered(self, found: Option<NameFound>) -> (next: RemovalStep)
        ensures
            next@ == spec_after_read(self@, found),
            // DN-20. What is sent, and after which read alone.
            !(next is Read),
            next@ is SendNoName <==> self@ is FirstRead && found == Some(NameFound::Named),
            next@ is SendEmpty <==> self@ is SecondRead && found == Some(NameFound::Named),
            next is Send <==> !(self@ is LastRead) && found == Some(NameFound::Named),
            // DN-21. What is said, and of which read alone.
            next == RemovalStep::End(RemovalOutcome::NoName { already: true })
                <==> self@ is FirstRead && found == Some(NameFound::Absent),
            next == RemovalStep::End(RemovalOutcome::NoName { already: false }) <==> !(
            self@ is FirstRead) && found == Some(NameFound::Absent),
            next == RemovalStep::End(RemovalOutcome::EmptyName { already: true })
                <==> self@ is FirstRead && found == Some(NameFound::Empty),
            next == RemovalStep::End(RemovalOutcome::EmptyName { already: false }) <==> !(
            self@ is FirstRead) && found == Some(NameFound::Empty),
            next == RemovalStep::End(RemovalOutcome::StillNamed) <==> self@ is LastRead && found
                == Some(NameFound::Named),
            next == RemovalStep::End(RemovalOutcome::NotSent) <==> self@ is FirstRead
                && found is None,
            next == RemovalStep::End(RemovalOutcome::Unknown) <==> !(self@ is FirstRead)
                && found is None,
    {
        RemovalStep::End(RemovalOutcome::Unknown)
    }
}

impl RemovalRequest {
    /// DN-20. The `display_name` this rename is sent with: none for the
    /// first, so that the field is left out, and the empty one for the second.
    pub fn display_name(&self) -> (name: Option<&'static str>)
        ensures
            name is None <==> self@ is SendNoName,
            name is Some <==> self@ is SendEmpty,
            name matches Some(text) ==> text@.len() == 0,
    {
        None
    }

    /// DN-20. The request is over: the server took it, refused it, or gave no
    /// answer, or it could not be sent. The device is read next, whichever it
    /// was, and nothing else is sent before that read. No precondition, no
    /// panic.
    pub fn over(self) -> (next: RemovalStep)
        ensures
            next@ == spec_after_request(self@),
            next is Read,
            next@ is SecondRead <==> self@ is SendNoName,
            next@ is LastRead <==> self@ is SendEmpty,
    {
        RemovalStep::End(RemovalOutcome::Unknown)
    }
}

impl RemovalOutcome {
    /// DN-21. Whether the name is gone: the device has none, or an empty one.
    /// The dialog closes exactly then; otherwise the removal came to nothing
    /// ([`super::NameDialog::removal_failed`]).
    pub fn name_gone(self) -> (gone: bool)
        ensures
            gone == spec_name_gone(self),
            !gone <==> self is StillNamed || self is NotSent || self is Unknown,
    {
        false
    }
}

/// DN-20. What counts as a name, in values: no field is none; the empty name
/// is empty; a space, an ideographic space, a zero-width space and a letter
/// are each a name, and so is every blank name (DN-10) but the empty one.
pub proof fn lemma_dn20_what_counts_as_a_name(name: Seq<char>)
    ensures
        spec_name_found(None) is Absent,
        spec_name_found(Some(Seq::<char>::empty())) is Empty,
        spec_name_found(Some(seq![' '])) is Named,
        spec_name_found(Some(seq!['\u{3000}'])) is Named,
        spec_name_found(Some(seq!['\u{200B}'])) is Named,
        spec_name_found(Some(seq!['a'])) is Named,
        spec_blank(name) && name != Seq::<char>::empty() ==> spec_name_found(Some(name)) is Named,
{
}

/// DN-20. Everything a removal does, by place, whatever its three reads give.
/// It reads first. The rename without a name is its second step, exactly when
/// the first read found a name; the rename to the empty name its fourth,
/// exactly when the first two did. So each goes out once at most, the empty
/// one only after the other and after a read since then that still found a
/// name, and none after a read that failed. Each is followed by a read; there
/// are three reads at most; and it ends, once.
pub proof fn lemma_dn20_what_a_removal_sends(reads: Seq<Option<NameFound>>)
    requires
        reads.len() == 3,
    ensures
        ({
            let steps = spec_removal(reads);
            let named = Some(NameFound::Named);
            &&& 2 <= steps.len() <= 6
            &&& steps[0] is FirstRead
            &&& forall|i: int|
                0 <= i < steps.len() ==> (#[trigger] steps[i] is SendNoName <==> i == 1 && reads[0]
                    == named)
            &&& forall|i: int|
                0 <= i < steps.len() ==> (#[trigger] steps[i] is SendEmpty <==> i == 3 && reads[0]
                    == named && reads[1] == named)
            &&& forall|i: int|
                0 <= i < steps.len() ==> (#[trigger] steps[i] is End <==> i == steps.len() - 1)
            &&& forall|i: int|
                #![trigger steps[i]]
                0 <= i < steps.len() && (steps[i] is FirstRead || steps[i] is SecondRead
                    || steps[i] is LastRead) ==> i == 0 || i == 2 || i == 4
            &&& reads[0] == named ==> steps.len() >= 4 && steps[2] is SecondRead
            &&& reads[0] == named && reads[1] == named ==> steps.len() == 6 && steps[4] is LastRead
        }),
{
}

/// DN-21. What is said at the end, by what the reads gave, each exactly when.
/// The first read alone decides that there was nothing to do, or that nothing
/// was sent. After a name was found and the first request made, the second
/// read decides, and only where it found a name still, the third.
pub proof fn lemma_dn21_what_a_removal_says(
    first: Option<NameFound>,
    second: Option<NameFound>,
    third: Option<NameFound>,
    outcome: RemovalOutcome,
)
    requires
        spec_removal(seq![first, second, third]).last() == RemovalModel::End(outcome),
    ensures
        ({
            let named = Some(NameFound::Named);
            let absent = Some(NameFound::Absent);
            let empty = Some(NameFound::Empty);
            &&& outcome == (RemovalOutcome::NoName { already: true }) <==> first == absent
            &&& outcome == (RemovalOutcome::EmptyName { already: true }) <==> first == empty
            &&& outcome is NotSent <==> first is None
            &&& outcome == (RemovalOutcome::NoName { already: false }) <==> first == named && (
            second == absent || second == named && third == absent)
            &&& outcome == (RemovalOutcome::EmptyName { already: false }) <==> first == named && (
            second == empty || second == named && third == empty)
            &&& outcome is StillNamed <==> first == named && second == named && third == named
            &&& outcome is Unknown <==> first == named && (second is None || second == named
                && third is None)
        }),
{
}

/// DN-21. The end claims no more than the last read showed. Of a removal of
/// `n` steps the last read is the one before the end. It found no name exactly
/// when the end says so, the same for the empty name and for one that still
/// stands; it failed exactly when the end says that nothing was sent or that
/// it is not known. The name is said to be gone exactly when it found none or
/// the empty one. And "already", as "nothing was sent", is said only where no
/// request is among the steps.
pub proof fn lemma_dn21_no_more_than_the_last_read(
    reads: Seq<Option<NameFound>>,
    outcome: RemovalOutcome,
)
    requires
        reads.len() == 3,
        spec_removal(reads).last() == RemovalModel::End(outcome),
    ensures
        ({
            let steps = spec_removal(reads);
            let last = reads[steps.len() / 2 - 1];
            let sent = exists|i: int|
                0 <= i < steps.len() && (#[trigger] steps[i] is SendNoName
                    || steps[i] is SendEmpty);
            &&& steps.len() == 2 || steps.len() == 4 || steps.len() == 6
            &&& outcome is NoName <==> last == Some(NameFound::Absent)
            &&& outcome is EmptyName <==> last == Some(NameFound::Empty)
            &&& outcome is StillNamed <==> last == Some(NameFound::Named)
            &&& outcome is NotSent || outcome is Unknown <==> last is None
            &&& spec_name_gone(outcome) <==> last == Some(NameFound::Absent) || last == Some(
                NameFound::Empty,
            )
            &&& outcome matches RemovalOutcome::NoName { already } ==> already == !sent
            &&& outcome matches RemovalOutcome::EmptyName { already } ==> already == !sent
            &&& outcome is NotSent ==> !sent
            &&& outcome is Unknown || outcome is StillNamed ==> sent
        }),
{
}

} // verus!
