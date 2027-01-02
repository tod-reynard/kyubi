// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Thread rules: which threads kyubi treats as subscribed, what each thread
//! adds to the unread badges, and whether a thread reply notifies.
//!
//! Component 27 of [verification.md](../../../docs/verification.md),
//! properties TH-1 to TH-12. The threads module reads, for each thread, the
//! account's subscription to it (MSC4306, read 2026-12-03 from the
//! proposal's branch `rei/msc_thread_subscriptions`), whether the user
//! started or replied in it, whether someone mentioned the user in it, and
//! the per-thread unread counts matrix-sdk keeps (MSC3773), and asks here
//! (D15):
//!
//! - [`treated_as_subscribed`]: the server's answer where the account uses
//!   thread subscriptions; where it does not, a thread the user started or
//!   replied in, or was mentioned in at any time, counts as subscribed, for
//!   kyubi's own badges and thread list only (the owner's decision of
//!   2026-12-03);
//! - [`thread_badge`] and [`room_badge`]: a subscribed thread counts in
//!   full, any other thread counts its mentions alone, and a thread that is
//!   not subscribed and holds no mention never makes its room unread;
//! - [`reply_notifies`]: a thread reply notifies only when the push rules
//!   say so and, besides, it mentions the user or the resolved
//!   `messages.threads.notify` follows the thread.
//!
//! [`UnreadWait`], in the `wait` module, says what becomes of a thread
//! panel's move to an unread thread that waits for the room's thread list
//! (TH-14 to TH-17).
//!
//! Counts are numbers and the rest are flags: nothing here holds a Matrix
//! identifier.
use vstd::prelude::*;

mod wait;

pub use wait::{ThreadListFacts, UnreadDrop, UnreadLook, UnreadPress, UnreadWait, WaitingMove};

verus! {

/// TH-1, TH-2. Whether kyubi treats a thread as subscribed, for its badges
/// and its thread list. Where the account uses thread subscriptions the
/// server's answer decides, and a thread whose answer is not known yet is
/// not subscribed. Where it does not, a thread the user started or replied
/// in is, and so is a thread someone mentioned the user in, at any time.
pub closed spec fn spec_treated_subscribed(
    subscription: Subscription,
    participated: bool,
    mentioned: bool,
) -> bool {
    subscription is Subscribed || (subscription is Unavailable && (participated || mentioned))
}

/// TH-3. What a timeline that counts in full adds to a badge: its
/// notifications, and never less than its mentions.
pub closed spec fn spec_full_count(counts: UnreadCounts) -> u64 {
    if counts.notifications >= counts.mentions {
        counts.notifications
    } else {
        counts.mentions
    }
}

/// TH-3, TH-4. What a thread adds to a badge: its full count when it is
/// treated as subscribed, and its mentions alone when it is not.
pub closed spec fn spec_thread_count(thread: ThreadFacts) -> u64 {
    if spec_treated_subscribed(thread.subscription, thread.participated, thread.mentioned) {
        spec_full_count(thread.counts)
    } else {
        thread.counts.mentions
    }
}

/// TH-5. The mark a thread shows: `Mention` when it holds an unread mention;
/// otherwise `Unread` when it is treated as subscribed and has something
/// unread; otherwise `Quiet` when it has something unread that counts for
/// nothing; otherwise none.
pub closed spec fn spec_thread_mark(thread: ThreadFacts) -> ThreadMark {
    if thread.counts.mentions > 0 {
        ThreadMark::Mention
    } else if thread.counts.messages == 0 && thread.counts.notifications == 0 {
        ThreadMark::None
    } else if spec_treated_subscribed(thread.subscription, thread.participated, thread.mentioned) {
        ThreadMark::Unread
    } else {
        ThreadMark::Quiet
    }
}

/// TH-3 to TH-5. A thread's badge.
pub closed spec fn spec_thread_badge(thread: ThreadFacts) -> ThreadBadge {
    ThreadBadge {
        mark: spec_thread_mark(thread),
        count: spec_thread_count(thread),
        mentions: thread.counts.mentions,
    }
}

/// TH-7. Whether a thread makes its room unread: its mark is `Unread` or
/// `Mention`.
pub closed spec fn spec_thread_active(thread: ThreadFacts) -> bool {
    spec_thread_mark(thread) is Unread || spec_thread_mark(thread) is Mention
}

/// TH-6. The sum of what the first `n` threads add to the room's count.
pub closed spec fn spec_count_sum(threads: Seq<ThreadFacts>, n: nat) -> nat
    recommends
        n <= threads.len(),
    decreases n,
{
    if n == 0 {
        0
    } else {
        spec_count_sum(threads, (n - 1) as nat) + spec_thread_count(threads[n - 1]) as nat
    }
}

/// TH-6. The sum of the first `n` threads' unread mentions.
pub closed spec fn spec_mention_sum(threads: Seq<ThreadFacts>, n: nat) -> nat
    recommends
        n <= threads.len(),
    decreases n,
{
    if n == 0 {
        0
    } else {
        spec_mention_sum(threads, (n - 1) as nat) + threads[n - 1].counts.mentions as nat
    }
}

/// TH-6. A sum as a badge holds it: the sum, or the largest number a badge
/// holds when the sum is larger.
pub closed spec fn spec_saturate(sum: nat) -> u64 {
    if sum >= u64::MAX {
        u64::MAX
    } else {
        sum as u64
    }
}

/// TH-6, TH-7. A room's badge: the main timeline's full count plus what
/// each thread adds; the main timeline's mentions plus every thread's; and
/// unread exactly when the main timeline has something unread or a thread
/// makes the room unread.
pub closed spec fn spec_room_badge(main: UnreadCounts, threads: Seq<ThreadFacts>) -> RoomBadge {
    RoomBadge {
        unread: main.messages > 0 || main.notifications > 0 || main.mentions > 0 || exists|i: int|
            0 <= i < threads.len() && spec_thread_active(#[trigger] threads[i]),
        count: spec_saturate(spec_full_count(main) as nat + spec_count_sum(threads, threads.len())),
        mentions: spec_saturate(main.mentions as nat + spec_mention_sum(threads, threads.len())),
        called: main.mentions as nat + spec_mention_sum(threads, threads.len()) > 0,
    }
}

/// TH-8. Whether the resolved `messages.threads.notify` follows a thread, so that
/// its replies may notify without a mention: every thread under `all`, a
/// thread the server says the account is subscribed to under `subscribed`,
/// and none under `mentions`. A thread that is only treated as subscribed
/// (TH-2) is not followed.
pub closed spec fn spec_follows(mode: ThreadNotify, subscription: Subscription) -> bool {
    mode is All || (mode is Subscribed && subscription is Subscribed)
}

/// TH-8, TH-9. Whether a thread reply notifies: the push rules say notify
/// and, besides, the reply mentions the user or `messages.threads.notify` follows
/// the thread.
pub closed spec fn spec_reply_notifies(
    mode: ThreadNotify,
    subscription: Subscription,
    push_notify: bool,
    mention: bool,
) -> bool {
    push_notify && (mention || spec_follows(mode, subscription))
}

/// TH-10. Whether the thread list shows a thread under a filter: every
/// thread under `All`, and under `Mine` the threads that are treated as
/// subscribed or that the user started or replied in.
pub closed spec fn spec_listed(
    filter: ThreadFilter,
    subscription: Subscription,
    participated: bool,
    mentioned: bool,
) -> bool {
    filter is All || participated || spec_treated_subscribed(subscription, participated, mentioned)
}

/// TH-11. Whether kyubi offers to subscribe to or unsubscribe from a
/// thread: only where the account uses thread subscriptions.
pub closed spec fn spec_subscription_offered(subscription: Subscription) -> bool {
    !(subscription is Unavailable)
}

/// TH-13. Whether the unread moves stop at a thread: its mark says it holds
/// something unread that counts, or a mention.
pub closed spec fn spec_stops_at(mark: ThreadMark) -> bool {
    mark is Unread || mark is Mention
}

/// TH-13. The thread the unread moves start from: the current one when the
/// list holds it, and none otherwise.
pub closed spec fn spec_start(marks: Seq<ThreadMark>, current: Option<usize>) -> Option<int> {
    match current {
        Some(c) => if c < marks.len() {
            Some(c as int)
        } else {
            None
        },
        None => None,
    }
}

/// TH-13. Whether thread `i` of the list is one an unread move may go to: it
/// holds something unread that counts, and it is not the thread the move
/// starts from.
pub closed spec fn spec_unread_target(
    marks: Seq<ThreadMark>,
    current: Option<usize>,
    i: int,
) -> bool {
    0 <= i < marks.len() && spec_stops_at(marks[i]) && spec_start(marks, current) != Some(i)
}

/// TH-13. How many steps thread `i` is from the start in the move's
/// direction, wrapping at the ends of the list. With no thread to start
/// from, `Next` counts from before the first thread and `Prev` from after
/// the last.
pub closed spec fn spec_steps_to(
    marks: Seq<ThreadMark>,
    current: Option<usize>,
    step: UnreadMove,
    i: int,
) -> int {
    let n = marks.len() as int;
    match (spec_start(marks, current), step) {
        (Some(c), UnreadMove::Next) => if i > c {
            i - c
        } else {
            i + n - c
        },
        (Some(c), UnreadMove::Prev) => if i < c {
            c - i
        } else {
            c + n - i
        },
        (None, UnreadMove::Next) => i + 1,
        (None, UnreadMove::Prev) => n - i,
    }
}

/// TH-13. Whether thread `i` is the nearest thread an unread move may go
/// to: no other such thread is fewer steps away.
pub closed spec fn spec_nearest_unread(
    marks: Seq<ThreadMark>,
    current: Option<usize>,
    step: UnreadMove,
    i: int,
) -> bool {
    &&& spec_unread_target(marks, current, i)
    &&& forall|j: int| #[trigger]
        spec_unread_target(marks, current, j) ==> spec_steps_to(marks, current, step, i)
            <= spec_steps_to(marks, current, step, j)
}

/// The unread counts of a room's main timeline or of one thread, as
/// matrix-sdk keeps them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct UnreadCounts {
    /// Unread messages.
    pub messages: u64,
    /// Unread events the push rules say notify for.
    pub notifications: u64,
    /// Unread events the push rules highlight: mentions.
    pub mentions: u64,
}

/// What is known of the account's subscription to a thread (MSC4306).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Subscription {
    /// The account does not use thread subscriptions: its server does not
    /// offer them, or `messages.threads.subscriptions` is off.
    Unavailable,
    /// The account uses them, and the server's answer for this thread is
    /// not known yet.
    Unknown,
    /// The server says the account is not subscribed.
    Unsubscribed,
    /// The server says the account is subscribed, automatically or by the
    /// user's choice.
    Subscribed,
}

/// The resolved `messages.threads.notify` of a room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ThreadNotify {
    /// `subscribed`: replies in subscribed threads, and mentions.
    Subscribed,
    /// `all`: replies in every thread.
    All,
    /// `mentions`: mentions alone.
    Mentions,
}

/// The facts of one thread.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ThreadFacts {
    /// What is known of the account's subscription to the thread.
    pub subscription: Subscription,
    /// Whether the user started the thread or replied in it.
    pub participated: bool,
    /// Whether someone mentioned the user in the thread, at any time: a
    /// mention the user has read counts as much as an unread one.
    pub mentioned: bool,
    /// The thread's unread counts.
    pub counts: UnreadCounts,
}

/// The mark a thread shows in the thread list and on its root.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ThreadMark {
    /// Nothing unread.
    None,
    /// Something unread that counts for nothing: the thread is not treated
    /// as subscribed and holds no mention.
    Quiet,
    /// Something unread in a thread treated as subscribed.
    Unread,
    /// An unread mention.
    Mention,
}

/// A thread's badge.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ThreadBadge {
    /// The mark the thread shows.
    pub mark: ThreadMark,
    /// What the thread adds to its room's count.
    pub count: u64,
    /// The thread's unread mentions.
    pub mentions: u64,
}

/// A room's badge, with its threads counted in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RoomBadge {
    /// Whether the room shows as unread.
    pub unread: bool,
    /// The room's count.
    pub count: u64,
    /// The room's unread mentions.
    pub mentions: u64,
    /// Whether the count is drawn as one with a mention among it: it has one,
    /// or it is a direct chat's ([`crate::levels::direct_marks`], NL-15).
    pub called: bool,
}

/// The thread list's filter.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ThreadFilter {
    /// Every thread of the room.
    All,
    /// The threads the user is subscribed to or took part in and, where the
    /// account does not use thread subscriptions, those the user was
    /// mentioned in.
    Mine,
}

/// Which way `threads::NextUnread` and `threads::PrevUnread` move in the
/// thread list.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UnreadMove {
    /// Down the list, to the next unread thread.
    Next,
    /// Up the list, to the previous unread thread.
    Prev,
}

/// Decides whether kyubi treats a thread as subscribed, for its badges and
/// its thread list.
///
/// - TH-1: where the account uses thread subscriptions the server's answer
///   decides, whatever the user did in the thread, and a thread whose answer
///   is not known yet is not subscribed.
/// - TH-2: where it does not, a thread the user started or replied in, or
///   was mentioned in at any time, is treated as subscribed, and no other.
///
/// The function has no precondition and never panics.
pub fn treated_as_subscribed(
    subscription: Subscription,
    participated: bool,
    mentioned: bool,
) -> (subscribed: bool)
    ensures
        subscribed == spec_treated_subscribed(subscription, participated, mentioned),
        // TH-1. The server's answer decides.
        subscription is Subscribed ==> subscribed,
        subscription is Unsubscribed || subscription is Unknown ==> !subscribed,
        // TH-2. Without one, taking part or being mentioned does.
        subscription is Unavailable ==> subscribed == (participated || mentioned),
{
    match subscription {
        Subscription::Subscribed => true,
        Subscription::Unsubscribed | Subscription::Unknown => false,
        Subscription::Unavailable => participated || mentioned,
    }
}

/// What a timeline that counts in full adds to a badge (TH-3).
fn full_count(counts: UnreadCounts) -> (count: u64)
    ensures
        count == spec_full_count(counts),
{
    if counts.notifications >= counts.mentions {
        counts.notifications
    } else {
        counts.mentions
    }
}

/// Decides a thread's badge.
///
/// - TH-3: a thread treated as subscribed adds its notifications to its
///   room's count, and never less than its mentions.
/// - TH-4: any other thread adds its mentions alone, so a mention counts in
///   every thread.
/// - TH-5: the mark is `Mention` exactly when the thread holds an unread
///   mention, none exactly when nothing in it is unread, `Unread` only for a
///   thread treated as subscribed, and `Quiet` only for one that is not and
///   adds nothing.
///
/// The function has no precondition and never panics.
pub fn thread_badge(thread: ThreadFacts) -> (badge: ThreadBadge)
    ensures
        badge == spec_thread_badge(thread),
        // TH-4. Mentions always count.
        badge.mentions == thread.counts.mentions,
        badge.count >= thread.counts.mentions,
        // TH-4. A thread that is not treated as subscribed adds nothing else.
        !spec_treated_subscribed(thread.subscription, thread.participated, thread.mentioned)
            ==> badge.count == thread.counts.mentions,
        // TH-3. A thread treated as subscribed counts in full.
        spec_treated_subscribed(thread.subscription, thread.participated, thread.mentioned)
            ==> badge.count >= thread.counts.notifications && (badge.count
            == thread.counts.notifications || badge.count == thread.counts.mentions),
        // TH-5. The mark.
        badge.mark is Mention <==> thread.counts.mentions > 0,
        badge.mark is None <==> thread.counts.messages == 0 && thread.counts.notifications == 0
            && thread.counts.mentions == 0,
        badge.mark is Unread ==> spec_treated_subscribed(
            thread.subscription,
            thread.participated,
            thread.mentioned,
        ),
        badge.mark is Quiet ==> !spec_treated_subscribed(
            thread.subscription,
            thread.participated,
            thread.mentioned,
        ) && badge.count == 0,
{
    let subscribed = treated_as_subscribed(
        thread.subscription,
        thread.participated,
        thread.mentioned,
    );
    let count = if subscribed {
        full_count(thread.counts)
    } else {
        thread.counts.mentions
    };
    let mark = if thread.counts.mentions > 0 {
        ThreadMark::Mention
    } else if thread.counts.messages == 0 && thread.counts.notifications == 0 {
        ThreadMark::None
    } else if subscribed {
        ThreadMark::Unread
    } else {
        ThreadMark::Quiet
    };
    ThreadBadge { mark, count, mentions: thread.counts.mentions }
}

/// The sum of two counts as a badge holds it (TH-6).
fn add_saturating(held: u64, more: u64) -> (total: u64)
    ensures
        total == spec_saturate(held as nat + more as nat),
{
    if held > u64::MAX - more {
        u64::MAX
    } else {
        held + more
    }
}

/// The threads' mentions never sum to more than their counts (TH-4).
proof fn lemma_mentions_within_counts(threads: Seq<ThreadFacts>, n: nat)
    ensures
        spec_mention_sum(threads, n) <= spec_count_sum(threads, n),
    decreases n,
{
    if n > 0 {
        lemma_mentions_within_counts(threads, (n - 1) as nat);
    }
}

/// A count above zero comes from a thread that makes the room unread
/// (TH-7).
proof fn lemma_count_needs_active(threads: Seq<ThreadFacts>, n: nat)
    requires
        n <= threads.len(),
        spec_count_sum(threads, n) > 0,
    ensures
        exists|i: int| 0 <= i < n && spec_thread_active(#[trigger] threads[i]),
    decreases n,
{
    if n > 0 {
        if spec_thread_count(threads[n - 1]) > 0 {
            assert(spec_thread_active(threads[n - 1]));
        } else {
            lemma_count_needs_active(threads, (n - 1) as nat);
            let i = choose|i: int| 0 <= i < n - 1 && spec_thread_active(#[trigger] threads[i]);
            assert(spec_thread_active(threads[i]));
        }
    }
}

/// The sums over the first `n` threads read those threads alone (TH-6).
proof fn lemma_sums_of_prefix(a: Seq<ThreadFacts>, b: Seq<ThreadFacts>, n: nat)
    requires
        n <= a.len(),
        n <= b.len(),
        forall|i: int| 0 <= i < n ==> a[i] == b[i],
    ensures
        spec_count_sum(a, n) == spec_count_sum(b, n),
        spec_mention_sum(a, n) == spec_mention_sum(b, n),
    decreases n,
{
    if n > 0 {
        lemma_sums_of_prefix(a, b, (n - 1) as nat);
    }
}

/// Decides a room's badge from its main timeline's counts and its threads.
///
/// - TH-6: the count is the main timeline's full count plus what each
///   thread adds by [`thread_badge`], and the mentions are the main
///   timeline's plus every thread's. A sum too large for a badge is held as
///   the largest number, never wrapped.
/// - TH-7: the room is unread exactly when the main timeline has something
///   unread, or a thread's mark is `Unread` or `Mention`. A thread that is
///   not treated as subscribed and holds no mention never makes it unread.
///
/// The function has no precondition and never panics.
pub fn room_badge(main: UnreadCounts, threads: &[ThreadFacts]) -> (badge: RoomBadge)
    ensures
        badge == spec_room_badge(main, threads@),
        // TH-6. Mentions always count: the count is never below them.
        badge.count >= badge.mentions,
        badge.mentions >= main.mentions,
        badge.count >= main.notifications,
        // TH-7. Unread from the main timeline or from a thread that counts.
        badge.unread <==> main.messages > 0 || main.notifications > 0 || main.mentions > 0
            || exists|i: int|
            0 <= i < threads@.len() && (spec_thread_mark(#[trigger] threads@[i]) is Unread
                || spec_thread_mark(threads@[i]) is Mention),
        badge.count > 0 ==> badge.unread,
{
    let mut count = full_count(main);
    let mut mentions = main.mentions;
    let mut unread = main.messages > 0 || main.notifications > 0 || main.mentions > 0;
    let mut at: usize = 0;
    while at < threads.len()
        invariant
            at <= threads@.len(),
            count == spec_saturate(
                spec_full_count(main) as nat + spec_count_sum(threads@, at as nat),
            ),
            mentions == spec_saturate(main.mentions as nat + spec_mention_sum(threads@, at as nat)),
            unread <==> main.messages > 0 || main.notifications > 0 || main.mentions > 0 || exists|
                i: int,
            |
                0 <= i < at && spec_thread_active(#[trigger] threads@[i]),
        decreases threads@.len() - at,
    {
        let badge = thread_badge(threads[at]);
        proof {
            // One more thread in each sum.
            assert(spec_count_sum(threads@, (at + 1) as nat) == spec_count_sum(threads@, at as nat)
                + spec_thread_count(threads@[at as int]) as nat);
            assert(spec_mention_sum(threads@, (at + 1) as nat) == spec_mention_sum(
                threads@,
                at as nat,
            ) + threads@[at as int].counts.mentions as nat);
            assert(spec_thread_active(threads@[at as int]) <==> badge.mark is Unread
                || badge.mark is Mention);
        }
        count = add_saturating(count, badge.count);
        mentions = add_saturating(mentions, badge.mentions);
        if matches!(badge.mark, ThreadMark::Unread | ThreadMark::Mention) {
            unread = true;
        }
        at += 1;
    }
    proof {
        let n = threads@.len();
        lemma_mentions_within_counts(threads@, n);
        if spec_count_sum(threads@, n) > 0 {
            lemma_count_needs_active(threads@, n);
        }
    }
    RoomBadge { unread, count, mentions, called: mentions > 0 }
}

/// Decides whether a thread reply notifies, from the resolved
/// `messages.threads.notify`, the server's answer on the thread's subscription, and
/// what the push rules say of the reply: whether they notify, and whether
/// they highlight it as a mention.
///
/// - TH-8: a reply that mentions nobody notifies only in a thread that
///   `messages.threads.notify` follows: every thread under `all`, a thread the server
///   says the account is subscribed to under `subscribed`, none under
///   `mentions`.
/// - TH-9: the rule only narrows. Nothing notifies against the push rules,
///   and a mention the push rules notify for always does.
///
/// The function has no precondition and never panics.
pub fn reply_notifies(
    mode: ThreadNotify,
    subscription: Subscription,
    push_notify: bool,
    mention: bool,
) -> (notifies: bool)
    ensures
        notifies == spec_reply_notifies(mode, subscription, push_notify, mention),
        // TH-9. Never against the push rules, and a mention always.
        notifies ==> push_notify,
        push_notify && mention ==> notifies,
        // TH-8. Without a mention, only in a followed thread.
        notifies && !mention ==> mode is All || (mode is Subscribed && subscription is Subscribed),
        mode is Mentions ==> (notifies <==> push_notify && mention),
        mode is All ==> notifies == push_notify,
{
    let follows = match mode {
        ThreadNotify::All => true,
        ThreadNotify::Subscribed => matches!(subscription, Subscription::Subscribed),
        ThreadNotify::Mentions => false,
    };
    push_notify && (mention || follows)
}

/// Decides whether the thread list shows a thread under a filter.
///
/// TH-10: every thread under `All`; under `Mine` exactly the threads treated
/// as subscribed and the threads the user started or replied in: those the
/// server says the account is subscribed to, those the user took part in
/// and, where the account does not use thread subscriptions, those the user
/// was mentioned in. The function has no precondition and never panics.
pub fn listed(
    filter: ThreadFilter,
    subscription: Subscription,
    participated: bool,
    mentioned: bool,
) -> (shown: bool)
    ensures
        shown == spec_listed(filter, subscription, participated, mentioned),
        filter is All ==> shown,
        filter is Mine ==> (shown <==> subscription is Subscribed || participated || (
        subscription is Unavailable && mentioned)),
{
    match filter {
        ThreadFilter::All => true,
        ThreadFilter::Mine => participated || treated_as_subscribed(
            subscription,
            participated,
            mentioned,
        ),
    }
}

/// Decides whether kyubi offers to subscribe to or unsubscribe from a
/// thread.
///
/// TH-11: exactly where the account uses thread subscriptions. Where it does
/// not, the subscription is kyubi's own reckoning (TH-2) and there is nothing
/// to toggle. The function has no precondition and never panics.
pub fn subscription_offered(subscription: Subscription) -> (offered: bool)
    ensures
        offered == spec_subscription_offered(subscription),
        offered <==> !(subscription is Unavailable),
{
    !matches!(subscription, Subscription::Unavailable)
}

/// Whether the unread moves stop at a thread with this mark.
fn stops_at(mark: ThreadMark) -> (r: bool)
    ensures
        r == spec_stops_at(mark),
{
    matches!(mark, ThreadMark::Unread | ThreadMark::Mention)
}

/// The first thread of `marks[from..to]` that the unread moves stop at.
fn first_unread(marks: &[ThreadMark], from: usize, to: usize) -> (r: Option<usize>)
    requires
        from <= to <= marks@.len(),
    ensures
        r matches Some(i) ==> from <= i < to && spec_stops_at(marks@[i as int]) && forall|j: int|
            from <= j < i ==> !spec_stops_at(#[trigger] marks@[j]),
        r is None ==> forall|j: int| from <= j < to ==> !spec_stops_at(#[trigger] marks@[j]),
{
    let mut i = from;
    while i < to
        invariant
            from <= i <= to <= marks@.len(),
            forall|j: int| from <= j < i ==> !spec_stops_at(#[trigger] marks@[j]),
        decreases to - i,
    {
        if stops_at(marks[i]) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// The last thread of `marks[from..to]` that the unread moves stop at.
fn last_unread(marks: &[ThreadMark], from: usize, to: usize) -> (r: Option<usize>)
    requires
        from <= to <= marks@.len(),
    ensures
        r matches Some(i) ==> from <= i < to && spec_stops_at(marks@[i as int]) && forall|j: int|
            i < j < to ==> !spec_stops_at(#[trigger] marks@[j]),
        r is None ==> forall|j: int| from <= j < to ==> !spec_stops_at(#[trigger] marks@[j]),
{
    let mut i = to;
    while i > from
        invariant
            from <= i <= to <= marks@.len(),
            forall|j: int| i <= j < to ==> !spec_stops_at(#[trigger] marks@[j]),
        decreases i - from,
    {
        i -= 1;
        if stops_at(marks[i]) {
            return Some(i);
        }
    }
    None
}

/// Decides which thread `threads::NextUnread` or `threads::PrevUnread` goes
/// to, from the marks of the listed threads in the list's order (each from
/// [`thread_badge`]), the selected thread's index, and the direction.
///
/// TH-13: the answer is the nearest thread in that direction, wrapping at
/// the ends of the list, whose mark is `Unread` or `Mention`, and never the
/// selected thread itself. It is `None` exactly when no other thread has
/// such a mark. With no thread selected, or a selection the list has
/// outgrown, `Next` gives the first such thread and `Prev` the last. A
/// `Quiet` thread is never a stop: it holds nothing that counts (TH-5). The
/// function has no precondition and never panics.
pub fn next_unread(marks: &[ThreadMark], current: Option<usize>, step: UnreadMove) -> (r: Option<
    usize,
>)
    ensures
        r matches Some(i) ==> spec_nearest_unread(marks@, current, step, i as int),
        r is None <==> forall|j: int| !spec_unread_target(marks@, current, j),
        // The answer is a listed thread with an unread mark, other than the
        // selected one.
        r matches Some(i) ==> i < marks@.len() && (marks@[i as int] is Unread
            || marks@[i as int] is Mention) && current != Some(i),
{
    let n = marks.len();
    let r = match current {
        // From the selected thread, when the list holds it.
        Some(c) if c < n => {
            assert(spec_start(marks@, current) == Some(c as int));
            match step {
                // After the selected thread first, then from the top down
                // to it.
                UnreadMove::Next => match first_unread(marks, c + 1, n) {
                    Some(i) => Some(i),
                    None => first_unread(marks, 0, c),
                },
                // Before the selected thread first, then from the bottom up
                // to it.
                UnreadMove::Prev => match last_unread(marks, 0, c) {
                    Some(i) => Some(i),
                    None => last_unread(marks, c + 1, n),
                },
            }
        },
        // With no thread to start from: the first, or the last.
        _ => {
            assert(spec_start(marks@, current) is None);
            match step {
                UnreadMove::Next => first_unread(marks, 0, n),
                UnreadMove::Prev => last_unread(marks, 0, n),
            }
        },
    };
    proof {
        match r {
            Some(i) => {
                assert(spec_unread_target(marks@, current, i as int));
                assert forall|j: int| #[trigger]
                    spec_unread_target(marks@, current, j) implies spec_steps_to(
                    marks@,
                    current,
                    step,
                    i as int,
                ) <= spec_steps_to(marks@, current, step, j) by {
                    assert(spec_stops_at(marks@[j]));
                }
            },
            None => {
                assert forall|j: int| !spec_unread_target(marks@, current, j) by {
                    if 0 <= j < n {
                        assert(spec_stops_at(marks@[j]) ==> spec_start(marks@, current) == Some(j));
                    }
                }
            },
        }
    }
    r
}

/// TH-1. The server's answer decides: where the account uses thread
/// subscriptions, a thread is treated as subscribed exactly when the server
/// says the account is subscribed, whether or not the user took part in it
/// or was mentioned in it.
pub proof fn lemma_th1_server_answer_decides(
    subscription: Subscription,
    participated: bool,
    mentioned: bool,
)
    ensures
        !(subscription is Unavailable) ==> (spec_treated_subscribed(
            subscription,
            participated,
            mentioned,
        ) <==> subscription is Subscribed),
        spec_treated_subscribed(Subscription::Subscribed, participated, mentioned),
        !spec_treated_subscribed(Subscription::Unsubscribed, participated, mentioned),
        !spec_treated_subscribed(Subscription::Unknown, participated, mentioned),
{
}

/// TH-2. The fallback: where the account does not use thread subscriptions,
/// a thread is treated as subscribed exactly when the user started or
/// replied in it or someone mentioned the user in it. A mention is enough
/// alone, and so is taking part.
pub proof fn lemma_th2_fallback_is_participation_or_mention(participated: bool, mentioned: bool)
    ensures
        spec_treated_subscribed(Subscription::Unavailable, participated, mentioned)
            <==> participated || mentioned,
        spec_treated_subscribed(Subscription::Unavailable, false, true),
        spec_treated_subscribed(Subscription::Unavailable, true, false),
        !spec_treated_subscribed(Subscription::Unavailable, false, false),
{
}

/// TH-3, TH-4. What a thread counts: its notifications, and never less than
/// its mentions, when it is treated as subscribed, and its mentions alone
/// when it is not. So a mention counts in every thread, and a thread that is
/// not treated as subscribed and holds no mention counts nothing.
pub proof fn lemma_th4_mentions_always_count(thread: ThreadFacts)
    ensures
        spec_thread_count(thread) >= thread.counts.mentions,
        spec_treated_subscribed(thread.subscription, thread.participated, thread.mentioned)
            ==> spec_thread_count(thread) >= thread.counts.notifications && (spec_thread_count(
            thread,
        ) == thread.counts.notifications || spec_thread_count(thread) == thread.counts.mentions),
        !spec_treated_subscribed(thread.subscription, thread.participated, thread.mentioned)
            ==> spec_thread_count(thread) == thread.counts.mentions,
        spec_thread_badge(thread).count == spec_thread_count(thread),
        spec_thread_badge(thread).mentions == thread.counts.mentions,
{
}

/// TH-5. The marks: `Mention` exactly for an unread mention, none exactly
/// when nothing is unread, and of the two marks between, `Unread` for a
/// thread treated as subscribed and `Quiet` for one that is not. A thread
/// makes its room unread exactly when its mark is `Unread` or `Mention`.
pub proof fn lemma_th5_marks(thread: ThreadFacts)
    ensures
        spec_thread_mark(thread) is Mention <==> thread.counts.mentions > 0,
        spec_thread_mark(thread) is None <==> thread.counts.messages == 0
            && thread.counts.notifications == 0 && thread.counts.mentions == 0,
        spec_thread_mark(thread) is Unread <==> thread.counts.mentions == 0 && (
        thread.counts.messages > 0 || thread.counts.notifications > 0) && spec_treated_subscribed(
            thread.subscription,
            thread.participated,
            thread.mentioned,
        ),
        spec_thread_mark(thread) is Quiet <==> thread.counts.mentions == 0 && (
        thread.counts.messages > 0 || thread.counts.notifications > 0) && !spec_treated_subscribed(
            thread.subscription,
            thread.participated,
            thread.mentioned,
        ),
        spec_thread_mark(thread) is Quiet ==> spec_thread_count(thread) == 0,
        spec_thread_active(thread) <==> spec_thread_mark(thread) is Unread || spec_thread_mark(
            thread,
        ) is Mention,
        spec_thread_badge(thread).mark == spec_thread_mark(thread),
{
}

/// TH-6. The room's sums: each thread adds its count and its mentions, one
/// thread at a time, and a sum is held as itself up to the largest number a
/// badge holds.
pub proof fn lemma_th6_room_sums(main: UnreadCounts, threads: Seq<ThreadFacts>, n: nat)
    requires
        n < threads.len(),
    ensures
        spec_count_sum(threads, 0) == 0,
        spec_mention_sum(threads, 0) == 0,
        spec_count_sum(threads, n + 1) == spec_count_sum(threads, n) + spec_thread_count(
            threads[n as int],
        ),
        spec_mention_sum(threads, n + 1) == spec_mention_sum(threads, n)
            + threads[n as int].counts.mentions,
        spec_mention_sum(threads, n) <= spec_count_sum(threads, n),
        forall|sum: nat| sum <= u64::MAX ==> #[trigger] spec_saturate(sum) == sum,
        forall|sum: nat| sum > u64::MAX ==> #[trigger] spec_saturate(sum) == u64::MAX,
        spec_room_badge(main, threads).count == spec_saturate(
            spec_full_count(main) as nat + spec_count_sum(threads, threads.len()),
        ),
        spec_room_badge(main, threads).mentions == spec_saturate(
            main.mentions as nat + spec_mention_sum(threads, threads.len()),
        ),
        spec_full_count(main) >= main.notifications && spec_full_count(main) >= main.mentions,
{
    lemma_mentions_within_counts(threads, n);
}

/// TH-7. A quiet thread changes nothing: a thread that is not treated as
/// subscribed and holds no unread mention leaves the room's badge as it is
/// without the thread, whatever else is unread in it. Messages in such a
/// thread are no activity of the room.
pub proof fn lemma_th7_quiet_thread_changes_nothing(
    main: UnreadCounts,
    threads: Seq<ThreadFacts>,
    quiet: ThreadFacts,
)
    requires
        !spec_treated_subscribed(quiet.subscription, quiet.participated, quiet.mentioned),
        quiet.counts.mentions == 0,
    ensures
        spec_room_badge(main, threads.push(quiet)) == spec_room_badge(main, threads),
{
    let grown = threads.push(quiet);
    let n = threads.len();
    lemma_sums_of_prefix(grown, threads, n);
    assert(grown[n as int] == quiet);
    assert(spec_count_sum(grown, grown.len()) == spec_count_sum(grown, n) + spec_thread_count(
        quiet,
    ) as nat);
    assert(spec_mention_sum(grown, grown.len()) == spec_mention_sum(grown, n)
        + quiet.counts.mentions as nat);
    // The quiet thread is not what makes the room unread.
    assert(!spec_thread_active(quiet));
    let with = exists|i: int| 0 <= i < grown.len() && spec_thread_active(#[trigger] grown[i]);
    let without = exists|i: int|
        0 <= i < threads.len() && spec_thread_active(#[trigger] threads[i]);
    if with {
        let i = choose|i: int| 0 <= i < grown.len() && spec_thread_active(#[trigger] grown[i]);
        assert(i < n);
        assert(spec_thread_active(threads[i]));
    }
    if without {
        let i = choose|i: int| 0 <= i < threads.len() && spec_thread_active(#[trigger] threads[i]);
        assert(spec_thread_active(grown[i]));
    }
}

/// TH-8, TH-9. The notify rule: a thread reply notifies only when the push
/// rules say so; a mention they notify for always does; and a reply that
/// mentions nobody does only in a thread `messages.threads.notify` follows: every
/// thread under `all`, one the server says the account is subscribed to
/// under `subscribed`, none under `mentions`. A thread that is only treated
/// as subscribed (TH-2) is not followed.
pub proof fn lemma_th8_notify_rule(
    mode: ThreadNotify,
    subscription: Subscription,
    push_notify: bool,
    mention: bool,
)
    ensures
        spec_reply_notifies(mode, subscription, push_notify, mention) ==> push_notify,
        push_notify && mention ==> spec_reply_notifies(mode, subscription, push_notify, mention),
        spec_reply_notifies(mode, subscription, push_notify, false) <==> push_notify && (mode is All
            || (mode is Subscribed && subscription is Subscribed)),
        spec_follows(mode, subscription) <==> mode is All || (mode is Subscribed
            && subscription is Subscribed),
        !spec_follows(ThreadNotify::Subscribed, Subscription::Unavailable),
        !spec_follows(ThreadNotify::Mentions, subscription),
{
}

/// TH-10, TH-11. The list filter and the subscription toggle: `Mine` shows
/// exactly the threads treated as subscribed and the threads the user
/// started or replied in, which are the threads the server says the account
/// is subscribed to, those the user took part in and, where the account
/// does not use thread subscriptions, those the user was mentioned in. The
/// toggle is offered exactly where the account uses thread subscriptions.
pub proof fn lemma_th10_filter_and_toggle(
    filter: ThreadFilter,
    subscription: Subscription,
    participated: bool,
    mentioned: bool,
)
    ensures
        spec_listed(ThreadFilter::All, subscription, participated, mentioned),
        spec_listed(ThreadFilter::Mine, subscription, participated, mentioned)
            <==> spec_treated_subscribed(subscription, participated, mentioned) || participated,
        spec_listed(ThreadFilter::Mine, subscription, participated, mentioned)
            <==> subscription is Subscribed || participated || (subscription is Unavailable
            && mentioned),
        spec_treated_subscribed(subscription, participated, mentioned) ==> spec_listed(
            filter,
            subscription,
            participated,
            mentioned,
        ),
        spec_subscription_offered(subscription) <==> !(subscription is Unavailable),
{
}

/// TH-13. The next unread thread: a move goes only to a listed thread whose
/// mark is `Unread` or `Mention` and that is not the selected one; the
/// nearest such thread is the only one, since two threads are never the
/// same number of steps away; and every step count is between 1 and the
/// length of the list, so the move wraps at most once.
pub proof fn lemma_th13_the_nearest_unread_thread_is_one(
    marks: Seq<ThreadMark>,
    current: Option<usize>,
    step: UnreadMove,
    i: int,
    j: int,
)
    ensures
        spec_stops_at(ThreadMark::Unread),
        spec_stops_at(ThreadMark::Mention),
        !spec_stops_at(ThreadMark::None),
        !spec_stops_at(ThreadMark::Quiet),
        spec_unread_target(marks, current, i) <==> 0 <= i < marks.len() && (marks[i] is Unread
            || marks[i] is Mention) && !(current matches Some(c) && c == i),
        spec_unread_target(marks, current, i) ==> 1 <= spec_steps_to(marks, current, step, i)
            <= marks.len(),
        spec_unread_target(marks, current, i) && spec_unread_target(marks, current, j)
            && spec_steps_to(marks, current, step, i) == spec_steps_to(marks, current, step, j)
            ==> i == j,
        spec_nearest_unread(marks, current, step, i) && spec_nearest_unread(marks, current, step, j)
            ==> i == j,
{
}

} // verus!
