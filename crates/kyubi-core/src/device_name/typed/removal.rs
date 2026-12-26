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
//! if a name still stands and the server answered the first rename, by doing
//! it or by refusing it. One that was lost on the way says nothing of what the
//! server would have done with it.
//!
//! The account's actor asks [`removal_permit`] with the dialog's
//! [`RemovalAsk`] and gives the permit to [`RemovalPermit::begin`]. From then
//! on it holds one [`RemovalStep`] at a time and does what it says:
//!
//! | Step | What the actor does | Then |
//! |---|---|---|
//! | `Read` | `GET /devices/{deviceId}`, once | [`RemovalRead::answered`] |
//! | `Send` | `PUT /devices/{deviceId}`, once, with [`RemovalRequest::display_name`] | [`RemovalRequest::over`], with [`request_end`]'s answer |
//! | `End` | tells the dialog the [`RemovalOutcome`] | |
//!
//! Each step is used up by its answer, can be made only here and cannot be
//! copied, so there is no answer that does not fit and no request twice.
//! However a request ended, the next step is a read, and only what a read
//! finds is believed of the name. How the first one ended decides one thing
//! alone: whether a name that the read still finds is a reason to send the
//! empty one.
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

/// How a request to the homeserver ended, as far as a removal asks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RequestEnd {
    /// The server answered it: it did what was asked, or refused to.
    Answered,
    /// It was lost on the way, or the server or a proxy before it could not
    /// take it just then. Whether it was carried out is not known, nor what
    /// the server would do with it.
    Unanswered,
}

/// How a removal ended: what the last read showed, and no more.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RemovalOutcome {
    /// The device has no name.
    NoName {
        /// Whether it had none before anything was sent: then nothing was.
        already: bool,
    },
    /// The device has an empty name.
    EmptyName {
        /// Whether it had it before anything was sent: then nothing was.
        already: bool,
    },
    /// A name still stands. Either both requests went out, or the first got
    /// no answer ([`RequestEnd::Unanswered`]) and the empty name was not sent.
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
    SecondRead {
        /// How that rename ended.
        end: RequestEnd,
    },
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

/// DN-20. How a request ended, by the HTTP status of the homeserver's answer:
/// answered where the status says that it was done (2xx) or refused (4xx).
/// Not so for 408 and 429, which say that the server gave up waiting or takes
/// nothing just now, for any other status, or without an answer.
pub closed spec fn spec_request_end(status: Option<u16>) -> RequestEnd {
    match status {
        Some(code) => if 200 <= code <= 299 || 400 <= code <= 499 && code != 408 && code != 429 {
            RequestEnd::Answered
        } else {
            RequestEnd::Unanswered
        },
        None => RequestEnd::Unanswered,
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
            RemovalModel::SecondRead { end: RequestEnd::Answered } => RemovalModel::SendEmpty,
            _ => RemovalModel::End(RemovalOutcome::StillNamed),
        },
    }
}

/// DN-20. The step after a request that ended with `end`: the read that
/// follows it. After the first one the read keeps the end; after the last one
/// nothing depends on it.
pub closed spec fn spec_after_request(step: RemovalModel, end: RequestEnd) -> RemovalModel {
    if step is SendNoName {
        RemovalModel::SecondRead { end }
    } else {
        RemovalModel::LastRead
    }
}

/// How many steps a removal can still take after this one.
spec fn spec_steps_left(step: RemovalModel) -> nat {
    match step {
        RemovalModel::FirstRead => 5,
        RemovalModel::SendNoName => 4,
        RemovalModel::SecondRead { .. } => 3,
        RemovalModel::SendEmpty => 2,
        RemovalModel::LastRead => 1,
        RemovalModel::End(_) => 0,
    }
}

/// DN-20, DN-21. All the steps from `step` to the end, in their order, on a
/// device whose reads give `reads` one after the other: `None` for one that
/// fails, as one past the end of `reads` does. Its requests end with `ends`,
/// one after the other, and one past the end of `ends` is not answered.
spec fn spec_steps_from(
    step: RemovalModel,
    reads: Seq<Option<NameFound>>,
    ends: Seq<RequestEnd>,
) -> Seq<RemovalModel>
    decreases spec_steps_left(step),
{
    match step {
        RemovalModel::End(_) => seq![step],
        RemovalModel::SendNoName | RemovalModel::SendEmpty => if ends.len() == 0 {
            seq![step] + spec_steps_from(
                spec_after_request(step, RequestEnd::Unanswered),
                reads,
                ends,
            )
        } else {
            seq![step] + spec_steps_from(
                spec_after_request(step, ends[0]),
                reads,
                ends.drop_first(),
            )
        },
        _ => if reads.len() == 0 {
            seq![step, spec_after_read(step, None)]
        } else {
            seq![step] + spec_steps_from(spec_after_read(step, reads[0]), reads.drop_first(), ends)
        },
    }
}

/// DN-20, DN-21. All the steps of a removal, from its first read on, whose
/// reads give `reads` and whose requests end with `ends`.
pub closed spec fn spec_removal(reads: Seq<Option<NameFound>>, ends: Seq<RequestEnd>) -> Seq<
    RemovalModel,
> {
    spec_steps_from(RemovalModel::FirstRead, reads, ends)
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
    /// With how the request before it ended.
    Second(RequestEnd),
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
            Place::Second(end) => RemovalModel::SecondRead { end },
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
    /// Send this rename, and say how it ended.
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
    match name {
        None => NameFound::Absent,
        Some(text) => if text.is_empty() {
            NameFound::Empty
        } else {
            NameFound::Named
        },
    }
}

/// DN-20. How a request ended. `status` is the HTTP status of the homeserver's
/// own answer, and `None` where there was none, whatever the reason: the
/// connection failed, the time was up, or the answer was not the
/// homeserver's. No precondition, no panic.
pub fn request_end(status: Option<u16>) -> (end: RequestEnd)
    ensures
        end == spec_request_end(status),
        status is None ==> end is Unanswered,
        status matches Some(code) ==> (end is Answered <==> code / 100 == 2 || code / 100 == 4 && !(
        code == 408 || code == 429)),
{
    match status {
        None | Some(408 | 429) => RequestEnd::Unanswered,
        Some(code) => match code / 100 {
            2 | 4 => RequestEnd::Answered,
            _ => RequestEnd::Unanswered,
        },
    }
}

/// DN-19. Decides whether `actor` takes its device's name away, as the user
/// answered in the dialog of the ask's account: exactly when that is the same
/// account. The ask is used up. No precondition, no panic.
#[expect(
    clippy::needless_pass_by_value,
    reason = "the ask is spent, so that one answer of the user gives one permit"
)]
pub fn removal_permit(ask: RemovalAsk, actor: AcctId) -> (answer: Option<RemovalPermit>)
    ensures
        answer is Some <==> ask.spec_acct() == actor,
        answer matches Some(permit) ==> permit.spec_acct() == actor,
{
    if ask.acct.same(actor) {
        Some(RemovalPermit { _acct: Ghost(actor) })
    } else {
        None
    }
}

impl RemovalPermit {
    /// The account the permit was given to.
    pub closed spec fn spec_acct(&self) -> AcctId {
        self._acct@
    }

    /// DN-20. Begins the removal, with a read. The permit is used up.
    #[expect(
        clippy::unused_self,
        reason = "the permit is spent, so that one permit begins one removal"
    )]
    pub fn begin(self) -> (step: RemovalStep)
        ensures
            step is Read,
            step@ is FirstRead,
    {
        RemovalStep::Read(RemovalRead { place: Place::First })
    }
}

impl RemovalRead {
    /// The read is over. `found` is what [`name_found`] says of the name the
    /// server gave, and `None` when the read failed, however it did.
    ///
    /// - DN-20: where no name stands, the removal ends. A name found by the
    ///   first read has the rename without a name sent. One found by the
    ///   second has the rename to the empty name sent, but only if the server
    ///   answered the first rename, and otherwise nothing. One found by the
    ///   third has nothing sent, and neither has a read that failed.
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
            next@ is SendEmpty <==> self@ == (RemovalModel::SecondRead {
                end: RequestEnd::Answered,
            }) && found == Some(NameFound::Named),
            next is Send <==> !(self@ is LastRead) && self@ != (RemovalModel::SecondRead {
                end: RequestEnd::Unanswered,
            }) && found == Some(NameFound::Named),
            // DN-21. What is said, and of which read alone.
            next == RemovalStep::End(RemovalOutcome::NoName { already: true })
                <==> self@ is FirstRead && found == Some(NameFound::Absent),
            next == RemovalStep::End(RemovalOutcome::NoName { already: false }) <==> !(
            self@ is FirstRead) && found == Some(NameFound::Absent),
            next == RemovalStep::End(RemovalOutcome::EmptyName { already: true })
                <==> self@ is FirstRead && found == Some(NameFound::Empty),
            next == RemovalStep::End(RemovalOutcome::EmptyName { already: false }) <==> !(
            self@ is FirstRead) && found == Some(NameFound::Empty),
            next == RemovalStep::End(RemovalOutcome::StillNamed) <==> (self@ is LastRead || self@
                == (RemovalModel::SecondRead { end: RequestEnd::Unanswered })) && found == Some(
                NameFound::Named,
            ),
            next == RemovalStep::End(RemovalOutcome::NotSent) <==> self@ is FirstRead
                && found is None,
            next == RemovalStep::End(RemovalOutcome::Unknown) <==> !(self@ is FirstRead)
                && found is None,
    {
        let first = matches!(self.place, Place::First);
        match found {
            None if first => RemovalStep::End(RemovalOutcome::NotSent),
            None => RemovalStep::End(RemovalOutcome::Unknown),
            Some(NameFound::Absent) => RemovalStep::End(RemovalOutcome::NoName { already: first }),
            Some(NameFound::Empty) => RemovalStep::End(
                RemovalOutcome::EmptyName { already: first },
            ),
            Some(NameFound::Named) => match self.place {
                Place::First => RemovalStep::Send(RemovalRequest { empty: false }),
                Place::Second(RequestEnd::Answered) => RemovalStep::Send(
                    RemovalRequest { empty: true },
                ),
                Place::Second(RequestEnd::Unanswered) | Place::Last => RemovalStep::End(
                    RemovalOutcome::StillNamed,
                ),
            },
        }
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
        if self.empty {
            proof {
                reveal_strlit("");
            }
            Some("")
        } else {
            None
        }
    }

    /// DN-20. The request is over, and `end` is what [`request_end`] says of
    /// it. The device is read next, whichever it was, and nothing else is sent
    /// before that read. The read after the first rename keeps `end`; after
    /// the rename to the empty name it changes nothing. No precondition, no
    /// panic.
    pub fn over(self, end: RequestEnd) -> (next: RemovalStep)
        ensures
            next@ == spec_after_request(self@, end),
            next is Read,
            next@ is SecondRead <==> self@ is SendNoName,
            next@ matches RemovalModel::SecondRead { end: kept } ==> kept == end,
            next@ is LastRead <==> self@ is SendEmpty,
    {
        let place = if self.empty {
            Place::Last
        } else {
            Place::Second(end)
        };
        RemovalStep::Read(RemovalRead { place })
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
        matches!(self, RemovalOutcome::NoName { .. } | RemovalOutcome::EmptyName { .. })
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
    assert(name.len() == 0 ==> name =~= Seq::<char>::empty());
}

/// DN-20. What counts as an answer, in values. Done or refused is one; no
/// answer, a proxy that finds no server behind it, a server that fails or is
/// overloaded, one that gave up waiting, a redirect and a number that is no
/// status are none.
pub proof fn lemma_dn20_what_counts_as_an_answer()
    ensures
        spec_request_end(Some(200)) is Answered,
        spec_request_end(Some(204)) is Answered,
        spec_request_end(Some(400)) is Answered,
        spec_request_end(Some(401)) is Answered,
        spec_request_end(Some(403)) is Answered,
        spec_request_end(Some(404)) is Answered,
        spec_request_end(Some(405)) is Answered,
        spec_request_end(Some(499)) is Answered,
        spec_request_end(None) is Unanswered,
        spec_request_end(Some(408)) is Unanswered,
        spec_request_end(Some(429)) is Unanswered,
        spec_request_end(Some(500)) is Unanswered,
        spec_request_end(Some(502)) is Unanswered,
        spec_request_end(Some(503)) is Unanswered,
        spec_request_end(Some(504)) is Unanswered,
        spec_request_end(Some(520)) is Unanswered,
        spec_request_end(Some(199)) is Unanswered,
        spec_request_end(Some(300)) is Unanswered,
        spec_request_end(Some(302)) is Unanswered,
        spec_request_end(Some(399)) is Unanswered,
        spec_request_end(Some(0)) is Unanswered,
{
}

/// The steps of a removal written out, by what its reads found and how its
/// first request ended.
proof fn lemma_the_steps_written_out(reads: Seq<Option<NameFound>>, ends: Seq<RequestEnd>)
    requires
        reads.len() == 3,
        ends.len() == 2,
    ensures
        ({
            let named = Some(NameFound::Named);
            let first = RemovalModel::FirstRead;
            let second = RemovalModel::SecondRead { end: ends[0] };
            let last = RemovalModel::LastRead;
            spec_removal(reads, ends) == if reads[0] != named {
                seq![first, spec_after_read(first, reads[0])]
            } else if !(ends[0] is Answered && reads[1] == named) {
                seq![first, RemovalModel::SendNoName, second, spec_after_read(second, reads[1])]
            } else {
                seq![
                    first,
                    RemovalModel::SendNoName,
                    second,
                    RemovalModel::SendEmpty,
                    last,
                    spec_after_read(last, reads[2]),
                ]
            }
        }),
{
    reveal_with_fuel(spec_steps_from, 6);
}

/// DN-20. Everything a removal does, by place, whatever its three reads give
/// and however its two requests end. It reads first. The rename without a name
/// is its second step, exactly when the first read found a name; the rename to
/// the empty name its fourth, exactly when the first two did and the server
/// answered the first rename. So each goes out once at most, the empty one
/// only after the other, after an answer to it and after a read since then
/// that still found a name, and none after a read that failed. Each is
/// followed by a read, however it ended; there are three reads at most; and it
/// ends, once. How the rename to the empty name ended changes no step.
pub proof fn lemma_dn20_what_a_removal_sends(
    reads: Seq<Option<NameFound>>,
    ends: Seq<RequestEnd>,
    other: RequestEnd,
)
    requires
        reads.len() == 3,
        ends.len() == 2,
    ensures
        ({
            let steps = spec_removal(reads, ends);
            let named = Some(NameFound::Named);
            let answered = ends[0] is Answered;
            &&& 2 <= steps.len() <= 6
            &&& steps[0] is FirstRead
            &&& forall|i: int|
                0 <= i < steps.len() ==> (#[trigger] steps[i] is SendNoName <==> i == 1 && reads[0]
                    == named)
            &&& forall|i: int|
                0 <= i < steps.len() ==> (#[trigger] steps[i] is SendEmpty <==> i == 3 && reads[0]
                    == named && answered && reads[1] == named)
            &&& forall|i: int|
                0 <= i < steps.len() ==> (#[trigger] steps[i] is End <==> i == steps.len() - 1)
            &&& forall|i: int|
                #![trigger steps[i]]
                0 <= i < steps.len() && (steps[i] is FirstRead || steps[i] is SecondRead
                    || steps[i] is LastRead) ==> i == 0 || i == 2 || i == 4
            &&& reads[0] == named ==> steps.len() >= 4 && steps[2] is SecondRead
            &&& reads[0] == named && !answered ==> steps.len() == 4
            &&& reads[0] == named && answered && reads[1] == named ==> steps.len() == 6
                && steps[4] is LastRead
            &&& spec_removal(reads, seq![ends[0], other]) == steps
        }),
{
    lemma_the_steps_written_out(reads, ends);
    lemma_the_steps_written_out(reads, seq![ends[0], other]);
}

/// DN-21. What is said at the end, by what the reads gave and how the first
/// request ended, each exactly when. The first read alone decides that there
/// was nothing to do, or that nothing was sent. After a name was found and the
/// first request made, the second read decides; and where it found a name
/// still, the third, if the server answered that request. If it did not, the
/// name is said to stand. How the second request ended, `last`, decides
/// nothing.
pub proof fn lemma_dn21_what_a_removal_says(
    first: Option<NameFound>,
    second: Option<NameFound>,
    third: Option<NameFound>,
    end: RequestEnd,
    last: RequestEnd,
    outcome: RemovalOutcome,
)
    requires
        spec_removal(seq![first, second, third], seq![end, last]).last() == RemovalModel::End(
            outcome,
        ),
    ensures
        ({
            let named = Some(NameFound::Named);
            let absent = Some(NameFound::Absent);
            let empty = Some(NameFound::Empty);
            let both = first == named && end is Answered && second == named;
            &&& outcome == (RemovalOutcome::NoName { already: true }) <==> first == absent
            &&& outcome == (RemovalOutcome::EmptyName { already: true }) <==> first == empty
            &&& outcome is NotSent <==> first is None
            &&& outcome == (RemovalOutcome::NoName { already: false }) <==> first == named && second
                == absent || both && third == absent
            &&& outcome == (RemovalOutcome::EmptyName { already: false }) <==> first == named
                && second == empty || both && third == empty
            &&& outcome is StillNamed <==> first == named && end is Unanswered && second == named
                || both && third == named
            &&& outcome is Unknown <==> first == named && second is None || both && third is None
        }),
{
    lemma_the_steps_written_out(seq![first, second, third], seq![end, last]);
}

/// DN-21. The end claims no more than the last read showed, however the
/// requests ended. Of a removal of `n` steps the last read is the one before
/// the end. It found no name exactly when the end says so, the same for the
/// empty name and for one that still stands; it failed exactly when the end
/// says that nothing was sent or that it is not known. The name is said to be
/// gone exactly when it found none or the empty one. And "already", as
/// "nothing was sent", is said only where no request is among the steps.
pub proof fn lemma_dn21_no_more_than_the_last_read(
    reads: Seq<Option<NameFound>>,
    ends: Seq<RequestEnd>,
    outcome: RemovalOutcome,
)
    requires
        reads.len() == 3,
        ends.len() == 2,
        spec_removal(reads, ends).last() == RemovalModel::End(outcome),
    ensures
        ({
            let steps = spec_removal(reads, ends);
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
    lemma_the_steps_written_out(reads, ends);
}

} // verus!
