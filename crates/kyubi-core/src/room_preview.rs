// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The preview of a room the account has not joined: which request may go
//! out, which of the events that came are drawn and with which text, and what
//! the panel says (D730, D731).
//!
//! Component 143 of [verification.md](../../../docs/verification.md),
//! "Previews of rooms not joined", properties RV-1 to RV-11.
//!
//! - [`next_request`] says which request may go out now, if any. The answer
//!   is a [`PreviewPermit`], which the one function that sends takes by
//!   value, and which says how many events to ask for. Messages are asked for
//!   only once the room's summary said that anyone may read them;
//! - [`older_left`] says whether older messages could be asked for, so that
//!   the panel offers them exactly then;
//! - [`drawn`] picks the messages to draw out of the events that came, with
//!   the place of the text of each;
//! - [`preview_says`] picks the words of the panel.
//!
//! Events, people and their identifiers are the shell's interned numbers,
//! never Matrix identifiers.
use vstd::prelude::*;

verus! {

/// RV-3, RV-4. The events a preview holds at most (D731).
pub const MOST_EVENTS: u64 = 2_000;

/// RV-4. The events one request asks for at most (D731).
pub const PAGE_EVENTS: u32 = 20;

/// RV-3. With this many messages found since the user's act, no further
/// request follows by itself: half of what one page holds.
pub const ENOUGH_FOUND: u64 = 10;

/// RV-3, RV-5. The requests for messages one act of the user's leads to at
/// most (D731).
pub const MOST_REQUESTS: u8 = 5;

/// RV-3, RV-6. Whether older messages could be asked for: the summary said
/// that anyone may read the room, a page came and named more, and the preview
/// is not full.
pub closed spec fn spec_older_left(held: Held) -> bool {
    held.readable == Some(true) && held.more == Some(true) && held.events < MOST_EVENTS
}

/// RV-4. How many older events are asked for: a page, or what is left up to
/// the most a preview holds.
pub closed spec fn spec_older_limit(events: u64) -> int {
    if MOST_EVENTS - events < PAGE_EVENTS {
        MOST_EVENTS - events
    } else {
        PAGE_EVENTS as int
    }
}

/// RV-1 to RV-4. Which request may go out, and for how many events.
pub closed spec fn spec_next_request(ask: Ask, held: Held) -> Option<RequestModel> {
    let summary = RequestModel { request: Request::Summary, limit: 0 };
    let newest = RequestModel { request: Request::Newest, limit: PAGE_EVENTS as int };
    let older = RequestModel { request: Request::Older, limit: spec_older_limit(held.events) };
    if held.busy || held.joined {
        None
    } else {
        match ask {
            Ask::Opened => if held.readable is None {
                Some(summary)
            } else {
                None
            },
            Ask::Refreshed => Some(summary),
            Ask::SummaryCame => if held.readable == Some(true) {
                Some(newest)
            } else {
                None
            },
            Ask::OlderWanted => if spec_older_left(held) {
                Some(older)
            } else {
                None
            },
            Ask::PageCame => if spec_older_left(held) && held.found < ENOUGH_FOUND && held.asked
                < MOST_REQUESTS {
                Some(older)
            } else {
                None
            },
        }
    }
}

/// RV-5. What the panel asks next and with what, once the answer to a request
/// came. A summary's answer says whether the room is readable, and a page's
/// never does. A page counts as one more request for messages and brings what
/// it brings, which the model leaves open.
pub closed spec fn spec_answered(request: Request, held: Held, answer: Answer) -> RequestFacts {
    match request {
        Request::Summary => RequestFacts {
            ask: Ask::SummaryCame,
            held: Held { joined: answer.joined, busy: false, readable: answer.readable, ..held },
        },
        Request::Newest | Request::Older => RequestFacts {
            ask: Ask::PageCame,
            held: Held {
                joined: answer.joined,
                busy: false,
                readable: held.readable,
                events: answer.events,
                more: answer.more,
                found: answer.found,
                asked: (held.asked + 1) as u8,
            },
        },
    }
}

/// RV-5. The requests that go out for an ask, when the homeserver gives these
/// answers one after the other. After the last of them nothing comes, as when
/// a request fails.
pub closed spec fn spec_sent(facts: RequestFacts, answers: Seq<Answer>) -> Seq<Request>
    decreases answers.len(),
{
    match spec_next_request(facts.ask, facts.held) {
        None => seq![],
        Some(next) => if answers.len() == 0 {
            seq![next.request]
        } else {
            seq![next.request] + spec_sent(
                spec_answered(next.request, facts.held, answers[0]),
                answers.drop_first(),
            )
        },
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
/// its sender is the message's, and it counts.
pub closed spec fn spec_edits(seen: Seq<Seen>, edit: int, at: int) -> bool {
    seen[edit].kind == (Kind::Edit { of: seen[at].id }) && seen[edit].sender == seen[at].sender
        && spec_counts(seen, edit)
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

/// RV-10. What the panel says: that the account is in the room, else what
/// became of the summary, else what became of the messages.
pub closed spec fn spec_preview_says(
    joined: bool,
    summary: SummaryNow,
    messages: MessagesNow,
) -> Says {
    if joined {
        Says::Joined
    } else {
        match summary {
            SummaryNow::Waiting => Says::Loading,
            SummaryNow::Failed => Says::SummaryFailed,
            SummaryNow::Closed => Says::MembersOnly,
            SummaryNow::Open => match messages {
                MessagesNow::Waiting => Says::Loading,
                MessagesNow::Refused => Says::NotGiven,
                MessagesNow::Failed => Says::MessagesFailed,
                MessagesNow::Loaded { drawn, more } => if drawn > 0 {
                    Says::Shown
                } else if more {
                    Says::NoneYet
                } else {
                    Says::Empty
                },
            },
        }
    }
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

/// Why the panel may ask the homeserver something. The first, the second and
/// the fourth are the user's own acts, and each of the others follows from
/// the answer to a request that one of them led to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// The user opened the preview.
    Opened,
    /// The user asked for it to be loaded again.
    Refreshed,
    /// The summary that was asked for came.
    SummaryCame,
    /// The user asked for older messages.
    OlderWanted,
    /// The page of messages that was asked for came.
    PageCame,
}

/// What the preview holds when it may ask, the answer that just came
/// included.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Held {
    /// The account's client has the room as joined now.
    pub joined: bool,
    /// A request of this preview is under way.
    pub busy: bool,
    /// Whether the last summary that came said that anyone may read the
    /// room's history. `None` before one came.
    pub readable: Option<bool>,
    /// How many events are held, whatever is drawn of them.
    pub events: u64,
    /// Whether the last page that came named a token to go on from. `None`
    /// before a page came.
    pub more: Option<bool>,
    /// How many messages that are drawn came since the user's act.
    pub found: u64,
    /// How many requests for messages were sent since the user's act.
    pub asked: u8,
}

/// What a [`PreviewPermit`] names.
pub ghost struct RequestModel {
    /// The request that may go out.
    pub request: Request,
    /// The most events it asks for: none for a summary.
    pub limit: int,
}

/// What [`next_request`] was asked, and with what, when it issued a
/// [`PreviewPermit`].
pub ghost struct RequestFacts {
    /// Why the panel asked.
    pub ask: Ask,
    /// What the preview held.
    pub held: Held,
}

/// RV-5. What is so once an answer came. The model reads `readable` of a
/// summary's answer alone, and `events`, `more` and `found` of a page's.
pub ghost struct Answer {
    /// The account is in the room by now.
    pub joined: bool,
    /// What the summary says of the room's history.
    pub readable: Option<bool>,
    /// The events held with this page.
    pub events: u64,
    /// Whether the page names a token to go on from.
    pub more: Option<bool>,
    /// The messages found since the user's act, with this page's.
    pub found: u64,
}

/// The permission to send one request of a preview. Its fields are private
/// and it cannot be copied: the only way to one is [`next_request`], and the
/// function that sends takes it by value, so one answer sends one request.
pub struct PreviewPermit {
    /// The request that may go out.
    request: Request,
    /// The most events it asks for.
    limit: u32,
    /// The facts the permit was issued under. It is ghost state, erased from
    /// the built code; the underscore tells rustc the field is unread there
    /// on purpose.
    _issued: Ghost<RequestFacts>,
}

impl View for PreviewPermit {
    type V = RequestModel;

    closed spec fn view(&self) -> RequestModel {
        RequestModel { request: self.request, limit: self.limit as int }
    }
}

impl PreviewPermit {
    /// The facts this permit was issued under.
    pub closed spec fn issued_under(self) -> RequestFacts {
        self._issued@
    }

    /// RV-1 to RV-4. The facts the permit was issued under lead to the
    /// request it names, for the events it names.
    #[verifier::type_invariant]
    spec fn issued_for_this_request(self) -> bool {
        spec_next_request(self._issued@.ask, self._issued@.held) == Some(self@)
    }

    /// The request that may go out.
    ///
    /// RV-1 to RV-4: the permit satisfies its invariant.
    pub fn request(&self) -> (request: Request)
        ensures
            request == self@.request,
            spec_next_request(self.issued_under().ask, self.issued_under().held) == Some(self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.request
    }

    /// The most events to ask for: the request's `limit`. It is 0 for a
    /// summary, which has none.
    ///
    /// RV-1 to RV-4: the permit satisfies its invariant.
    pub fn limit(&self) -> (limit: u32)
        ensures
            limit == self@.limit,
            spec_next_request(self.issued_under().ask, self.issued_under().held) == Some(self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.limit
    }
}

/// What an event is to a preview.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// What a timeline draws as a message: a text, a sticker, a poll, an
    /// encrypted event.
    Message,
    /// An event whose content was deleted, whatever it was.
    Deleted,
    /// An edit of another event.
    Edit {
        /// The event it edits.
        of: u64,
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

/// What became of the room's summary.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SummaryNow {
    /// It has not come yet.
    Waiting,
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
    /// The homeserver refused the first page: `M_FORBIDDEN`.
    Refused,
    /// The request for the first page failed in another way.
    Failed,
    /// At least one page came.
    Loaded {
        /// How many messages are drawn.
        drawn: u64,
        /// The last page named a token to go on from.
        more: bool,
    },
}

/// What the panel says or shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Says {
    /// The account is in the room: the preview gives way to its timeline.
    Joined,
    /// The preview is being loaded.
    Loading,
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

/// Decides which request a preview may send now, if any.
///
/// - RV-1: nothing goes out while another request is under way, nor once the
///   account is in the room. The summary is asked for exactly when the user
///   opened the preview and none came yet, or asked for it to be loaded
///   again.
/// - RV-2: the newest messages are asked for exactly when the summary came
///   and says that anyone may read them.
/// - RV-3: older ones are asked for exactly where that is so, the last page
///   named more and fewer than 2,000 events are held; and then when the user
///   asked, or when a page came, fewer than 10 messages were found since the
///   user's act and fewer than 5 requests for messages were sent since.
/// - RV-4: a request for messages asks for 20 events, or for as many as are
///   left up to 2,000.
/// - RV-11: the function has no precondition and never panics.
pub fn next_request(ask: Ask, held: Held) -> (permit: Option<PreviewPermit>)
    ensures
        permit is Some <==> spec_next_request(ask, held) is Some,
        permit matches Some(issued) ==> spec_next_request(ask, held) == Some(issued@)
            && issued.issued_under() == (RequestFacts { ask, held }),
        // RV-1.
        held.busy || held.joined ==> permit is None,
        (permit matches Some(issued) && issued@.request is Summary) <==> !held.busy && !held.joined
            && (ask is Refreshed || ask is Opened && held.readable is None),
        // RV-2.
        (permit matches Some(issued) && issued@.request is Newest) <==> !held.busy && !held.joined
            && ask is SummaryCame && held.readable == Some(true),
        // RV-3.
        (permit matches Some(issued) && issued@.request is Older) <==> {
            &&& !held.busy
            &&& !held.joined
            &&& held.readable == Some(true)
            &&& held.more == Some(true)
            &&& held.events < 2_000
            &&& ask is OlderWanted || ask is PageCame && held.found < 10 && held.asked < 5
        },
        // RV-4.
        permit matches Some(issued) ==> issued@.request is Summary ==> issued@.limit == 0,
        permit matches Some(issued) ==> issued@.request is Newest ==> issued@.limit == 20,
        permit matches Some(issued) ==> issued@.request is Older ==> {
            &&& 1 <= issued@.limit <= 20
            &&& held.events + issued@.limit <= 2_000
            &&& issued@.limit < 20 ==> held.events + issued@.limit == 2_000
        },
{
    let _ = (ask, held);
    None
}

/// Decides whether older messages could be asked for, from what the preview
/// holds: whether the panel offers them. It reads neither whether a request
/// is under way nor whether the account is in the room, so that the offer
/// does not come and go with each request.
///
/// RV-6: exactly when the summary says that anyone may read the room, the
/// last page named more and fewer than 2,000 events are held. RV-11: the
/// function has no precondition and never panics.
pub fn older_left(held: Held) -> (left: bool)
    ensures
        left == spec_older_left(held),
        left <==> held.readable == Some(true) && held.more == Some(true) && held.events < 2_000,
{
    let _ = held;
    false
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
///   sender that is not deleted, and the message's own without one.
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
                &&& rows@[k].text == rows@[k].event || (seen@[rows@[k].text as int].kind == (
                Kind::Edit { of: seen@[rows@[k].event as int].id })
                    && seen@[rows@[k].text as int].sender == seen@[rows@[k].event as int].sender)
            },
        // RV-9. That edit is deleted nowhere, and it is the first with its ID.
        forall|k: int, j: int|
            0 <= k < rows@.len() && 0 <= j < seen@.len() && ((#[trigger] seen@[j]).kind is Deleted
                || j < rows@[k].text) ==> seen@[(#[trigger] rows@[k]).text as int].id
                != seen@[j].id,
        // RV-9. An edit by the sender that is newer than the text drawn, or
        // any where the message's own text is, is a deleted or a repeated one.
        forall|k: int, j: int|
            0 <= k < rows@.len() && 0 <= j < seen@.len() && (#[trigger] seen@[j]).kind == (
            Kind::Edit { of: seen@[(#[trigger] rows@[k]).event as int].id }) && seen@[j].sender
                == seen@[rows@[k].event as int].sender && (j < rows@[k].text || rows@[k].text
                == rows@[k].event) ==> exists|h: int|
                0 <= h < seen@.len() && h != j && (#[trigger] seen@[h]).id == seen@[j].id && (h < j
                    || seen@[h].kind is Deleted),
{
    let _ = seen;
    Vec::new()
}

/// Decides what the panel says, or that it shows the messages.
///
/// RV-10: first that the account is in the room; then what became of the
/// summary, unless it says that anyone may read the room; and only then what
/// became of the messages. RV-11: the function has no precondition and never
/// panics.
pub fn preview_says(joined: bool, summary: SummaryNow, messages: MessagesNow) -> (says: Says)
    ensures
        says == spec_preview_says(joined, summary, messages),
        says is Joined <==> joined,
        says is Loading <==> !joined && (summary is Waiting || summary is Open
            && messages is Waiting),
        says is SummaryFailed <==> !joined && summary is Failed,
        says is MembersOnly <==> !joined && summary is Closed,
        says is NotGiven <==> !joined && summary is Open && messages is Refused,
        says is MessagesFailed <==> !joined && summary is Open && messages is Failed,
        says is Empty <==> !joined && summary is Open && messages == (MessagesNow::Loaded {
            drawn: 0,
            more: false,
        }),
        says is NoneYet <==> !joined && summary is Open && messages == (MessagesNow::Loaded {
            drawn: 0,
            more: true,
        }),
        says is Shown <==> !joined && summary is Open && (messages matches MessagesNow::Loaded {
            drawn,
            ..
        } && drawn >= 1),
{
    let _ = (joined, summary, messages);
    Says::Loading
}

/// RV-1 to RV-4. What a permit stands for, in literal terms: a request while
/// no other is under way and the account is not in the room, and for
/// messages only once the summary said that anyone may read them.
pub proof fn lemma_rv1_what_a_permit_stands_for(facts: RequestFacts, model: RequestModel)
    ensures
        spec_next_request(facts.ask, facts.held) == Some(model) ==> {
            &&& !facts.held.busy
            &&& !facts.held.joined
            &&& !(model.request is Summary) ==> facts.held.readable == Some(true)
            &&& model.request is Summary ==> facts.ask is Opened || facts.ask is Refreshed
            &&& 0 <= model.limit <= 20
        },
{
}

/// RV-3, RV-4. The bounds by example, for a room that anyone may read and
/// whose last page named more: the tenth message found and the fifth request
/// end what goes on by itself, and neither holds back the user; the last
/// request before 2,000 events asks for what is left; and at 2,000 even the
/// user gets no more.
pub proof fn lemma_rv3_the_bounds_in_values()
    ensures
        ({
            let held = |events: u64, found: u64, asked: u8|
                Held {
                    joined: false,
                    busy: false,
                    readable: Some(true),
                    events,
                    more: Some(true),
                    found,
                    asked,
                };
            let older = |limit: int| Some(RequestModel { request: Request::Older, limit });
            &&& spec_next_request(Ask::PageCame, held(20, 9, 4)) == older(20)
            &&& spec_next_request(Ask::PageCame, held(20, 10, 1)) is None
            &&& spec_next_request(Ask::PageCame, held(100, 0, 5)) is None
            &&& spec_next_request(Ask::OlderWanted, held(100, 10, 5)) == older(20)
            &&& spec_next_request(Ask::OlderWanted, held(1_980, 0, 0)) == older(20)
            &&& spec_next_request(Ask::OlderWanted, held(1_981, 0, 0)) == older(19)
            &&& spec_next_request(Ask::OlderWanted, held(1_999, 0, 0)) == older(1)
            &&& spec_next_request(Ask::OlderWanted, held(2_000, 0, 0)) is None
            &&& spec_next_request(Ask::PageCame, held(2_000, 0, 1)) is None
        }),
{
}

/// RV-5. What one act of the user's sends, whatever the homeserver answers:
/// one summary at most, and first; at most five requests for messages, the
/// newest first and only after a summary, the older ones after it; and none
/// for messages unless the summary that came last said that anyone may read
/// them.
pub proof fn lemma_rv5_one_act_sends_little(facts: RequestFacts, answers: Seq<Answer>)
    requires
        facts.ask is Opened || facts.ask is Refreshed || facts.ask is OlderWanted,
        facts.held.asked == 0,
    ensures
        ({
            let sent = spec_sent(facts, answers);
            &&& facts.ask is OlderWanted ==> sent.len() <= 5 && forall|i: int|
                0 <= i < sent.len() ==> (#[trigger] sent[i]) is Older
            &&& !(facts.ask is OlderWanted) ==> sent.len() <= 6 && forall|i: int|
                0 <= i < sent.len() ==> (#[trigger] sent[i]) == if i == 0 {
                    Request::Summary
                } else if i == 1 {
                    Request::Newest
                } else {
                    Request::Older
                }
            &&& facts.ask is OlderWanted && sent.len() > 0 ==> facts.held.readable == Some(true)
            &&& !(facts.ask is OlderWanted) && sent.len() > 1 ==> answers.len() > 0
                && answers[0].readable == Some(true)
        }),
{
}

/// RV-5, by example. A summary's answer that says this of the room's history.
pub open spec fn spec_example_summary(readable: bool) -> Answer {
    Answer { joined: false, readable: Some(readable), events: 0, more: None, found: 0 }
}

/// RV-5, by example. A page's answer: the events held with it, the messages
/// found by then, and more to ask for.
pub open spec fn spec_example_page(events: u64, found: u64) -> Answer {
    Answer { joined: false, readable: None, events, more: Some(true), found }
}

/// RV-5, by example. A preview the user just opened.
pub open spec fn spec_example_opened() -> RequestFacts {
    RequestFacts {
        ask: Ask::Opened,
        held: Held {
            joined: false,
            busy: false,
            readable: None,
            events: 0,
            more: None,
            found: 0,
            asked: 0,
        },
    }
}

/// RV-5, by example. An open room with nothing to draw is asked for its
/// summary and five pages, and then for nothing; one whose second page brings
/// the tenth message for those two; and one that only members may read for
/// its summary alone.
pub proof fn lemma_rv5_one_act_in_values()
    ensures
        spec_sent(
            spec_example_opened(),
            seq![
                spec_example_summary(true),
                spec_example_page(20, 0),
                spec_example_page(40, 0),
                spec_example_page(60, 0),
                spec_example_page(80, 0),
                spec_example_page(100, 0),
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
            spec_example_opened(),
            seq![spec_example_summary(true), spec_example_page(20, 9), spec_example_page(40, 10)],
        ) == seq![Request::Summary, Request::Newest, Request::Older],
        spec_sent(spec_example_opened(), seq![spec_example_summary(false)]) == seq![
            Request::Summary,
        ],
{
    assert(spec_sent(
        spec_example_opened(),
        seq![
            spec_example_summary(true),
            spec_example_page(20, 0),
            spec_example_page(40, 0),
            spec_example_page(60, 0),
            spec_example_page(80, 0),
            spec_example_page(100, 0),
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
        spec_example_opened(),
        seq![spec_example_summary(true), spec_example_page(20, 9), spec_example_page(40, 10)],
    ) == seq![Request::Summary, Request::Newest, Request::Older]) by (compute);
    assert(spec_sent(spec_example_opened(), seq![spec_example_summary(false)]) == seq![
        Request::Summary,
    ]) by (compute);
}

/// RV-6. Older messages are offered exactly where the user's asking for them
/// would send a request, once none is under way and as long as the account is
/// not in the room.
pub proof fn lemma_rv6_what_is_offered_is_what_is_asked_for(held: Held)
    ensures
        spec_older_left(held) <==> spec_next_request(
            Ask::OlderWanted,
            Held { busy: false, joined: false, ..held },
        ) is Some,
{
}

/// RV-7 to RV-9, by example. An event of a person whom the account does not
/// ignore.
pub open spec fn spec_example_event(id: u64, sender: u64, kind: Kind) -> Seen {
    Seen { id, sender, kind, ignored: false }
}

/// RV-7 to RV-9, by example. The newest first: 1 edited their message 10
/// twice, and 2 tried to in between; 3 is ignored; 2 wrote 14 and deleted 13;
/// a second page repeats 14.
pub open spec fn spec_example_events() -> Seq<Seen> {
    seq![
        spec_example_event(18, 1, Kind::Edit { of: 10 }),
        spec_example_event(17, 2, Kind::Edit { of: 10 }),
        Seen { id: 16, sender: 3, kind: Kind::Message, ignored: true },
        spec_example_event(15, 1, Kind::Edit { of: 10 }),
        spec_example_event(14, 2, Kind::Message),
        spec_example_event(13, 2, Kind::Deleted),
        spec_example_event(12, 1, Kind::Other),
        spec_example_event(14, 2, Kind::Message),
        spec_example_event(10, 1, Kind::Message),
    ]
}

/// RV-7 to RV-9, by example. 1 edited their message 10 twice, and a later
/// page has the newer edit as deleted, and so message 20 too.
pub open spec fn spec_example_deleted_since() -> Seq<Seen> {
    seq![
        spec_example_event(20, 1, Kind::Message),
        spec_example_event(18, 1, Kind::Edit { of: 10 }),
        spec_example_event(15, 1, Kind::Edit { of: 10 }),
        spec_example_event(20, 1, Kind::Deleted),
        spec_example_event(18, 1, Kind::Deleted),
        spec_example_event(10, 1, Kind::Message),
    ]
}

/// RV-7 to RV-9, by example. Of the first events, the message 10 is drawn
/// with its newest edit and then 14 once, at its first place; of the second,
/// 10 alone, with the edit that is left; an edit that stands behind its
/// message applies all the same; and an edit of an edit changes nothing.
pub proof fn lemma_rv7_to_rv9_by_example()
    ensures
        spec_rows(spec_example_events(), 0) == seq![
            RowModel { event: 8, text: 0 },
            RowModel { event: 4, text: 4 },
        ],
        spec_rows(spec_example_deleted_since(), 0) == seq![RowModel { event: 5, text: 2 }],
        spec_rows(
            seq![
                spec_example_event(10, 1, Kind::Message),
                spec_example_event(18, 1, Kind::Edit { of: 10 }),
            ],
            0,
        ) == seq![RowModel { event: 0, text: 1 }],
        spec_rows(
            seq![
                spec_example_event(19, 1, Kind::Edit { of: 18 }),
                spec_example_event(18, 1, Kind::Edit { of: 10 }),
                spec_example_event(10, 1, Kind::Message),
            ],
            0,
        ) == seq![RowModel { event: 2, text: 1 }],
{
    assert(spec_rows(spec_example_events(), 0) == seq![
        RowModel { event: 8, text: 0 },
        RowModel { event: 4, text: 4 },
    ]) by (compute);
    assert(spec_rows(spec_example_deleted_since(), 0) == seq![RowModel { event: 5, text: 2 }])
        by (compute);
    assert(spec_rows(
        seq![
            spec_example_event(10, 1, Kind::Message),
            spec_example_event(18, 1, Kind::Edit { of: 10 }),
        ],
        0,
    ) == seq![RowModel { event: 0, text: 1 }]) by (compute);
    assert(spec_rows(
        seq![
            spec_example_event(19, 1, Kind::Edit { of: 18 }),
            spec_example_event(18, 1, Kind::Edit { of: 10 }),
            spec_example_event(10, 1, Kind::Message),
        ],
        0,
    ) == seq![RowModel { event: 2, text: 1 }]) by (compute);
}

} // verus!
