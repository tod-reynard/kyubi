// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The preview of a room the account has not joined: which request may go
//! out, which of the events that came are drawn and with which text, and what
//! the panel says (D730, D731).
//!
//! Component 143 of [verification.md](../../../docs/verification.md),
//! "Previews of rooms not joined", properties RV-1 to RV-13.
//!
//! - [`Preview`] is the state of one preview. The user's acts go in by
//!   [`Preview::act`] and the homeserver's answers by [`Preview::answered`],
//!   and each says which request may go out now, if any. That is a
//!   [`PreviewPermit`], which the one function that sends takes by value, and
//!   which says how many events to ask for. Messages are asked for only while
//!   the room's last summary says that anyone may read them;
//! - [`Preview::says`] picks the words of the panel, and
//!   [`Preview::older_left`] says whether it offers older messages;
//! - [`drawn`] picks the messages to draw out of the events that came, with
//!   the place of the text of each.
//!
//! Previews, events, people and their identifiers are the shell's interned
//! numbers, never Matrix identifiers.
use vstd::prelude::*;

verus! {

/// RV-3, RV-12. The events a preview holds at most (D731).
pub const MOST_EVENTS: u64 = 2_000;

/// RV-4. The events one request asks for at most (D731).
pub const PAGE_EVENTS: u32 = 20;

/// RV-3. With this many more messages drawn than at the user's act, no
/// further request follows by itself: half of what one page holds.
pub const ENOUGH_FOUND: u64 = 10;

/// RV-3, RV-5. The requests for messages one act of the user's leads to at
/// most (D731).
pub const MOST_REQUESTS: u8 = 5;

/// RV-1. A preview of which nothing was asked yet.
pub closed spec fn spec_new(number: u64) -> PreviewModel {
    PreviewModel {
        number,
        under_way: None,
        summary: SummaryNow::Waiting,
        messages: MessagesNow::Waiting,
        rows_before: 0,
        asked: 0,
    }
}

/// RV-3, RV-6. Whether older messages could be asked for: the last summary
/// says that anyone may read the room, the last page held named more, and the
/// preview is not full.
pub closed spec fn spec_older_left(state: PreviewModel) -> bool {
    match state.messages {
        MessagesNow::Held { events, more, .. } => state.summary is Open && more && events
            < MOST_EVENTS,
        _ => false,
    }
}

/// RV-12. How many more events the preview holds at most, once the answer to
/// the request under way came. The page a request for the newest messages
/// brings takes the place of what is held, so it counts from none.
pub closed spec fn spec_page_room(state: PreviewModel) -> int {
    match (state.under_way, state.messages) {
        (Some(Request::Newest), _) => MOST_EVENTS as int,
        (Some(Request::Older), MessagesNow::Held { events, .. }) => MOST_EVENTS - events,
        _ => 0,
    }
}

/// RV-4. The request under way and how much it asks for: nothing for the
/// summary, a page for the newest messages, and for older ones a page or what
/// is left up to the most a preview holds.
pub closed spec fn spec_request(state: PreviewModel) -> Option<RequestModel> {
    match state.under_way {
        None => None,
        Some(request) => Some(
            RequestModel {
                preview: state.number,
                request,
                limit: if request is Summary {
                    0
                } else if spec_page_room(state) < PAGE_EVENTS {
                    spec_page_room(state)
                } else {
                    PAGE_EVENTS as int
                },
            },
        ),
    }
}

/// RV-1 to RV-3, RV-5. The state once this request went out, and the request.
/// One for messages counts towards what the user's act may lead to.
pub closed spec fn spec_asking(state: PreviewModel, request: Request) -> (
    PreviewModel,
    Option<RequestModel>,
) {
    let after = PreviewModel {
        under_way: Some(request),
        asked: if request is Summary {
            state.asked
        } else {
            (state.asked + 1) as u8
        },
        ..state
    };
    (after, spec_request(after))
}

/// RV-1, RV-3, RV-13. What an act of the user's leads to: the state after it,
/// and the request that may go out. While a request is under way, and once
/// the account is in the room, nothing. An act that asks for something starts
/// the count of requests anew, and that of the messages found from what is
/// drawn then, or from none where the newest are to come.
pub closed spec fn spec_act(was: PreviewModel, act: Act, joined: bool) -> (
    PreviewModel,
    Option<RequestModel>,
) {
    if joined || was.under_way is Some {
        (was, None)
    } else {
        match act {
            Act::Open if was.summary is Open || was.summary is Closed => (was, None),
            Act::Open => spec_asking(spec_forgotten(was), Request::Summary),
            Act::Reload => spec_asking(spec_forgotten(was), Request::Summary),
            Act::Older => match was.messages {
                MessagesNow::Held { rows, .. } if spec_older_left(was) => spec_asking(
                    PreviewModel { rows_before: rows, asked: 0, ..was },
                    Request::Older,
                ),
                _ => (was, None),
            },
        }
    }
}

/// RV-13. The preview when it is loaded again: the last summary's word is
/// forgotten, and what became of the messages too, but for a page that is
/// held.
pub closed spec fn spec_forgotten(was: PreviewModel) -> PreviewModel {
    PreviewModel {
        summary: SummaryNow::Waiting,
        messages: if was.messages is Held {
            was.messages
        } else {
            MessagesNow::Waiting
        },
        rows_before: 0,
        asked: 0,
        ..was
    }
}

/// RV-1. Whether an answer is one to the request under way.
pub closed spec fn spec_fits(under_way: Option<Request>, answer: Answer) -> bool {
    match under_way {
        None => false,
        Some(Request::Summary) => !(answer is Page),
        Some(Request::Newest) | Some(Request::Older) => !(answer is Summary),
    }
}

/// RV-12, RV-13. The messages once a page came to `before` events: those of
/// the page that find room are held. Without any event and without more to
/// ask for, the homeserver gave nothing.
pub closed spec fn spec_held(before: int, events: u64, rows: u64, more: bool) -> MessagesNow {
    if before + events == 0 && !more {
        MessagesNow::NotGiven
    } else if before + events > MOST_EVENTS {
        MessagesNow::Held { events: MOST_EVENTS, rows, more }
    } else {
        MessagesNow::Held { events: (before + events) as u64, rows, more }
    }
}

/// RV-13. The state once an answer that fits the request under way was taken
/// in, before anything else is asked.
pub closed spec fn spec_taken_in(was: PreviewModel, answer: Answer, joined: bool) -> PreviewModel {
    let state = PreviewModel { under_way: None, ..was };
    match (was.under_way, answer) {
        (Some(Request::Summary), Answer::Summary { open: true }) => PreviewModel {
            summary: SummaryNow::Open,
            // The account is in the room by now, so none is asked for.
            messages: if joined && was.messages is Waiting {
                MessagesNow::Failed
            } else {
                was.messages
            },
            ..state
        },
        (Some(Request::Summary), Answer::Summary { open: false }) => PreviewModel {
            summary: SummaryNow::Closed,
            messages: MessagesNow::Waiting,
            ..state
        },
        (Some(Request::Summary), Answer::Refused) => PreviewModel {
            summary: SummaryNow::Refused,
            ..state
        },
        (Some(Request::Summary), Answer::Failed) => PreviewModel {
            summary: SummaryNow::Failed,
            ..state
        },
        (Some(Request::Newest), Answer::Page { events, rows, more }) => PreviewModel {
            messages: spec_held(0, events, rows, more),
            ..state
        },
        (Some(Request::Newest), Answer::Refused) => PreviewModel {
            messages: MessagesNow::NotGiven,
            ..state
        },
        (Some(Request::Newest), Answer::Failed) => PreviewModel {
            messages: if was.messages is Held {
                was.messages
            } else {
                MessagesNow::Failed
            },
            ..state
        },
        (Some(Request::Older), Answer::Page { events, rows, more }) => PreviewModel {
            messages: match was.messages {
                MessagesNow::Held { events: before, .. } => spec_held(
                    before as int,
                    events,
                    rows,
                    more,
                ),
                other => other,
            },
            ..state
        },
        _ => state,
    }
}

/// RV-1 to RV-3, RV-13. What an answer of the homeserver's leads to: the
/// state after it, and the request that may go out.
pub closed spec fn spec_answered(was: PreviewModel, answer: Answer, joined: bool) -> (
    PreviewModel,
    Option<RequestModel>,
) {
    let state = spec_taken_in(was, answer, joined);
    if !spec_fits(was.under_way, answer) {
        (was, None)
    } else if joined {
        (state, None)
    } else {
        match answer {
            Answer::Summary { open: true } => spec_asking(state, Request::Newest),
            Answer::Page { rows, .. } => if spec_older_left(state) && rows - was.rows_before
                < ENOUGH_FOUND && was.asked < MOST_REQUESTS {
                spec_asking(state, Request::Older)
            } else {
                (state, None)
            },
            _ => (state, None),
        }
    }
}

/// RV-1, RV-2, RV-5, RV-12, RV-13. What is so of every preview, whatever the
/// user did and the homeserver answered: messages are under way only where
/// the last summary says that anyone may read them; no more than five
/// requests for them went out for the act, and no more than 2,000 events are
/// held; a page without events has more behind it; and with nothing under way
/// either nothing was asked yet or it is known what became of it.
pub closed spec fn spec_well_formed(state: PreviewModel) -> bool {
    &&& state.asked <= MOST_REQUESTS
    &&& match state.messages {
        MessagesNow::Waiting => true,
        MessagesNow::NotGiven | MessagesNow::Failed => state.summary is Open,
        MessagesNow::Held { events, more, .. } => {
            &&& events <= MOST_EVENTS
            &&& events == 0 ==> more
            &&& !(state.summary is Closed)
        },
    }
    &&& match state.under_way {
        None => {
            &&& state.summary is Waiting ==> state == spec_new(state.number)
            &&& state.summary is Open ==> !(state.messages is Waiting)
        },
        Some(Request::Summary) => {
            &&& state.summary is Waiting
            &&& state.asked == 0
            &&& state.rows_before == 0
        },
        Some(Request::Newest) => {
            &&& state.summary is Open
            &&& state.messages is Waiting || state.messages is Held
            &&& state.asked == 1
            &&& state.rows_before == 0
        },
        Some(Request::Older) => spec_older_left(state) && state.asked >= 1,
    }
}

/// RV-10. What the panel says: that the account is in the room, else what the
/// page that is held gives, else what became of the summary, else what became
/// of the messages.
pub closed spec fn spec_says(state: PreviewModel, joined: bool) -> Says {
    match (joined, state.messages, state.summary) {
        (true, _, _) => Says::Joined,
        (_, MessagesNow::Held { rows, more, .. }, _) => if rows > 0 {
            Says::Shown
        } else if more {
            Says::NoneYet
        } else {
            Says::Empty
        },
        (_, _, SummaryNow::Waiting) => Says::Loading,
        (_, _, SummaryNow::Refused) => Says::NoSuchRoom,
        (_, _, SummaryNow::Failed) => Says::SummaryFailed,
        (_, _, SummaryNow::Closed) => Says::MembersOnly,
        (_, MessagesNow::Waiting, SummaryNow::Open) => Says::Loading,
        (_, MessagesNow::NotGiven, SummaryNow::Open) => Says::NotGiven,
        (_, MessagesNow::Failed, SummaryNow::Open) => Says::MessagesFailed,
    }
}

/// RV-5. What one step leads to: the state after it, and the request that may
/// go out.
pub closed spec fn spec_step(was: PreviewModel, step: Step) -> (
    PreviewModel,
    Option<RequestModel>,
) {
    match step {
        Step::Acts { act, joined } => spec_act(was, act, joined),
        Step::Answers { answer, joined } => spec_answered(was, answer, joined),
    }
}

/// RV-5, RV-12. The state after these steps, one after the other.
pub closed spec fn spec_run(was: PreviewModel, steps: Seq<Step>) -> PreviewModel
    decreases steps.len(),
{
    if steps.len() == 0 {
        was
    } else {
        spec_run(spec_step(was, steps[0]).0, steps.drop_first())
    }
}

/// RV-5. The requests that go out in the course of these steps.
pub closed spec fn spec_sent(was: PreviewModel, steps: Seq<Step>) -> Seq<Request>
    decreases steps.len(),
{
    if steps.len() == 0 {
        seq![]
    } else {
        let (after, sent) = spec_step(was, steps[0]);
        match sent {
            Some(model) => seq![model.request] + spec_sent(after, steps.drop_first()),
            None => spec_sent(after, steps.drop_first()),
        }
    }
}

/// RV-5. How many of these steps are acts of the user's.
pub closed spec fn spec_acts(steps: Seq<Step>) -> int
    decreases steps.len(),
{
    if steps.len() == 0 {
        0
    } else {
        spec_acts(steps.drop_first()) + if steps[0] is Acts {
            1int
        } else {
            0int
        }
    }
}

/// RV-5. How many of these requests ask for the summary.
pub closed spec fn spec_summaries(sent: Seq<Request>) -> int
    decreases sent.len(),
{
    if sent.len() == 0 {
        0
    } else {
        spec_summaries(sent.drop_first()) + if sent[0] is Summary {
            1int
        } else {
            0int
        }
    }
}

/// RV-1. A permit, as the specification reads it.
pub closed spec fn spec_permit(permit: Option<PreviewPermit>) -> Option<RequestModel> {
    match permit {
        Some(issued) => Some(issued@),
        None => None,
    }
}

/// RV-7, RV-9. Whether an event with this ID is among the first `to`.
pub closed spec fn spec_came_before(seen: Seq<Seen>, id: u64, to: int) -> bool
    decreases to,
{
    if to <= 0 {
        false
    } else {
        seen[to - 1].id == id || spec_came_before(seen, id, to - 1)
    }
}

/// RV-7, RV-9. Whether an event with this ID is there as a deleted one, at
/// `from` or after it.
pub closed spec fn spec_deleted(seen: Seq<Seen>, id: u64, from: int) -> bool
    decreases seen.len() - from,
{
    if from < 0 || from >= seen.len() {
        false
    } else {
        seen[from].id == id && seen[from].kind is Deleted || spec_deleted(seen, id, from + 1)
    }
}

/// RV-7, RV-9. Whether the event at a place counts: it is the first with its
/// ID, and none with that ID is deleted.
pub closed spec fn spec_counts(seen: Seq<Seen>, at: int) -> bool {
    !spec_came_before(seen, seen[at].id, at) && !spec_deleted(seen, seen[at].id, 0)
}

/// RV-7. Whether the event at a place is a message that is drawn.
pub closed spec fn spec_is_drawn(seen: Seq<Seen>, at: int) -> bool {
    seen[at].kind is Message && !seen[at].ignored && spec_counts(seen, at)
}

/// RV-9. Whether the event at `edit` edits the message at `at`: it says so,
/// it is of the message's class, its sender is the message's, and it counts.
pub closed spec fn spec_edits(seen: Seq<Seen>, edit: int, at: int) -> bool {
    match (seen[edit].kind, seen[at].kind) {
        (Kind::Edit { of, class }, Kind::Message { class: edited }) => of == seen[at].id && class
            == edited && seen[edit].sender == seen[at].sender && spec_counts(seen, edit),
        _ => false,
    }
}

/// RV-9. The place of the text of the message at `at`: the first edit of it
/// at `from` or after it, which is the newest, or the message itself.
pub closed spec fn spec_text(seen: Seq<Seen>, at: int, from: int) -> int
    decreases seen.len() - from,
{
    if from < 0 || from >= seen.len() {
        at
    } else if spec_edits(seen, from, at) {
        from
    } else {
        spec_text(seen, at, from + 1)
    }
}

/// RV-7 to RV-9. The rows of the events at `from` and after it, the oldest
/// first, that is the last event first.
pub closed spec fn spec_rows(seen: Seq<Seen>, from: int) -> Seq<RowModel>
    decreases seen.len() - from,
{
    if from < 0 || from >= seen.len() {
        seq![]
    } else {
        let older = spec_rows(seen, from + 1);
        if spec_is_drawn(seen, from) {
            older.push(RowModel { event: from, text: spec_text(seen, from, 0) })
        } else {
            older
        }
    }
}

/// RV-7 to RV-9. Whether these rows are those of the model, one for one.
pub closed spec fn spec_are_rows(rows: Seq<Drawn>, model: Seq<RowModel>) -> bool {
    &&& rows.len() == model.len()
    &&& forall|k: int| 0 <= k < rows.len() ==> (#[trigger] rows[k])@ == model[k]
}

/// A request a preview makes of the account's homeserver.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// The room's summary, which says whether anyone may read its history.
    Summary,
    /// The room's newest messages.
    Newest,
    /// The messages before the oldest that is held, from the token the last
    /// page named.
    Older,
}

/// What the user does with a preview that may ask the homeserver something.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// The user opened the preview.
    Open,
    /// The user asked for it to be loaded again.
    Reload,
    /// The user asked for older messages.
    Older,
}

/// What became of the request under way.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// The room's summary came.
    Summary {
        /// It says that anyone may read the room's history.
        open: bool,
    },
    /// A page of messages came.
    Page {
        /// How many events came with it and were kept, whatever is drawn of
        /// them: at most [`Preview::page_room`].
        events: u64,
        /// How many messages are drawn of all that is held now, this page
        /// included ([`drawn`]).
        rows: u64,
        /// There are events before these: the page named a token to go on
        /// from, or not all that came was kept.
        more: bool,
    },
    /// The homeserver refused: `M_FORBIDDEN` or `M_NOT_FOUND`.
    Refused,
    /// The request failed in any other way, or was not sent after all.
    Failed,
}

/// What became of the room's summary since it was last asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SummaryNow {
    /// It has not come yet.
    Waiting,
    /// The homeserver refused it: it knows no such room, or does not show it
    /// to this account.
    Refused,
    /// The request failed.
    Failed,
    /// It says that only members may read the room.
    Closed,
    /// It says that anyone may read the room.
    Open,
}

/// What became of the room's messages.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MessagesNow {
    /// No page has come yet.
    Waiting,
    /// The homeserver refused them, or gave no event and named no more.
    NotGiven,
    /// The request for the newest failed, or was not made because the
    /// account was in the room when the summary came.
    Failed,
    /// At least one page came.
    Held {
        /// How many events are held, whatever is drawn of them.
        events: u64,
        /// How many messages are drawn of them.
        rows: u64,
        /// There are events before the oldest that is held.
        more: bool,
    },
}

/// The state of one preview: what is under way, what became of the summary
/// and of the messages, and how much the user's last act led to so far. It is
/// not `Clone`, since each copy would start with requests of its own to spend.
pub struct Preview {
    /// The shell's number of the preview.
    number: u64,
    /// The request under way.
    under_way: Option<Request>,
    /// What became of the summary.
    summary: SummaryNow,
    /// What became of the messages.
    messages: MessagesNow,
    /// How many messages were drawn at the user's act, or none where the
    /// newest are to come.
    rows_before: u64,
    /// How many requests for messages were sent since the user's act.
    asked: u8,
}

/// A [`Preview`], as the specification reads it.
pub ghost struct PreviewModel {
    /// The shell's number of the preview.
    pub number: u64,
    /// The request under way.
    pub under_way: Option<Request>,
    /// What became of the summary.
    pub summary: SummaryNow,
    /// What became of the messages.
    pub messages: MessagesNow,
    /// How many messages were drawn at the user's act, or none where the
    /// newest are to come.
    pub rows_before: u64,
    /// How many requests for messages were sent since the user's act.
    pub asked: u8,
}

impl View for Preview {
    type V = PreviewModel;

    closed spec fn view(&self) -> PreviewModel {
        PreviewModel {
            number: self.number,
            under_way: self.under_way,
            summary: self.summary,
            messages: self.messages,
            rows_before: self.rows_before,
            asked: self.asked,
        }
    }
}

/// What a [`PreviewPermit`] names.
pub ghost struct RequestModel {
    /// The number of the preview whose request it is.
    pub preview: u64,
    /// The request that may go out.
    pub request: Request,
    /// The most events it asks for: none for a summary.
    pub limit: int,
}

/// RV-5. One step of a preview.
pub ghost enum Step {
    /// The user acts.
    Acts {
        /// What the user does.
        act: Act,
        /// The account is in the room by then.
        joined: bool,
    },
    /// An answer comes.
    Answers {
        /// What became of a request.
        answer: Answer,
        /// The account is in the room by then.
        joined: bool,
    },
}

/// The permission to send one request of a preview. Its fields are private
/// and it cannot be copied: the only ways to one are [`Preview::act`] and
/// [`Preview::answered`], and the function that sends takes it by value, so
/// one permit sends one request. It names the preview by the shell's number:
/// the actor that sends belongs to one account and keeps one room for each
/// number, so the number binds both.
pub struct PreviewPermit {
    /// The number of the preview.
    preview: u64,
    /// The request that may go out.
    request: Request,
    /// The most events it asks for.
    limit: u32,
    /// The state of the preview once the request is under way. It is ghost
    /// state, erased from the built code; the underscore tells rustc the
    /// field is unread there on purpose.
    _issued: Ghost<PreviewModel>,
}

impl View for PreviewPermit {
    type V = RequestModel;

    closed spec fn view(&self) -> RequestModel {
        RequestModel { preview: self.preview, request: self.request, limit: self.limit as int }
    }
}

impl PreviewPermit {
    /// The state of the preview this permit was issued under, its request
    /// under way.
    pub closed spec fn issued_under(self) -> PreviewModel {
        self._issued@
    }

    /// RV-1 to RV-5. The permit names the request that is under way in the
    /// state it was issued under, which is that of a preview.
    #[verifier::type_invariant]
    spec fn issued_for_this_request(self) -> bool {
        spec_request(self._issued@) == Some(self@) && spec_well_formed(self._issued@)
    }

    /// The number of the preview, which stands for its account and its room.
    ///
    /// RV-1: the permit satisfies its invariant.
    pub fn preview(&self) -> (preview: u64)
        ensures
            preview == self@.preview,
            preview == self.issued_under().number,
    {
        proof {
            use_type_invariant(self);
        }
        self.preview
    }

    /// The request that may go out.
    ///
    /// RV-1 to RV-5: the permit satisfies its invariant. A request for
    /// messages stands under a summary that says that anyone may read them,
    /// and is one of the first five since the user's act.
    pub fn request(&self) -> (request: Request)
        ensures
            request == self@.request,
            spec_request(self.issued_under()) == Some(self@),
            self.issued_under().under_way == Some(request),
            !(request is Summary) ==> self.issued_under().summary is Open && 1
                <= self.issued_under().asked <= 5,
    {
        proof {
            use_type_invariant(self);
        }
        self.request
    }

    /// The most events to ask for: the request's `limit`. It is 0 for a
    /// summary, which has none.
    ///
    /// RV-4: the permit satisfies its invariant.
    pub fn limit(&self) -> (limit: u32)
        ensures
            limit == self@.limit,
            limit == 0 <==> self@.request is Summary,
            limit <= 20,
    {
        proof {
            use_type_invariant(self);
        }
        self.limit
    }
}

/// What kind of message an event is, by its type. An edit applies only to a
/// message of its own class.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// `m.room.message`.
    Text,
    /// `m.sticker`.
    Sticker,
    /// The start of a poll.
    Poll,
    /// `m.room.encrypted`, which cannot be read before joining.
    Encrypted,
    /// Anything else that a timeline draws as a message. The shell gives an
    /// edit of such a type as [`Kind::Other`], since this class does not say
    /// which type it is.
    Other,
}

/// What an event is to a preview.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// What a timeline draws as a message.
    Message {
        /// What kind of message.
        class: Class,
    },
    /// An event whose content was deleted, whatever it was.
    Deleted,
    /// An edit of another event.
    Edit {
        /// The event it edits.
        of: u64,
        /// What kind of message it is itself. That of an encrypted edit is
        /// [`Class::Encrypted`]: what it edits is in clear all the same.
        class: Class,
    },
    /// Anything else: a reaction, a change of the room or of who is in it.
    Other,
}

/// An event, as a page brought it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Seen {
    /// Its number, one for each event ID.
    pub id: u64,
    /// Its sender's number, one for each user ID.
    pub sender: u64,
    /// What it is.
    pub kind: Kind,
    /// The account ignores its sender. Read only of a [`Kind::Message`].
    pub ignored: bool,
}

/// A message that is drawn, as places in the events it was picked from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Drawn {
    /// The place of the message itself: whose it is and when it was sent.
    pub event: usize,
    /// The place of the event with the text to draw: the newest edit, or the
    /// message itself.
    pub text: usize,
}

/// A [`Drawn`], as the specification reads it.
pub ghost struct RowModel {
    /// The place of the message.
    pub event: int,
    /// The place of its text.
    pub text: int,
}

impl View for Drawn {
    type V = RowModel;

    open spec fn view(&self) -> RowModel {
        RowModel { event: self.event as int, text: self.text as int }
    }
}

/// What the panel says or shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Says {
    /// The account is in the room: the preview gives way to its timeline.
    Joined,
    /// The preview is being loaded.
    Loading,
    /// The homeserver knows no such room, or does not show it to this
    /// account.
    NoSuchRoom,
    /// The request for the summary failed.
    SummaryFailed,
    /// Only members may read the room.
    MembersOnly,
    /// The room is open to everyone, but the homeserver gave no messages,
    /// most likely because nobody on it is in the room.
    NotGiven,
    /// The request for the messages failed.
    MessagesFailed,
    /// The room is open and has no messages that anyone may read.
    Empty,
    /// There is no message among the events that came, and they are not all
    /// there are.
    NoneYet,
    /// The messages.
    Shown,
}

impl Preview {
    /// RV-1, RV-2, RV-5, RV-12, RV-13. What is so of every preview
    /// (`spec_well_formed`).
    #[verifier::type_invariant]
    spec fn well_formed(self) -> bool {
        spec_well_formed(self@)
    }

    /// A preview of which nothing was asked yet. `number` is the shell's: the
    /// account's actor keeps one room for each, and every permit of the
    /// preview names it.
    ///
    /// RV-1: nothing is under way, and nothing is held. RV-11: the function
    /// has no precondition and never panics.
    pub fn new(number: u64) -> (preview: Preview)
        ensures
            preview@ == spec_new(number),
            preview@.number == number,
            preview@.under_way is None,
            preview@.summary is Waiting,
            preview@.messages is Waiting,
    {
        Preview {
            number,
            under_way: None,
            summary: SummaryNow::Waiting,
            messages: MessagesNow::Waiting,
            rows_before: 0,
            asked: 0,
        }
    }

    /// Notes an act of the user's and decides which request may go out for
    /// it, if any. `joined` says whether the account is in the room now.
    ///
    /// - RV-1: nothing goes out while a request of the preview is under way,
    ///   nor once the account is in the room, and then nothing changes. The
    ///   summary is asked for exactly when the user opened the preview and
    ///   none that came stands, or asked for it to be loaded again.
    /// - RV-2: an act never leads to the newest messages at once.
    /// - RV-3: older ones are asked for exactly when the user asked for them,
    ///   the last summary says that anyone may read the room, the last page
    ///   named more and fewer than 2,000 events are held.
    /// - RV-4: that request asks for 20 events, or for as many as are left up
    ///   to 2,000.
    /// - RV-5: an act that asks for something starts the counts anew.
    /// - RV-13: loading again forgets what the last summary said and keeps
    ///   the page that is held.
    /// - RV-11: the function has no precondition and never panics.
    pub fn act(&mut self, act: Act, joined: bool) -> (permit: Option<PreviewPermit>)
        ensures
            (final(self)@, spec_permit(permit)) == spec_act(old(self)@, act, joined),
            permit matches Some(issued) ==> issued.issued_under() == final(self)@,
            // RV-1.
            joined || old(self)@.under_way is Some ==> permit is None,
            permit is None ==> final(self)@ == old(self)@,
            permit matches Some(issued) ==> {
                &&& issued@.preview == old(self)@.number
                &&& final(self)@.number == old(self)@.number
                &&& final(self)@.under_way == Some(issued@.request)
            },
            (permit matches Some(issued) && issued@.request is Summary) <==> !joined && old(
                self,
            )@.under_way is None && (act is Reload || act is Open && !(old(self)@.summary is Open)
                && !(old(self)@.summary is Closed)),
            // RV-2.
            permit matches Some(issued) ==> !(issued@.request is Newest),
            // RV-3.
            (permit matches Some(issued) && issued@.request is Older) <==> {
                &&& !joined
                &&& old(self)@.under_way is None
                &&& act is Older
                &&& old(self)@.summary is Open
                &&& old(self)@.messages is Held
                &&& old(self)@.messages->more
                &&& old(self)@.messages->events < 2_000
            },
            // RV-4.
            permit matches Some(issued) ==> issued@.request is Summary ==> issued@.limit == 0,
            permit matches Some(issued) ==> issued@.request is Older ==> {
                &&& 1 <= issued@.limit <= 20
                &&& old(self)@.messages->events + issued@.limit <= 2_000
                &&& issued@.limit < 20 ==> old(self)@.messages->events + issued@.limit == 2_000
            },
            // RV-5, RV-13. What was seen so far stays on screen.
            permit matches Some(issued) ==> issued@.request is Summary ==> {
                &&& final(self)@.asked == 0
                &&& final(self)@.rows_before == 0
                &&& final(self)@.summary is Waiting
                &&& old(self)@.messages is Held ==> final(self)@.messages == old(self)@.messages
                &&& !(old(self)@.messages is Held) ==> final(self)@.messages is Waiting
            },
            permit matches Some(issued) ==> issued@.request is Older ==> {
                &&& final(self)@.asked == 1
                &&& final(self)@.rows_before == old(self)@.messages->rows
                &&& final(self)@.summary is Open
                &&& final(self)@.messages == old(self)@.messages
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        if joined || self.under_way.is_some() {
            return None;
        }
        let load = match act {
            Act::Open => !matches!(self.summary, SummaryNow::Open | SummaryNow::Closed),
            Act::Reload => true,
            Act::Older => false,
        };
        if load {
            *self =
            Preview {
                number: self.number,
                under_way: Some(Request::Summary),
                summary: SummaryNow::Waiting,
                messages: match self.messages {
                    MessagesNow::Held { .. } => self.messages,
                    _ => MessagesNow::Waiting,
                },
                rows_before: 0,
                asked: 0,
            };
            return Some(self.permit(Request::Summary));
        }
        match self.messages {
            MessagesNow::Held { rows, .. } if matches!(act, Act::Older) && self.older_left() => {
                *self =
                Preview {
                    number: self.number,
                    under_way: Some(Request::Older),
                    summary: self.summary,
                    messages: self.messages,
                    rows_before: rows,
                    asked: 1,
                };
                Some(self.permit(Request::Older))
            },
            _ => None,
        }
    }

    /// Takes in what became of the request under way, and decides which one
    /// may go out next, if any. The shell calls it once for each permit, with
    /// `joined` as it is when the answer comes. An answer that fits no
    /// request under way changes nothing.
    ///
    /// - RV-1: one request at a time, none once the account is in the room,
    ///   and the summary for the user's acts alone ([`Preview::act`]).
    /// - RV-2: the newest messages are asked for exactly when the summary
    ///   came and says that anyone may read them.
    /// - RV-3: older ones are asked for exactly when a page came, there is
    ///   more, fewer than 2,000 events are held, fewer than 10 more messages
    ///   are drawn than at the user's act and fewer than 5 requests for
    ///   messages were sent since. After a request that failed or was refused
    ///   nothing follows.
    /// - RV-4: a request for messages asks for 20 events, or for as many as
    ///   are left up to 2,000.
    /// - RV-12: no more than 2,000 events count as held, however many came.
    /// - RV-13: a summary that says that only members may read the room, and
    ///   a homeserver that gives none of the newest messages, end what was
    ///   held; any other failure leaves it.
    /// - RV-11: the function has no precondition and never panics.
    pub fn answered(&mut self, answer: Answer, joined: bool) -> (permit: Option<PreviewPermit>)
        ensures
            (final(self)@, spec_permit(permit)) == spec_answered(old(self)@, answer, joined),
            permit matches Some(issued) ==> issued.issued_under() == final(self)@,
            // RV-1. An answer that nobody waits for, or to something else.
            old(self)@.under_way is None ==> permit is None && final(self)@ == old(self)@,
            old(self)@.under_way == Some(Request::Summary) && answer is Page ==> permit is None
                && final(self)@ == old(self)@,
            old(self)@.under_way is Some && old(self)@.under_way != Some(Request::Summary)
                && answer is Summary ==> permit is None && final(self)@ == old(self)@,
            // RV-1.
            joined ==> permit is None,
            permit matches Some(issued) ==> {
                &&& issued@.preview == old(self)@.number
                &&& final(self)@.under_way == Some(issued@.request)
                &&& !(issued@.request is Summary)
            },
            // RV-1. Any other answer ends the request.
            permit is None && old(self)@.under_way == Some(Request::Summary) && !(answer is Page)
                ==> final(self)@.under_way is None,
            permit is None && old(self)@.under_way != Some(Request::Summary) && !(answer is Summary)
                ==> final(self)@.under_way is None,
            final(self)@.number == old(self)@.number,
            // RV-2.
            (permit matches Some(issued) && issued@.request is Newest) <==> !joined && old(
                self,
            )@.under_way == Some(Request::Summary) && answer == (Answer::Summary { open: true }),
            // RV-3.
            (permit matches Some(issued) && issued@.request is Older) <==> {
                &&& !joined
                &&& old(self)@.under_way == Some(Request::Newest) || old(self)@.under_way == Some(
                    Request::Older,
                )
                &&& answer is Page
                &&& final(self)@.messages is Held
                &&& final(self)@.messages->more
                &&& final(self)@.messages->events < 2_000
                &&& final(self)@.messages->rows < old(self)@.rows_before + 10
                &&& old(self)@.asked < 5
            },
            // RV-4.
            permit matches Some(issued) ==> issued@.request is Newest ==> issued@.limit == 20,
            permit matches Some(issued) ==> issued@.request is Older ==> {
                &&& 1 <= issued@.limit <= 20
                &&& final(self)@.messages->events + issued@.limit <= 2_000
                &&& issued@.limit < 20 ==> final(self)@.messages->events + issued@.limit == 2_000
            },
            // RV-5.
            final(self)@.rows_before == old(self)@.rows_before,
            permit is Some ==> final(self)@.asked == old(self)@.asked + 1,
            permit is None ==> final(self)@.asked == old(self)@.asked,
            // RV-12. The first page takes the place of what was held, and a
            // later one is added to it, up to 2,000 events in all.
            final(self)@.messages is Held ==> final(self)@.messages->events <= 2_000,
            old(self)@.under_way == Some(Request::Newest) ==> (answer matches Answer::Page {
                events,
                rows,
                more,
            } ==> {
                &&& events == 0 && !more ==> final(self)@.messages is NotGiven
                &&& events <= 2_000 && (events > 0 || more) ==> final(self)@.messages == (
                MessagesNow::Held { events, rows, more })
                &&& events > 2_000 ==> final(self)@.messages == (MessagesNow::Held {
                    events: 2_000,
                    rows,
                    more,
                })
            }),
            old(self)@.under_way == Some(Request::Older) ==> (answer matches Answer::Page {
                events,
                rows,
                more,
            } ==> {
                let held = old(self)@.messages->events;
                &&& held == 0 && events == 0 && !more ==> final(self)@.messages is NotGiven
                &&& held > 0 || events > 0 || more ==> {
                    &&& final(self)@.messages is Held
                    &&& final(self)@.messages->rows == rows
                    &&& final(self)@.messages->more == more
                    &&& held + events <= 2_000 ==> final(self)@.messages->events == held + events
                    &&& held + events > 2_000 ==> final(self)@.messages->events == 2_000
                }
            }),
            // RV-13. The summary's word, and what it does to the page held.
            old(self)@.under_way == Some(Request::Summary) ==> {
                &&& answer == (Answer::Summary { open: true }) ==> {
                    &&& final(self)@.summary is Open
                    &&& old(self)@.messages is Held || !joined ==> final(self)@.messages == old(
                        self,
                    )@.messages
                    &&& !(old(self)@.messages is Held) && joined ==> final(self)@.messages is Failed
                }
                &&& answer == (Answer::Summary { open: false }) ==> final(self)@.summary is Closed
                    && final(self)@.messages is Waiting
                &&& answer is Refused ==> final(self)@.summary is Refused && final(self)@.messages
                    == old(self)@.messages
                &&& answer is Failed ==> final(self)@.summary is Failed && final(self)@.messages
                    == old(self)@.messages
            },
            old(self)@.under_way != Some(Request::Summary) ==> final(self)@.summary == old(
                self,
            )@.summary,
            // RV-13. A request for messages that brought none.
            old(self)@.under_way == Some(Request::Newest) ==> {
                &&& answer is Refused ==> final(self)@.messages is NotGiven
                &&& answer is Failed && old(self)@.messages is Held ==> final(self)@.messages
                    == old(self)@.messages
                &&& answer is Failed && !(old(self)@.messages is Held)
                    ==> final(self)@.messages is Failed
            },
            old(self)@.under_way == Some(Request::Older) && (answer is Refused || answer is Failed)
                ==> final(self)@.messages == old(self)@.messages,
    {
        proof {
            use_type_invariant(&*self);
        }
        let (summary, messages) = self.taken_in(answer, joined)?;
        let next = match answer {
            _ if joined => None,
            Answer::Summary { open: true } => Some(Request::Newest),
            Answer::Page { rows, .. } if more_to_ask(summary, messages) && rows.saturating_sub(
                self.rows_before,
            ) < ENOUGH_FOUND && self.asked < MOST_REQUESTS => Some(Request::Older),
            _ => None,
        };
        *self =
        Preview {
            number: self.number,
            under_way: next,
            summary,
            messages,
            rows_before: self.rows_before,
            asked: if next.is_some() {
                self.asked + 1
            } else {
                self.asked
            },
        };
        Some(self.permit(next?))
    }

    /// RV-1, RV-12, RV-13. What the summary and the messages are once an
    /// answer was taken in, or `None` for one that does not fit the request
    /// under way.
    fn taken_in(&self, answer: Answer, joined: bool) -> (now: Option<(SummaryNow, MessagesNow)>)
        ensures
            now is Some <==> spec_fits(self@.under_way, answer),
            now matches Some(both) ==> spec_taken_in(self@, answer, joined) == (PreviewModel {
                under_way: None,
                summary: both.0,
                messages: both.1,
                ..self@
            }),
    {
        proof {
            use_type_invariant(self);
        }
        let held = matches!(self.messages, MessagesNow::Held { .. });
        let summary = self.summary;
        match (self.under_way?, answer) {
            (Request::Summary, Answer::Summary { open: true }) => {
                // The account is in the room by now, so none is asked for.
                let messages = if joined && !held {
                    MessagesNow::Failed
                } else {
                    self.messages
                };
                Some((SummaryNow::Open, messages))
            },
            (Request::Summary, Answer::Summary { open: false }) => {
                Some((SummaryNow::Closed, MessagesNow::Waiting))
            },
            (Request::Summary, Answer::Refused) => Some((SummaryNow::Refused, self.messages)),
            (Request::Summary, Answer::Failed) => Some((SummaryNow::Failed, self.messages)),
            (Request::Newest, Answer::Page { events, rows, more }) => {
                Some((summary, held_now(0, events, rows, more)))
            },
            (Request::Newest, Answer::Refused) => Some((summary, MessagesNow::NotGiven)),
            (Request::Newest, Answer::Failed) if !held => Some((summary, MessagesNow::Failed)),
            (Request::Older, Answer::Page { events, rows, more }) => {
                let before = match self.messages {
                    MessagesNow::Held { events, .. } => events,
                    _ => 0,
                };
                Some((summary, held_now(before, events, rows, more)))
            },
            (Request::Newest, Answer::Failed)
            | (Request::Older, Answer::Refused | Answer::Failed) => Some((summary, self.messages)),
            (Request::Summary, Answer::Page { .. })
            | (Request::Newest | Request::Older, Answer::Summary { .. }) => None,
        }
    }

    /// RV-1 to RV-5. The permit for the request under way. Only
    /// [`Preview::act`] and [`Preview::answered`] call it, once each time
    /// they put a request under way.
    fn permit(&self, request: Request) -> (issued: PreviewPermit)
        requires
            self@.under_way == Some(request),
        ensures
            spec_request(self@) == Some(issued@),
            issued.issued_under() == self@,
    {
        proof {
            use_type_invariant(self);
        }
        let limit = match request {
            Request::Summary => 0,
            Request::Newest | Request::Older => page_limit(self.page_room()),
        };
        PreviewPermit { preview: self.number, request, limit, _issued: Ghost(self@) }
    }

    /// How many events of the page under way the shell keeps, the newest
    /// first, and 0 while no page is under way.
    ///
    /// RV-12: 2,000 for the newest messages, since they take the place of
    /// what is held, and for older ones as many as are left up to 2,000. A
    /// homeserver may send more than it was asked for; what is within these
    /// bounds is kept all the same, or the next page would leave a gap.
    /// RV-11: the function has no precondition and never panics.
    pub fn page_room(&self) -> (room: u64)
        ensures
            room == spec_page_room(self@),
            self@.under_way == Some(Request::Newest) ==> room == 2_000,
            self@.under_way == Some(Request::Older) ==> room >= 1 && self@.messages is Held
                && self@.messages->events + room == 2_000,
            self@.under_way is None || self@.under_way == Some(Request::Summary) ==> room == 0,
    {
        proof {
            use_type_invariant(self);
        }
        match (self.under_way, self.messages) {
            (Some(Request::Newest), _) => MOST_EVENTS,
            (Some(Request::Older), MessagesNow::Held { events, .. }) => MOST_EVENTS - events,
            _ => 0,
        }
    }

    /// The request under way, if any: what the panel marks as being loaded.
    ///
    /// RV-1. RV-11: the function has no precondition and never panics.
    pub fn under_way(&self) -> (request: Option<Request>)
        ensures
            request == self@.under_way,
            request matches Some(asked) ==> !(asked is Summary) ==> self@.summary is Open,
    {
        proof {
            use_type_invariant(self);
        }
        self.under_way
    }

    /// Decides whether older messages could be asked for: whether the panel
    /// offers them. It reads neither whether a request is under way nor
    /// whether the account is in the room.
    ///
    /// RV-6: exactly when the last summary stands and says that anyone may
    /// read the room, the last page named more and fewer than 2,000 events
    /// are held. RV-11: the function has no precondition and never panics.
    pub fn older_left(&self) -> (left: bool)
        ensures
            left == spec_older_left(self@),
            left <==> {
                &&& self@.summary is Open
                &&& self@.messages is Held
                &&& self@.messages->more
                &&& self@.messages->events < 2_000
            },
    {
        more_to_ask(self.summary, self.messages)
    }

    /// Decides what the panel says, or that it shows the messages. `joined`
    /// says whether the account is in the room now.
    ///
    /// RV-10: first that the account is in the room; then what the page that
    /// is held gives, whatever became of a request since; then what became of
    /// the summary; and only where that says that anyone may read the room,
    /// what became of the messages. RV-11: the function has no precondition
    /// and never panics.
    pub fn says(&self, joined: bool) -> (says: Says)
        ensures
            says == spec_says(self@, joined),
            says is Joined <==> joined,
            // RV-10. A page is held.
            says is Shown <==> !joined && self@.messages is Held && self@.messages->rows >= 1,
            says is NoneYet <==> !joined && self@.messages is Held && self@.messages->rows == 0
                && self@.messages->more,
            says is Empty <==> !joined && self@.messages is Held && self@.messages->rows == 0
                && !self@.messages->more,
            says is Empty ==> self@.messages->events >= 1,
            // RV-10. None is held.
            says is NoSuchRoom <==> !joined && !(self@.messages is Held)
                && self@.summary is Refused,
            says is SummaryFailed <==> !joined && !(self@.messages is Held)
                && self@.summary is Failed,
            says is MembersOnly <==> !joined && self@.summary is Closed,
            says is NotGiven <==> !joined && self@.messages is NotGiven,
            says is MessagesFailed <==> !joined && self@.messages is Failed,
            says is NotGiven || says is MessagesFailed ==> self@.summary is Open,
            says is Loading <==> !joined && self@.messages is Waiting && (self@.summary is Waiting
                || self@.summary is Open),
            // RV-10. The panel says that it loads only while something does,
            // or before the user's first act.
            says is Loading ==> self@.under_way is Some || self@ == spec_new(self@.number),
    {
        proof {
            use_type_invariant(self);
        }
        if joined {
            return Says::Joined;
        }
        match (self.messages, self.summary) {
            (MessagesNow::Held { rows, more, .. }, _) => if rows > 0 {
                Says::Shown
            } else if more {
                Says::NoneYet
            } else {
                Says::Empty
            },
            (_, SummaryNow::Waiting) | (MessagesNow::Waiting, SummaryNow::Open) => Says::Loading,
            (_, SummaryNow::Refused) => Says::NoSuchRoom,
            (_, SummaryNow::Failed) => Says::SummaryFailed,
            (_, SummaryNow::Closed) => Says::MembersOnly,
            (MessagesNow::NotGiven, SummaryNow::Open) => Says::NotGiven,
            (MessagesNow::Failed, SummaryNow::Open) => Says::MessagesFailed,
        }
    }
}

/// RV-3, RV-6. Whether older messages could be asked for while this is what
/// became of the summary and of the messages.
fn more_to_ask(summary: SummaryNow, messages: MessagesNow) -> (left: bool)
    ensures
        left <==> {
            &&& summary is Open
            &&& messages is Held
            &&& messages->more
            &&& messages->events < MOST_EVENTS
        },
{
    match (summary, messages) {
        (SummaryNow::Open, MessagesNow::Held { events, more, .. }) => more && events < MOST_EVENTS,
        _ => false,
    }
}

/// RV-12, RV-13. The messages once a page came to `before` events.
fn held_now(before: u64, events: u64, rows: u64, more: bool) -> (messages: MessagesNow)
    requires
        before <= MOST_EVENTS,
    ensures
        messages == spec_held(before as int, events, rows, more),
{
    if before == 0 && events == 0 && !more {
        MessagesNow::NotGiven
    } else if events > MOST_EVENTS - before {
        MessagesNow::Held { events: MOST_EVENTS, rows, more }
    } else {
        MessagesNow::Held { events: before + events, rows, more }
    }
}

/// RV-4. How much a request for messages asks for where so many more events
/// find room.
#[expect(clippy::cast_possible_truncation, reason = "the room is less than a page there")]
fn page_limit(room: u64) -> (limit: u32)
    ensures
        limit == if room < PAGE_EVENTS {
            room as int
        } else {
            PAGE_EVENTS as int
        },
{
    if room < u64::from(PAGE_EVENTS) {
        room as u32
    } else {
        PAGE_EVENTS
    }
}

/// Decides which messages a preview draws, the oldest first, and where the
/// text of each is. `seen` holds the events that came, the newest first, as
/// the homeserver ordered them.
///
/// - RV-7: a message is drawn exactly when the account does not ignore its
///   sender, no event with its ID came as a deleted one, and it is the first
///   with its ID: nothing else is a row.
/// - RV-8: the rows stand in the order of the events turned round.
/// - RV-9: the text is that of the newest edit of the message by its own
///   sender that is of the message's class and not deleted, and the
///   message's own without one.
/// - RV-11: the function has no precondition and never panics.
///
/// Each message is compared with every event, so the cost grows with the
/// square of their number: some millions of comparisons for the 2,000 a
/// preview holds at most.
pub fn drawn(seen: &[Seen]) -> (rows: Vec<Drawn>)
    ensures
        spec_are_rows(rows@, spec_rows(seen@, 0)),
        // RV-7. A row is a message, of somebody who is not ignored.
        forall|k: int|
            0 <= k < rows@.len() ==> {
                &&& (#[trigger] rows@[k]).event < seen@.len()
                &&& seen@[rows@[k].event as int].kind is Message
                &&& !seen@[rows@[k].event as int].ignored
            },
        // RV-7. It is deleted nowhere, and it is the first with its ID.
        forall|k: int, j: int|
            0 <= k < rows@.len() && 0 <= j < seen@.len() && ((#[trigger] seen@[j]).kind is Deleted
                || j < rows@[k].event) ==> seen@[(#[trigger] rows@[k]).event as int].id
                != seen@[j].id,
        // RV-7. No such message is left out.
        forall|i: int|
            0 <= i < seen@.len() && (#[trigger] seen@[i]).kind is Message && !seen@[i].ignored ==> {
                ||| exists|k: int| 0 <= k < rows@.len() && (#[trigger] rows@[k]).event == i
                ||| exists|j: int|
                    0 <= j < seen@.len() && j != i && (#[trigger] seen@[j]).id == seen@[i].id && (j
                        < i || seen@[j].kind is Deleted)
            },
        // RV-8.
        forall|j: int, k: int|
            0 <= j < k < rows@.len() ==> (#[trigger] rows@[j]).event > (#[trigger] rows@[k]).event,
        // RV-9. The text is the message's own, or an edit of it by its sender.
        forall|k: int|
            0 <= k < rows@.len() ==> {
                &&& (#[trigger] rows@[k]).text < seen@.len()
                &&& rows@[k].text == rows@[k].event || {
                    &&& seen@[rows@[k].text as int].kind is Edit
                    &&& seen@[rows@[k].text as int].kind->of == seen@[rows@[k].event as int].id
                    &&& seen@[rows@[k].text as int].kind->Edit_class
                        == seen@[rows@[k].event as int].kind->Message_class
                    &&& seen@[rows@[k].text as int].sender == seen@[rows@[k].event as int].sender
                }
            },
        // RV-9. That edit is deleted nowhere, and it is the first with its ID.
        forall|k: int, j: int|
            0 <= k < rows@.len() && 0 <= j < seen@.len() && ((#[trigger] seen@[j]).kind is Deleted
                || j < rows@[k].text) ==> seen@[(#[trigger] rows@[k]).text as int].id
                != seen@[j].id,
        // RV-9. An edit by the sender and of the message's class that is
        // newer than the text drawn, or any where the message's own text is,
        // is a deleted or a repeated one.
        forall|k: int, j: int|
            0 <= k < rows@.len() && 0 <= j < seen@.len() && (#[trigger] seen@[j]).kind is Edit
                && seen@[j].kind->of == seen@[(#[trigger] rows@[k]).event as int].id
                && seen@[j].kind->Edit_class == seen@[rows@[k].event as int].kind->Message_class
                && seen@[j].sender == seen@[rows@[k].event as int].sender && (j < rows@[k].text
                || rows@[k].text == rows@[k].event) ==> exists|h: int|
                0 <= h < seen@.len() && h != j && (#[trigger] seen@[h]).id == seen@[j].id && (h < j
                    || seen@[h].kind is Deleted),
{
    let mut rows: Vec<Drawn> = Vec::new();
    let mut from = seen.len();
    while from > 0
        invariant
            from <= seen@.len(),
            spec_are_rows(rows@, spec_rows(seen@, from as int)),
        decreases from,
    {
        from -= 1;
        if is_drawn(seen, from) {
            rows.push(Drawn { event: from, text: text_of(seen, from) });
        }
    }
    proof {
        lemma_drawn(seen@, rows@);
        assert forall|i: int|
            0 <= i < seen@.len() && (#[trigger] seen@[i]).kind is Message
                && !seen@[i].ignored implies {
            ||| exists|k: int| 0 <= k < rows@.len() && (#[trigger] rows@[k]).event == i
            ||| exists|j: int|
                0 <= j < seen@.len() && j != i && (#[trigger] seen@[j]).id == seen@[i].id && (j < i
                    || seen@[j].kind is Deleted)
        } by {
            if !spec_is_drawn(seen@, i) {
                lemma_another(seen@, i);
            }
        }
        assert forall|k: int, j: int|
            0 <= k < rows@.len() && 0 <= j < seen@.len() && (#[trigger] seen@[j]).kind is Edit
                && seen@[j].kind->of == seen@[(#[trigger] rows@[k]).event as int].id
                && seen@[j].kind->Edit_class == seen@[rows@[k].event as int].kind->Message_class
                && seen@[j].sender == seen@[rows@[k].event as int].sender && (j < rows@[k].text
                || rows@[k].text == rows@[k].event) implies exists|h: int|
            0 <= h < seen@.len() && h != j && (#[trigger] seen@[h]).id == seen@[j].id && (h < j
                || seen@[h].kind is Deleted) by {
            assert(!spec_edits(seen@, j, rows@[k].event as int));
            lemma_another(seen@, j);
        }
    }
    rows
}

/// RV-7, RV-9. Whether an event with this ID is among the first `to`.
fn came_before(seen: &[Seen], id: u64, to: usize) -> (came: bool)
    requires
        to <= seen@.len(),
    ensures
        came == spec_came_before(seen@, id, to as int),
{
    let mut at = to;
    while at > 0
        invariant
            at <= to <= seen@.len(),
            spec_came_before(seen@, id, to as int) == spec_came_before(seen@, id, at as int),
        decreases at,
    {
        at -= 1;
        if seen[at].id == id {
            return true;
        }
    }
    false
}

/// RV-7, RV-9. Whether an event with this ID is there as a deleted one.
fn deleted(seen: &[Seen], id: u64) -> (gone: bool)
    ensures
        gone == spec_deleted(seen@, id, 0),
{
    let mut at = 0;
    while at < seen.len()
        invariant
            at <= seen@.len(),
            spec_deleted(seen@, id, 0) == spec_deleted(seen@, id, at as int),
        decreases seen@.len() - at,
    {
        if seen[at].id == id && matches!(seen[at].kind, Kind::Deleted) {
            return true;
        }
        at += 1;
    }
    false
}

/// RV-7, RV-9. Whether the event at a place counts.
fn counts(seen: &[Seen], at: usize) -> (counted: bool)
    requires
        at < seen@.len(),
    ensures
        counted == spec_counts(seen@, at as int),
{
    let id = seen[at].id;
    !came_before(seen, id, at) && !deleted(seen, id)
}

/// RV-7. Whether the event at a place is a message that is drawn.
fn is_drawn(seen: &[Seen], at: usize) -> (drawn: bool)
    requires
        at < seen@.len(),
    ensures
        drawn == spec_is_drawn(seen@, at as int),
{
    matches!(seen[at].kind, Kind::Message { .. }) && !seen[at].ignored && counts(seen, at)
}

/// RV-9. Whether two events are of one class.
fn same_class(one: Class, other: Class) -> (same: bool)
    ensures
        same == (one == other),
{
    matches!(
        (one, other),
        (Class::Text, Class::Text) | (Class::Sticker, Class::Sticker) | (Class::Poll, Class::Poll)
            | (Class::Encrypted, Class::Encrypted) | (Class::Other, Class::Other)
    )
}

/// RV-9. Whether the event at `edit` edits the message at `at`.
fn edits(seen: &[Seen], edit: usize, at: usize) -> (edited: bool)
    requires
        edit < seen@.len(),
        at < seen@.len(),
    ensures
        edited == spec_edits(seen@, edit as int, at as int),
{
    match (seen[edit].kind, seen[at].kind) {
        (Kind::Edit { of, class }, Kind::Message { class: edited }) => of == seen[at].id
            && same_class(class, edited) && seen[edit].sender == seen[at].sender && counts(
            seen,
            edit,
        ),
        _ => false,
    }
}

/// RV-9. The place of the text of the message at `at`.
fn text_of(seen: &[Seen], at: usize) -> (text: usize)
    requires
        at < seen@.len(),
    ensures
        text == spec_text(seen@, at as int, 0),
{
    let mut from = 0;
    while from < seen.len()
        invariant
            from <= seen@.len(),
            at < seen@.len(),
            spec_text(seen@, at as int, 0) == spec_text(seen@, at as int, from as int),
        decreases seen@.len() - from,
    {
        if edits(seen, from, at) {
            return from;
        }
        from += 1;
    }
    at
}

/// RV-7, RV-9. That the event at a place is the first with its ID, which is
/// deleted nowhere.
spec fn spec_stands_alone(seen: Seq<Seen>, at: int) -> bool {
    forall|j: int|
        0 <= j < seen.len() && ((#[trigger] seen[j]).kind is Deleted || j < at) ==> seen[at].id
            != seen[j].id
}

/// RV-7, RV-9. `spec_came_before` finds a place.
proof fn lemma_came_before(seen: Seq<Seen>, id: u64, to: int)
    requires
        to <= seen.len(),
    ensures
        spec_came_before(seen, id, to) <==> exists|j: int|
            0 <= j < to && (#[trigger] seen[j]).id == id,
    decreases to,
{
    if to > 0 {
        lemma_came_before(seen, id, to - 1);
    }
}

/// RV-7, RV-9. `spec_deleted` finds a place.
proof fn lemma_deleted(seen: Seq<Seen>, id: u64, from: int)
    requires
        0 <= from,
    ensures
        spec_deleted(seen, id, from) <==> exists|j: int|
            from <= j < seen.len() && (#[trigger] seen[j]).id == id && seen[j].kind is Deleted,
    decreases seen.len() - from,
{
    if from < seen.len() {
        lemma_deleted(seen, id, from + 1);
    }
}

/// RV-7, RV-9. What it is for an event to count, without the searches.
proof fn lemma_counts(seen: Seq<Seen>, at: int)
    requires
        0 <= at < seen.len(),
    ensures
        spec_counts(seen, at) <==> spec_stands_alone(seen, at),
{
    lemma_came_before(seen, seen[at].id, at);
    lemma_deleted(seen, seen[at].id, 0);
}

/// RV-9. That `text` is the place of the text of the message at `at`: no edit
/// of it stands before that place, and none at all where it is the message's.
spec fn spec_text_stands(seen: Seq<Seen>, at: int, text: int) -> bool {
    &&& 0 <= text < seen.len()
    &&& text == at || spec_edits(seen, text, at)
    &&& forall|j: int| 0 <= j < seen.len() && (j < text || text == at) ==> !spec_edits(seen, j, at)
}

/// RV-9. `spec_text` finds the first edit.
proof fn lemma_text(seen: Seq<Seen>, at: int, from: int)
    requires
        0 <= at < seen.len(),
        0 <= from <= seen.len(),
        seen[at].kind is Message,
        forall|j: int| 0 <= j < from ==> !spec_edits(seen, j, at),
    ensures
        spec_text_stands(seen, at, spec_text(seen, at, from)),
    decreases seen.len() - from,
{
    if from < seen.len() && !spec_edits(seen, from, at) {
        lemma_text(seen, at, from + 1);
    }
}

/// RV-7, RV-9. An event that does not count is there once more, before it or
/// as a deleted one.
proof fn lemma_another(seen: Seq<Seen>, at: int)
    requires
        0 <= at < seen.len(),
        !(seen[at].kind is Deleted),
        !spec_counts(seen, at),
    ensures
        exists|h: int|
            0 <= h < seen.len() && h != at && (#[trigger] seen[h]).id == seen[at].id && (h < at
                || seen[h].kind is Deleted),
{
    lemma_counts(seen, at);
}

/// RV-7, RV-9. What is so of one row: it is a message that is drawn, and its
/// text is where the text of that message is.
spec fn spec_row_stands(seen: Seq<Seen>, event: int, text: int) -> bool {
    &&& 0 <= event < seen.len()
    &&& seen[event].kind is Message
    &&& !seen[event].ignored
    &&& spec_stands_alone(seen, event)
    &&& spec_text_stands(seen, event, text)
    &&& spec_stands_alone(seen, text)
}

/// RV-7 to RV-9. What is so of the rows `drawn` answers with.
proof fn lemma_drawn(seen: Seq<Seen>, rows: Seq<Drawn>)
    requires
        spec_are_rows(rows, spec_rows(seen, 0)),
    ensures
        forall|k: int|
            0 <= k < rows.len() ==> spec_row_stands(
                seen,
                (#[trigger] rows[k]).event as int,
                rows[k].text as int,
            ),
        forall|j: int, k: int|
            0 <= j < k < rows.len() ==> (#[trigger] rows[j]).event > (#[trigger] rows[k]).event,
        forall|i: int|
            0 <= i < seen.len() && #[trigger] spec_is_drawn(seen, i) ==> exists|k: int|
                0 <= k < rows.len() && (#[trigger] rows[k]).event == i,
{
    let model = spec_rows(seen, 0);
    lemma_rows(seen, 0);
    assert forall|k: int| 0 <= k < rows.len() implies spec_row_stands(
        seen,
        (#[trigger] rows[k]).event as int,
        rows[k].text as int,
    ) by {
        assert(rows[k]@ == model[k]);
        lemma_text(seen, model[k].event, 0);
        lemma_counts(seen, model[k].event);
        lemma_counts(seen, model[k].text);
    }
    assert forall|i: int| 0 <= i < seen.len() && #[trigger] spec_is_drawn(seen, i) implies exists|
        k: int,
    |
        0 <= k < rows.len() && (#[trigger] rows[k]).event == i by {
        let k = choose|k: int| 0 <= k < model.len() && (#[trigger] model[k]).event == i;
        assert(rows[k]@ == model[k]);
    }
    assert forall|j: int, k: int| 0 <= j < k < rows.len() implies (#[trigger] rows[j]).event > (
    #[trigger] rows[k]).event by {
        assert(rows[j]@ == model[j]);
        assert(rows[k]@ == model[k]);
    }
}

/// RV-7, RV-8. The rows from a place on: each is drawn, with its text, none
/// that is drawn is left out, and the later event comes first.
proof fn lemma_rows(seen: Seq<Seen>, from: int)
    requires
        0 <= from <= seen.len(),
    ensures
        ({
            let rows = spec_rows(seen, from);
            &&& forall|k: int|
                0 <= k < rows.len() ==> {
                    &&& from <= (#[trigger] rows[k]).event < seen.len()
                    &&& spec_is_drawn(seen, rows[k].event)
                    &&& rows[k].text == spec_text(seen, rows[k].event, 0)
                }
            &&& forall|j: int, k: int|
                0 <= j < k < rows.len() ==> (#[trigger] rows[j]).event > (#[trigger] rows[k]).event
            &&& forall|i: int|
                from <= i < seen.len() && #[trigger] spec_is_drawn(seen, i) ==> exists|k: int|
                    0 <= k < rows.len() && (#[trigger] rows[k]).event == i
        }),
    decreases seen.len() - from,
{
    if from < seen.len() {
        lemma_rows(seen, from + 1);
        let older = spec_rows(seen, from + 1);
        let rows = spec_rows(seen, from);
        assert forall|i: int|
            from <= i < seen.len() && #[trigger] spec_is_drawn(seen, i) implies exists|k: int|
            0 <= k < rows.len() && (#[trigger] rows[k]).event == i by {
            if i == from {
                assert(rows[older.len() as int].event == i);
            } else {
                let k = choose|k: int| 0 <= k < older.len() && (#[trigger] older[k]).event == i;
                assert(rows[k] == older[k]);
            }
        }
    }
}

/// RV-1 to RV-5. What a permit stands for, in literal terms: one request that
/// is under way, and for messages only while the last summary says that
/// anyone may read them, and one of the first five since the user's act.
pub proof fn lemma_rv1_what_a_permit_stands_for(was: PreviewModel, step: Step)
    requires
        spec_well_formed(was),
    ensures
        spec_step(was, step).1 matches Some(model) ==> {
            let after = spec_step(was, step).0;
            &&& after.under_way == Some(model.request)
            &&& after.number == model.preview
            &&& match step {
                Step::Acts { joined, .. } => !joined,
                Step::Answers { joined, .. } => !joined,
            }
            &&& model.request is Summary ==> step is Acts && !(step->act is Older)
            &&& !(model.request is Summary) ==> after.summary is Open && 1 <= after.asked <= 5
            &&& model.request is Summary <==> model.limit == 0
            &&& 0 <= model.limit <= 20
        },
{
}

/// RV-2, RV-13. The one thing that opens a room to requests for messages is
/// a summary that came because it was asked for and says that anyone may read
/// the room; and what it said is forgotten when the summary is asked for
/// again.
pub proof fn lemma_rv2_only_its_summary_opens_a_room(was: PreviewModel, step: Step)
    ensures
        ({
            let (after, sent) = spec_step(was, step);
            &&& after.summary is Open ==> {
                ||| was.summary is Open && !(sent matches Some(model) && model.request is Summary)
                ||| was.under_way == Some(Request::Summary) && step is Answers && step->answer == (
                Answer::Summary { open: true })
            }
            &&& (sent matches Some(model) && model.request is Summary) ==> after.summary is Waiting
        }),
{
}

/// RV-3, by example. A room that anyone may read, with an older page under
/// way: so many events held of which none is drawn, so many messages drawn at
/// the user's act, and so many requests sent since.
pub open spec fn spec_example_older(events: u64, rows_before: u64, asked: u8) -> PreviewModel {
    PreviewModel {
        number: 7,
        under_way: Some(Request::Older),
        summary: SummaryNow::Open,
        messages: MessagesNow::Held { events, rows: rows_before, more: true },
        rows_before,
        asked,
    }
}

/// RV-3, by example. What goes out when a page with more behind it comes to
/// this preview.
pub open spec fn spec_example_after_page(was: PreviewModel, events: u64, rows: u64) -> Option<
    RequestModel,
> {
    spec_answered(was, Answer::Page { events, rows, more: true }, false).1
}

/// RV-3, RV-4, RV-12. The bounds by example, for a room that anyone may read
/// and whose last page named more. The tenth message more than at the user's
/// act and the fifth request end what goes on by itself, also where some were
/// drawn before, and where a deletion took one off the screen. Neither holds
/// back the user. The last request before 2,000 events asks for what is left,
/// at 2,000 even the user gets no more, and a homeserver that sends more than
/// it was asked for does not get past them.
pub proof fn lemma_rv3_the_bounds_in_values()
    ensures
        ({
            let older = |limit: int|
                Some(RequestModel { preview: 7, request: Request::Older, limit });
            let idle = |events: u64|
                PreviewModel { under_way: None, ..spec_example_older(events, 30, 5) };
            &&& spec_example_after_page(spec_example_older(20, 0, 4), 20, 9) == older(20)
            &&& spec_example_after_page(spec_example_older(20, 0, 1), 20, 10) is None
            &&& spec_example_after_page(spec_example_older(20, 0, 5), 20, 0) is None
            &&& spec_example_after_page(spec_example_older(60, 30, 1), 20, 39) == older(20)
            &&& spec_example_after_page(spec_example_older(60, 30, 1), 20, 40) is None
            &&& spec_example_after_page(spec_example_older(60, 30, 1), 20, 29) == older(20)
            &&& spec_example_after_page(spec_example_older(1_960, 0, 1), 20, 0) == older(20)
            &&& spec_example_after_page(spec_example_older(1_960, 0, 1), 35, 0) == older(5)
            &&& spec_example_after_page(spec_example_older(1_960, 0, 1), 40, 0) is None
            &&& spec_example_after_page(spec_example_older(1_960, 0, 1), 500, 0) is None
            &&& spec_act(idle(100), Act::Older, false).1 == older(20)
            &&& spec_act(idle(1_980), Act::Older, false).1 == older(20)
            &&& spec_act(idle(1_981), Act::Older, false).1 == older(19)
            &&& spec_act(idle(1_999), Act::Older, false).1 == older(1)
            &&& spec_act(idle(2_000), Act::Older, false).1 is None
            &&& spec_page_room(spec_example_older(1_960, 0, 1)) == 40
        }),
{
}

/// RV-5. What one act of the user's sends, whatever the homeserver answers,
/// how often and in which order: one summary at most, and first; at most five
/// requests for messages, the newest first and only after a summary that says
/// that anyone may read them, the older ones after it.
pub proof fn lemma_rv5_one_act_sends_little(was: PreviewModel, steps: Seq<Step>)
    requires
        was.under_way is None,
        steps.len() > 0,
        steps[0] is Acts,
        forall|i: int| 0 < i < steps.len() ==> (#[trigger] steps[i]) is Answers,
    ensures
        ({
            let sent = spec_sent(was, steps);
            let act = steps[0]->act;
            &&& act is Older ==> sent.len() <= 5 && forall|i: int|
                0 <= i < sent.len() ==> (#[trigger] sent[i]) is Older
            &&& !(act is Older) ==> sent.len() <= 6 && forall|i: int|
                0 <= i < sent.len() ==> (#[trigger] sent[i]) == if i == 0 {
                    Request::Summary
                } else if i == 1 {
                    Request::Newest
                } else {
                    Request::Older
                }
            &&& act is Older && sent.len() > 0 ==> was.summary is Open
            &&& !(act is Older) && sent.len() > 1 ==> exists|i: int|
                0 < i < steps.len() && (#[trigger] steps[i])->answer == (Answer::Summary {
                    open: true,
                })
        }),
{
    let (after, sent) = spec_step(was, steps[0]);
    let rest = steps.drop_first();
    assert forall|i: int| 0 <= i < rest.len() implies (#[trigger] rest[i]) is Answers by {
        assert(rest[i] == steps[i + 1]);
    }
    if after.under_way == Some(Request::Summary) {
        lemma_answers_to_the_summary(after, rest);
        if spec_sent(after, rest).len() > 0 {
            let i = choose|i: int|
                0 <= i < rest.len() && (#[trigger] rest[i])->answer == (Answer::Summary {
                    open: true,
                });
            assert(steps[i + 1] == rest[i]);
        }
    } else {
        lemma_answers_to_a_page(after, rest);
    }
}

/// RV-5. How many more requests for messages may follow without an act of the
/// user's.
spec fn spec_left(state: PreviewModel) -> int {
    match state.under_way {
        None => 0,
        Some(_) => MOST_REQUESTS - state.asked,
    }
}

/// RV-5. With a page under way, or with nothing, answers alone lead to
/// requests for older messages, and to no more than are left.
proof fn lemma_answers_to_a_page(was: PreviewModel, steps: Seq<Step>)
    requires
        was.under_way != Some(Request::Summary),
        was.under_way is Some ==> 1 <= was.asked <= MOST_REQUESTS,
        forall|i: int| 0 <= i < steps.len() ==> (#[trigger] steps[i]) is Answers,
    ensures
        spec_sent(was, steps).len() <= spec_left(was),
        forall|i: int|
            0 <= i < spec_sent(was, steps).len() ==> (#[trigger] spec_sent(was, steps)[i]) is Older,
    decreases steps.len(),
{
    if steps.len() > 0 {
        assert(steps[0] is Answers);
        lemma_answers_to_a_page(spec_step(was, steps[0]).0, steps.drop_first());
    }
}

/// RV-5. With the summary under way, answers alone lead to the newest
/// messages, once it says that anyone may read them, and then to older ones.
proof fn lemma_answers_to_the_summary(was: PreviewModel, steps: Seq<Step>)
    requires
        was.under_way == Some(Request::Summary),
        was.asked == 0,
        forall|i: int| 0 <= i < steps.len() ==> (#[trigger] steps[i]) is Answers,
    ensures
        ({
            let sent = spec_sent(was, steps);
            &&& sent.len() <= MOST_REQUESTS
            &&& forall|i: int|
                0 <= i < sent.len() ==> (#[trigger] sent[i]) == if i == 0 {
                    Request::Newest
                } else {
                    Request::Older
                }
            &&& sent.len() > 0 ==> exists|i: int|
                0 <= i < steps.len() && (#[trigger] steps[i])->answer == (Answer::Summary {
                    open: true,
                })
        }),
    decreases steps.len(),
{
    if steps.len() > 0 {
        assert(steps[0] is Answers);
        let after = spec_step(was, steps[0]).0;
        let rest = steps.drop_first();
        if after.under_way == Some(Request::Summary) {
            lemma_answers_to_the_summary(after, rest);
            if spec_sent(after, rest).len() > 0 {
                let i = choose|i: int|
                    0 <= i < rest.len() && (#[trigger] rest[i])->answer == (Answer::Summary {
                        open: true,
                    });
                assert(steps[i + 1] == rest[i]);
            }
        } else {
            lemma_answers_to_a_page(after, rest);
        }
    }
}

/// RV-5. What a preview sends in all, whatever the user does and the
/// homeserver answers, in any order: no more summaries than the user acted
/// times, and no more than five times as many requests for messages.
pub proof fn lemma_rv5_a_preview_sends_little(number: u64, steps: Seq<Step>)
    ensures
        ({
            let sent = spec_sent(spec_new(number), steps);
            &&& spec_summaries(sent) <= spec_acts(steps)
            &&& sent.len() - spec_summaries(sent) <= 5 * spec_acts(steps)
        }),
{
    lemma_a_run_sends_little(spec_new(number), steps);
}

/// RV-5. What a run sends from any state a preview can be in: what is left of
/// the last act's requests comes on top.
proof fn lemma_a_run_sends_little(was: PreviewModel, steps: Seq<Step>)
    requires
        spec_well_formed(was),
    ensures
        ({
            let sent = spec_sent(was, steps);
            &&& spec_summaries(sent) <= spec_acts(steps)
            &&& sent.len() - spec_summaries(sent) <= 5 * spec_acts(steps) + spec_left(was)
        }),
    decreases steps.len(),
{
    if steps.len() > 0 {
        let (after, sent) = spec_step(was, steps[0]);
        let rest = spec_sent(after, steps.drop_first());
        lemma_step_well_formed(was, steps[0]);
        lemma_a_run_sends_little(after, steps.drop_first());
        if let Some(model) = sent {
            assert((seq![model.request] + rest).drop_first() =~= rest);
        }
    }
}

/// RV-2, RV-5, RV-12. What is so of every preview stays so, whatever step
/// comes, and the preview keeps its number.
proof fn lemma_step_well_formed(was: PreviewModel, step: Step)
    requires
        spec_well_formed(was),
    ensures
        spec_well_formed(spec_step(was, step).0),
        spec_step(was, step).0.number == was.number,
{
}

/// RV-2, RV-5, RV-12. And so after any run of steps.
proof fn lemma_run_well_formed(was: PreviewModel, steps: Seq<Step>)
    requires
        spec_well_formed(was),
    ensures
        spec_well_formed(spec_run(was, steps)),
        spec_run(was, steps).number == was.number,
    decreases steps.len(),
{
    if steps.len() > 0 {
        lemma_step_well_formed(was, steps[0]);
        lemma_run_well_formed(spec_step(was, steps[0]).0, steps.drop_first());
    }
}

/// RV-5, RV-13, by example. An act while the account is not in the room.
pub open spec fn spec_example_act(act: Act) -> Step {
    Step::Acts { act, joined: false }
}

/// RV-5, RV-13, by example. An answer while the account is not in the room.
pub open spec fn spec_example_answer(answer: Answer) -> Step {
    Step::Answers { answer, joined: false }
}

/// RV-5, by example. A page with more behind it.
pub open spec fn spec_example_page(events: u64, rows: u64) -> Step {
    spec_example_answer(Answer::Page { events, rows, more: true })
}

/// RV-5, by example. The user opens a preview, and the summary says this.
pub open spec fn spec_example_opened(open: bool) -> Seq<Step> {
    seq![spec_example_act(Act::Open), spec_example_answer(Answer::Summary { open })]
}

/// RV-5, by example. An open room with nothing to draw is asked for its
/// summary and five pages, and then for nothing, however many pages come; one
/// whose second page brings the tenth message for those two; one that only
/// members may read for its summary alone; and nothing that comes twice, or
/// is pressed twice while a request is under way, asks for more.
pub proof fn lemma_rv5_one_act_in_values()
    ensures
        spec_sent(
            spec_new(7),
            spec_example_opened(true) + seq![
                spec_example_page(20, 0),
                spec_example_page(20, 0),
                spec_example_page(20, 0),
                spec_example_page(20, 0),
                spec_example_page(20, 0),
                spec_example_page(20, 0),
            ],
        ) == seq![
            Request::Summary,
            Request::Newest,
            Request::Older,
            Request::Older,
            Request::Older,
            Request::Older,
        ],
        spec_sent(
            spec_new(7),
            spec_example_opened(true) + seq![spec_example_page(20, 9), spec_example_page(20, 10)],
        ) == seq![Request::Summary, Request::Newest, Request::Older],
        spec_sent(spec_new(7), spec_example_opened(false)) == seq![Request::Summary],
        spec_sent(
            spec_new(7),
            seq![
                spec_example_act(Act::Open),
                spec_example_act(Act::Reload),
                spec_example_answer(Answer::Summary { open: true }),
                spec_example_answer(Answer::Summary { open: true }),
                spec_example_act(Act::Reload),
            ],
        ) == seq![Request::Summary, Request::Newest],
{
    assert(spec_sent(
        spec_new(7),
        spec_example_opened(true) + seq![
            spec_example_page(20, 0),
            spec_example_page(20, 0),
            spec_example_page(20, 0),
            spec_example_page(20, 0),
            spec_example_page(20, 0),
            spec_example_page(20, 0),
        ],
    ) == seq![
        Request::Summary,
        Request::Newest,
        Request::Older,
        Request::Older,
        Request::Older,
        Request::Older,
    ]) by (compute);
    assert(spec_sent(
        spec_new(7),
        spec_example_opened(true) + seq![spec_example_page(20, 9), spec_example_page(20, 10)],
    ) == seq![Request::Summary, Request::Newest, Request::Older]) by (compute);
    assert(spec_sent(spec_new(7), spec_example_opened(false)) == seq![Request::Summary])
        by (compute);
    assert(spec_sent(
        spec_new(7),
        seq![
            spec_example_act(Act::Open),
            spec_example_act(Act::Reload),
            spec_example_answer(Answer::Summary { open: true }),
            spec_example_answer(Answer::Summary { open: true }),
            spec_example_act(Act::Reload),
        ],
    ) == seq![Request::Summary, Request::Newest]) by (compute);
}

/// RV-6. Older messages are offered exactly where the user's asking for them
/// would send a request, once none is under way and as long as the account is
/// not in the room.
pub proof fn lemma_rv6_what_is_offered_is_what_is_asked_for(state: PreviewModel)
    ensures
        spec_older_left(state) <==> spec_act(
            PreviewModel { under_way: None, ..state },
            Act::Older,
            false,
        ).1 is Some,
{
}

/// RV-2, RV-5, RV-12. What is so of every preview, in literal terms, whatever
/// the user did, the homeserver answered and the shell counted: no more than
/// 2,000 events are held, no more than five requests for messages were sent
/// since the user's act, and one is under way only while the last summary
/// says that anyone may read the room.
pub proof fn lemma_rv12_whatever_comes(number: u64, steps: Seq<Step>)
    ensures
        ({
            let after = spec_run(spec_new(number), steps);
            &&& after.number == number
            &&& after.asked <= 5
            &&& after.messages matches MessagesNow::Held { events, .. } ==> events <= 2_000
            &&& after.under_way == Some(Request::Newest) || after.under_way == Some(Request::Older)
                ==> after.summary is Open
        }),
{
    lemma_run_well_formed(spec_new(number), steps);
}

/// RV-10, RV-13, by example. What the panel says after these steps, and
/// whether it offers older messages.
pub open spec fn spec_example_seen(steps: Seq<Step>) -> (Says, bool) {
    let after = spec_run(spec_new(7), steps);
    (spec_says(after, false), spec_older_left(after))
}

/// RV-10, RV-13, by example. What the panel says after each way a preview can
/// go: the first load, and one more once twelve messages are on screen. These
/// stay there while they are loaded again, and when that fails; older ones
/// are offered then only where a new summary stands.
pub proof fn lemma_rv13_what_stays_in_values()
    ensures
        ({
            let asked = seq![spec_example_act(Act::Open)];
            let opened = spec_example_opened(true);
            let shown = opened.push(spec_example_page(20, 12));
            let again = shown.push(spec_example_act(Act::Reload));
            let refused = spec_example_answer(Answer::Refused);
            let failed = spec_example_answer(Answer::Failed);
            let open = spec_example_answer(Answer::Summary { open: true });
            let closed = spec_example_answer(Answer::Summary { open: false });
            let last = |events: u64|
                spec_example_answer(Answer::Page { events, rows: 0, more: false });
            &&& spec_example_seen(asked) == (Says::Loading, false)
            &&& spec_example_seen(asked.push(refused)) == (Says::NoSuchRoom, false)
            &&& spec_example_seen(asked.push(failed)) == (Says::SummaryFailed, false)
            &&& spec_example_seen(asked.push(closed)) == (Says::MembersOnly, false)
            &&& spec_example_seen(opened) == (Says::Loading, false)
            &&& spec_example_seen(opened.push(refused)) == (Says::NotGiven, false)
            &&& spec_example_seen(opened.push(failed)) == (Says::MessagesFailed, false)
            &&& spec_example_seen(opened.push(last(0))) == (Says::NotGiven, false)
            &&& spec_example_seen(opened.push(last(1))) == (Says::Empty, false)
            &&& spec_example_seen(opened.push(spec_example_page(0, 0))) == (Says::NoneYet, true)
            &&& spec_example_seen(shown) == (Says::Shown, true)
            &&& spec_example_seen(again) == (Says::Shown, false)
            &&& spec_example_seen(again.push(refused)) == (Says::Shown, false)
            &&& spec_example_seen(again.push(failed)) == (Says::Shown, false)
            &&& spec_example_seen(again.push(closed)) == (Says::MembersOnly, false)
            &&& spec_example_seen(again.push(open)) == (Says::Shown, true)
            &&& spec_example_seen(again.push(open).push(failed)) == (Says::Shown, true)
            &&& spec_example_seen(again.push(open).push(refused)) == (Says::NotGiven, false)
        }),
{
    assert({
        let asked = seq![spec_example_act(Act::Open)];
        let opened = spec_example_opened(true);
        let shown = opened.push(spec_example_page(20, 12));
        let again = shown.push(spec_example_act(Act::Reload));
        let refused = spec_example_answer(Answer::Refused);
        let failed = spec_example_answer(Answer::Failed);
        let open = spec_example_answer(Answer::Summary { open: true });
        let closed = spec_example_answer(Answer::Summary { open: false });
        let last = |events: u64| spec_example_answer(Answer::Page { events, rows: 0, more: false });
        &&& spec_example_seen(asked) == (Says::Loading, false)
        &&& spec_example_seen(asked.push(refused)) == (Says::NoSuchRoom, false)
        &&& spec_example_seen(asked.push(failed)) == (Says::SummaryFailed, false)
        &&& spec_example_seen(asked.push(closed)) == (Says::MembersOnly, false)
        &&& spec_example_seen(opened) == (Says::Loading, false)
        &&& spec_example_seen(opened.push(refused)) == (Says::NotGiven, false)
        &&& spec_example_seen(opened.push(failed)) == (Says::MessagesFailed, false)
        &&& spec_example_seen(opened.push(last(0))) == (Says::NotGiven, false)
        &&& spec_example_seen(opened.push(last(1))) == (Says::Empty, false)
        &&& spec_example_seen(opened.push(spec_example_page(0, 0))) == (Says::NoneYet, true)
        &&& spec_example_seen(shown) == (Says::Shown, true)
        &&& spec_example_seen(again) == (Says::Shown, false)
        &&& spec_example_seen(again.push(refused)) == (Says::Shown, false)
        &&& spec_example_seen(again.push(failed)) == (Says::Shown, false)
        &&& spec_example_seen(again.push(closed)) == (Says::MembersOnly, false)
        &&& spec_example_seen(again.push(open)) == (Says::Shown, true)
        &&& spec_example_seen(again.push(open).push(failed)) == (Says::Shown, true)
        &&& spec_example_seen(again.push(open).push(refused)) == (Says::NotGiven, false)
    }) by (compute);
}

/// RV-7 to RV-9, by example. An event of a person whom the account does not
/// ignore.
pub open spec fn spec_example_event(id: u64, sender: u64, kind: Kind) -> Seen {
    Seen { id, sender, kind, ignored: false }
}

/// RV-7 to RV-9, by example. A text.
pub open spec fn spec_example_text() -> Kind {
    Kind::Message { class: Class::Text }
}

/// RV-7 to RV-9, by example. A text that edits this event.
pub open spec fn spec_example_edit(of: u64) -> Kind {
    Kind::Edit { of, class: Class::Text }
}

/// RV-7 to RV-9, by example. The newest first: 1 edited their message 10
/// twice, and 2 tried to in between; 3 is ignored; 2 wrote 14 and deleted 13;
/// a second page repeats 14.
pub open spec fn spec_example_events() -> Seq<Seen> {
    seq![
        spec_example_event(18, 1, spec_example_edit(10)),
        spec_example_event(17, 2, spec_example_edit(10)),
        Seen { id: 16, sender: 3, kind: spec_example_text(), ignored: true },
        spec_example_event(15, 1, spec_example_edit(10)),
        spec_example_event(14, 2, spec_example_text()),
        spec_example_event(13, 2, Kind::Deleted),
        spec_example_event(12, 1, Kind::Other),
        spec_example_event(14, 2, spec_example_text()),
        spec_example_event(10, 1, spec_example_text()),
    ]
}

/// RV-7 to RV-9, by example. 1 edited their message 10 twice, and a later
/// page has the newer edit as deleted, and so message 20 too.
pub open spec fn spec_example_deleted_since() -> Seq<Seen> {
    seq![
        spec_example_event(20, 1, spec_example_text()),
        spec_example_event(18, 1, spec_example_edit(10)),
        spec_example_event(15, 1, spec_example_edit(10)),
        spec_example_event(20, 1, Kind::Deleted),
        spec_example_event(18, 1, Kind::Deleted),
        spec_example_event(10, 1, spec_example_text()),
    ]
}

/// RV-9, by example. What 1 sent, the newest first: an encrypted edit and
/// then one that is a poll, both of the text 10, and an encrypted edit of the
/// encrypted message 5.
pub open spec fn spec_example_other_classes() -> Seq<Seen> {
    seq![
        spec_example_event(13, 1, Kind::Edit { of: 10, class: Class::Encrypted }),
        spec_example_event(12, 1, Kind::Edit { of: 10, class: Class::Poll }),
        spec_example_event(11, 1, Kind::Edit { of: 5, class: Class::Encrypted }),
        spec_example_event(10, 1, spec_example_text()),
        spec_example_event(5, 1, Kind::Message { class: Class::Encrypted }),
    ]
}

/// RV-7 to RV-9, by example. Of the first events, the message 10 is drawn
/// with its newest edit and then 14 once, at its first place; of the second,
/// 10 alone, with the edit that is left; an edit that stands behind its
/// message applies all the same; an edit of an edit changes nothing; and one
/// of another class than its message changes nothing either.
pub proof fn lemma_rv7_to_rv9_by_example()
    ensures
        spec_rows(spec_example_events(), 0) == seq![
            RowModel { event: 8, text: 0 },
            RowModel { event: 4, text: 4 },
        ],
        spec_rows(spec_example_deleted_since(), 0) == seq![RowModel { event: 5, text: 2 }],
        spec_rows(
            seq![
                spec_example_event(10, 1, spec_example_text()),
                spec_example_event(18, 1, spec_example_edit(10)),
            ],
            0,
        ) == seq![RowModel { event: 0, text: 1 }],
        spec_rows(
            seq![
                spec_example_event(19, 1, spec_example_edit(18)),
                spec_example_event(18, 1, spec_example_edit(10)),
                spec_example_event(10, 1, spec_example_text()),
            ],
            0,
        ) == seq![RowModel { event: 2, text: 1 }],
        spec_rows(spec_example_other_classes(), 0) == seq![
            RowModel { event: 4, text: 2 },
            RowModel { event: 3, text: 3 },
        ],
{
    assert(spec_rows(spec_example_events(), 0) == seq![
        RowModel { event: 8, text: 0 },
        RowModel { event: 4, text: 4 },
    ]) by (compute);
    assert(spec_rows(spec_example_deleted_since(), 0) == seq![RowModel { event: 5, text: 2 }])
        by (compute);
    assert(spec_rows(
        seq![
            spec_example_event(10, 1, spec_example_text()),
            spec_example_event(18, 1, spec_example_edit(10)),
        ],
        0,
    ) == seq![RowModel { event: 0, text: 1 }]) by (compute);
    assert(spec_rows(
        seq![
            spec_example_event(19, 1, spec_example_edit(18)),
            spec_example_event(18, 1, spec_example_edit(10)),
            spec_example_event(10, 1, spec_example_text()),
        ],
        0,
    ) == seq![RowModel { event: 2, text: 1 }]) by (compute);
    assert(spec_rows(spec_example_other_classes(), 0) == seq![
        RowModel { event: 4, text: 2 },
        RowModel { event: 3, text: 3 },
    ]) by (compute);
}

} // verus!
