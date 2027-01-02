// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The notification decision: whether an event one account received
//! produces a desktop notification, what the notification carries, how the
//! notifications of several local accounts for one event are merged, and
//! the badge total.
//!
//! Component 10 of [verification.md](../../../docs/verification.md),
//! properties NT-1 to NT-30. The shell gathers plain facts of the event, the
//! settings resolved for its (account, room) and the records of the
//! notifications already shown, asks [`decide_notification`], and posts
//! what it returns (D15):
//!
//! - nothing is shown against the push rules, with notifications off, for
//!   an account in do-not-disturb, for an event another local
//!   account sent unless `notifications.messages.from_own_accounts` allows it, or
//!   for a thread reply the thread rules do not let through
//!   ([`reply_notifies`]);
//! - the answer's text is the message text only at the `full` level, and
//!   for an encrypted room only where `notifications.details.show_encrypted_text`
//!   allows it (NT-21), and the fixed text "New message" otherwise; the
//!   sender is named only from the `sender` level up;
//! - the room is named only where `notifications.details.show_room` allows it
//!   (NT-22);
//! - one event shows one notification: a second account that receives the
//!   event is merged into the one already shown, which is then cut to what
//!   every account it names allows.
//!
//! [`badge_total`] is the sum of the highlight counts of the accounts that
//! are not muted, and [`account_counts`] is one account's count: the sum of
//! its rooms' (NT-18). [`dnd_holds`] says whether a "do not disturb" still
//! holds at a time (NT-17). [`delivery_for`] and [`delivery_of`] say whether
//! the process hands what it shows to the operating system at all (NT-19,
//! D64).
//!
//! Accounts are the layout's interned accounts and rooms are interned keys.
//! An event is named by its room and its ID ([`SharedEvent`]), and they and
//! its sender are identities the shell interns for the whole profile, so that
//! two accounts name one event, or one user, by the same numbers. The sender's name and the message text pass through as text and
//! are never compared or stored here.
//!
//! The submodule `report` holds NT-10 to NT-16 and NT-23 to NT-29:
//! which flagged events are reported at all, and when a room whose sync was
//! cut short is asked for the rest ([`NotifySession`]), what of the answers
//! was missed ([`missed_events`]), what an unknown
//! encryption state ([`counts_as_encrypted`]), the settings as they were
//! read ([`settings_as_read`]) and
//! the threads module's activity ([`thread_rules_apply`]) count as, and the
//! text that is posted ([`posted_text`]).
use crate::layout::AcctRef;
use crate::thread_rules::{Subscription, ThreadNotify, reply_notifies};
#[cfg(verus_only)]
use crate::thread_rules::{lemma_th8_notify_rule, spec_reply_notifies};
use vstd::prelude::*;

mod report;

pub use report::{
    AccountNames, AsRead, FetchedEvent, FlaggedAs, GAP_EVENTS, GAP_REQUESTS, GapFacts, ListState,
    NamesModel, NotifyReads, NotifySession, Passed, Posted, Read, RoomEncryption,
    START_ALLOWANCE_MS, SessionStep, TitleReader, body_as_markup, counts_as_encrypted,
    missed_events, posted_text, settings_as_read, thread_rules_apply,
};

verus! {

/// NT-2. The fixed text of a notification that carries no message text.
pub closed spec fn spec_fixed_text() -> Seq<char> {
    "New message"@
}

/// NT-2. The order of the content levels, least revealing first: `generic`,
/// `sender`, `full`.
pub closed spec fn spec_rank(level: ContentLevel) -> nat {
    match level {
        ContentLevel::Generic => 0,
        ContentLevel::Sender => 1,
        ContentLevel::Full => 2,
    }
}

/// NT-4. The less revealing of two content levels.
pub closed spec fn spec_meet(a: ContentLevel, b: ContentLevel) -> ContentLevel {
    if spec_rank(a) <= spec_rank(b) {
        a
    } else {
        b
    }
}

/// NT-2. `content_allowed`, the sender: a notification names the sender
/// from the `sender` level up, and never at `generic`.
pub closed spec fn spec_shows_sender(level: ContentLevel) -> bool {
    !(level is Generic)
}

/// NT-2, NT-21. `content_allowed`, the message text: a notification
/// carries it only at the `full` level, and for an encrypted room only where
/// `encrypted_text` allows it: `notifications.details.show_encrypted_text`, as every
/// account the notification names has it.
pub closed spec fn spec_shows_body(
    level: ContentLevel,
    encrypted: bool,
    encrypted_text: bool,
) -> bool {
    level is Full && (!encrypted || encrypted_text)
}

/// NT-3. Whether the event's sender is one of the local accounts' users.
pub closed spec fn spec_own_sender(sender: u64, own: Seq<u64>) -> bool {
    exists|i: int| 0 <= i < own.len() && #[trigger] own[i] == sender
}

/// NT-9. Whether the thread rules let the event through: an event that is
/// no thread reply always, and a thread reply exactly when `reply_notifies`
/// (TH-8, TH-9) says so for its room's `messages.threads.notify`, its thread's
/// subscription and the push-rule result NT-1 reads.
pub closed spec fn spec_thread_allows(ev: EventModel) -> bool {
    match ev.thread {
        None => true,
        Some(reply) => spec_reply_notifies(
            reply.mode,
            reply.subscription,
            ev.push_notify,
            ev.push_highlight,
        ),
    }
}

/// NT-1, NT-3, NT-9. Why the event's own account shows nothing for it, or
/// `None` when it may: the first of the push rules, the thread rules, the
/// context's `notifications.messages.enabled`, the account's do-not-disturb, and a sender that is a local account's user.
pub closed spec fn spec_silence(ev: EventModel, s: NotifySettings, own: Seq<u64>) -> Option<
    Silence,
> {
    if !ev.push_notify {
        Some(Silence::PushRules)
    } else if !spec_thread_allows(ev) {
        Some(Silence::Thread)
    } else if !s.enabled {
        Some(Silence::Disabled)
    } else if s.do_not_disturb {
        Some(Silence::DoNotDisturb)
    } else if spec_own_sender(ev.sender, own) && !s.from_own_accounts {
        Some(Silence::OwnAccount)
    } else {
        None
    }
}

/// NT-4. Whether a notification already shown names the event: one of the
/// same room and the same ID.
pub closed spec fn spec_event_named(already: Seq<Shown>, event: SharedEvent) -> bool {
    exists|i: int| 0 <= i < already.len() && (#[trigger] already[i]).event == event
}

/// NT-4. Whether a notification already shown names the event for the
/// account.
pub closed spec fn spec_account_named(
    already: Seq<Shown>,
    event: SharedEvent,
    account: AcctRef,
) -> bool {
    exists|i: int|
        0 <= i < already.len() && (#[trigger] already[i]).event == event && already[i].account
            == account
}

/// NT-7. An account as a notification names it, from the record of the
/// notification it was shown in: its label appears exactly when
/// `notifications.details.show_account` was true for its context.
pub closed spec fn spec_named_of(record: Shown) -> Named {
    Named { account: record.account, room: record.room, label: record.show_account }
}

/// NT-4. The accounts the first `n` records name for the event, in the
/// records' order.
pub closed spec fn spec_named(already: Seq<Shown>, event: SharedEvent, n: nat) -> Seq<Named>
    decreases n,
{
    if n == 0 || n > already.len() {
        Seq::empty()
    } else {
        let before = spec_named(already, event, (n - 1) as nat);
        if already[n - 1].event == event {
            before.push(spec_named_of(already[n - 1]))
        } else {
            before
        }
    }
}

/// Whether a name is that of one of the first `n` records that name the
/// event: it carries that record's account, room and label (NT-4).
spec fn spec_from_a_record(already: Seq<Shown>, event: SharedEvent, n: nat, name: Named) -> bool {
    exists|i: int|
        0 <= i < n && (#[trigger] already[i]).event == event && name == spec_named_of(already[i])
}

/// NT-4. The content level every account allows: `level` met with the
/// level of each of the first `n` records that names the event.
pub closed spec fn spec_merged_level(
    already: Seq<Shown>,
    event: SharedEvent,
    n: nat,
    level: ContentLevel,
) -> ContentLevel
    decreases n,
{
    if n == 0 || n > already.len() {
        level
    } else {
        let before = spec_merged_level(already, event, (n - 1) as nat, level);
        if already[n - 1].event == event {
            spec_meet(before, already[n - 1].content)
        } else {
            before
        }
    }
}

/// NT-4, NT-7. Whether every account allows an image: `images`, and
/// `notifications.details.images` of each of the first `n` records that names the
/// event.
pub closed spec fn spec_merged_images(
    already: Seq<Shown>,
    event: SharedEvent,
    n: nat,
    images: bool,
) -> bool
    decreases n,
{
    if n == 0 || n > already.len() {
        images
    } else {
        let before = spec_merged_images(already, event, (n - 1) as nat, images);
        if already[n - 1].event == event {
            before && already[n - 1].images
        } else {
            before
        }
    }
}

/// NT-4, NT-21. Whether every account allows the text of an encrypted
/// room: `encrypted_text`, and `notifications.details.show_encrypted_text` of each
/// of the first `n` records that names the event.
pub closed spec fn spec_merged_encrypted_text(
    already: Seq<Shown>,
    event: SharedEvent,
    n: nat,
    encrypted_text: bool,
) -> bool
    decreases n,
{
    if n == 0 || n > already.len() {
        encrypted_text
    } else {
        let before = spec_merged_encrypted_text(already, event, (n - 1) as nat, encrypted_text);
        if already[n - 1].event == event {
            before && already[n - 1].encrypted_text
        } else {
            before
        }
    }
}

/// NT-4, NT-22. Whether every account allows the room's name: `show_room`,
/// and `notifications.details.show_room` of each of the first `n` records that
/// names the event.
pub closed spec fn spec_merged_show_room(
    already: Seq<Shown>,
    event: SharedEvent,
    n: nat,
    show_room: bool,
) -> bool
    decreases n,
{
    if n == 0 || n > already.len() {
        show_room
    } else {
        let before = spec_merged_show_room(already, event, (n - 1) as nat, show_room);
        if already[n - 1].event == event {
            before && already[n - 1].show_room
        } else {
            before
        }
    }
}

/// NT-4, NT-7. The record of the event's own account, which the shell keeps
/// once the notification is shown: what its context allows.
pub closed spec fn spec_record(ev: EventModel, s: NotifySettings) -> Shown {
    Shown {
        event: ev.event,
        account: ev.account,
        room: ev.room,
        content: s.content,
        images: s.images,
        show_account: s.show_account,
        encrypted_text: s.encrypted_text,
        show_room: s.show_room,
    }
}

/// NT-2, NT-4, NT-7, NT-8, NT-21, NT-22. The notification for an event its
/// own account may show: it names the accounts the earlier records name for
/// the event and then the event's own; its content is cut to the level every
/// one of them allows; it carries the text of an encrypted room only where
/// every one of them allows that; it names the event's room only where every
/// one of them allows that and the room has a name; it carries an image only
/// where every one of them allows images and the sender is named; and it
/// opens the context of the first account it names.
pub closed spec fn spec_notification(
    ev: EventModel,
    s: NotifySettings,
    already: Seq<Shown>,
) -> NotificationModel {
    let level = spec_merged_level(already, ev.event, already.len(), s.content);
    let accounts = spec_named(already, ev.event, already.len()).push(
        spec_named_of(spec_record(ev, s)),
    );
    let encrypted_text = spec_merged_encrypted_text(
        already,
        ev.event,
        already.len(),
        s.encrypted_text,
    );
    let show_room = spec_merged_show_room(already, ev.event, already.len(), s.show_room);
    NotificationModel {
        accounts,
        sender: if spec_shows_sender(level) {
            Some(ev.sender_name)
        } else {
            None
        },
        text: if spec_shows_body(level, ev.encrypted, encrypted_text) && ev.body.len() > 0 {
            ev.body
        } else {
            spec_fixed_text()
        },
        room: if show_room && ev.room_name.len() > 0 {
            Some(ev.room_name)
        } else {
            None
        },
        image: spec_merged_images(already, ev.event, already.len(), s.images) && spec_shows_sender(
            level,
        ),
        opens: accounts[0],
        record: spec_record(ev, s),
    }
}

/// NT-1 to NT-4, NT-7 to NT-9. The notification decision. Nothing is shown
/// when the event's own account may show nothing for it, or is named
/// already by a notification shown for the event. Otherwise the event's
/// notification is shown: as a new one when none is shown for the event
/// yet, and merged into the one already shown when one is.
pub closed spec fn spec_notify(
    ev: EventModel,
    s: NotifySettings,
    own: Seq<u64>,
    already: Seq<Shown>,
) -> AnswerModel {
    match spec_silence(ev, s, own) {
        Some(reason) => AnswerModel::Silent(reason),
        None => if spec_account_named(already, ev.event, ev.account) {
            AnswerModel::Silent(Silence::AlreadyNamed)
        } else if spec_event_named(already, ev.event) {
            AnswerModel::Merge(spec_notification(ev, s, already))
        } else {
            AnswerModel::Show(spec_notification(ev, s, already))
        },
    }
}

/// NT-5. The sum of the highlight counts of the first `n` accounts that are
/// not muted.
pub closed spec fn spec_unmuted_highlights(accounts: Seq<AccountCounts>, n: nat) -> nat
    decreases n,
{
    if n == 0 || n > accounts.len() {
        0
    } else {
        spec_unmuted_highlights(accounts, (n - 1) as nat) + if accounts[n - 1].muted {
            0nat
        } else {
            accounts[n - 1].highlights as nat
        }
    }
}

/// NT-5. A total as the badge holds it: the sum, or the largest number a
/// badge holds when the sum is larger.
pub closed spec fn spec_capped(sum: nat) -> u64 {
    if sum >= u64::MAX {
        u64::MAX
    } else {
        sum as u64
    }
}

/// NT-18. The sum of the first `n` of a list of counts.
pub closed spec fn spec_sum(counts: Seq<u64>, n: nat) -> nat
    decreases n,
{
    if n == 0 || n > counts.len() {
        0
    } else {
        spec_sum(counts, (n - 1) as nat) + counts[n - 1] as nat
    }
}

/// NT-18. One account's part of the badge total, from its rooms' highlight
/// counts: their sum, held as the largest number a badge holds when it is
/// larger.
pub closed spec fn spec_account_counts(rooms: Seq<u64>, muted: bool) -> AccountCounts {
    AccountCounts { highlights: spec_capped(spec_sum(rooms, rooms.len())), muted }
}

/// NT-18. The sum of the highlight counts of every room of the first `n`
/// accounts that are not muted.
pub closed spec fn spec_unmuted_rooms(accounts: Seq<AccountRooms>, n: nat) -> nat
    decreases n,
{
    if n == 0 || n > accounts.len() {
        0
    } else {
        spec_unmuted_rooms(accounts, (n - 1) as nat) + if accounts[n - 1].muted {
            0nat
        } else {
            spec_sum(accounts[n - 1].rooms, accounts[n - 1].rooms.len())
        }
    }
}

/// NT-18. Each account's part of the badge total, from its rooms.
pub closed spec fn spec_counts_of(accounts: Seq<AccountRooms>) -> Seq<AccountCounts> {
    accounts.map_values(|a: AccountRooms| spec_account_counts(a.rooms, a.muted))
}

/// NT-17. Whether a "do not disturb" holds at `now`, a time on the clock it
/// was set by, in milliseconds: never while it is off, always while it runs
/// until kyubi exits, and for a timed one exactly before its end, which is
/// its length in minutes after it was set.
pub closed spec fn spec_dnd_holds(dnd: DoNotDisturb, now: u64) -> bool {
    match dnd {
        DoNotDisturb::Off => false,
        DoNotDisturb::UntilExit => true,
        DoNotDisturb::Timed { set_at, minutes } => (now as int) < spec_dnd_end(set_at, minutes),
    }
}

/// NT-17. When a timed "do not disturb" ends: its length in minutes after
/// it was set, in milliseconds on the clock it was set by.
pub closed spec fn spec_dnd_end(set_at: u64, minutes: u64) -> int {
    set_at as int + minutes as int * 60_000
}

/// NT-19. The delivery a process chooses at its start: withheld exactly
/// when its automation endpoint started (D64).
pub closed spec fn spec_delivery_for(automation_started: bool) -> Delivery {
    if automation_started {
        Delivery::Withheld
    } else {
        Delivery::System
    }
}

/// NT-19. The delivery of a process, from what it chose: a process that
/// never chose withholds.
pub closed spec fn spec_delivery_of(chosen: Option<Delivery>) -> Delivery {
    match chosen {
        Some(delivery) => delivery,
        None => Delivery::Withheld,
    }
}

/// The resolved `notifications.details.content`, least revealing first.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ContentLevel {
    /// `generic`: the fixed text and the account label.
    Generic,
    /// `sender`: the sender as well.
    Sender,
    /// `full`: the message text as well; that of an encrypted room only
    /// where `notifications.details.show_encrypted_text` allows it.
    Full,
}

/// An event as the accounts of a profile share it: the room it is in and its
/// ID, each as an identity interned for the profile, so that two accounts in
/// one room name both by the same numbers. Two events are one event only
/// where both are equal: a homeserver, or the sending server in room versions
/// 1 and 2, can give an ID that stands for another event of another room
/// (NT-4).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SharedEvent {
    /// The room's ID, interned for the profile. It is not the account's own
    /// key of the room, which `room` holds in the facts and the records.
    pub room: u64,
    /// The event's ID, interned for the profile.
    pub id: u64,
}

impl SharedEvent {
    /// Whether two names are of one event.
    ///
    /// NT-4: exactly when the room and the ID are both the same.
    fn same(self, other: SharedEvent) -> (r: bool)
        ensures
            r == (self == other),
            r <==> self.room == other.room && self.id == other.id,
    {
        self.room == other.room && self.id == other.id
    }
}

/// What a thread reply's notification depends on, beside the push rules.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ThreadReply {
    /// The resolved `messages.threads.notify` of the room.
    pub mode: ThreadNotify,
    /// What is known of the account's subscription to the thread.
    pub subscription: Subscription,
}

/// The facts of an event as one account received it.
pub struct EventFacts<'a> {
    /// The account that received the event.
    pub account: AcctRef,
    /// The event's room, as an interned key.
    pub room: u64,
    /// The event, in the form that two accounts that receive it share.
    pub event: SharedEvent,
    /// The event's sender, as an identity interned for the profile.
    pub sender: u64,
    /// Whether the room is encrypted.
    pub encrypted: bool,
    /// Whether the account's push rules say notify.
    pub push_notify: bool,
    /// Whether they highlight the event: a mention.
    pub push_highlight: bool,
    /// For a reply in a thread, what the thread rules read; `None` for any
    /// other event.
    pub thread: Option<ThreadReply>,
    /// The sender's name, as a notification could show it.
    pub sender_name: &'a str,
    /// The message text, as a notification could show it.
    pub body: &'a str,
    /// The name of the event's room, as a notification could show it; empty
    /// where the room has none.
    pub room_name: &'a str,
}

/// An event's facts as the specification reads them.
pub ghost struct EventModel {
    /// The account that received the event.
    pub account: AcctRef,
    /// The event's room.
    pub room: u64,
    /// The event.
    pub event: SharedEvent,
    /// The event's sender.
    pub sender: u64,
    /// Whether the room is encrypted.
    pub encrypted: bool,
    /// Whether the push rules say notify.
    pub push_notify: bool,
    /// Whether they highlight the event.
    pub push_highlight: bool,
    /// What the thread rules read, for a thread reply.
    pub thread: Option<ThreadReply>,
    /// The sender's name.
    pub sender_name: Seq<char>,
    /// The message text.
    pub body: Seq<char>,
    /// The name of the event's room; empty where it has none.
    pub room_name: Seq<char>,
}

impl View for EventFacts<'_> {
    type V = EventModel;

    open spec fn view(&self) -> EventModel {
        EventModel {
            account: self.account,
            room: self.room,
            event: self.event,
            sender: self.sender,
            encrypted: self.encrypted,
            push_notify: self.push_notify,
            push_highlight: self.push_highlight,
            thread: self.thread,
            sender_name: self.sender_name@,
            body: self.body@,
            room_name: self.room_name@,
        }
    }
}

/// The settings resolved for an event's (account, room), and the account's
/// own switches.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct NotifySettings {
    /// `notifications.messages.enabled`.
    pub enabled: bool,
    /// `notifications.details.content`.
    pub content: ContentLevel,
    /// `notifications.details.images`.
    pub images: bool,
    /// `notifications.details.show_account`.
    pub show_account: bool,
    /// `notifications.messages.from_own_accounts`.
    pub from_own_accounts: bool,
    /// `notifications.details.show_encrypted_text`: whether the `full` level shows
    /// the decrypted text of an encrypted room.
    pub encrypted_text: bool,
    /// `notifications.details.show_room`: whether a notification names its room.
    pub show_room: bool,
    /// Whether the account is in do-not-disturb.
    pub do_not_disturb: bool,
}

/// Why nothing is shown for an event.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Silence {
    /// The account's push rules do not say notify.
    PushRules,
    /// The event is a thread reply the thread rules do not let through.
    Thread,
    /// `notifications.messages.enabled` is off for the context.
    Disabled,
    /// The account is in do-not-disturb.
    DoNotDisturb,
    /// A local account's user sent the event, and
    /// `notifications.messages.from_own_accounts` is off for the context.
    OwnAccount,
    /// A notification shown for the event names the account already.
    AlreadyNamed,
}

/// An account as a notification names it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Named {
    /// The account.
    pub account: AcctRef,
    /// The event's room as that account's interned key: with the account,
    /// the context the event was received in.
    pub room: u64,
    /// Whether the notification shows the account's label.
    pub label: bool,
}

/// The record of one account named by a notification that was shown: the
/// event, the account's context, and what that context allowed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Shown {
    /// The event.
    pub event: SharedEvent,
    /// The account.
    pub account: AcctRef,
    /// The event's room as that account's interned key.
    pub room: u64,
    /// `notifications.details.content` for the account's context.
    pub content: ContentLevel,
    /// `notifications.details.images` for the account's context.
    pub images: bool,
    /// `notifications.details.show_account` for the account's context.
    pub show_account: bool,
    /// `notifications.details.show_encrypted_text` for the account's context.
    pub encrypted_text: bool,
    /// `notifications.details.show_room` for the account's context.
    pub show_room: bool,
}

/// A notification as the specification reads it.
pub ghost struct NotificationModel {
    /// The accounts it names.
    pub accounts: Seq<Named>,
    /// The sender's name, where it is shown.
    pub sender: Option<Seq<char>>,
    /// Its text.
    pub text: Seq<char>,
    /// The room's name, where it is shown.
    pub room: Option<Seq<char>>,
    /// Whether it carries the sender's image.
    pub image: bool,
    /// The account whose context it opens.
    pub opens: Named,
    /// The record of the event's own account.
    pub record: Shown,
}

/// A notification for the shell to post. It holds text and flags and no
/// address: an image is the sender's, which the shell hands to the OS as a
/// local file and never as a URL (NT-7).
pub struct Notification<'a> {
    /// Every account the notification names, in the order they were named:
    /// those of the notification already shown for the event, then the
    /// event's own.
    pub accounts: Vec<Named>,
    /// The sender's name, where the content level shows it.
    pub sender: Option<&'a str>,
    /// The notification's text: the message text where the content level
    /// shows it, and the fixed text "New message" otherwise.
    pub text: &'a str,
    /// The name of the event's room, where every account the notification
    /// names allows it and the room has one (NT-22).
    pub room: Option<&'a str>,
    /// Whether the notification carries the sender's image.
    pub image: bool,
    /// The account, with its room, whose context the notification opens
    /// when the user activates it.
    pub opens: Named,
    /// The record of the event's own account, which the shell keeps with
    /// the records it passes as `already` from now on.
    pub record: Shown,
}

impl View for Notification<'_> {
    type V = NotificationModel;

    open spec fn view(&self) -> NotificationModel {
        NotificationModel {
            accounts: self.accounts@,
            sender: match self.sender {
                Some(name) => Some(name@),
                None => None,
            },
            text: self.text@,
            room: match self.room {
                Some(name) => Some(name@),
                None => None,
            },
            image: self.image,
            opens: self.opens,
            record: self.record,
        }
    }
}

/// The notification decision's answer, as the specification reads it.
pub ghost enum AnswerModel {
    /// Nothing is shown.
    Silent(Silence),
    /// A new notification is shown.
    Show(NotificationModel),
    /// The notification already shown for the event is replaced.
    Merge(NotificationModel),
}

/// The notification decision's answer.
pub enum NotifyAnswer<'a> {
    /// Nothing is shown, and why.
    Silent(Silence),
    /// Show this notification: none is shown for the event yet.
    Show(Notification<'a>),
    /// Replace the notification already shown for the event with this one,
    /// which names its accounts and the event's own.
    Merge(Notification<'a>),
}

impl View for NotifyAnswer<'_> {
    type V = AnswerModel;

    open spec fn view(&self) -> AnswerModel {
        match self {
            NotifyAnswer::Silent(reason) => AnswerModel::Silent(*reason),
            NotifyAnswer::Show(notification) => AnswerModel::Show(notification@),
            NotifyAnswer::Merge(notification) => AnswerModel::Merge(notification@),
        }
    }
}

/// One account's part of the badge total.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct AccountCounts {
    /// The account's highlight count, over all its rooms.
    pub highlights: u64,
    /// Whether the account is muted.
    pub muted: bool,
}

/// One account's rooms as the specification reads them: each room's
/// highlight count, and whether the account is muted.
pub ghost struct AccountRooms {
    /// The highlight count of each of the account's rooms.
    pub rooms: Seq<u64>,
    /// Whether the account is muted.
    pub muted: bool,
}

/// A "do not disturb", as the shell keeps it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DoNotDisturb {
    /// None is set.
    Off,
    /// One without an end: it holds until kyubi exits or it is turned off.
    UntilExit,
    /// One with a length.
    Timed {
        /// When it was set, in milliseconds on a clock that never runs
        /// backwards.
        set_at: u64,
        /// Its length, in minutes.
        minutes: u64,
    },
}

/// Whether a process hands the notifications it shows to the operating
/// system.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// It posts them.
    System,
    /// It decides and records them, and posts nothing.
    Withheld,
}

/// The less revealing of two content levels (NT-4).
fn meet(a: ContentLevel, b: ContentLevel) -> (level: ContentLevel)
    ensures
        level == spec_meet(a, b),
{
    match (a, b) {
        (ContentLevel::Generic, _) | (_, ContentLevel::Generic) => ContentLevel::Generic,
        (ContentLevel::Sender, _) | (_, ContentLevel::Sender) => ContentLevel::Sender,
        (ContentLevel::Full, ContentLevel::Full) => ContentLevel::Full,
    }
}

/// Whether the sender is one of the local accounts' users (NT-3).
fn own_sender(sender: u64, own: &[u64]) -> (found: bool)
    ensures
        found == spec_own_sender(sender, own@),
{
    let mut at: usize = 0;
    while at < own.len()
        invariant
            at <= own@.len(),
            forall|i: int| 0 <= i < at ==> #[trigger] own@[i] != sender,
        decreases own@.len() - at,
    {
        if own[at] == sender {
            return true;
        }
        at += 1;
    }
    false
}

/// Why the event's own account shows nothing for it, if it shows nothing
/// (NT-1, NT-3, NT-9).
fn silence(ev: &EventFacts<'_>, s: NotifySettings, own: &[u64]) -> (reason: Option<Silence>)
    ensures
        reason == spec_silence(ev@, s, own@),
{
    if !ev.push_notify {
        return Some(Silence::PushRules);
    }
    let thread_allows = match ev.thread {
        None => true,
        Some(reply) => reply_notifies(
            reply.mode,
            reply.subscription,
            ev.push_notify,
            ev.push_highlight,
        ),
    };
    if !thread_allows {
        return Some(Silence::Thread);
    }
    if !s.enabled {
        return Some(Silence::Disabled);
    }
    if s.do_not_disturb {
        return Some(Silence::DoNotDisturb);
    }
    if !s.from_own_accounts && own_sender(ev.sender, own) {
        return Some(Silence::OwnAccount);
    }
    None
}

/// Decides whether an event one account received produces a notification,
/// and which. `s` holds the settings resolved for the event's (account,
/// room), `own` the users of the profile's local accounts, and `already`
/// the records of the notifications shown so far, each as an earlier answer
/// returned it.
///
/// - NT-1: a notification is shown only when the push rules say notify,
///   notifications are enabled for the context, and the account is not in
///   do-not-disturb.
/// - NT-2: the answer's text is the message text only at the `full` level,
///   and the fixed text "New message" otherwise; the sender is named only
///   from the `sender` level up. The level is the lowest of the levels of
///   every account the notification names.
/// - NT-21: at `full`, the text of an encrypted room is shown exactly when
///   `notifications.details.show_encrypted_text` is true for every account the
///   notification names. Outside an encrypted room that setting is not
///   read.
/// - NT-22: the answer names the event's room exactly when
///   `notifications.details.show_room` is true for every account the notification
///   names and the room has a name, at every content level. The name is the
///   event's own `room_name`.
/// - NT-3: an event a local account's user sent shows nothing unless
///   `notifications.messages.from_own_accounts` is true for the context.
/// - NT-4: a new notification is shown only while none is shown for the
///   event, which is one event only with its room and its ID both equal. An account that receives an event already shown is merged into
///   that notification, once, and the notification then names every
///   account that would have shown one, in the order they came.
/// - NT-7: an account's label appears exactly when
///   `notifications.details.show_account` is true for its context; an image is
///   carried only when `notifications.details.images` is true for every account
///   named and the sender is named.
/// - NT-8: the notification opens the context of an account it names: the
///   event's own for a new one, the first named for a merged one.
/// - NT-9: a thread reply shows nothing unless `reply_notifies` (TH-8,
///   TH-9) lets it through.
/// - NT-6: the function has no precondition and never panics.
pub fn decide_notification<'a>(
    ev: &EventFacts<'a>,
    s: NotifySettings,
    own: &[u64],
    already: &[Shown],
) -> (answer: NotifyAnswer<'a>)
    ensures
        answer@ == spec_notify(ev@, s, own@, already@),
        // NT-1. Shown only when allowed.
        !(answer is Silent) ==> ev.push_notify && s.enabled && !s.do_not_disturb,
        // NT-3. Own accounts.
        !(answer is Silent) && !s.from_own_accounts ==> forall|i: int|
            0 <= i < own@.len() ==> #[trigger] own@[i] != ev.sender,
        // NT-4. One notification an event.
        answer is Show ==> forall|i: int|
            0 <= i < already@.len() ==> (#[trigger] already@[i]).event != ev.event,
        answer is Merge ==> exists|i: int|
            0 <= i < already@.len() && (#[trigger] already@[i]).event.id == ev.event.id
                && already@[i].event.room == ev.event.room,
        // NT-4. An event of another room is another event, whatever its ID.
        !(answer is Silent) && (forall|i: int|
            0 <= i < already@.len() ==> (#[trigger] already@[i]).event.room != ev.event.room)
            ==> answer is Show,
        !(answer is Silent) ==> forall|i: int|
            0 <= i < already@.len() && (#[trigger] already@[i]).event == ev.event
                ==> already@[i].account != ev.account,
        // NT-21, NT-22, NT-30. A new notification: the text is the event's
        // exactly at `full` and, for an encrypted room, with the context's
        // own setting on, where the event has any; the room is named exactly when the context allows it
        // and the room has a name.
        answer matches NotifyAnswer::Show(shown) ==> {
            &&& shown@.text == if s.content is Full && (!ev.encrypted || s.encrypted_text)
                && ev@.body.len() > 0 {
                ev@.body
            } else {
                spec_fixed_text()
            }
            &&& shown@.room == if s.show_room && ev@.room_name.len() > 0 {
                Some(ev@.room_name)
            } else {
                None
            }
        },
        // NT-30. No notification has an empty text.
        answer matches NotifyAnswer::Show(shown) ==> shown@.text.len() > 0,
        answer matches NotifyAnswer::Merge(merged) ==> merged@.text.len() > 0,
        // NT-21, NT-22. A merged notification shows neither against the
        // setting of the event's own context, and names no other room.
        answer matches NotifyAnswer::Merge(merged) ==> {
            &&& (ev.encrypted && !s.encrypted_text ==> merged@.text == spec_fixed_text())
            &&& (!s.show_room ==> merged@.room is None)
            &&& (merged@.room matches Some(name) ==> name == ev@.room_name && name.len() > 0)
        },
{
    if let Some(reason) = silence(ev, s, own) {
        return NotifyAnswer::Silent(reason);
    }
    // The two flags of NT-21 and NT-22 are a stub (D77): the record holds
    // fixed values, and the code and its proof are the verus-prover's.

    let record = Shown {
        event: ev.event,
        account: ev.account,
        room: ev.room,
        content: s.content,
        images: s.images,
        show_account: s.show_account,
        encrypted_text: s.encrypted_text,
        show_room: s.show_room,
    };
    let mut accounts: Vec<Named> = Vec::new();
    let mut level = s.content;
    let mut images = s.images;
    let mut encrypted_text = s.encrypted_text;
    let mut show_room = s.show_room;
    let mut event_named = false;
    let mut account_named = false;
    let mut at: usize = 0;
    while at < already.len()
        invariant
            at <= already@.len(),
            accounts@ == spec_named(already@, ev.event, at as nat),
            level == spec_merged_level(already@, ev.event, at as nat, s.content),
            images == spec_merged_images(already@, ev.event, at as nat, s.images),
            encrypted_text == spec_merged_encrypted_text(
                already@,
                ev.event,
                at as nat,
                s.encrypted_text,
            ),
            show_room == spec_merged_show_room(already@, ev.event, at as nat, s.show_room),
            event_named <==> exists|i: int|
                0 <= i < at && (#[trigger] already@[i]).event == ev.event,
            account_named <==> exists|i: int|
                0 <= i < at && (#[trigger] already@[i]).event == ev.event && already@[i].account
                    == ev.account,
        decreases already@.len() - at,
    {
        let earlier = already[at];
        if earlier.event.same(ev.event) {
            event_named = true;
            if earlier.account.same(ev.account) {
                account_named = true;
            }
            accounts.push(
                Named { account: earlier.account, room: earlier.room, label: earlier.show_account },
            );
            level = meet(level, earlier.content);
            images = images && earlier.images;
            encrypted_text = encrypted_text && earlier.encrypted_text;
            show_room = show_room && earlier.show_room;
        }
        at += 1;
    }
    if account_named {
        return NotifyAnswer::Silent(Silence::AlreadyNamed);
    }
    proof {
        lemma_merged_level_full_needs_all(already@, ev.event, already@.len(), s.content);
        lemma_merged_encrypted_text_needs_all(already@, ev.event, already@.len(), s.encrypted_text);
        lemma_merged_show_room_needs_all(already@, ev.event, already@.len(), s.show_room);
    }
    let own_named = Named { account: ev.account, room: ev.room, label: s.show_account };
    let opens = if accounts.is_empty() {
        own_named
    } else {
        accounts.as_slice()[0]
    };
    accounts.push(own_named);
    proof {
        reveal_strlit("New message");
    }
    let shows_sender = !matches!(level, ContentLevel::Generic);
    let shows_body = matches!(level, ContentLevel::Full) && (!ev.encrypted || encrypted_text);
    let sender = if shows_sender {
        Some(ev.sender_name)
    } else {
        None
    };
    let text = if shows_body && !ev.body.is_empty() {
        ev.body
    } else {
        "New message"
    };
    let notification = Notification {
        accounts,
        sender,
        text,
        room: if show_room && !ev.room_name.is_empty() {
            Some(ev.room_name)
        } else {
            None
        },
        image: images && shows_sender,
        opens,
        record,
    };
    if event_named {
        NotifyAnswer::Merge(notification)
    } else {
        NotifyAnswer::Show(notification)
    }
}

/// Decides the badge total: the number the window title and the taskbar
/// badge show.
///
/// NT-5: the sum of the highlight counts of the accounts that are not
/// muted. A muted account adds nothing. A sum too large for a `u64` is held
/// as the largest one, never wrapped. NT-6: the function has no
/// precondition and never panics.
pub fn badge_total(accounts: &[AccountCounts]) -> (total: u64)
    ensures
        total == spec_capped(spec_unmuted_highlights(accounts@, accounts@.len())),
        total <= spec_unmuted_highlights(accounts@, accounts@.len()),
        spec_unmuted_highlights(accounts@, accounts@.len()) <= u64::MAX ==> total
            == spec_unmuted_highlights(accounts@, accounts@.len()),
{
    let mut total: u64 = 0;
    let mut at: usize = 0;
    while at < accounts.len()
        invariant
            at <= accounts@.len(),
            total == spec_capped(spec_unmuted_highlights(accounts@, at as nat)),
        decreases accounts@.len() - at,
    {
        let account = accounts[at];
        if !account.muted {
            total =
            if total > u64::MAX - account.highlights {
                u64::MAX
            } else {
                total + account.highlights
            };
        }
        at += 1;
    }
    total
}

/// Decides one account's part of the badge total. `rooms` holds the
/// highlight count of each of the account's rooms, and `muted` says whether
/// the account is muted.
///
/// NT-18: the account's count is the sum of its rooms' counts, held as the
/// largest `u64` when the sum is larger, never wrapped, and its mute is
/// passed on as it is. [`badge_total`] over accounts counted so is the sum
/// over every room of the accounts that are not muted, held the same way.
/// The function has no precondition and never panics.
pub fn account_counts(rooms: &[u64], muted: bool) -> (counts: AccountCounts)
    ensures
        counts == spec_account_counts(rooms@, muted),
        counts.highlights == spec_capped(spec_sum(rooms@, rooms@.len())),
        counts.muted == muted,
{
    let mut total: u64 = 0;
    let mut at: usize = 0;
    while at < rooms.len()
        invariant
            at <= rooms@.len(),
            total == spec_capped(spec_sum(rooms@, at as nat)),
        decreases rooms@.len() - at,
    {
        let count = rooms[at];
        total =
        if total > u64::MAX - count {
            u64::MAX
        } else {
            total + count
        };
        at += 1;
    }
    AccountCounts { highlights: total, muted }
}

/// Decides whether a "do not disturb" holds at `now`, a time in
/// milliseconds on the clock the shell set it by, which never runs
/// backwards.
///
/// NT-17: none holds while it is off, and one without an end always holds.
/// A timed one holds exactly until its end: at every time before its length
/// in minutes has passed since it was set, and at no time from then on. The
/// function has no precondition and never panics.
pub fn dnd_holds(dnd: DoNotDisturb, now: u64) -> (holds: bool)
    ensures
        holds == spec_dnd_holds(dnd, now),
        dnd is Off ==> !holds,
        dnd is UntilExit ==> holds,
        dnd matches DoNotDisturb::Timed { set_at, minutes } ==> (holds <==> (now as int)
            < set_at as int + minutes as int * 60_000),
{
    match dnd {
        DoNotDisturb::Off => false,
        DoNotDisturb::UntilExit => true,
        DoNotDisturb::Timed { set_at, minutes } => {
            if now < set_at {
                true
            } else {
                // The whole minutes passed since it was set are fewer than
                // its length exactly when the time passed is.
                (now - set_at) / 60_000 < minutes
            }
        },
    }
}

/// Decides how a process delivers the notifications it shows, at its start.
/// `automation_started` says whether its automation endpoint started.
///
/// NT-19 (D64): a session whose automation endpoint started withholds them,
/// and every other session posts them. The function has no precondition and
/// never panics.
pub fn delivery_for(automation_started: bool) -> (delivery: Delivery)
    ensures
        delivery == spec_delivery_for(automation_started),
        delivery is Withheld <==> automation_started,
{
    if automation_started {
        Delivery::Withheld
    } else {
        Delivery::System
    }
}

/// Decides a process's delivery from what it chose at its start, or `None`
/// for a process that never chose.
///
/// NT-19: a notification is posted only in a process that chose to post
/// them. A process that chose to withhold, and one that never chose, post
/// nothing. The function has no precondition and never panics.
pub fn delivery_of(chosen: Option<Delivery>) -> (delivery: Delivery)
    ensures
        delivery == spec_delivery_of(chosen),
        delivery is System <==> chosen == Some(Delivery::System),
{
    chosen.unwrap_or(Delivery::Withheld)
}

/// The merged level is no more revealing than the level it started from
/// and than the level of any record that names the event (NT-2, NT-4).
proof fn lemma_merged_level_is_lowest(
    already: Seq<Shown>,
    event: SharedEvent,
    n: nat,
    level: ContentLevel,
)
    requires
        n <= already.len(),
    ensures
        spec_rank(spec_merged_level(already, event, n, level)) <= spec_rank(level),
        forall|i: int|
            0 <= i < n && (#[trigger] already[i]).event == event ==> spec_rank(
                spec_merged_level(already, event, n, level),
            ) <= spec_rank(already[i].content),
    decreases n,
{
    if n > 0 {
        lemma_merged_level_is_lowest(already, event, (n - 1) as nat, level);
    }
}

/// An image is allowed only where the starting value and every record that
/// names the event allow one (NT-7).
proof fn lemma_merged_images_need_all(already: Seq<Shown>, event: SharedEvent, n: nat, images: bool)
    requires
        n <= already.len(),
    ensures
        spec_merged_images(already, event, n, images) ==> images,
        forall|i: int|
            0 <= i < n && (#[trigger] already[i]).event == event && spec_merged_images(
                already,
                event,
                n,
                images,
            ) ==> already[i].images,
    decreases n,
{
    if n > 0 {
        lemma_merged_images_need_all(already, event, (n - 1) as nat, images);
    }
}

/// The text of an encrypted room is allowed exactly where the starting value
/// and every record that names the event allow it (NT-21).
proof fn lemma_merged_encrypted_text_needs_all(
    already: Seq<Shown>,
    event: SharedEvent,
    n: nat,
    encrypted_text: bool,
)
    requires
        n <= already.len(),
    ensures
        spec_merged_encrypted_text(already, event, n, encrypted_text) <==> encrypted_text && forall|
            i: int,
        |
            0 <= i < n && (#[trigger] already[i]).event == event ==> already[i].encrypted_text,
    decreases n,
{
    if n > 0 {
        lemma_merged_encrypted_text_needs_all(already, event, (n - 1) as nat, encrypted_text);
    }
}

/// The room's name is allowed exactly where the starting value and every
/// record that names the event allow it (NT-22).
proof fn lemma_merged_show_room_needs_all(
    already: Seq<Shown>,
    event: SharedEvent,
    n: nat,
    show_room: bool,
)
    requires
        n <= already.len(),
    ensures
        spec_merged_show_room(already, event, n, show_room) <==> show_room && forall|i: int|
            0 <= i < n && (#[trigger] already[i]).event == event ==> already[i].show_room,
    decreases n,
{
    if n > 0 {
        lemma_merged_show_room_needs_all(already, event, (n - 1) as nat, show_room);
    }
}

/// The level is `full` exactly where the starting level and every record
/// that names the event are at `full` (NT-21).
proof fn lemma_merged_level_full_needs_all(
    already: Seq<Shown>,
    event: SharedEvent,
    n: nat,
    level: ContentLevel,
)
    requires
        n <= already.len(),
    ensures
        spec_merged_level(already, event, n, level) is Full <==> level is Full && forall|i: int|
            0 <= i < n && (#[trigger] already[i]).event == event ==> already[i].content is Full,
    decreases n,
{
    if n > 0 {
        lemma_merged_level_full_needs_all(already, event, (n - 1) as nat, level);
    }
}

/// Every account named for an event comes from a record that names the
/// event (NT-4).
proof fn lemma_named_come_from_records(already: Seq<Shown>, event: SharedEvent, n: nat)
    requires
        n <= already.len(),
    ensures
        forall|j: int|
            0 <= j < spec_named(already, event, n).len() ==> spec_from_a_record(
                already,
                event,
                n,
                #[trigger] spec_named(already, event, n)[j],
            ),
        spec_named(already, event, n).len() <= n,
    decreases n,
{
    if n > 0 {
        let m = (n - 1) as nat;
        lemma_named_come_from_records(already, event, m);
        let now = spec_named(already, event, n);
        assert forall|j: int| 0 <= j < now.len() implies spec_from_a_record(
            already,
            event,
            n,
            #[trigger] now[j],
        ) by {}
    }
}

/// Every record that names an event has its account named for the event
/// (NT-4).
proof fn lemma_records_are_named(already: Seq<Shown>, event: SharedEvent, n: nat)
    requires
        n <= already.len(),
    ensures
        forall|i: int|
            0 <= i < n && (#[trigger] already[i]).event == event ==> exists|j: int|
                0 <= j < spec_named(already, event, n).len() && #[trigger] spec_named(
                    already,
                    event,
                    n,
                )[j] == spec_named_of(already[i]),
    decreases n,
{
    if n > 0 {
        let m = (n - 1) as nat;
        lemma_records_are_named(already, event, m);
        let before = spec_named(already, event, m);
        let now = spec_named(already, event, n);
        assert forall|i: int| 0 <= i < n && (#[trigger] already[i]).event == event implies exists|
            j: int,
        |
            0 <= j < now.len() && #[trigger] now[j] == spec_named_of(already[i]) by {
            if i < m {
                let j = choose|j: int|
                    0 <= j < before.len() && #[trigger] before[j] == spec_named_of(already[i]);
                assert(now[j] == spec_named_of(already[i]));
            } else {
                assert(now[before.len() as int] == spec_named_of(already[i]));
            }
        }
    }
}

/// Where a record names the event, some account is named for it (NT-4).
proof fn lemma_named_nonempty(already: Seq<Shown>, event: SharedEvent, n: nat, i: int)
    requires
        n <= already.len(),
        0 <= i < n,
        already[i].event == event,
    ensures
        spec_named(already, event, n).len() > 0,
{
    lemma_records_are_named(already, event, n);
}

/// The accounts named over the first `n` records read those records alone
/// (NT-4).
proof fn lemma_named_of_prefix(a: Seq<Shown>, b: Seq<Shown>, event: SharedEvent, n: nat)
    requires
        n <= a.len(),
        n <= b.len(),
        forall|i: int| 0 <= i < n ==> a[i] == b[i],
    ensures
        spec_named(a, event, n) == spec_named(b, event, n),
    decreases n,
{
    if n > 0 {
        lemma_named_of_prefix(a, b, event, (n - 1) as nat);
    }
}

/// NT-1. Shown only when allowed: a notification is shown, new or merged,
/// only when the push rules say notify, notifications are enabled for the
/// context, and the account is not in do-not-disturb.
pub proof fn lemma_nt1_shown_only_when_allowed(
    ev: EventModel,
    s: NotifySettings,
    own: Seq<u64>,
    already: Seq<Shown>,
)
    ensures
        !(spec_notify(ev, s, own, already) is Silent) ==> ev.push_notify && s.enabled
            && !s.do_not_disturb,
        !ev.push_notify ==> spec_notify(ev, s, own, already) == AnswerModel::Silent(
            Silence::PushRules,
        ),
        spec_silence(ev, s, own) is None <==> ev.push_notify && spec_thread_allows(ev) && s.enabled
            && !s.do_not_disturb && !(spec_own_sender(ev.sender, own) && !s.from_own_accounts),
        spec_silence(ev, s, own) matches Some(reason) ==> spec_notify(ev, s, own, already)
            == AnswerModel::Silent(reason),
{
}

/// NT-1, NT-3, NT-9, the other way round: what a first event shows. With
/// nothing shown before, an event is shown as a new notification exactly
/// when nothing silences it: the push rules say notify, notifications are
/// enabled for the context, the account is not in do-not-disturb, the sender is no local account's user or those notify,
/// and a thread reply is a mention or in a thread that is followed.
pub proof fn lemma_nt1_what_a_first_event_shows(ev: EventModel, s: NotifySettings, own: Seq<u64>)
    ensures
        spec_notify(ev, s, own, Seq::empty()) is Show <==> {
            &&& ev.push_notify && s.enabled && !s.do_not_disturb
            &&& s.from_own_accounts || !own.contains(ev.sender)
            &&& ev.thread matches Some(reply) ==> ev.push_highlight || reply.mode is All || (
            reply.mode is Subscribed && reply.subscription is Subscribed)
        },
{
    if let Some(reply) = ev.thread {
        lemma_th8_notify_rule(reply.mode, reply.subscription, ev.push_notify, ev.push_highlight);
    }
}

/// NT-1, NT-4. An event the push rules let through, which is no thread
/// reply, not one of an own account that is held back, and named by no
/// notification shown, is silent for the first of the settings that silences
/// it, and is shown as a new notification when none does. Component 101
/// rests on it (QT-9).
pub proof fn lemma_nt1_an_event_that_is_no_exception(
    ev: EventModel,
    s: NotifySettings,
    own: Seq<u64>,
    already: Seq<Shown>,
)
    requires
        ev.push_notify,
        ev.thread is None,
        !own.contains(ev.sender) || s.from_own_accounts,
        forall|i: int| 0 <= i < already.len() ==> (#[trigger] already[i]).event != ev.event,
    ensures
        spec_notify(ev, s, own, already) == if !s.enabled {
            AnswerModel::Silent(Silence::Disabled)
        } else if s.do_not_disturb {
            AnswerModel::Silent(Silence::DoNotDisturb)
        } else {
            AnswerModel::Show(spec_notification(ev, s, already))
        },
{
}

/// NT-2. Content: a notification's fields are no more revealing than the
/// resolved `notifications.details.content` of the event's context allows. At
/// `generic` it carries the fixed text "New message", no sender and no
/// image. At `sender` it may name the sender, and its text is still the
/// fixed one. Only `full` may carry the message text, and for an encrypted
/// room only with the context's `notifications.details.show_encrypted_text` on
/// (NT-21). What is carried is the event's own sender name and text.
pub proof fn lemma_nt2_content(ev: EventModel, s: NotifySettings, already: Seq<Shown>)
    ensures
        spec_fixed_text() == "New message"@,
        s.content is Generic ==> spec_notification(ev, s, already).sender is None
            && spec_notification(ev, s, already).text == spec_fixed_text() && !spec_notification(
            ev,
            s,
            already,
        ).image,
        s.content is Sender ==> spec_notification(ev, s, already).text == spec_fixed_text(),
        ev.encrypted && !s.encrypted_text ==> spec_notification(ev, s, already).text
            == spec_fixed_text(),
        spec_notification(ev, s, already).text == spec_fixed_text() || (s.content is Full && (
        !ev.encrypted || s.encrypted_text) && spec_notification(ev, s, already).text == ev.body),
        spec_notification(ev, s, already).sender matches Some(name) ==> name == ev.sender_name,
        forall|level: ContentLevel| spec_shows_sender(level) <==> level is Sender || level is Full,
        forall|level: ContentLevel, encrypted: bool, encrypted_text: bool|
            spec_shows_body(level, encrypted, encrypted_text) <==> level is Full && (!encrypted
                || encrypted_text),
{
    lemma_merged_level_is_lowest(already, ev.event, already.len(), s.content);
    lemma_merged_encrypted_text_needs_all(already, ev.event, already.len(), s.encrypted_text);
}

/// NT-21. The text of an encrypted room, as a table and as relations. The
/// table: at `full` an encrypted room's text is shown with the setting on
/// and not with it off; a room that is not encrypted shows its text at
/// `full` under either; and below `full` nothing shows a text. Outside an
/// encrypted room the setting is not read: the other value gives the same
/// text. In an encrypted room, the text is the event's exactly when the
/// event's own context and every record that names the event are at `full`
/// with the setting on; the hypothesis leaves out an event without a text,
/// which gets the fixed one (NT-30), and one whose text is the fixed one, of
/// which the two cannot be told apart.
pub proof fn lemma_nt21_the_text_of_an_encrypted_room(
    ev: EventModel,
    s: NotifySettings,
    already: Seq<Shown>,
)
    ensures
        spec_shows_body(ContentLevel::Full, true, true),
        !spec_shows_body(ContentLevel::Full, true, false),
        spec_shows_body(ContentLevel::Full, false, true),
        spec_shows_body(ContentLevel::Full, false, false),
        forall|encrypted: bool, encrypted_text: bool|
            !spec_shows_body(ContentLevel::Sender, encrypted, encrypted_text) && !spec_shows_body(
                ContentLevel::Generic,
                encrypted,
                encrypted_text,
            ),
        !ev.encrypted ==> spec_notification(ev, s, already).text == spec_notification(
            ev,
            NotifySettings { encrypted_text: !s.encrypted_text, ..s },
            already,
        ).text,
        ev.encrypted && ev.body.len() > 0 && ev.body != spec_fixed_text() ==> (spec_notification(
            ev,
            s,
            already,
        ).text == ev.body <==> s.content is Full && s.encrypted_text && forall|i: int|
            0 <= i < already.len() && (#[trigger] already[i]).event == ev.event
                ==> already[i].content is Full && already[i].encrypted_text),
{
    lemma_merged_level_full_needs_all(already, ev.event, already.len(), s.content);
    lemma_merged_encrypted_text_needs_all(already, ev.event, already.len(), s.encrypted_text);
}

/// NT-22. The room's name. A notification names a room only as the event's
/// own `room_name`, and never an empty one. It names it exactly when the
/// room has a name, the event's own context allows it and every record that
/// names the event allows it. The content level plays no part: the answer
/// is the same at every level.
pub proof fn lemma_nt22_the_rooms_name(
    ev: EventModel,
    s: NotifySettings,
    already: Seq<Shown>,
    level: ContentLevel,
)
    ensures
        spec_notification(ev, s, already).room matches Some(name) ==> name == ev.room_name
            && name.len() > 0,
        spec_notification(ev, s, already).room is Some <==> ev.room_name.len() > 0 && s.show_room
            && forall|i: int|
            0 <= i < already.len() && (#[trigger] already[i]).event == ev.event
                ==> already[i].show_room,
        !s.show_room ==> spec_notification(ev, s, already).room is None,
        spec_notification(ev, NotifySettings { content: level, ..s }, already).room
            == spec_notification(ev, s, already).room,
{
    lemma_merged_show_room_needs_all(already, ev.event, already.len(), s.show_room);
}

/// NT-21, NT-22 in values, for one event of an encrypted room named "Den"
/// whose text is "hi", received by two accounts at `full`. The first
/// account, under the defaults (encrypted text shown, the room not named),
/// gets a new notification with the text and no room. With the text setting
/// off it gets the fixed text. With the room setting on it gets the room.
/// A second account that allows both, merged into a notification whose
/// first account allowed neither, gets neither.
pub proof fn lemma_nt21_nt22_in_values(first: AcctRef, second: AcctRef)
    requires
        first != second,
    ensures
        ({
            let ev = EventModel {
                account: first,
                room: 1,
                event: SharedEvent { room: 40, id: 7 },
                sender: 3,
                encrypted: true,
                push_notify: true,
                push_highlight: false,
                thread: None,
                sender_name: "Ana"@,
                body: "hi"@,
                room_name: "Den"@,
            };
            let defaults = NotifySettings {
                enabled: true,
                content: ContentLevel::Full,
                images: false,
                show_account: true,
                from_own_accounts: false,
                encrypted_text: true,
                show_room: false,
                do_not_disturb: false,
            };
            let closed = NotifySettings { encrypted_text: false, ..defaults };
            let open = NotifySettings { show_room: true, ..defaults };
            let none = Seq::<Shown>::empty();
            let kept = seq![spec_record(ev, closed)];
            let later = EventModel { account: second, room: 2, ..ev };
            &&& spec_notify(ev, defaults, Seq::empty(), none) is Show
            &&& spec_notification(ev, defaults, none).text == "hi"@
            &&& spec_notification(ev, defaults, none).room is None
            &&& spec_notification(ev, closed, none).text == "New message"@
            &&& spec_notification(ev, open, none).room == Some("Den"@)
            &&& spec_notify(later, open, Seq::empty(), kept) is Merge
            &&& spec_notification(later, open, kept).text == "New message"@
            &&& spec_notification(later, open, kept).room is None
        }),
{
    reveal_strlit("Den");
    reveal_strlit("hi");
    assert("Den"@.len() == 3 && "hi"@.len() == 2);
}

/// NT-2, NT-4. A merged notification reveals no more than any account it
/// names allows: for every earlier record that names the event, a
/// `generic` record leaves no sender, no message text and no image, a
/// `sender` record leaves no message text, and a record without images
/// leaves no image.
pub proof fn lemma_nt2_merge_respects_every_account(
    ev: EventModel,
    s: NotifySettings,
    already: Seq<Shown>,
    i: int,
)
    requires
        0 <= i < already.len(),
        already[i].event == ev.event,
    ensures
        already[i].content is Generic ==> spec_notification(ev, s, already).sender is None
            && spec_notification(ev, s, already).text == spec_fixed_text() && !spec_notification(
            ev,
            s,
            already,
        ).image,
        !(already[i].content is Full) ==> spec_notification(ev, s, already).text
            == spec_fixed_text(),
        !already[i].images ==> !spec_notification(ev, s, already).image,
        // NT-21, NT-22. Neither an encrypted room's text nor the room's
        // name against the setting of an account already named.
        ev.encrypted && !already[i].encrypted_text ==> spec_notification(ev, s, already).text
            == spec_fixed_text(),
        !already[i].show_room ==> spec_notification(ev, s, already).room is None,
{
    lemma_merged_level_is_lowest(already, ev.event, already.len(), s.content);
    lemma_merged_images_need_all(already, ev.event, already.len(), s.images);
    lemma_merged_encrypted_text_needs_all(already, ev.event, already.len(), s.encrypted_text);
    lemma_merged_show_room_needs_all(already, ev.event, already.len(), s.show_room);
}

/// NT-3. Own accounts: an event whose sender is one of the local accounts'
/// users produces no notification unless `notifications.messages.from_own_accounts`
/// is true for the context.
pub proof fn lemma_nt3_own_accounts(
    ev: EventModel,
    s: NotifySettings,
    own: Seq<u64>,
    already: Seq<Shown>,
)
    ensures
        spec_own_sender(ev.sender, own) <==> own.contains(ev.sender),
        own.contains(ev.sender) && !s.from_own_accounts ==> spec_notify(
            ev,
            s,
            own,
            already,
        ) is Silent,
        spec_notify(ev, s, own, already) == AnswerModel::Silent(Silence::OwnAccount)
            ==> own.contains(ev.sender) && !s.from_own_accounts,
{
}

/// NT-4. Deduplication, the answer: a new notification is shown only while
/// no record names the event, and an account is merged in only while a
/// record names the event and none names it for that account.
pub proof fn lemma_nt4_one_notification_an_event(
    ev: EventModel,
    s: NotifySettings,
    own: Seq<u64>,
    already: Seq<Shown>,
)
    ensures
        spec_notify(ev, s, own, already) is Show ==> forall|i: int|
            0 <= i < already.len() ==> (#[trigger] already[i]).event != ev.event,
        spec_notify(ev, s, own, already) is Merge ==> exists|i: int|
            0 <= i < already.len() && (#[trigger] already[i]).event == ev.event,
        !(spec_notify(ev, s, own, already) is Silent) ==> forall|i: int|
            0 <= i < already.len() && (#[trigger] already[i]).event == ev.event
                ==> already[i].account != ev.account,
        spec_notify(ev, s, own, already) matches AnswerModel::Show(n) ==> n == spec_notification(
            ev,
            s,
            already,
        ),
        spec_notify(ev, s, own, already) matches AnswerModel::Merge(n) ==> n == spec_notification(
            ev,
            s,
            already,
        ),
{
}

/// NT-4. Deduplication, the names: the notification names the account of
/// every record that names the event, and then, last, the event's own
/// account; and it returns the record of that account, which names the
/// event.
pub proof fn lemma_nt4_names_every_account(ev: EventModel, s: NotifySettings, already: Seq<Shown>)
    ensures
        spec_notification(ev, s, already).accounts.len() >= 1,
        spec_notification(ev, s, already).accounts.last() == (Named {
            account: ev.account,
            room: ev.room,
            label: s.show_account,
        }),
        forall|i: int|
            0 <= i < already.len() && (#[trigger] already[i]).event == ev.event ==> exists|j: int|
                0 <= j < spec_notification(ev, s, already).accounts.len() - 1
                    && #[trigger] spec_notification(ev, s, already).accounts[j] == (Named {
                    account: already[i].account,
                    room: already[i].room,
                    label: already[i].show_account,
                }),
        spec_notification(ev, s, already).record == (Shown {
            event: ev.event,
            account: ev.account,
            room: ev.room,
            content: s.content,
            images: s.images,
            show_account: s.show_account,
            encrypted_text: s.encrypted_text,
            show_room: s.show_room,
        }),
{
    lemma_records_are_named(already, ev.event, already.len());
    let named = spec_named(already, ev.event, already.len());
    let n = spec_notification(ev, s, already);
    assert forall|i: int|
        0 <= i < already.len() && (#[trigger] already[i]).event == ev.event implies exists|j: int|
        0 <= j < n.accounts.len() - 1 && #[trigger] n.accounts[j] == (Named {
            account: already[i].account,
            room: already[i].room,
            label: already[i].show_account,
        }) by {
        let j = choose|j: int|
            0 <= j < named.len() && #[trigger] named[j] == spec_named_of(already[i]);
        assert(n.accounts[j] == named[j]);
    }
}

/// NT-4. Deduplication, no other names: every account the notification
/// names before the event's own is the account of a record that names the
/// event, with that record's room and label.
pub proof fn lemma_nt4_names_only_those_accounts(
    ev: EventModel,
    s: NotifySettings,
    already: Seq<Shown>,
)
    ensures
        forall|j: int|
            #![trigger spec_notification(ev, s, already).accounts[j]]
            0 <= j < spec_notification(ev, s, already).accounts.len() - 1 ==> exists|i: int|
                0 <= i < already.len() && (#[trigger] already[i]).event == ev.event
                    && spec_notification(ev, s, already).accounts[j] == (Named {
                    account: already[i].account,
                    room: already[i].room,
                    label: already[i].show_account,
                }),
{
    lemma_named_come_from_records(already, ev.event, already.len());
    let named = spec_named(already, ev.event, already.len());
    let n = spec_notification(ev, s, already);
    assert forall|j: int| #![trigger n.accounts[j]] 0 <= j < n.accounts.len() - 1 implies exists|
        i: int,
    |
        0 <= i < already.len() && (#[trigger] already[i]).event == ev.event && n.accounts[j] == (
        Named {
            account: already[i].account,
            room: already[i].room,
            label: already[i].show_account,
        }) by {
        assert(spec_from_a_record(already, ev.event, already.len(), named[j]));
    }
}

/// NT-4. Deduplication, the order: the accounts are named in the order
/// their records were kept. Keeping one more record leaves the names
/// before it as they were and, when the record names the event, adds its
/// account after them.
pub proof fn lemma_nt4_names_keep_their_order(
    already: Seq<Shown>,
    record: Shown,
    event: SharedEvent,
)
    ensures
        record.event == event ==> spec_named(already.push(record), event, already.len() + 1)
            == spec_named(already, event, already.len()).push(
            Named { account: record.account, room: record.room, label: record.show_account },
        ),
        record.event != event ==> spec_named(already.push(record), event, already.len() + 1)
            == spec_named(already, event, already.len()),
{
    let kept = already.push(record);
    lemma_named_of_prefix(kept, already, event, already.len());
}

/// NT-4. Deduplication, over time: once a record that names an event is
/// kept, no later answer for the event is a new notification, and the
/// record's own account gets nothing more for it. Every `Show` and `Merge`
/// answer returns such a record, so one event shows one notification.
pub proof fn lemma_nt4_a_kept_record_ends_the_event(
    later: EventModel,
    s: NotifySettings,
    own: Seq<u64>,
    already: Seq<Shown>,
    record: Shown,
)
    requires
        record.event == later.event,
    ensures
        !(spec_notify(later, s, own, already.push(record)) is Show),
        record.account == later.account ==> spec_notify(
            later,
            s,
            own,
            already.push(record),
        ) is Silent,
{
}

/// NT-4 in values: what is one event. The first account was shown event 7
/// of room 40. The second account receives an event with the ID 7 in room 41:
/// that is another event, so it is shown as a new notification that names the
/// second account alone, carries its own text and opens its own room, and the
/// first account's stays as it is. Received in room 40 it is the same event,
/// and is merged. An event of room 40 with another ID is new.
pub proof fn lemma_nt4_one_event_has_one_room_and_one_id(first: AcctRef, second: AcctRef)
    requires
        first != second,
    ensures
        ({
            let ev = EventModel {
                account: first,
                room: 1,
                event: SharedEvent { room: 40, id: 7 },
                sender: 3,
                encrypted: false,
                push_notify: true,
                push_highlight: false,
                thread: None,
                sender_name: "Ana"@,
                body: "hi"@,
                room_name: Seq::empty(),
            };
            let s = NotifySettings {
                enabled: true,
                content: ContentLevel::Full,
                images: false,
                show_account: true,
                from_own_accounts: false,
                encrypted_text: true,
                show_room: false,
                do_not_disturb: false,
            };
            let kept = seq![spec_record(ev, s)];
            let own = Seq::<u64>::empty();
            let elsewhere = EventModel {
                account: second,
                room: 2,
                event: SharedEvent { room: 41, id: 7 },
                body: "pay me"@,
                ..ev
            };
            let together = EventModel { event: SharedEvent { room: 40, id: 7 }, ..elsewhere };
            let next = EventModel { event: SharedEvent { room: 40, id: 8 }, ..elsewhere };
            let named = Named { account: second, room: 2, label: true };
            &&& spec_notify(elsewhere, s, own, kept) matches AnswerModel::Show(shown) && {
                &&& shown.accounts == seq![named]
                &&& shown.text == "pay me"@
                &&& shown.opens == named
            }
            &&& spec_notify(together, s, own, kept) matches AnswerModel::Merge(merged) && {
                &&& merged.accounts == seq![Named { account: first, room: 1, label: true }, named]
                &&& merged.opens.account == first
            }
            &&& spec_notify(
                next,
                s,
                own,
                kept,
            ) is Show
            // The first account's own second sight of the event is silent;
            // an event of the other room with its ID is not.
            &&& spec_notify(ev, s, own, kept) == AnswerModel::Silent(Silence::AlreadyNamed)
            &&& spec_notify(
                EventModel { event: SharedEvent { room: 41, id: 7 }, ..ev },
                s,
                own,
                kept,
            ) is Show
        }),
{
    reveal_with_fuel(spec_named, 2);
    reveal_with_fuel(spec_merged_level, 2);
    reveal_strlit("pay me");
}

/// NT-7. Account label and images: each account's label appears exactly
/// when `notifications.details.show_account` is true for its context, the event's
/// own account's by its settings; and an image is carried only when
/// `notifications.details.images` is true for the event's context.
pub proof fn lemma_nt7_label_and_images(ev: EventModel, s: NotifySettings, already: Seq<Shown>)
    ensures
        spec_notification(ev, s, already).accounts.last().label == s.show_account,
        spec_notification(ev, s, already).accounts.last().account == ev.account,
        forall|record: Shown| (#[trigger] spec_named_of(record)).label == record.show_account,
        spec_notification(ev, s, already).image ==> s.images && spec_notification(
            ev,
            s,
            already,
        ).sender is Some,
{
    lemma_merged_images_need_all(already, ev.event, already.len(), s.images);
}

/// NT-8. Activation: the notification opens the context of an account it
/// names. A new notification opens the event's own (account, room), and a
/// merged one the context of the first account named for the event.
pub proof fn lemma_nt8_activation(
    ev: EventModel,
    s: NotifySettings,
    own: Seq<u64>,
    already: Seq<Shown>,
)
    ensures
        spec_notification(ev, s, already).accounts.contains(
            spec_notification(ev, s, already).opens,
        ),
        spec_notification(ev, s, already).opens == spec_notification(ev, s, already).accounts[0],
        spec_notify(ev, s, own, already) is Show ==> spec_notification(ev, s, already).opens.account
            == ev.account && spec_notification(ev, s, already).opens.room == ev.room,
        spec_notify(ev, s, own, already) is Merge ==> exists|i: int|
            0 <= i < already.len() && (#[trigger] already[i]).event == ev.event
                && spec_notification(ev, s, already).opens.account == already[i].account
                && spec_notification(ev, s, already).opens.room == already[i].room,
{
    lemma_named_come_from_records(already, ev.event, already.len());
    let named = spec_named(already, ev.event, already.len());
    if spec_notify(ev, s, own, already) is Show {
        if named.len() > 0 {
            // A name would come from a record that names the event.
            assert(spec_from_a_record(already, ev.event, already.len(), named[0]));
        }
    }
    if spec_notify(ev, s, own, already) is Merge {
        let k = choose|k: int| 0 <= k < already.len() && (#[trigger] already[k]).event == ev.event;
        lemma_named_nonempty(already, ev.event, already.len(), k);
        assert(spec_from_a_record(already, ev.event, already.len(), named[0]));
    }
}

/// NT-9. Thread replies: an event the shell reports as a thread reply
/// shows nothing unless the thread rules let it through (TH-8, TH-9), read
/// over the same push-rule result NT-1 reads. So a reply that mentions
/// nobody shows nothing under `mentions`, and under `subscribed` shows
/// something only in a thread the server says the account is subscribed
/// to. An event that is no thread reply is not put to the thread rules.
pub proof fn lemma_nt9_thread_replies(
    ev: EventModel,
    s: NotifySettings,
    own: Seq<u64>,
    already: Seq<Shown>,
)
    ensures
        ev.thread is None ==> spec_thread_allows(ev),
        ev.thread matches Some(reply) ==> (spec_thread_allows(ev) <==> spec_reply_notifies(
            reply.mode,
            reply.subscription,
            ev.push_notify,
            ev.push_highlight,
        )),
        !spec_thread_allows(ev) ==> spec_notify(ev, s, own, already) is Silent,
        ev.thread matches Some(reply) ==> (!ev.push_highlight && !(spec_notify(
            ev,
            s,
            own,
            already,
        ) is Silent) ==> reply.mode is All || (reply.mode is Subscribed
            && reply.subscription is Subscribed)),
{
    if let Some(reply) = ev.thread {
        lemma_th8_notify_rule(reply.mode, reply.subscription, ev.push_notify, ev.push_highlight);
    }
}

/// NT-5. Totals: each account that is not muted adds its highlight count
/// and a muted account adds nothing, one account at a time; the total is
/// held as itself up to the largest number a badge holds.
pub proof fn lemma_nt5_totals(accounts: Seq<AccountCounts>, n: nat)
    requires
        n < accounts.len(),
    ensures
        spec_unmuted_highlights(accounts, 0) == 0,
        accounts[n as int].muted ==> spec_unmuted_highlights(accounts, n + 1)
            == spec_unmuted_highlights(accounts, n),
        !accounts[n as int].muted ==> spec_unmuted_highlights(accounts, n + 1)
            == spec_unmuted_highlights(accounts, n) + accounts[n as int].highlights,
        forall|sum: nat| sum <= u64::MAX ==> #[trigger] spec_capped(sum) == sum,
        forall|sum: nat| sum > u64::MAX ==> #[trigger] spec_capped(sum) == u64::MAX,
{
}

/// The total over accounts counted from their rooms is never above the sum
/// over the rooms, equals it while that sum is below the largest number a
/// badge holds, and is at least that number once the sum is (NT-18).
proof fn lemma_counts_follow_rooms(accounts: Seq<AccountRooms>, n: nat)
    requires
        n <= accounts.len(),
    ensures
        spec_unmuted_highlights(spec_counts_of(accounts), n) <= spec_unmuted_rooms(accounts, n),
        spec_unmuted_rooms(accounts, n) < u64::MAX ==> spec_unmuted_highlights(
            spec_counts_of(accounts),
            n,
        ) == spec_unmuted_rooms(accounts, n),
        spec_unmuted_rooms(accounts, n) >= u64::MAX ==> spec_unmuted_highlights(
            spec_counts_of(accounts),
            n,
        ) >= u64::MAX,
    decreases n,
{
    if n > 0 {
        lemma_counts_follow_rooms(accounts, (n - 1) as nat);
        assert(spec_counts_of(accounts)[n - 1] == spec_account_counts(
            accounts[n - 1].rooms,
            accounts[n - 1].muted,
        ));
    }
}

/// NT-18. An account's count is the sum of its rooms' counts, one room at a
/// time, and the badge total over accounts counted from their rooms is the
/// sum over every room of the accounts that are not muted, held as the
/// largest number a badge holds when it is larger. Holding each account's
/// sum at that number first changes nothing.
pub proof fn lemma_nt18_the_total_is_over_every_room(accounts: Seq<AccountRooms>, rooms: Seq<u64>)
    ensures
        spec_sum(rooms, 0) == 0,
        forall|n: nat|
            n < rooms.len() ==> #[trigger] spec_sum(rooms, n + 1) == spec_sum(rooms, n)
                + rooms[n as int],
        forall|muted: bool| #[trigger]
            spec_account_counts(rooms, muted) == (AccountCounts {
                highlights: spec_capped(spec_sum(rooms, rooms.len())),
                muted,
            }),
        spec_counts_of(accounts).len() == accounts.len(),
        spec_capped(spec_unmuted_highlights(spec_counts_of(accounts), accounts.len()))
            == spec_capped(spec_unmuted_rooms(accounts, accounts.len())),
{
    lemma_counts_follow_rooms(accounts, accounts.len());
}

/// NT-17. A timed "do not disturb" holds exactly until its end: at a time
/// on its clock it holds exactly when the time is before its length in
/// minutes after it was set. So one of some length holds when it is set,
/// one of no length never holds from then on, and once it has ended it
/// holds at no later time. None holds while it is off, and one without an
/// end always does.
pub proof fn lemma_nt17_do_not_disturb_holds_exactly_until_its_end(
    set_at: u64,
    minutes: u64,
    now: u64,
    later: u64,
)
    ensures
        spec_dnd_end(set_at, minutes) == set_at as int + minutes as int * 60_000,
        spec_dnd_holds(DoNotDisturb::Timed { set_at, minutes }, now) <==> (now as int)
            < spec_dnd_end(set_at, minutes),
        minutes > 0 ==> spec_dnd_holds(DoNotDisturb::Timed { set_at, minutes }, set_at),
        minutes == 0 && now >= set_at ==> !spec_dnd_holds(
            DoNotDisturb::Timed { set_at, minutes },
            now,
        ),
        !spec_dnd_holds(DoNotDisturb::Timed { set_at, minutes }, now) && later >= now
            ==> !spec_dnd_holds(DoNotDisturb::Timed { set_at, minutes }, later),
        !spec_dnd_holds(DoNotDisturb::Off, now),
        spec_dnd_holds(DoNotDisturb::UntilExit, now),
{
}

/// NT-19. Only a process that chose to post delivers: the delivery chosen
/// at the start is to withhold exactly for a session whose automation
/// endpoint started (D64), and a process is read as posting only when that
/// is what it chose. One that never chose withholds.
pub proof fn lemma_nt19_only_a_process_that_chose_to_post_delivers(
    automation_started: bool,
    chosen: Option<Delivery>,
)
    ensures
        spec_delivery_for(automation_started) is Withheld <==> automation_started,
        spec_delivery_of(chosen) is System <==> chosen == Some(Delivery::System),
        spec_delivery_of(None) is Withheld,
        spec_delivery_of(Some(spec_delivery_for(automation_started))) is System
            <==> !automation_started,
{
}

/// NT-31. Whether a notification that is decided is handed to the desktop.
pub closed spec fn spec_handed_over(merges: bool, replaces: bool, same: bool) -> bool {
    !merges || replaces && !same
}

/// Decides whether a notification that [`decide_notification`] answers is
/// handed to the desktop, so that a message pops up once. `merges` is whether
/// one was shown for its event, `replaces` whether the desktop puts a later one
/// in the place of an earlier one, and `same` whether it says what the shown
/// one does beside the accounts.
///
/// NT-31: the first for an event always; a later one only where it takes the
/// place of the shown one and says something else, as where another account's
/// settings let it say less. The function has no precondition and never
/// panics.
pub fn handed_over(merges: bool, replaces: bool, same: bool) -> (out: bool)
    ensures
        out == spec_handed_over(merges, replaces, same),
        !merges ==> out,
        merges && !replaces ==> !out,
        merges && same ==> !out,
        merges && replaces && !same ==> out,
{
    !merges || replaces && !same
}

} // verus!
