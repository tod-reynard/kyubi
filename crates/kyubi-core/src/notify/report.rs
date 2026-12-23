// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What the notification path decides around the notification decision:
//! which flagged events are reported at all, what a room's encryption
//! state, the settings as they were read and the threads module's activity
//! count as, and the text that is posted.
//!
//! Component 10 of [verification.md](../../../../docs/verification.md),
//! properties NT-10 to NT-16, NT-20 and NT-23 to NT-29. The account's actor
//! and the window's notifier pass what they read, as it is, and the core
//! picks what an
//! unknown, unread or missing fact counts as (D15):
//!
//! - [`NotifySession::step`] hears, in the order they arrive, each event the
//!   push rules flag and each state of the account's room list. An event is
//!   reported only after a state that follows a completed sync, only when
//!   it is a timeline event (an invite's stripped state is not), and only
//!   when it is not more than five minutes older than the session's start
//!   (D65, D69).
//! - [`NotifySession::asks_for_missed`] says whether a room whose part of a
//!   sync answer was cut short is asked for what was missed (NT-27), and
//!   [`NotifySession::asks_again`] whether to ask once more after an answer
//!   (NT-29). [`missed_events`] says which of the events that the requests
//!   for one gap brought were missed (NT-28, D432).
//! - [`counts_as_encrypted`] reads a room whose encryption state is not
//!   known as encrypted.
//! - [`settings_as_read`] gives the settings of an event's (account, room)
//!   from what reading each gave: nothing when one could not be read, and
//!   the registered default for one that is absent. [`muted_as_read`] does
//!   the same for the account's mute, `notifications.muted` (D66), and
//!   [`muted_for_badge`] says what a mute as read is for the badge total,
//!   where a mute that could not be read hides nothing.
//! - [`thread_rules_apply`] says whether a reply in a thread is put to the
//!   thread rules: where the threads module is active for the room, and
//!   where the room's own answer is not known, for the account.
//! - [`posted_text`] puts a notification's title and body together, and
//!   picks which of an account's two names the title takes (NT-25); the
//!   title holds the room's name where the notification names its room
//!   (NT-24).
//! - [`body_as_markup`] writes a finished body so that a desktop which reads
//!   it as markup shows the text it was (NT-26, D321).
use super::{ContentLevel, Notification, NotifySettings};
#[cfg(verus_only)]
use super::{
    EventModel, Named, Shown, lemma_nt2_content, spec_fixed_text, spec_notification,
    spec_shows_body,
};
use crate::thread_rules::ThreadNotify;
use vstd::prelude::*;

verus! {

/// NT-10. Whether a state of the room list follows a completed sync:
/// `SettingUp`, `Recovering` and `Running` are set only after a response
/// was taken in.
pub closed spec fn spec_follows_a_sync(state: ListState) -> bool {
    state is SettingUp || state is Recovering || state is Running
}

/// NT-10. Whether a sync of the session has completed once `passed` was
/// heard: it had before, or `passed` is a state that follows one.
pub closed spec fn spec_synced_after(synced: bool, passed: Passed) -> bool {
    synced || (passed matches Passed::State(state) && spec_follows_a_sync(state))
}

/// NT-10, NT-14. Whether what was heard is reported: a timeline event the
/// push rules flagged, heard after a sync of the session completed.
pub closed spec fn spec_reports(synced: bool, passed: Passed) -> bool {
    synced && passed == Passed::Flagged(FlaggedAs::Sync)
}

/// NT-16. Whether an event is not too old for the session: both times are
/// known, and the event's is not more than the allowance, five minutes,
/// before the session's start (D65, D69). The times are milliseconds since
/// the Unix epoch, as `origin_server_ts` counts them. The difference is taken
/// over the integers, so no time is too large or too small for the rule.
pub closed spec fn spec_not_too_old(started: Option<u64>, sent: Option<u64>) -> bool {
    match (started, sent) {
        (Some(start), Some(at)) => start as int - at as int <= START_ALLOWANCE_MS as int,
        _ => false,
    }
}

/// NT-10. Whether a sync of the session has completed after the first `n`
/// of a run of things heard, from the session's start.
pub closed spec fn spec_session_run(run: Seq<Passed>, n: nat) -> bool
    decreases n,
{
    if n == 0 || n > run.len() {
        false
    } else {
        spec_synced_after(spec_session_run(run, (n - 1) as nat), run[n - 1])
    }
}

/// NT-27. Whether a room is asked for what was missed: a sync of the session
/// has completed, the room's part of the answer was cut short, its newest
/// event is new to the session and not too old for it, the room itself is not
/// new to the session, it is not known to be muted, and no request of the
/// account failed since the part was heard.
pub closed spec fn spec_asks_for_missed(
    synced: bool,
    started: Option<u64>,
    facts: GapFacts,
) -> bool {
    &&& synced
    &&& facts.cut
    &&& !facts.newest_known
    &&& facts.room_known
    &&& spec_not_too_old(started, facts.newest_sent)
    &&& facts.muted != Some(true)
    &&& !facts.failed_since
}

/// NT-28. The places of the events that are not known among the first `n` of
/// those fetched, which are newest first: the last place first, so that the
/// oldest event is.
pub closed spec fn spec_missed_before(fetched: Seq<FetchedEvent>, n: nat) -> Seq<int>
    decreases n,
{
    if n == 0 || n > fetched.len() {
        Seq::empty()
    } else {
        let newer = spec_missed_before(fetched, (n - 1) as nat);
        if fetched[n - 1].known {
            newer
        } else {
            seq![n - 1] + newer
        }
    }
}

/// NT-28. The places of the events missed among all that was fetched for one
/// gap, oldest first: those of every event that is not known.
pub closed spec fn spec_missed(fetched: Seq<FetchedEvent>) -> Seq<int> {
    spec_missed_before(fetched, fetched.len())
}

/// NT-29. Whether to ask again after the `requests`th request for a gap: the
/// room's start was not reached, fewer than [`GAP_REQUESTS`] requests were
/// made, and the batch is empty, or its last event, the oldest, is not known
/// and one of its events at least is not too old for the session.
pub closed spec fn spec_asks_again(
    started: Option<u64>,
    batch: Seq<FetchedEvent>,
    requests: int,
    start_reached: bool,
) -> bool {
    &&& !start_reached
    &&& requests < GAP_REQUESTS as int
    &&& batch.len() == 0 || (!batch.last().known && exists|i: int|
        0 <= i < batch.len() && spec_not_too_old(started, (#[trigger] batch[i]).sent))
}

/// NT-11. Whether a room counts as encrypted: always, unless it is known
/// not to be.
pub closed spec fn spec_counts_as_encrypted(state: RoomEncryption) -> bool {
    !(state is NotEncrypted)
}

/// NT-12. What reading a setting gives the decision: its value, the
/// registered default where there are no settings to read, and nothing
/// where the read failed.
pub closed spec fn spec_read<T>(read: Read<T>, default: T) -> Option<T> {
    match read {
        Read::Value(value) => Some(value),
        Read::Failed => None,
        Read::Absent => Some(default),
    }
}

/// NT-12. The settings of an event's (account, room) as they were read,
/// with the account's mute and do-not-disturb as given; nothing when a
/// setting could not be read.
pub closed spec fn spec_settings_as_read(
    reads: NotifyReads,
    muted: bool,
    do_not_disturb: bool,
) -> Option<AsRead> {
    match (
        spec_read(reads.enabled, true),
        spec_read(reads.content, ContentLevel::Generic),
        spec_read(reads.images, false),
        spec_read(reads.show_account, true),
        spec_read(reads.from_own_accounts, false),
        spec_read(reads.threads_notify, ThreadNotify::Subscribed),
    ) {
        (
            Some(enabled),
            Some(content),
            Some(images),
            Some(show_account),
            Some(from_own_accounts),
            Some(threads_notify),
        ) => match (spec_read(reads.encrypted_text, true), spec_read(reads.show_room, false)) {
            (Some(encrypted_text), Some(show_room)) => Some(
                AsRead {
                    settings: NotifySettings {
                        enabled,
                        content,
                        images,
                        show_account,
                        from_own_accounts,
                        encrypted_text,
                        show_room,
                        muted,
                        do_not_disturb,
                    },
                    threads_notify,
                },
            ),
            _ => None,
        },
        _ => None,
    }
}

/// NT-20. Whether an account is left out of the badge total: only when its
/// mute was read and is on.
pub closed spec fn spec_muted_for_badge(read: Read<bool>) -> bool {
    read == Read::Value(true)
}

/// NT-13. Whether a reply in a thread is put to the thread rules: where
/// the threads module is active for the event's room, and, where the room's
/// own answer is not known, for the account.
pub closed spec fn spec_thread_rules_apply(
    in_thread: bool,
    room_active: Option<bool>,
    account_active: bool,
) -> bool {
    in_thread && match room_active {
        Some(active) => active,
        None => account_active,
    }
}

/// NT-15. Texts joined by a comma and a space.
pub closed spec fn spec_joined(parts: Seq<Seq<char>>) -> Seq<char>
    decreases parts.len(),
{
    if parts.len() == 0 {
        Seq::empty()
    } else if parts.len() == 1 {
        parts[0]
    } else {
        spec_joined(parts.drop_last()) + ", "@ + parts.last()
    }
}

/// NT-25. The name a title takes for one account, of the two the window has
/// for it. The operating system is given the drawn name, the account's user
/// ID, only by a notification that names one account; one that names several
/// gives it their labels, and a text kept inside kyubi has the label always.
/// The label also stands in for a user ID that is not known yet (D96).
pub closed spec fn spec_name_for(reader: TitleReader, count: nat, names: NamesModel) -> Option<
    Seq<char>,
> {
    if reader is Desktop && count == 1 && names.drawn is Some {
        names.drawn
    } else {
        names.label
    }
}

/// NT-25. The name a title takes for each account a notification names, in
/// the order named.
pub closed spec fn spec_names_for(reader: TitleReader, count: nat, names: Seq<NamesModel>) -> Seq<
    Option<Seq<char>>,
> {
    names.map_values(|one: NamesModel| spec_name_for(reader, count, one))
}

/// The names the window passes, as the specification reads them.
pub open spec fn names_model(names: Seq<AccountNames>) -> Seq<NamesModel> {
    names.map_values(|one: AccountNames| one@)
}

/// NT-15. The names a notification's title shows, over the first `n`
/// accounts it names: the name of each account named with `label` for
/// which the shell has one, in the order named. `labels` holds the name for
/// each account, which [`spec_names_for`] picks (NT-25).
pub closed spec fn spec_title_labels(
    accounts: Seq<Named>,
    labels: Seq<Option<Seq<char>>>,
    n: nat,
) -> Seq<Seq<char>>
    decreases n,
{
    if n == 0 || n > accounts.len() {
        Seq::empty()
    } else {
        let before = spec_title_labels(accounts, labels, (n - 1) as nat);
        if accounts[n - 1].label && n - 1 < labels.len() {
            match labels[n - 1] {
                Some(label) => before.push(label),
                None => before,
            }
        } else {
            before
        }
    }
}

/// NT-24. A notification's title: the labels its title shows, joined, and
/// the room's name where the notification names its room. The name stands
/// alone where no label is shown, and behind the labels, a colon and a
/// space otherwise.
pub closed spec fn spec_title(labels: Seq<Seq<char>>, room: Option<Seq<char>>) -> Seq<char> {
    match room {
        None => spec_joined(labels),
        Some(name) => if labels.len() == 0 {
            name
        } else {
            spec_joined(labels) + ": "@ + name
        },
    }
}

/// NT-15. A notification's body: its text, behind the sender's name and a
/// colon exactly when it names the sender.
pub closed spec fn spec_body(sender: Option<Seq<char>>, text: Seq<char>) -> Seq<char> {
    match sender {
        Some(name) => name + ": "@ + text,
        None => text,
    }
}

/// NT-26. One character of a body as markup that reads as it: `&`, `<` and
/// `>` as `&amp;`, `&lt;` and `&gt;`, and every other character as it is.
pub closed spec fn spec_escaped(c: char) -> Seq<char> {
    if c == '&' {
        seq!['&', 'a', 'm', 'p', ';']
    } else if c == '<' {
        seq!['&', 'l', 't', ';']
    } else if c == '>' {
        seq!['&', 'g', 't', ';']
    } else {
        seq![c]
    }
}

/// NT-26. A body as markup that reads as it: each character of the body in
/// turn, so an entity written for one is not escaped again.
pub closed spec fn spec_as_markup(body: Seq<char>) -> Seq<char>
    decreases body.len(),
{
    if body.len() == 0 {
        Seq::empty()
    } else {
        spec_as_markup(body.drop_last()) + spec_escaped(body.last())
    }
}

/// NT-26. Whether `part` stands in `text` at place `at`.
pub open spec fn spec_stands_at(text: Seq<char>, at: int, part: Seq<char>) -> bool {
    &&& 0 <= at
    &&& at + part.len() <= text.len()
    &&& text.subrange(at, at + part.len()) == part
}

/// NT-26. What a reader of markup shows of a text without tags, from the
/// left: `&amp;`, `&lt;` and `&gt;` as the character each names, and
/// anything else as it is. It is written as the reader and not as the
/// inverse of the writer, `spec_as_markup`.
pub open spec fn spec_read_as_markup(markup: Seq<char>) -> Seq<char>
    decreases markup.len(),
{
    if markup.len() == 0 {
        Seq::empty()
    } else if spec_stands_at(markup, 0, seq!['&', 'a', 'm', 'p', ';']) {
        seq!['&'] + spec_read_as_markup(markup.skip(5))
    } else if spec_stands_at(markup, 0, seq!['&', 'l', 't', ';']) {
        seq!['<'] + spec_read_as_markup(markup.skip(4))
    } else if spec_stands_at(markup, 0, seq!['&', 'g', 't', ';']) {
        seq!['>'] + spec_read_as_markup(markup.skip(4))
    } else {
        seq![markup[0]] + spec_read_as_markup(markup.skip(1))
    }
}

/// NT-26. Whether a text is markup without a tag and without another entity
/// than the three: no `<` or `>` stands in it, and at every `&` stands
/// `&amp;`, `&lt;` or `&gt;`.
pub open spec fn spec_plain_markup(markup: Seq<char>) -> bool {
    &&& forall|i: int| 0 <= i < markup.len() ==> #[trigger] markup[i] != '<' && markup[i] != '>'
    &&& forall|i: int|
        0 <= i < markup.len() && #[trigger] markup[i] == '&' ==> spec_stands_at(markup, i, "&amp;"@)
            || spec_stands_at(markup, i, "&lt;"@) || spec_stands_at(markup, i, "&gt;"@)
}

/// The state of an account's room list, by the names of the variants of
/// matrix-sdk-ui's `room_list_service::State` (0.20.0). The state an
/// `Error` or a `Terminated` came from stays in the shell.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ListState {
    /// `State::Init`: no response has been taken in.
    Init,
    /// `State::SettingUp`: the first rooms have been synced.
    SettingUp,
    /// `State::Recovering`: syncing again after an error, a stop or a long
    /// pause.
    Recovering,
    /// `State::Running`: all rooms are syncing.
    Running,
    /// `State::Error`: the sync stopped on an error.
    Error,
    /// `State::Terminated`: the sync was stopped.
    Terminated,
}

/// How an event the push rules flagged was handed over, by the names of
/// the variants of matrix-sdk's `RawAnySyncOrStrippedTimelineEvent`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FlaggedAs {
    /// `Sync`: an event of a room's timeline.
    Sync,
    /// `Stripped`: the stripped state of an invite, which has no event ID.
    Stripped,
}

/// One thing the notification path hears, in the order it arrives.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Passed {
    /// The push rules flagged an event.
    Flagged(FlaggedAs),
    /// The account's room list reported a state.
    State(ListState),
}

/// Whether a state of the room list follows a completed sync (NT-10).
fn follows_a_sync(state: ListState) -> (r: bool)
    ensures
        r == spec_follows_a_sync(state),
{
    matches!(state, ListState::SettingUp | ListState::Recovering | ListState::Running)
}

/// The clock difference the session-start rule allows between the sending
/// server and this machine, in milliseconds: five minutes (NT-16, D69).
pub const START_ALLOWANCE_MS: u64 = 300_000;

/// Whether an event is not too old for the session: not more than five
/// minutes older than its start (NT-16).
fn not_too_old(started: Option<u64>, sent: Option<u64>) -> (r: bool)
    ensures
        r == spec_not_too_old(started, sent),
{
    if let (Some(start), Some(at)) = (started, sent) {
        at >= start || start - at <= START_ALLOWANCE_MS
    } else {
        false
    }
}

/// How many requests are made for one gap at most (NT-29, D432).
pub const GAP_REQUESTS: u32 = 3;

/// How many events one request for a gap asks for at most (D432). The shell
/// passes it on; no decision reads it.
pub const GAP_EVENTS: u16 = 30;

/// What is known of a room's part of a sync answer when it was heard, and
/// again, for `failed_since`, when it is its turn to be asked about (NT-27).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct GapFacts {
    /// Whether the part was cut short (`limited`): there were more events
    /// than it holds.
    pub cut: bool,
    /// The `origin_server_ts` of the newest event in the part, in
    /// milliseconds since the Unix epoch, or `None` where there is no event
    /// or no time that can be read.
    pub newest_sent: Option<u64>,
    /// Whether the session had heard of that newest event before this part.
    pub newest_known: bool,
    /// Whether the session had heard of any event of the room before this
    /// part. What came before the first is not something missed: a room just
    /// joined has a history, too.
    pub room_known: bool,
    /// Whether the user has muted the room, by the room's own rule, or `None`
    /// where the client does not know yet. The account's mute (D66) is not
    /// meant and not looked at.
    pub muted: Option<bool>,
    /// Whether a request of the account for a gap failed since the part was
    /// heard.
    pub failed_since: bool,
}

/// One event that a request for a gap brought (NT-28, NT-29).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FetchedEvent {
    /// Whether the session heard of the event before: a sync answer held it,
    /// or it was missed and then heard by way of an earlier gap. What the
    /// account's own read receipts cover counts as heard of, too, and so does
    /// all that lies before the first event of the room it heard of.
    pub known: bool,
    /// Its `origin_server_ts`, in milliseconds since the Unix epoch, or
    /// `None` where it has none that can be read.
    pub sent: Option<u64>,
}

/// What the notification path keeps of an account's session: whether a
/// sync has completed (NT-10), and when the session started (NT-16). Its
/// fields are private: a session starts from [`NotifySession::start`], only
/// a step that hears a state which follows a completed sync changes the
/// first, and nothing changes the second.
#[derive(Clone, Copy)]
pub struct NotifySession {
    /// Whether a sync of the session has completed.
    synced: bool,
    /// When the session started, in milliseconds since the Unix epoch, or
    /// `None` where the clock gave no such time.
    started: Option<u64>,
}

/// What a step of the session answers.
pub struct SessionStep {
    /// The session afterwards.
    pub session: NotifySession,
    /// Whether what was heard is reported as an event that may notify.
    pub reports: bool,
}

impl NotifySession {
    /// Whether a sync of the session has completed.
    pub closed spec fn synced(self) -> bool {
        self.synced
    }

    /// When the session started, where the clock said.
    pub closed spec fn started(self) -> Option<u64> {
        self.started
    }

    /// The session of an account whose sync has not started. `started` is
    /// the wall clock's time now, in milliseconds since the Unix epoch, or
    /// `None` where the clock gives no such time.
    ///
    /// NT-10: no sync has completed in it. NT-16: it started at `started`.
    pub fn start(started: Option<u64>) -> (session: NotifySession)
        ensures
            !session.synced(),
            session.started() == started,
    {
        NotifySession { synced: false, started }
    }

    /// Hears one thing, and says whether it is reported. For an event,
    /// `sent` is its `origin_server_ts`, in milliseconds since the Unix
    /// epoch, or `None` where it has none that can be read; for a state of
    /// the room list it is not read.
    ///
    /// - NT-10: an event is reported only when a state that follows a
    ///   completed sync was heard before it, so nothing the account's first
    ///   sync of the session delivers is reported. Once such a state is
    ///   heard the session stays synced, whatever follows; an event changes
    ///   nothing.
    /// - NT-14: only an event of a room's timeline is reported. An
    ///   invite's stripped state is not.
    /// - NT-16 (D65, D69): an event more than five minutes older than the
    ///   session's start is not reported, whenever it arrives. Neither is
    ///   an event whose time cannot be read, nor any event of a session
    ///   whose start is not known. An event dated up to five minutes before
    ///   the start, at the start or after it, the future included, is not
    ///   held back by its time. No step changes the session's start.
    /// - The function has no precondition and never panics.
    pub fn step(self, passed: Passed, sent: Option<u64>) -> (r: SessionStep)
        ensures
            r.session.synced() == spec_synced_after(self.synced(), passed),
            r.session.started() == self.started(),
            r.reports == (spec_reports(self.synced(), passed) && spec_not_too_old(
                self.started(),
                sent,
            )),
            // NT-10. Nothing before the first completed sync.
            r.reports ==> self.synced(),
            self.synced() ==> r.session.synced(),
            passed is Flagged ==> r.session.synced() == self.synced(),
            r.session.synced() && !self.synced() ==> (passed matches Passed::State(state) && (
            state is SettingUp || state is Recovering || state is Running)),
            // NT-14. Only a timeline event.
            r.reports ==> passed == Passed::Flagged(FlaggedAs::Sync),
            passed == Passed::Flagged(FlaggedAs::Stripped) ==> !r.reports,
            // NT-16. Nothing more than five minutes older than the session's
            // start.
            r.reports ==> (self.started() matches Some(start) && sent matches Some(at) && start - at
                <= 300_000),
            self.started() is None || sent is None ==> !r.reports,
    {
        match passed {
            Passed::Flagged(flagged) => {
                let reports = self.synced && matches!(flagged, FlaggedAs::Sync) && not_too_old(
                    self.started,
                    sent,
                );
                SessionStep { session: self, reports }
            },
            Passed::State(state) => {
                let follows = follows_a_sync(state);
                SessionStep {
                    session: NotifySession {
                        synced: self.synced || follows,
                        started: self.started,
                    },
                    reports: false,
                }
            },
        }
    }

    /// Decides whether a room is asked for what was missed.
    ///
    /// NT-27 (D432): exactly when a sync of the session has completed, the
    /// room's part of the answer was cut short, its newest event was not heard
    /// of before and is not too old for the session (NT-16), another event of
    /// the room was, the room is not known to be muted, and no request of the
    /// account failed since the part was heard. So the first part of a room in
    /// a session, one just joined for example, asks nothing, and neither does
    /// an event whose time cannot be read or a session whose start is not
    /// known. A room whose mute is not known is asked, and the account's own
    /// mute (D66) is not looked at, since the inbox lists what a muted account
    /// hears. The session does not change. The function has no precondition
    /// and never panics.
    pub fn asks_for_missed(&self, facts: GapFacts) -> (asks: bool)
        ensures
            asks == spec_asks_for_missed(self.synced(), self.started(), facts),
            // NT-27, in literal terms.
            asks <==> facts.cut && self.synced() && (self.started() matches Some(start)
                && facts.newest_sent matches Some(at) && start - at <= 300_000)
                && !facts.newest_known && facts.room_known && !facts.failed_since && (
            facts.muted is None || facts.muted == Some(false)),
    {
        let muted = matches!(facts.muted, Some(true));
        facts.cut && self.synced && !facts.newest_known && facts.room_known && !facts.failed_since
            && !muted && not_too_old(self.started, facts.newest_sent)
    }

    /// Decides whether to ask for the events before a batch. `batch` holds
    /// the events the last request for a gap brought, newest first;
    /// `requests` is how many requests were made for this gap, that one
    /// included; `start_reached` says whether the room has no events before
    /// the batch.
    ///
    /// NT-29 (D432): exactly when the room's start was not reached, fewer than
    /// three requests were made, and either the batch is empty, which does not
    /// say that nothing is left, or its last event, the oldest, is not known
    /// and at least one of its events is not too old for the session (NT-16).
    /// A known event before the last ends nothing. The session does not
    /// change. The function has no precondition and never panics.
    pub fn asks_again(&self, batch: &[FetchedEvent], requests: u32, start_reached: bool) -> (again:
        bool)
        ensures
            again == spec_asks_again(self.started(), batch@, requests as int, start_reached),
            // NT-29, in literal terms.
            start_reached || requests >= 3 ==> !again,
            !start_reached && requests < 3 && batch@.len() == 0 ==> again,
            !start_reached && requests < 3 && batch@.len() > 0 ==> (again <==> !batch@[batch@.len()
                - 1].known && exists|i: int|
                0 <= i < batch@.len() && (self.started() matches Some(start) && (
                #[trigger] batch@[i]).sent matches Some(at) && start - at <= 300_000)),
    {
        if start_reached || requests >= GAP_REQUESTS {
            return false;
        }
        let count = batch.len();
        if count == 0 {
            return true;
        }
        if batch[count - 1].known {
            return false;
        }
        let mut i = 0;
        while i < count
            invariant
                i <= count == batch@.len(),
                !batch@[count - 1].known,
                !start_reached,
                requests < GAP_REQUESTS,
                forall|j: int|
                    0 <= j < i ==> !spec_not_too_old(self.started, (#[trigger] batch@[j]).sent),
            decreases count - i,
        {
            if not_too_old(self.started, batch[i].sent) {
                return true;
            }
            i += 1;
        }
        false
    }
}

/// Picks what was missed from everything that was fetched for one gap: the
/// batches of its requests, one behind the other, newest event first. The
/// answer holds places in `fetched`, in the order in which the events are to
/// be heard, the oldest first.
///
/// NT-28 (D432): exactly the events that are not known, each once, the places
/// strictly falling. A known event says nothing of those behind it: a room can
/// be cut short again while its request waits, and the order of a room's
/// history is not the one in which a sync brought it. No event's time changes
/// the answer; whether an event is reported is for [`NotifySession::step`] to
/// say (NT-14, NT-16). The function has no precondition and never panics.
pub fn missed_events(fetched: &[FetchedEvent]) -> (missed: Vec<usize>)
    ensures
        missed@.map_values(|place: usize| place as int) == spec_missed(fetched@),
        // NT-28, in literal terms: only events that are not known, all of
        // them, the oldest first.
        forall|i: int|
            0 <= i < missed@.len() ==> (#[trigger] missed@[i]) < fetched@.len()
                && !fetched@[missed@[i] as int].known,
        forall|p: int|
            0 <= p < fetched@.len() && !(#[trigger] fetched@[p]).known ==> exists|i: int|
                0 <= i < missed@.len() && #[trigger] missed@[i] == p,
        forall|i: int, j: int|
            0 <= i < j < missed@.len() ==> #[trigger] missed@[i] > #[trigger] missed@[j],
{
    let mut missed: Vec<usize> = Vec::new();
    let mut place = fetched.len();
    while place > 0
        invariant
            place <= fetched@.len(),
            missed@.map_values(|place: usize| place as int) + spec_missed_before(
                fetched@,
                place as nat,
            ) == spec_missed(fetched@),
        decreases place,
    {
        place -= 1;
        if !fetched[place].known {
            missed.push(place);
        }
    }
    proof {
        let places = missed@.map_values(|place: usize| place as int);
        lemma_missed_before(fetched@, fetched@.len());
        assert(forall|i: int| 0 <= i < missed@.len() ==> #[trigger] missed@[i] == places[i]);
    }
    missed
}

/// What is known of a room's encryption, by the names of the variants of
/// matrix-sdk's `EncryptionState`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RoomEncryption {
    /// The room is encrypted.
    Encrypted,
    /// The room is not encrypted.
    NotEncrypted,
    /// The client does not know yet.
    Unknown,
}

/// Decides whether a room counts as encrypted for a notification.
///
/// NT-11: always, unless the room is known not to be encrypted. A room
/// whose state is not known counts as encrypted, so its notification
/// carries no message text at any content level (NT-2). The function has
/// no precondition and never panics.
pub fn counts_as_encrypted(state: RoomEncryption) -> (encrypted: bool)
    ensures
        encrypted == spec_counts_as_encrypted(state),
        encrypted <==> state is Encrypted || state is Unknown,
{
    !matches!(state, RoomEncryption::NotEncrypted)
}

/// What reading one setting gave.
pub enum Read<T> {
    /// The read succeeded: the setting's resolved value.
    Value(T),
    /// There are settings and the read failed: nothing answered, or the
    /// value is none the setting has.
    Failed,
    /// There is nothing to read: the actor has no settings route, or
    /// nothing registers the setting.
    Absent,
}

/// What reading each setting of a notification gave, for the event's
/// (account, room).
pub struct NotifyReads {
    /// `notifications.enabled`.
    pub enabled: Read<bool>,
    /// `notifications.content`.
    pub content: Read<ContentLevel>,
    /// `notifications.images`.
    pub images: Read<bool>,
    /// `notifications.show_account`.
    pub show_account: Read<bool>,
    /// `notifications.from_own_accounts`.
    pub from_own_accounts: Read<bool>,
    /// `threads.notify`, which the threads module registers.
    pub threads_notify: Read<ThreadNotify>,
    /// `notifications.show_encrypted_text` (NT-23).
    pub encrypted_text: Read<bool>,
    /// `notifications.show_room` (NT-23).
    pub show_room: Read<bool>,
}

/// The settings of a notification as they were read.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct AsRead {
    /// The settings the notification decision takes.
    pub settings: NotifySettings,
    /// The room's `threads.notify`, for a reply in a thread.
    pub threads_notify: ThreadNotify,
}

/// What reading a setting gives the decision (NT-12).
fn read_or<T>(read: Read<T>, default: T) -> (value: Option<T>)
    ensures
        value == spec_read(read, default),
{
    match read {
        Read::Value(value) => Some(value),
        Read::Failed => None,
        Read::Absent => Some(default),
    }
}

/// Decides the settings of an event's (account, room) from what reading
/// each gave. `muted` and `do_not_disturb` are the account's own switches,
/// which pass through.
///
/// NT-12: where the read of any setting failed the answer is none, and the
/// event is not reported: no notification is shown under a setting that
/// could not be read. A setting read is taken as read. One that is absent
/// takes its registered default: notifications enabled, the `generic`
/// content level, no images, the account label shown, nothing from own
/// accounts, and `subscribed` for `threads.notify`.
///
/// NT-23: the same holds of the two settings of NT-21 and NT-22. A failed
/// read of either reports nothing, a value read is used as read, and an
/// absent one takes its registered default: the text of an encrypted room
/// shown (`notifications.show_encrypted_text`) and the room not named
/// (`notifications.show_room`). The function has no precondition and never
/// panics.
pub fn settings_as_read(reads: NotifyReads, muted: bool, do_not_disturb: bool) -> (r: Option<
    AsRead,
>)
    ensures
        r == spec_settings_as_read(reads, muted, do_not_disturb),
        // NT-12, NT-23. A failed read reports nothing, and nothing else
        // does.
        r is None <==> reads.enabled is Failed || reads.content is Failed || reads.images is Failed
            || reads.show_account is Failed || reads.from_own_accounts is Failed
            || reads.threads_notify is Failed || reads.encrypted_text is Failed
            || reads.show_room is Failed,
        // NT-12. A value read is the value used.
        r matches Some(read) ==> {
            &&& (reads.enabled matches Read::Value(v) ==> read.settings.enabled == v)
            &&& (reads.content matches Read::Value(v) ==> read.settings.content == v)
            &&& (reads.images matches Read::Value(v) ==> read.settings.images == v)
            &&& (reads.show_account matches Read::Value(v) ==> read.settings.show_account == v)
            &&& (reads.from_own_accounts matches Read::Value(v) ==> read.settings.from_own_accounts
                == v)
            &&& (reads.threads_notify matches Read::Value(v) ==> read.threads_notify == v)
            &&& (reads.encrypted_text matches Read::Value(v) ==> read.settings.encrypted_text == v)
            &&& (reads.show_room matches Read::Value(v) ==> read.settings.show_room == v)
            &&& read.settings.muted == muted
            &&& read.settings.do_not_disturb == do_not_disturb
        },
        // NT-12. An absent setting takes its registered default.
        r matches Some(read) ==> {
            &&& (reads.enabled is Absent ==> read.settings.enabled)
            &&& (reads.content is Absent ==> read.settings.content is Generic)
            &&& (reads.images is Absent ==> !read.settings.images)
            &&& (reads.show_account is Absent ==> read.settings.show_account)
            &&& (reads.from_own_accounts is Absent ==> !read.settings.from_own_accounts)
            &&& (reads.threads_notify is Absent ==> read.threads_notify is Subscribed)
            &&& (reads.encrypted_text is Absent ==> read.settings.encrypted_text)
            &&& (reads.show_room is Absent ==> !read.settings.show_room)
        },
{
    let enabled = read_or(reads.enabled, true);
    let content = read_or(reads.content, ContentLevel::Generic);
    let images = read_or(reads.images, false);
    let show_account = read_or(reads.show_account, true);
    let from_own_accounts = read_or(reads.from_own_accounts, false);
    let threads_notify = read_or(reads.threads_notify, ThreadNotify::Subscribed);
    let encrypted_text = read_or(reads.encrypted_text, true);
    let show_room = read_or(reads.show_room, false);
    match (enabled, content, images, show_account, from_own_accounts, threads_notify) {
        (
            Some(enabled),
            Some(content),
            Some(images),
            Some(show_account),
            Some(from_own_accounts),
            Some(threads_notify),
        ) => match (encrypted_text, show_room) {
            (Some(encrypted_text), Some(show_room)) => Some(
                AsRead {
                    settings: NotifySettings {
                        enabled,
                        content,
                        images,
                        show_account,
                        from_own_accounts,
                        encrypted_text,
                        show_room,
                        muted,
                        do_not_disturb,
                    },
                    threads_notify,
                },
            ),
            _ => None,
        },
        _ => None,
    }
}

/// Decides the account's mute for an event's notification, the `muted` of
/// [`settings_as_read`], from what reading `notifications.muted` gave
/// (D66).
///
/// NT-20: a value read is the mute. Where there is nothing to read the
/// account is not muted, the setting's registered default. Where the read
/// failed the answer is none, and the event is not reported: no
/// notification is shown under a mute that could not be read. The function
/// has no precondition and never panics.
pub fn muted_as_read(read: Read<bool>) -> (muted: Option<bool>)
    ensures
        muted == spec_read(read, false),
        read matches Read::Value(value) ==> muted == Some(value),
        read is Absent ==> muted == Some(false),
        read is Failed <==> muted is None,
{
    read_or(read, false)
}

/// Decides the account's mute for the badge total, the `muted` of
/// `AccountCounts`, from what reading `notifications.muted` gave (D66).
///
/// NT-20: a value read is the mute, and an account whose mute is absent or
/// could not be read counts as not muted. So only a mute that was read
/// leaves an account's highlights out of the total: a failed read hides
/// none. The function has no precondition and never panics.
pub fn muted_for_badge(read: &Read<bool>) -> (muted: bool)
    ensures
        muted == spec_muted_for_badge(*read),
        muted <==> *read == Read::Value(true),
{
    match read {
        Read::Value(value) => *value,
        Read::Failed | Read::Absent => false,
    }
}

/// Decides whether an event is put to the thread rules (NT-9). `in_thread`
/// says whether the event is a reply in a thread; `room_active` is the
/// gate's answer for the threads module in the event's room, or `None`
/// where the shell does not know it; `account_active` is the answer for the
/// account.
///
/// NT-13: exactly a reply in a thread where the threads module is active
/// for the room. The room's own answer decides when it is known; where it
/// is not, the account's stands in. The function has no precondition and
/// never panics.
pub fn thread_rules_apply(in_thread: bool, room_active: Option<bool>, account_active: bool) -> (r:
    bool)
    ensures
        r == spec_thread_rules_apply(in_thread, room_active, account_active),
        r ==> in_thread,
        room_active matches Some(active) ==> (r <==> in_thread && active),
        room_active is None ==> (r <==> in_thread && account_active),
{
    in_thread && room_active.unwrap_or(account_active)
}

/// Who reads a notification's title and body (NT-25).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TitleReader {
    /// The operating system, which shows them on the desktop, records them
    /// and may hand them on.
    Desktop,
    /// Kyubi itself: a snapshot, which carries no Matrix identifier.
    Snapshot,
}

/// The two names the window has for an account, each `None` where it has
/// none.
pub struct AccountNames {
    /// The account's user ID, which the window draws as its name; `None`
    /// while it is not known.
    pub drawn: Option<String>,
    /// The account's label, which holds no Matrix identifier.
    pub label: Option<String>,
}

/// An account's two names, as the specification reads them.
pub ghost struct NamesModel {
    /// The account's user ID.
    pub drawn: Option<Seq<char>>,
    /// The account's label.
    pub label: Option<Seq<char>>,
}

impl View for AccountNames {
    type V = NamesModel;

    open spec fn view(&self) -> NamesModel {
        NamesModel {
            drawn: match self.drawn {
                Some(name) => Some(name@),
                None => None,
            },
            label: match self.label {
                Some(name) => Some(name@),
                None => None,
            },
        }
    }
}

/// The text of a notification as it is posted.
pub struct Posted {
    /// The title: the names of the accounts the notification names, and
    /// the room's name where it names its room.
    pub title: String,
    /// The body.
    pub body: String,
}

/// Puts a notification's title and body together, for `reader`. `names`
/// holds, for each account the notification names and in that order, the two
/// names the window has for it.
///
/// NT-25: the title takes an account's drawn name, its user ID, exactly when
/// the operating system reads it, the notification names one account and the
/// ID is known. Otherwise it takes the account's label, so that no text the operating
/// system is given ties two user IDs together (D96), and none kept in kyubi
/// holds one.
///
/// NT-15: the title holds the name of each account the notification names
/// with `label`, in the order named, separated by a comma and a space. The
/// body is the notification's text, behind the sender's name and a colon
/// exactly when the notification names the sender. So what is posted holds
/// no more than the notification does (NT-2, NT-7).
///
/// NT-24: where the notification names its room, the title holds the
/// room's name too: alone where the title shows no account, and behind the
/// accounts, a colon and a space otherwise. Where it names none, the title is
/// the accounts and nothing else. The function has no precondition and never
/// panics.
pub fn posted_text(
    notification: &Notification<'_>,
    names: &[AccountNames],
    reader: TitleReader,
) -> (posted: Posted)
    ensures
        posted.title@ == spec_title(
            spec_title_labels(
                notification@.accounts,
                spec_names_for(reader, notification@.accounts.len(), names_model(names@)),
                notification@.accounts.len(),
            ),
            notification@.room,
        ),
        // NT-25. With several accounts, or for kyubi's own reading, the
        // title is made of the labels.
        notification@.accounts.len() > 1 || reader is Snapshot ==> posted.title@ == spec_title(
            spec_title_labels(
                notification@.accounts,
                names_model(names@).map_values(|one: NamesModel| one.label),
                notification@.accounts.len(),
            ),
            notification@.room,
        ),
        // NT-25, NT-15. One account alone, on the desktop: its user ID, or
        // its label while that is not known, where it is named with `label`,
        // and otherwise nothing of it.
        reader is Desktop && notification@.accounts.len() == 1 && names@.len() == 1
            && notification@.room is None ==> posted.title@ == (if notification@.accounts[0].label {
            match (names@[0].drawn, names@[0].label) {
                (Some(id), _) => id@,
                (None, Some(label)) => label@,
                (None, None) => Seq::empty(),
            }
        } else {
            Seq::empty()
        }),
        // NT-24. A room with no account before it is the whole title.
        notification@.room matches Some(name) ==> ((forall|i: int|
            0 <= i < notification@.accounts.len() ==> !(#[trigger] notification@.accounts[i]).label)
            ==> posted.title@ == name),
        posted.body@ == spec_body(notification@.sender, notification@.text),
        notification@.sender is None ==> posted.body@ == notification@.text,
{
    let mut title = String::new();
    let mut any = false;
    let ghost mut shown: Seq<Seq<char>> = Seq::empty();
    let accounts = notification.accounts.as_slice();
    // NT-25. A user ID stands only in the title of one account alone, and
    // only on the desktop.
    let alone = accounts.len() == 1 && matches!(reader, TitleReader::Desktop);
    let ghost picked = spec_names_for(reader, accounts@.len(), names_model(names@));
    let mut at: usize = 0;
    while at < accounts.len()
        invariant
            at <= accounts@.len(),
            accounts@ == notification@.accounts,
            alone <==> accounts@.len() == 1 && reader is Desktop,
            picked == spec_names_for(reader, accounts@.len(), names_model(names@)),
            shown == spec_title_labels(accounts@, picked, at as nat),
            title@ == spec_joined(shown),
            any <==> shown.len() > 0,
        decreases accounts@.len() - at,
    {
        // The name shown for this account, where one is.
        let name = if !accounts[at].label || at >= names.len() {
            None
        } else if alone && names[at].drawn.is_some() {
            names[at].drawn.as_ref()
        } else {
            names[at].label.as_ref()
        };
        if let Some(name) = name {
            proof {
                let next = shown.push(name@);
                assert(next.drop_last() == shown);
                shown = next;
            }
            if any {
                title.push_str(", ");
            }
            title.push_str(name.as_str());
            any = true;
        }
        at += 1;
    }
    // NT-24. The room's name, behind the accounts where there are any.
    if let Some(name) = notification.room {
        if any {
            title.push_str(": ");
        }
        title.push_str(name);
    }
    let mut body = String::new();
    if let Some(name) = notification.sender {
        body.push_str(name);
        body.push_str(": ");
    }
    body.push_str(notification.text);
    proof {
        // The names of a shared title, and of kyubi's own, are the labels.
        if !alone {
            assert(picked =~= names_model(names@).map_values(|one: NamesModel| one.label));
        }
        lemma_title_shows_labelled_accounts(accounts@, picked, accounts@.len());
    }
    Posted { title, body }
}

/// Writes a notification's finished body as markup that reads as the body,
/// for a desktop whose notification server reads bodies as markup (D321;
/// the freedesktop.org Desktop Notifications specification). `body` is
/// [`posted_text`]'s, sender's name included, and is not markup itself.
///
/// NT-26: `&`, `<` and `>` become `&amp;`, `&lt;` and `&gt;`, and every
/// other character stays as and where it is. So the answer holds no tag,
/// and with it no link and no image; every `&` in it starts one of the
/// three entities; and a reader that turns those back has the body again,
/// also where the body itself holds an entity's text. The title is no
/// markup by that specification, and a desktop that takes plain text gets
/// the body as it is: which one a desktop is, the shell knows. The function
/// has no precondition and never panics.
pub fn body_as_markup(body: &str) -> (markup: String)
    ensures
        markup@ == spec_as_markup(body@),
        // NT-26. No tag, and no entity but the three.
        forall|i: int| 0 <= i < markup@.len() ==> #[trigger] markup@[i] != '<' && markup@[i] != '>',
        forall|i: int|
            0 <= i < markup@.len() && #[trigger] markup@[i] == '&' ==> spec_stands_at(
                markup@,
                i,
                "&amp;"@,
            ) || spec_stands_at(markup@, i, "&lt;"@) || spec_stands_at(markup@, i, "&gt;"@),
        // NT-26. It reads as the body.
        spec_read_as_markup(markup@) == body@,
        // NT-26. A body with none of the three is as it was.
        (forall|i: int|
            0 <= i < body@.len() ==> #[trigger] body@[i] != '&' && body@[i] != '<' && body@[i]
                != '>') ==> markup@ == body@,
{
    let mut markup = String::new();
    for c in it: body.chars()
        invariant
            it.seq() == body@,
            markup@ == spec_as_markup(body@.take(it.index())),
    {
        proof {
            let done = body@.take(it.index());
            assert(body@.take(it.index() + 1) =~= done.push(c));
            assert(done.push(c).drop_last() =~= done);
            lemma_entities();
        }
        match c {
            '&' => markup.push_str("&amp;"),
            '<' => markup.push_str("&lt;"),
            '>' => markup.push_str("&gt;"),
            _ => markup.push(c),
        }
    }
    proof {
        assert(body@.take(body@.len() as int) =~= body@);
        lemma_the_escape_is_plain_and_reads_back(body@);
        if forall|i: int|
            0 <= i < body@.len() ==> #[trigger] body@[i] != '&' && body@[i] != '<' && body@[i]
                != '>' {
            lemma_nothing_to_escape(body@);
        }
    }
    markup
}

/// NT-26. The three entities, character by character.
proof fn lemma_entities()
    ensures
        "&amp;"@ == seq!['&', 'a', 'm', 'p', ';'],
        "&lt;"@ == seq!['&', 'l', 't', ';'],
        "&gt;"@ == seq!['&', 'g', 't', ';'],
{
    reveal_strlit("&amp;");
    reveal_strlit("&lt;");
    reveal_strlit("&gt;");
}

/// NT-26. The escape of two texts together is their escapes together.
proof fn lemma_as_markup_of_two(a: Seq<char>, b: Seq<char>)
    ensures
        spec_as_markup(a + b) == spec_as_markup(a) + spec_as_markup(b),
    decreases b.len(),
{
    if b.len() > 0 {
        lemma_as_markup_of_two(a, b.drop_last());
        assert((a + b).drop_last() =~= a + b.drop_last());
    }
}

/// NT-26. The escape of one character.
proof fn lemma_as_markup_of_one(c: char)
    ensures
        spec_as_markup(seq![c]) == spec_escaped(c),
{
    assert(seq![c].drop_last() =~= Seq::<char>::empty());
    assert(spec_as_markup(Seq::empty()) =~= Seq::<char>::empty());
}

/// NT-26. A text with none of the three characters is its own escape.
proof fn lemma_nothing_to_escape(body: Seq<char>)
    requires
        forall|i: int|
            0 <= i < body.len() ==> #[trigger] body[i] != '&' && body[i] != '<' && body[i] != '>',
    ensures
        spec_as_markup(body) == body,
    decreases body.len(),
{
    if body.len() > 0 {
        lemma_nothing_to_escape(body.drop_last());
    }
}

/// NT-26. An escaped character ahead of a text reads as that character ahead
/// of what the text reads as.
proof fn lemma_an_escaped_character_reads(c: char, rest: Seq<char>)
    ensures
        spec_read_as_markup(spec_escaped(c) + rest) == seq![c] + spec_read_as_markup(rest),
{
    let first = spec_escaped(c);
    let all = first + rest;
    let n = first.len() as int;
    assert(all.skip(n) =~= rest);
    assert(all.subrange(0, n) =~= first);
    assert(all.len() >= 5 ==> all.subrange(0, 5)[1] == all[1]);
    assert(all.len() >= 4 ==> all.subrange(0, 4)[1] == all[1]);
}

/// NT-26. An escaped character ahead of a text without tags is a text
/// without tags.
proof fn lemma_an_escaped_character_is_plain(c: char, rest: Seq<char>)
    requires
        spec_plain_markup(rest),
    ensures
        spec_plain_markup(spec_escaped(c) + rest),
{
    lemma_entities();
    let first = spec_escaped(c);
    let all = first + rest;
    let n = first.len() as int;
    assert(all.subrange(0, n) =~= first);
    assert forall|i: int| 0 <= i < all.len() && #[trigger] all[i] == '&' implies spec_stands_at(
        all,
        i,
        "&amp;"@,
    ) || spec_stands_at(all, i, "&lt;"@) || spec_stands_at(all, i, "&gt;"@) by {
        if i >= n {
            assert(all[i] == rest[i - n]);
            if i + 5 <= all.len() {
                assert(all.subrange(i, i + 5) =~= rest.subrange(i - n, i - n + 5));
            }
            if i + 4 <= all.len() {
                assert(all.subrange(i, i + 4) =~= rest.subrange(i - n, i - n + 4));
            }
        }
    }
}

/// NT-26. The escape of a text holds no tag and no entity but the three,
/// and reads as the text.
proof fn lemma_the_escape_is_plain_and_reads_back(body: Seq<char>)
    ensures
        spec_plain_markup(spec_as_markup(body)),
        spec_read_as_markup(spec_as_markup(body)) == body,
    decreases body.len(),
{
    if body.len() > 0 {
        let rest = body.skip(1);
        assert(body =~= seq![body[0]] + rest);
        lemma_as_markup_of_two(seq![body[0]], rest);
        lemma_as_markup_of_one(body[0]);
        lemma_the_escape_is_plain_and_reads_back(rest);
        lemma_an_escaped_character_reads(body[0], spec_as_markup(rest));
        lemma_an_escaped_character_is_plain(body[0], spec_as_markup(rest));
    }
}

/// NT-26. What follows the first `n` characters of a text without tags is
/// one too.
proof fn lemma_plain_after(markup: Seq<char>, n: int)
    requires
        spec_plain_markup(markup),
        0 <= n <= markup.len(),
    ensures
        spec_plain_markup(markup.skip(n)),
{
    lemma_entities();
    let rest = markup.skip(n);
    assert forall|i: int| 0 <= i < rest.len() && #[trigger] rest[i] == '&' implies spec_stands_at(
        rest,
        i,
        "&amp;"@,
    ) || spec_stands_at(rest, i, "&lt;"@) || spec_stands_at(rest, i, "&gt;"@) by {
        if i + 5 <= rest.len() {
            assert(rest.subrange(i, i + 5) =~= markup.subrange(i + n, i + n + 5));
        }
        if i + 4 <= rest.len() {
            assert(rest.subrange(i, i + 4) =~= markup.subrange(i + n, i + n + 4));
        }
    }
}

/// A sync has completed after the first `n` things heard exactly when one
/// of them is a state that follows a completed sync (NT-10).
proof fn lemma_synced_after_a_state(run: Seq<Passed>, n: nat)
    requires
        n <= run.len(),
    ensures
        spec_session_run(run, n) <==> exists|j: int|
            0 <= j < n && (#[trigger] run[j] matches Passed::State(state) && spec_follows_a_sync(
                state,
            )),
    decreases n,
{
    if n > 0 {
        lemma_synced_after_a_state(run, (n - 1) as nat);
        if spec_session_run(run, n) && !spec_session_run(run, (n - 1) as nat) {
            assert(run[n - 1] matches Passed::State(state) && spec_follows_a_sync(state));
        }
    }
}

/// NT-10. Nothing before the first completed sync: in any run of things
/// heard from a session's start, an event is reported only when a state
/// that follows a completed sync (`SettingUp`, `Recovering` or `Running`)
/// was heard before it, and every timeline event heard after such a state
/// is reported. `Init`, `Error` and `Terminated` open nothing.
pub proof fn lemma_nt10_nothing_before_the_first_completed_sync(run: Seq<Passed>, i: int)
    requires
        0 <= i < run.len(),
    ensures
        spec_reports(spec_session_run(run, i as nat), run[i]) <==> run[i] == Passed::Flagged(
            FlaggedAs::Sync,
        ) && exists|j: int|
            0 <= j < i && (#[trigger] run[j] matches Passed::State(state) && (state is SettingUp
                || state is Recovering || state is Running)),
        !spec_session_run(run, 0),
        forall|state: ListState| #[trigger]
            spec_follows_a_sync(state) <==> state is SettingUp || state is Recovering
                || state is Running,
{
    lemma_synced_after_a_state(run, i as nat);
}

/// NT-16. Nothing more than five minutes older than the session's start
/// (D65, D69): an event counts as not too old exactly when the session's
/// start and the event's time are both known and the event's is not more
/// than five minutes, 300,000 milliseconds, before the start. So an event
/// dated more than five minutes before the start is held back, as is one
/// whose time cannot be read and every event of a session whose start is not
/// known. An event dated exactly five minutes before the start is not held
/// back, nor is one dated at the start or after it, the future included. An
/// event that is not too old stays so at every later time it could carry.
pub proof fn lemma_nt16_nothing_more_than_five_minutes_older(
    started: Option<u64>,
    sent: Option<u64>,
)
    ensures
        START_ALLOWANCE_MS == 5 * 60 * 1000,
        spec_not_too_old(started, sent) <==> (started matches Some(start) && sent matches Some(at)
            && start - at <= 300_000),
        !spec_not_too_old(None, sent),
        !spec_not_too_old(started, None),
        forall|start: u64, at: u64|
            start - at > 300_000 ==> !#[trigger] spec_not_too_old(Some(start), Some(at)),
        forall|start: u64, at: u64|
            start - at <= 300_000 ==> #[trigger] spec_not_too_old(Some(start), Some(at)),
        forall|start: u64, at: u64|
            at >= start ==> #[trigger] spec_not_too_old(Some(start), Some(at)),
        forall|start: u64, at: u64|
            start - at == 300_000 ==> #[trigger] spec_not_too_old(Some(start), Some(at)),
        forall|start: u64, at: u64|
            start - at == 300_001 ==> !#[trigger] spec_not_too_old(Some(start), Some(at)),
        forall|start: u64, at: u64, later: u64|
            at <= later && #[trigger] spec_not_too_old(Some(start), Some(at))
                ==> #[trigger] spec_not_too_old(Some(start), Some(later)),
{
}

/// NT-10, NT-14, NT-16. What a session reports: in any run of things heard
/// from a session's start, the thing heard at `i`, sent at `sent`, is
/// reported exactly when it is a timeline event, a state that follows a
/// completed sync was heard before it, and it is not more than five minutes
/// older than the session's start. NT-16 only takes away from what NT-10 and
/// NT-14 report.
pub proof fn lemma_nt16_a_session_reports(
    run: Seq<Passed>,
    started: Option<u64>,
    sent: Option<u64>,
    i: int,
)
    requires
        0 <= i < run.len(),
    ensures
        spec_reports(spec_session_run(run, i as nat), run[i]) && spec_not_too_old(started, sent)
            <==> run[i] == Passed::Flagged(FlaggedAs::Sync) && (exists|j: int|
            0 <= j < i && (#[trigger] run[j] matches Passed::State(state) && (state is SettingUp
                || state is Recovering || state is Running))) && (started matches Some(start)
            && sent matches Some(at) && start - at <= 300_000),
{
    lemma_nt10_nothing_before_the_first_completed_sync(run, i);
}

/// NT-27. When a session asks for what was missed: after the first `n` of
/// any run of things heard from its start, exactly where the room's part of
/// the answer was cut short, a state that follows a completed sync was among
/// them, the newest event was not heard of before and is not more than five
/// minutes older than the session's start, another event of the room was
/// heard of, the room is not known to be muted,
/// and no request failed since. That is where the newest event would itself
/// be reported if it were flagged then (NT-10, NT-14, NT-16), in a part cut
/// short, with a new event, in a room heard of and not known to be muted and with no
/// request failed.
pub proof fn lemma_nt27_a_session_asks(
    run: Seq<Passed>,
    n: nat,
    started: Option<u64>,
    facts: GapFacts,
)
    requires
        n <= run.len(),
    ensures
        spec_asks_for_missed(spec_session_run(run, n), started, facts) <==> facts.cut
            && !facts.newest_known && facts.room_known && !facts.failed_since && !(
        facts.muted matches Some(on) && on) && (exists|j: int|
            0 <= j < n && (#[trigger] run[j] matches Passed::State(state) && (state is SettingUp
                || state is Recovering || state is Running))) && (started matches Some(start)
            && facts.newest_sent matches Some(at) && start - at <= 300_000),
        spec_asks_for_missed(spec_session_run(run, n), started, facts) <==> facts.cut
            && !facts.newest_known && facts.room_known && !facts.failed_since && facts.muted
            != Some(true) && spec_reports(
            spec_session_run(run, n),
            Passed::Flagged(FlaggedAs::Sync),
        ) && spec_not_too_old(started, facts.newest_sent),
{
    lemma_synced_after_a_state(run, n);
}

/// NT-27. What each fact alone does, whatever the others are: a mute that is
/// not known answers as a room that is not muted, and a room known to be
/// muted, a room not heard of before, a newest event heard of before, a request that failed since and a
/// part that was not cut short each ask nothing.
pub proof fn lemma_nt27_each_fact_alone(synced: bool, started: Option<u64>, facts: GapFacts)
    ensures
        spec_asks_for_missed(synced, started, GapFacts { muted: None, ..facts })
            == spec_asks_for_missed(synced, started, GapFacts { muted: Some(false), ..facts }),
        !spec_asks_for_missed(synced, started, GapFacts { muted: Some(true), ..facts }),
        !spec_asks_for_missed(synced, started, GapFacts { newest_known: true, ..facts }),
        !spec_asks_for_missed(synced, started, GapFacts { room_known: false, ..facts }),
        !spec_asks_for_missed(synced, started, GapFacts { failed_since: true, ..facts }),
        !spec_asks_for_missed(synced, started, GapFacts { cut: false, ..facts }),
{
}

/// What the first `n` events give (NT-28): the places of those not known, each
/// of them, strictly falling.
proof fn lemma_missed_before(fetched: Seq<FetchedEvent>, n: nat)
    requires
        n <= fetched.len(),
    ensures
        forall|i: int|
            0 <= i < spec_missed_before(fetched, n).len() ==> 0 <= #[trigger] spec_missed_before(
                fetched,
                n,
            )[i] < n && !fetched[spec_missed_before(fetched, n)[i]].known,
        forall|p: int|
            0 <= p < n && !(#[trigger] fetched[p]).known ==> exists|i: int|
                0 <= i < spec_missed_before(fetched, n).len() && #[trigger] spec_missed_before(
                    fetched,
                    n,
                )[i] == p,
        forall|i: int, j: int|
            0 <= i < j < spec_missed_before(fetched, n).len() ==> #[trigger] spec_missed_before(
                fetched,
                n,
            )[i] > #[trigger] spec_missed_before(fetched, n)[j],
    decreases n,
{
    if n > 0 {
        let newer = spec_missed_before(fetched, (n - 1) as nat);
        let places = spec_missed_before(fetched, n);
        lemma_missed_before(fetched, (n - 1) as nat);
        if !fetched[n - 1].known {
            assert(places[0] == n - 1);
            assert(forall|i: int| 0 <= i < newer.len() ==> #[trigger] newer[i] == places[i + 1]);
        }
    }
}

/// What the first `n` events give (NT-28) reads whether each is known, and
/// nothing else of them.
proof fn lemma_missed_reads_known(a: Seq<FetchedEvent>, b: Seq<FetchedEvent>, n: nat)
    requires
        n <= a.len(),
        n <= b.len(),
        forall|i: int| 0 <= i < n ==> (#[trigger] a[i]).known == b[i].known,
    ensures
        spec_missed_before(a, n) == spec_missed_before(b, n),
    decreases n,
{
    if n > 0 {
        lemma_missed_reads_known(a, b, (n - 1) as nat);
    }
}

/// What a batch and the first `n` events of the one behind it give (NT-28).
proof fn lemma_missed_behind(newer: Seq<FetchedEvent>, older: Seq<FetchedEvent>, n: nat)
    requires
        n <= older.len(),
    ensures
        spec_missed_before(newer + older, newer.len() + n) == spec_missed_before(
            older,
            n,
        ).map_values(|p: int| newer.len() + p) + spec_missed(newer),
    decreases n,
{
    if n == 0 {
        lemma_missed_reads_known(newer + older, newer, newer.len());
    } else {
        lemma_missed_behind(newer, older, (n - 1) as nat);
    }
}

/// NT-28. What was missed, place by place: the place `p` is in the answer
/// exactly when the event there is not known, whatever the others are, and
/// the places fall from one to the next, so that none is there twice and an
/// older event comes before a newer one.
pub proof fn lemma_nt28_exactly_what_is_not_known(fetched: Seq<FetchedEvent>, p: int)
    ensures
        spec_missed(fetched).contains(p) <==> 0 <= p < fetched.len() && !fetched[p].known,
        forall|i: int, j: int|
            0 <= i < j < spec_missed(fetched).len() ==> #[trigger] spec_missed(fetched)[i]
                > #[trigger] spec_missed(fetched)[j],
{
    lemma_missed_before(fetched, fetched.len());
}

/// NT-28. A known event hides no other: whether the event at `i` is known
/// decides over the place `i` alone, before it and behind it alike.
pub proof fn lemma_nt28_a_known_event_hides_no_other(
    fetched: Seq<FetchedEvent>,
    i: int,
    known: bool,
    p: int,
)
    requires
        0 <= i < fetched.len(),
        p != i,
    ensures
        spec_missed(fetched.update(i, FetchedEvent { known, ..fetched[i] })).contains(p)
            <==> spec_missed(fetched).contains(p),
{
    lemma_nt28_exactly_what_is_not_known(fetched, p);
    lemma_nt28_exactly_what_is_not_known(
        fetched.update(i, FetchedEvent { known, ..fetched[i] }),
        p,
    );
}

/// NT-28. Where a gap is cut into batches changes nothing: what was missed in
/// two batches put together is what was missed in the older one, its places
/// behind the newer one's, and then what was missed in the newer one.
pub proof fn lemma_nt28_batches_put_together(newer: Seq<FetchedEvent>, older: Seq<FetchedEvent>)
    ensures
        spec_missed(newer + older) == spec_missed(older).map_values(|p: int| newer.len() + p)
            + spec_missed(newer),
{
    lemma_missed_behind(newer, older, older.len());
}

/// NT-28. A date changes nothing: of two runs of events that differ only in
/// when their events say they were sent, the same places were missed.
pub proof fn lemma_nt28_a_date_changes_nothing(fetched: Seq<FetchedEvent>, other: Seq<FetchedEvent>)
    requires
        fetched.len() == other.len(),
        forall|i: int| 0 <= i < fetched.len() ==> (#[trigger] fetched[i]).known == other[i].known,
    ensures
        spec_missed(fetched) == spec_missed(other),
{
    lemma_missed_reads_known(fetched, other, fetched.len());
}

/// NT-29. One event's date does not end the search: in a batch whose event
/// at `j` is not too old, the event at `i` may carry any date, or none, and
/// the answer is the same. It is then to ask again exactly where the room's
/// start was not reached, fewer than three requests were made and the last
/// event is not known.
pub proof fn lemma_nt29_an_old_date_does_not_end_the_search(
    started: Option<u64>,
    batch: Seq<FetchedEvent>,
    i: int,
    sent: Option<u64>,
    j: int,
    requests: int,
    start_reached: bool,
)
    requires
        0 <= i < batch.len(),
        0 <= j < batch.len(),
        i != j,
        spec_not_too_old(started, batch[j].sent),
    ensures
        spec_asks_again(
            started,
            batch.update(i, FetchedEvent { sent, ..batch[i] }),
            requests,
            start_reached,
        ) == spec_asks_again(started, batch, requests, start_reached),
        spec_asks_again(started, batch, requests, start_reached) <==> !start_reached && requests < 3
            && !batch[batch.len() - 1].known,
{
    let dated = batch.update(i, FetchedEvent { sent, ..batch[i] });
    assert(dated[j] == batch[j]);
}

/// NT-29. A known event ends the search only as the last of its batch, the
/// oldest: whether any other event is known changes nothing, and a batch
/// whose last event is known is the last one asked for.
pub proof fn lemma_nt29_only_the_oldest_event_ends_the_search(
    started: Option<u64>,
    batch: Seq<FetchedEvent>,
    i: int,
    known: bool,
    requests: int,
    start_reached: bool,
)
    requires
        0 <= i < batch.len(),
    ensures
        i < batch.len() - 1 ==> spec_asks_again(
            started,
            batch.update(i, FetchedEvent { known, ..batch[i] }),
            requests,
            start_reached,
        ) == spec_asks_again(started, batch, requests, start_reached),
        i == batch.len() - 1 && batch[i].known ==> !spec_asks_again(
            started,
            batch,
            requests,
            start_reached,
        ),
{
    let marked = batch.update(i, FetchedEvent { known, ..batch[i] });
    assert(forall|k: int| 0 <= k < batch.len() ==> (#[trigger] batch[k]).sent == marked[k].sent);
}

/// NT-29. A gap takes three requests at most. `batches` holds what the
/// requests for one gap brought, in the order made, and `starts` whether
/// each reached the room's start. Each but the last said to ask again. Then
/// there are at most three, and none but the last reached the start or ended
/// with a known event.
pub proof fn lemma_nt29_three_requests_at_most(
    started: Option<u64>,
    batches: Seq<Seq<FetchedEvent>>,
    starts: Seq<bool>,
)
    requires
        starts.len() == batches.len(),
        forall|j: int|
            0 <= j < batches.len() - 1 ==> spec_asks_again(
                started,
                #[trigger] batches[j],
                j + 1,
                starts[j],
            ),
    ensures
        batches.len() <= 3,
        forall|j: int|
            0 <= j < batches.len() - 1 ==> !starts[j] && ((#[trigger] batches[j]).len() > 0
                ==> !batches[j][batches[j].len() - 1].known),
{
    if batches.len() > 3 {
        assert(spec_asks_again(started, batches[2], 3, starts[2]));
    }
}

/// NT-27 in values, for a session that started at 1,000,000. An event sent at
/// 700,000 is the oldest that is not too old.
pub proof fn lemma_nt27_in_values()
    ensures
        ({
            let start = Some(1_000_000u64);
            let gap = GapFacts {
                cut: true,
                newest_sent: Some(1_000_500),
                newest_known: false,
                room_known: true,
                muted: Some(false),
                failed_since: false,
            };
            &&& spec_asks_for_missed(true, start, gap)
            &&& spec_asks_for_missed(true, start, GapFacts { muted: None, ..gap })
            &&& !spec_asks_for_missed(true, start, GapFacts { muted: Some(true), ..gap })
            &&& !spec_asks_for_missed(true, start, GapFacts { newest_known: true, ..gap })
            &&& !spec_asks_for_missed(true, start, GapFacts { room_known: false, ..gap })
            &&& !spec_asks_for_missed(true, start, GapFacts { failed_since: true, ..gap })
            &&& !spec_asks_for_missed(true, start, GapFacts { cut: false, ..gap })
            &&& spec_asks_for_missed(true, start, GapFacts { newest_sent: Some(700_000), ..gap })
            &&& !spec_asks_for_missed(true, start, GapFacts { newest_sent: Some(699_999), ..gap })
            &&& !spec_asks_for_missed(true, start, GapFacts { newest_sent: None, ..gap })
            &&& !spec_asks_for_missed(true, None, gap)
            &&& !spec_asks_for_missed(false, start, gap)
        }),
{
}

/// NT-28 in values. Of two events not known, a known one, three not known and
/// a known one, newest first, the five not known were missed, the oldest
/// first: a known event does not end the taking. A date changes nothing, and
/// where nothing is known everything was missed.
pub proof fn lemma_nt28_in_values()
    ensures
        ({
            let new = FetchedEvent { known: false, sent: Some(1_000_500) };
            let old = FetchedEvent { known: false, sent: Some(5) };
            let undated = FetchedEvent { known: false, sent: None };
            let known = FetchedEvent { known: true, sent: Some(1_000_400) };
            &&& spec_missed(seq![new, new, known, new, new, new, known]) == seq![5int, 4, 3, 1, 0]
            &&& spec_missed(seq![new, old, known, undated]) == seq![3int, 1, 0]
            &&& spec_missed(seq![known, new]) == seq![1int]
            &&& spec_missed(seq![old, undated, new]) == seq![2int, 1, 0]
            &&& spec_missed(seq![known, known]) == Seq::<int>::empty()
            &&& spec_missed(Seq::empty()) == Seq::<int>::empty()
        }),
{
    reveal_with_fuel(spec_missed_before, 8);
}

/// NT-29 in values, for a session that started at 1,000,000. An empty batch
/// asks again after the first request and the second, and not after the third
/// or at the room's start. A known event ends the search as the last of its
/// batch and not before it. A batch of old dates ends it, and one event that
/// is not too old, a known one too, keeps it going.
pub proof fn lemma_nt29_in_values()
    ensures
        GAP_REQUESTS == 3,
        GAP_EVENTS == 30,
        ({
            let start = Some(1_000_000u64);
            let new = FetchedEvent { known: false, sent: Some(1_000_500) };
            let edge = FetchedEvent { known: false, sent: Some(700_000) };
            let past = FetchedEvent { known: false, sent: Some(699_999) };
            let old = FetchedEvent { known: false, sent: Some(5) };
            let undated = FetchedEvent { known: false, sent: None };
            let known = FetchedEvent { known: true, sent: Some(1_000_400) };
            let missed = seq![new, undated, old];
            &&& spec_asks_again(start, missed, 1, false)
            &&& spec_asks_again(start, missed, 2, false)
            &&& !spec_asks_again(start, missed, 3, false)
            &&& !spec_asks_again(start, missed, 1, true)
            &&& !spec_asks_again(None, missed, 1, false)
            &&& spec_asks_again(start, Seq::empty(), 1, false)
            &&& spec_asks_again(start, Seq::empty(), 2, false)
            &&& !spec_asks_again(start, Seq::empty(), 3, false)
            &&& !spec_asks_again(start, Seq::empty(), 1, true)
            &&& spec_asks_again(start, seq![new, known, new], 1, false)
            &&& spec_asks_again(start, seq![known, old], 1, false)
            &&& !spec_asks_again(start, seq![new, known], 1, false)
            &&& spec_asks_again(start, seq![edge], 1, false)
            &&& !spec_asks_again(start, seq![past], 1, false)
            &&& !spec_asks_again(start, seq![old, undated], 1, false)
        }),
{
}

/// NT-20. The mute as read: a value read is the mute, for the
/// notification and for the badge alike, and an absent setting is its
/// default, not muted. A failed read gives the notification path nothing,
/// so no notification is shown, and counts as not muted for the badge, so
/// no highlight is hidden.
pub proof fn lemma_nt20_the_mute_as_read(value: bool)
    ensures
        spec_read(Read::Value(value), false) == Some(value),
        spec_read(Read::<bool>::Absent, false) == Some(false),
        spec_read(Read::<bool>::Failed, false) == None::<bool>,
        spec_muted_for_badge(Read::Value(value)) == value,
        !spec_muted_for_badge(Read::<bool>::Absent),
        !spec_muted_for_badge(Read::<bool>::Failed),
{
}

/// NT-14. Only a timeline event is reported: an invite's stripped state is
/// reported in no session, and a state of the room list is never an event.
pub proof fn lemma_nt14_an_invite_is_not_reported(synced: bool, state: ListState)
    ensures
        !spec_reports(synced, Passed::Flagged(FlaggedAs::Stripped)),
        !spec_reports(synced, Passed::State(state)),
        spec_reports(synced, Passed::Flagged(FlaggedAs::Sync)) <==> synced,
{
}

/// NT-11. A room whose encryption state is not known is read as an
/// encrypted room: it counts as encrypted, and the notification of an event
/// of a room that counts as encrypted carries the fixed text at every
/// content level unless the context's `notifications.show_encrypted_text`
/// is on (NT-21). Until 2026-12-12 the lemma was
/// `lemma_nt11_an_unknown_room_shows_no_text`, and held without the setting.
pub proof fn lemma_nt11_an_unknown_room_counts_as_encrypted(
    ev: EventModel,
    s: NotifySettings,
    already: Seq<Shown>,
    state: RoomEncryption,
)
    requires
        ev.encrypted == spec_counts_as_encrypted(state),
    ensures
        spec_counts_as_encrypted(RoomEncryption::Unknown),
        spec_counts_as_encrypted(RoomEncryption::Encrypted),
        !spec_counts_as_encrypted(RoomEncryption::NotEncrypted),
        !(state is NotEncrypted) && !s.encrypted_text ==> spec_notification(ev, s, already).text
            == spec_fixed_text(),
        forall|level: ContentLevel|
            !#[trigger] spec_shows_body(
                level,
                spec_counts_as_encrypted(RoomEncryption::Unknown),
                false,
            ),
{
    lemma_nt2_content(ev, s, already);
}

/// NT-12, NT-23. Reading the settings: a failed read gives nothing; a value
/// read is used as read; an absent setting takes its registered default,
/// which for the content level is the least revealing one, for the text of
/// an encrypted room is shown, and for the room's name is not shown.
pub proof fn lemma_nt12_a_setting_as_read(reads: NotifyReads, muted: bool, do_not_disturb: bool)
    ensures
        forall|read: Read<bool>, default: bool|
            (#[trigger] spec_read(read, default)) == (match read {
                Read::Value(value) => Some(value),
                Read::Failed => None::<bool>,
                Read::Absent => Some(default),
            }),
        reads.enabled is Failed || reads.content is Failed || reads.images is Failed
            || reads.show_account is Failed || reads.from_own_accounts is Failed
            || reads.threads_notify is Failed || reads.encrypted_text is Failed
            || reads.show_room is Failed ==> spec_settings_as_read(
            reads,
            muted,
            do_not_disturb,
        ) is None,
        reads.enabled is Absent && reads.content is Absent && reads.images is Absent
            && reads.show_account is Absent && reads.from_own_accounts is Absent
            && reads.threads_notify is Absent && reads.encrypted_text is Absent
            && reads.show_room is Absent ==> spec_settings_as_read(reads, muted, do_not_disturb)
            == Some(
            AsRead {
                settings: NotifySettings {
                    enabled: true,
                    content: ContentLevel::Generic,
                    images: false,
                    show_account: true,
                    from_own_accounts: false,
                    encrypted_text: true,
                    show_room: false,
                    muted,
                    do_not_disturb,
                },
                threads_notify: ThreadNotify::Subscribed,
            },
        ),
{
}

/// NT-23. The two settings of NT-21 and NT-22 as they were read, as a
/// relation between reads that differ in those two alone. Whether anything
/// is answered does not turn on their values. A value read is the value
/// used, and nothing to read gives the defaults, the text of an encrypted
/// room shown and the room not named. Nothing else of the answer changes
/// with them. And a failed read of either gives nothing.
pub proof fn lemma_nt23_the_two_settings_as_read(
    reads: NotifyReads,
    muted: bool,
    do_not_disturb: bool,
    text: bool,
    room: bool,
)
    ensures
        ({
            let read = spec_settings_as_read(
                NotifyReads {
                    encrypted_text: Read::Value(text),
                    show_room: Read::Value(room),
                    ..reads
                },
                muted,
                do_not_disturb,
            );
            let unset = spec_settings_as_read(
                NotifyReads { encrypted_text: Read::Absent, show_room: Read::Absent, ..reads },
                muted,
                do_not_disturb,
            );
            &&& read is Some <==> unset is Some
            &&& unset matches Some(b) ==> b.settings.encrypted_text && !b.settings.show_room
            &&& read matches Some(a) ==> (unset matches Some(b) ==> a == AsRead {
                settings: NotifySettings { encrypted_text: text, show_room: room, ..b.settings },
                threads_notify: b.threads_notify,
            })
        }),
        spec_settings_as_read(
            NotifyReads { encrypted_text: Read::Failed, ..reads },
            muted,
            do_not_disturb,
        ) is None,
        spec_settings_as_read(
            NotifyReads { show_room: Read::Failed, ..reads },
            muted,
            do_not_disturb,
        ) is None,
{
}

/// NT-24. The title with a room, in cases and in values. Without a room it
/// is the labels joined, as NT-15 has it. A room with no label shown is the
/// whole title, and a room behind labels follows them, a colon and a space.
/// So two labels "work" and "home" and the room "Den" give
/// "work, home: Den", and the room alone gives "Den".
pub proof fn lemma_nt24_the_title_with_a_room(labels: Seq<Seq<char>>, name: Seq<char>)
    ensures
        spec_title(labels, None) == spec_joined(labels),
        spec_title(Seq::empty(), Some(name)) == name,
        labels.len() > 0 ==> spec_title(labels, Some(name)) == spec_joined(labels) + ": "@ + name,
        spec_title(seq!["work"@, "home"@], Some("Den"@)) == "work, home: Den"@,
        spec_title(Seq::empty(), Some("Den"@)) == "Den"@,
        spec_title(seq!["work"@], None) == "work"@,
{
    let two = seq!["work"@, "home"@];
    assert(two.drop_last() =~= seq!["work"@]);
    assert(spec_joined(seq!["work"@]) == "work"@);
    assert(two.last() == "home"@);
    assert(spec_joined(two) == spec_joined(two.drop_last()) + ", "@ + two.last());
    reveal_strlit("work");
    reveal_strlit("home");
    reveal_strlit(", ");
    reveal_strlit(": ");
    reveal_strlit("Den");
    reveal_strlit("work, home: Den");
    assert(spec_joined(two) == "work"@ + ", "@ + "home"@);
    assert("work"@ + ", "@ + "home"@ + ": "@ + "Den"@ =~= "work, home: Den"@);
}

/// NT-26. The escape is the only one: a text without a tag and without
/// another entity than the three, that reads as the body, is the escape of
/// the body. So nothing the escape adds or leaves is a matter of taste.
pub proof fn lemma_nt26_the_escape_is_the_only_one(body: Seq<char>, markup: Seq<char>)
    requires
        spec_plain_markup(markup),
        spec_read_as_markup(markup) == body,
    ensures
        markup == spec_as_markup(body),
    decreases markup.len(),
{
    if markup.len() > 0 {
        lemma_entities();
        let (c, n) = if spec_stands_at(markup, 0, "&amp;"@) {
            ('&', 5int)
        } else if spec_stands_at(markup, 0, "&lt;"@) {
            ('<', 4int)
        } else if spec_stands_at(markup, 0, "&gt;"@) {
            ('>', 4int)
        } else {
            (markup[0], 1int)
        };
        let rest = markup.skip(n);
        lemma_plain_after(markup, n);
        lemma_nt26_the_escape_is_the_only_one(spec_read_as_markup(rest), rest);
        lemma_as_markup_of_two(seq![c], spec_read_as_markup(rest));
        lemma_as_markup_of_one(c);
    }
}

/// NT-26. The escape of a link, in values. It and the three after it are
/// lemmas of their own, since one that unfolds all four values exceeds the
/// solver's limit.
proof fn lemma_a_link_in_values()
    ensures
        spec_as_markup("<a href=\"x\">Hi</a>"@) == "&lt;a href=\"x\"&gt;Hi&lt;/a&gt;"@,
{
    reveal_strlit("<a href=\"x\">Hi</a>");
    reveal_strlit("&lt;a href=\"x\"&gt;Hi&lt;/a&gt;");
    reveal_with_fuel(spec_as_markup, 19);
}

/// NT-26. The escape of an image, in values.
proof fn lemma_an_image_in_values()
    ensures
        spec_as_markup("<img src='x'/>"@) == "&lt;img src='x'/&gt;"@,
{
    reveal_strlit("<img src='x'/>");
    reveal_strlit("&lt;img src='x'/&gt;");
    reveal_with_fuel(spec_as_markup, 15);
}

/// NT-26. The escape of a text that holds an entity, in values.
proof fn lemma_an_entity_in_values()
    ensures
        spec_as_markup("&lt;b&gt;"@) == "&amp;lt;b&amp;gt;"@,
{
    reveal_strlit("&lt;b&gt;");
    reveal_strlit("&amp;lt;b&amp;gt;");
    reveal_with_fuel(spec_as_markup, 10);
}

/// NT-26. The escape of a name and a text, in values.
proof fn lemma_a_name_and_a_text_in_values()
    ensures
        spec_as_markup("A&B: 1 < 2"@) == "A&amp;B: 1 &lt; 2"@,
{
    reveal_strlit("A&B: 1 < 2");
    reveal_strlit("A&amp;B: 1 &lt; 2");
    reveal_with_fuel(spec_as_markup, 11);
}

/// NT-26. Bodies in values: a link and an image as another person could
/// write them, a text that holds an entity already, a name and a text with
/// `&` and `<`, and a text with none of the three, quotes and a line break
/// among it.
pub proof fn lemma_nt26_bodies_in_values()
    ensures
        spec_as_markup("<a href=\"x\">Hi</a>"@) == "&lt;a href=\"x\"&gt;Hi&lt;/a&gt;"@,
        spec_as_markup("<img src='x'/>"@) == "&lt;img src='x'/&gt;"@,
        spec_as_markup("&lt;b&gt;"@) == "&amp;lt;b&amp;gt;"@,
        spec_as_markup("A&B: 1 < 2"@) == "A&amp;B: 1 &lt; 2"@,
        spec_as_markup("\"It's\n fine\""@) == "\"It's\n fine\""@,
        spec_as_markup(""@) == ""@,
{
    lemma_a_link_in_values();
    lemma_an_image_in_values();
    lemma_an_entity_in_values();
    lemma_a_name_and_a_text_in_values();
    reveal_strlit("\"It's\n fine\"");
    lemma_nothing_to_escape("\"It's\n fine\""@);
    reveal_strlit("");
}

/// NT-13. The thread rules apply to replies in threads only, the room's
/// own answer decides when it is known, and the account's stands in when it
/// is not.
pub proof fn lemma_nt13_the_rooms_answer_decides_when_known(
    in_thread: bool,
    active: bool,
    account_active: bool,
)
    ensures
        !spec_thread_rules_apply(false, Some(active), account_active),
        !spec_thread_rules_apply(false, None, account_active),
        spec_thread_rules_apply(in_thread, Some(active), account_active) <==> in_thread && active,
        spec_thread_rules_apply(in_thread, None, account_active) <==> in_thread && account_active,
{
}

/// NT-15. What is posted: joining adds one name and its separator at a
/// time; a title shows one name for each account named with `label` that
/// the shell has a name for, so none for an account named without; and the
/// body is the text alone exactly when no sender is named.
pub proof fn lemma_nt15_what_is_posted(
    accounts: Seq<Named>,
    labels: Seq<Option<Seq<char>>>,
    parts: Seq<Seq<char>>,
    part: Seq<char>,
    name: Seq<char>,
    text: Seq<char>,
)
    ensures
        spec_joined(Seq::empty()) == Seq::<char>::empty(),
        spec_joined(seq![part]) == part,
        parts.len() > 0 ==> spec_joined(parts.push(part)) == spec_joined(parts) + ", "@ + part,
        spec_title_labels(accounts, labels, accounts.len()).len() <= accounts.len(),
        (forall|i: int| 0 <= i < accounts.len() ==> !(#[trigger] accounts[i]).label)
            ==> spec_title_labels(accounts, labels, accounts.len()).len() == 0,
        spec_body(None, text) == text,
        spec_body(Some(name), text) == name + ": "@ + text,
{
    assert(parts.push(part).drop_last() == parts);
    lemma_title_shows_labelled_accounts(accounts, labels, accounts.len());
}

/// A title shows at most one name an account, and none where no account
/// is named with `label` (NT-15).
proof fn lemma_title_shows_labelled_accounts(
    accounts: Seq<Named>,
    labels: Seq<Option<Seq<char>>>,
    n: nat,
)
    requires
        n <= accounts.len(),
    ensures
        spec_title_labels(accounts, labels, n).len() <= n,
        (forall|i: int| 0 <= i < n ==> !(#[trigger] accounts[i]).label) ==> spec_title_labels(
            accounts,
            labels,
            n,
        ).len() == 0,
    decreases n,
{
    if n > 0 {
        lemma_title_shows_labelled_accounts(accounts, labels, (n - 1) as nat);
    }
}

/// NT-15. Each account's own flag decides whether its name is in the title,
/// whatever the others' say. `other` differs from `labels` in the name of
/// account `i` alone. Where that account is named without `label`, the two
/// give one title, so the name of an account that hides it reaches no title.
/// Where it is named with `label` and has a name, the title shows it.
pub proof fn lemma_nt15_each_accounts_own_flag_decides(
    accounts: Seq<Named>,
    labels: Seq<Option<Seq<char>>>,
    other: Seq<Option<Seq<char>>>,
    i: int,
)
    requires
        0 <= i < accounts.len(),
        labels.len() == accounts.len(),
        other.len() == accounts.len(),
        forall|j: int| 0 <= j < labels.len() && j != i ==> labels[j] == other[j],
    ensures
        !accounts[i].label ==> spec_title_labels(accounts, labels, accounts.len())
            == spec_title_labels(accounts, other, accounts.len()),
        accounts[i].label && labels[i] is Some ==> spec_title_labels(
            accounts,
            labels,
            accounts.len(),
        ).contains(labels[i]->0),
{
    lemma_only_shown_names_are_read(accounts, labels, other, accounts.len());
    if accounts[i].label && labels[i] is Some {
        lemma_a_labelled_name_is_shown(accounts, labels, i, accounts.len());
    }
}

/// Two lists of names give one title over the first `n` accounts where they
/// have the same name for each account named with `label` (NT-15).
proof fn lemma_only_shown_names_are_read(
    accounts: Seq<Named>,
    labels: Seq<Option<Seq<char>>>,
    other: Seq<Option<Seq<char>>>,
    n: nat,
)
    requires
        n <= accounts.len(),
        labels.len() == other.len(),
    ensures
        (forall|j: int|
            0 <= j < n && j < labels.len() && (#[trigger] accounts[j]).label ==> labels[j]
                == other[j]) ==> spec_title_labels(accounts, labels, n) == spec_title_labels(
            accounts,
            other,
            n,
        ),
    decreases n,
{
    if n > 0 {
        lemma_only_shown_names_are_read(accounts, labels, other, (n - 1) as nat);
    }
}

/// The name of an account named with `label` is among those shown over any
/// first `n` accounts that hold it (NT-15).
proof fn lemma_a_labelled_name_is_shown(
    accounts: Seq<Named>,
    labels: Seq<Option<Seq<char>>>,
    i: int,
    n: nat,
)
    requires
        0 <= i < n <= accounts.len(),
        i < labels.len(),
        accounts[i].label,
        labels[i] is Some,
    ensures
        spec_title_labels(accounts, labels, n).contains(labels[i]->0),
    decreases n,
{
    let shown = spec_title_labels(accounts, labels, n);
    let before = spec_title_labels(accounts, labels, (n - 1) as nat);
    if i == n - 1 {
        assert(shown[before.len() as int] == labels[i]->0);
    } else {
        lemma_a_labelled_name_is_shown(accounts, labels, i, (n - 1) as nat);
        let at = choose|at: int| 0 <= at < before.len() && before[at] == labels[i]->0;
        assert(shown[at] == labels[i]->0);
    }
}

/// NT-25. A title holds no user ID but that of an account that stands alone
/// in it, and only on the desktop. Two windows that have the same labels for
/// the accounts, and any user IDs, give one title wherever the notification
/// names several accounts, and one for kyubi's own reading always.
pub proof fn lemma_nt25_a_shared_title_reads_no_user_id(
    accounts: Seq<Named>,
    names: Seq<NamesModel>,
    other: Seq<NamesModel>,
    reader: TitleReader,
)
    requires
        names.len() == other.len(),
        forall|i: int| 0 <= i < names.len() ==> (#[trigger] names[i]).label == other[i].label,
        accounts.len() > 1 || reader is Snapshot,
    ensures
        spec_title_labels(accounts, spec_names_for(reader, accounts.len(), names), accounts.len())
            == spec_title_labels(
            accounts,
            spec_names_for(reader, accounts.len(), other),
            accounts.len(),
        ),
{
    assert(spec_names_for(reader, accounts.len(), names) =~= spec_names_for(
        reader,
        accounts.len(),
        other,
    ));
}

/// NT-15, NT-24, NT-25 in values, for the accounts `@a:x` and `@b:y`,
/// labelled "Account 1" and "Account 2". Alone on the desktop the first is
/// "@a:x", and in a snapshot "Account 1"; the two together are "Account 1,
/// Account 2" for either; with the second hiding its name the title is
/// "Account 1", and with the first hiding it "Account 2". Hidden alone, the
/// title is empty, or the room's name. While its user ID is not known, the
/// first alone is "Account 1" on the desktop too.
pub proof fn lemma_nt25_titles_in_values(a: Named, b: Named)
    requires
        a.label,
        b.label,
    ensures
        ({
            let first = NamesModel { drawn: Some("@a:x"@), label: Some("Account 1"@) };
            let second = NamesModel { drawn: Some("@b:y"@), label: Some("Account 2"@) };
            let title = |reader: TitleReader, accounts: Seq<Named>, names: Seq<NamesModel>, room|
                spec_title(
                    spec_title_labels(
                        accounts,
                        spec_names_for(reader, accounts.len(), names),
                        accounts.len(),
                    ),
                    room,
                );
            let hidden_a = Named { label: false, ..a };
            let hidden_b = Named { label: false, ..b };
            let both = seq![first, second];
            let unknown = NamesModel { drawn: None, label: Some("Account 1"@) };
            &&& title(TitleReader::Desktop, seq![a], seq![first], None) == "@a:x"@
            &&& title(TitleReader::Snapshot, seq![a], seq![first], None) == "Account 1"@
            &&& title(TitleReader::Desktop, seq![a, b], both, None) == "Account 1, Account 2"@
            &&& title(TitleReader::Snapshot, seq![a, b], both, None) == "Account 1, Account 2"@
            &&& title(TitleReader::Desktop, seq![a, hidden_b], both, None) == "Account 1"@
            &&& title(TitleReader::Desktop, seq![hidden_a, b], both, None) == "Account 2"@
            &&& title(TitleReader::Desktop, seq![hidden_a], seq![first], None) == ""@
            &&& title(TitleReader::Desktop, seq![hidden_a], seq![first], Some("Den"@)) == "Den"@
            &&& title(TitleReader::Desktop, seq![a, b], both, Some("Den"@))
                == "Account 1, Account 2: Den"@
            &&& title(TitleReader::Desktop, seq![a], seq![unknown], None) == "Account 1"@
        }),
{
    reveal_with_fuel(spec_title_labels, 3);
    reveal_with_fuel(spec_joined, 3);
    reveal_strlit("Account 1");
    reveal_strlit("Account 2");
    reveal_strlit(", ");
    reveal_strlit(": ");
    reveal_strlit("Den");
    reveal_strlit("");
    reveal_strlit("Account 1, Account 2");
    reveal_strlit("Account 1, Account 2: Den");
}

} // verus!
