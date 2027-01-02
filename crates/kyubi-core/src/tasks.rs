// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Background tasks: what each kind of one can do, how far one is, what the
//! user may do to it, when its next request may begin and how long a pause the
//! homeserver gets, what of it is left when it ended or was cut off, and which
//! tasks the view lists, in which order and for how long (D680 to D683), by the
//! limits the user chose for that (D1362). The deletion of many messages is one
//! of them (D468).
//!
//! Component 138 of [verification.md](../../../docs/verification.md),
//! properties BT-1 to BT-21. A task is a [`Work`]: its [`Kind`], one step for
//! each person, room, setting or message, and what the user wants of it. The
//! shell
//!
//! - makes one with [`Work::begin`] and tells it of each step with
//!   [`Work::hear`], and of rooms that come later to the fetching of old
//!   messages with [`Work::more`];
//! - asks [`gate`] before it begins a step, which may first read something, and
//!   again right before the request that acts, and says [`Item::Out`] only
//!   then;
//! - asks [`put_off`] how long to wait when the homeserver put a request off;
//! - offers what [`Work::offers`] says, and hands a press to [`Work::hold`],
//!   [`Work::go_on`] or [`Work::end`];
//! - calls [`Work::cut`] when the worker is gone, writes what [`kept`] says to
//!   the session file, and calls [`Work::cut_off`] for it after a restart;
//! - reads the [`Limits`] from the profile's settings, keeps an [`Entry`] for
//!   each task, with [`shows`]'s answer, and asks [`on_list`], [`order`],
//!   [`summary`], [`outlived`] and [`turns_in`] what the view shows, and
//!   [`spoken`] whether a screen reader is told of its end.
//!
//! A step is its place in the task. Whom or what it is about stays in the
//! shell, and nothing here names it.
use vstd::prelude::*;

verus! {

/// BT-16. What a kind of task can do at all: a file and images do not pause,
/// and images are not cancelled.
pub closed spec fn spec_can(kind: Kind) -> Can {
    match kind {
        Kind::People
        | Kind::Rooms
        | Kind::Settings
        | Kind::Messages
        | Kind::Broadcast
        | Kind::Fetch => Can { hold: true, end: true },
        Kind::Save => Can { hold: false, end: true },
        Kind::Images => Can { hold: false, end: false },
    }
}

/// BT-20. Whether a kind of task only fetches something for this computer, and
/// is no command.
pub closed spec fn spec_only_fetches(kind: Kind) -> bool {
    match kind {
        Kind::Save | Kind::Images | Kind::Fetch => true,
        Kind::People | Kind::Rooms | Kind::Settings | Kind::Messages | Kind::Broadcast => false,
    }
}

/// BT-20. From how many steps on a command is listed at once, by the number that
/// was chosen. None at all are never enough, so 0 is taken for 1.
pub closed spec fn spec_from(chosen: usize) -> nat {
    if chosen == 0 {
        1
    } else {
        chosen as nat
    }
}

/// BT-20 and BT-21. Whether a task ended with a part not done, or was cut off.
pub closed spec fn spec_failed(over: Option<Over>) -> bool {
    match over {
        Some(Over::Missed | Over::Cut) => true,
        _ => false,
    }
}

/// BT-20 and BT-21. How a task is listed: what is fetched once it is slow, but a
/// file below the size never; a command at once from as many steps on as was
/// chosen, and one on several whatever was chosen once it failed, but not the
/// marking of rooms read: what is left of that is still unread in the inbox.
pub closed spec fn spec_shows(does: Does, over: Option<Over>, limits: Limits) -> Shows {
    if spec_only_fetches(does.kind) {
        match (does.kind, does.bytes) {
            (Kind::Save, Some(bytes)) if bytes < limits.files_from => Shows::Never,
            _ => Shows::OnceSlow,
        }
    } else if does.steps >= spec_from(
        if does.reads {
            limits.marked_read_from
        } else {
            limits.at_once_from
        },
    ) || (spec_failed(over) && !does.reads && does.steps >= 2) {
        Shows::AtOnce
    } else {
        Shows::OnceSlow
    }
}

/// BT-17. Whether a task is written to the session file: one on more than one
/// person or room that has not ended, or was cut off. The messages that a
/// deletion leaves can be found again, so that is not kept (D468).
pub closed spec fn spec_kept(kind: Kind, steps: nat, phase: Phase) -> bool {
    &&& kind is People || kind is Rooms
    &&& steps >= 2
    &&& match phase {
        Phase::Over(over) => over is Cut,
        _ => true,
    }
}

/// BT-1. Whether a step may go from one state to another. One whose request is
/// on its way can no longer be said to be refused or never sent.
pub closed spec fn spec_may_move(from: Item, to: Item) -> bool {
    match (from, to) {
        (Item::Waiting, Item::Waiting) => false,
        (Item::Waiting, _) => true,
        (Item::Out, Item::Waiting | Item::Done | Item::Failed | Item::Unclear) => true,
        _ => false,
    }
}

/// BT-1. Whether a task takes that the step at a place stands so now. Of the
/// fetching of old messages a room only ever waits until it is done, or until
/// the user cancelled and it was never sent; of every other kind a step goes as
/// [`spec_may_move`] says.
pub closed spec fn spec_may_hear(work: WorkModel, at: int, item: Item) -> bool {
    &&& 0 <= at < work.items.len()
    &&& spec_may_move(work.items[at], item)
    &&& work.kind is Fetch ==> work.items[at] is Waiting && match item {
        Item::Done => true,
        Item::NotSent => work.wish is End,
        _ => false,
    }
}

/// BT-2. Whether a step goes on: it has not begun, or its request is on its
/// way.
pub closed spec fn spec_goes_on(item: Item) -> bool {
    !spec_ended(item)
}

/// BT-1 and BT-2. Whether what became of a step is known for good.
pub closed spec fn spec_ended(item: Item) -> bool {
    match item {
        Item::Waiting | Item::Out => false,
        Item::Done | Item::Refused | Item::Failed | Item::Unclear | Item::NotSent => true,
    }
}

/// BT-6. How many of the first `n` steps are in a state.
pub closed spec fn spec_count(items: Seq<Item>, item: Item, n: int) -> nat
    decreases n,
{
    if n <= 0 || n > items.len() {
        0
    } else {
        spec_count(items, item, n - 1) + if items[n - 1] == item {
            1nat
        } else {
            0nat
        }
    }
}

/// BT-6. How many steps are in a state.
pub open spec fn spec_all_of(items: Seq<Item>, item: Item) -> nat {
    spec_count(items, item, items.len() as int)
}

/// BT-2. Whether a task is over: no step goes on.
pub closed spec fn spec_over(work: WorkModel) -> bool {
    forall|i: int| 0 <= i < work.items.len() ==> spec_ended(#[trigger] work.items[i])
}

/// BT-2. How a task ended.
pub closed spec fn spec_how_over(work: WorkModel) -> Over {
    if work.cut {
        Over::Cut
    } else if spec_all_of(work.items, Item::Done) == work.items.len() {
        Over::Done
    } else if work.wish is End && spec_all_of(work.items, Item::NotSent) > 0 {
        Over::Stopped
    } else {
        Over::Missed
    }
}

/// BT-2. How a task stands.
pub closed spec fn spec_phase(work: WorkModel) -> Phase {
    if spec_over(work) {
        Phase::Over(spec_how_over(work))
    } else {
        match work.wish {
            Wish::Go => Phase::Running,
            Wish::Hold => if spec_all_of(work.items, Item::Out) > 0 {
                Phase::Holding
            } else {
                Phase::Held
            },
            Wish::End => Phase::Ending,
        }
    }
}

/// BT-7. Whether a step that ended so may be asked about again. Of a broadcast
/// only what failed: a message whose outcome is not known may still go out by
/// itself. Of a deletion all three: a message that is deleted twice is deleted.
/// Nothing of what was fetched.
pub closed spec fn spec_asked_again(kind: Kind, item: Item) -> bool {
    match item {
        Item::Failed => !(kind is Save || kind is Images || kind is Fetch),
        Item::Unclear | Item::NotSent => kind is People || kind is Rooms || kind is Settings
            || kind is Messages,
        _ => false,
    }
}

/// BT-7. The places among the first `n` steps that were not done and may be
/// asked about again, rising.
pub closed spec fn spec_left_first(kind: Kind, items: Seq<Item>, n: int) -> Seq<usize>
    decreases n,
{
    if n <= 0 || n > items.len() {
        Seq::empty()
    } else {
        let before = spec_left_first(kind, items, n - 1);
        if spec_asked_again(kind, items[n - 1]) {
            before.push((n - 1) as usize)
        } else {
            before
        }
    }
}

/// BT-7. What "Go on" and "Try again" ask about: nothing while the task goes
/// on.
pub closed spec fn spec_left(work: WorkModel) -> Seq<usize> {
    if spec_over(work) {
        spec_left_first(work.kind, work.items, work.items.len() as int)
    } else {
        Seq::empty()
    }
}

/// BT-3. What a task offers, by its phase.
pub closed spec fn spec_offers(work: WorkModel) -> Offers {
    let phase = spec_phase(work);
    Offers {
        hold: phase is Running && spec_can(work.kind).hold && spec_all_of(work.items, Item::Waiting)
            > 0,
        go_on: phase is Holding || phase is Held,
        end: (phase is Running || phase is Holding || phase is Held) && spec_can(work.kind).end,
        again: phase is Over && spec_left(work).len() > 0,
    }
}

/// BT-5. What a cut makes of a step.
pub closed spec fn spec_item_cut(item: Item) -> Item {
    match item {
        Item::Waiting => Item::NotSent,
        Item::Out => Item::Unclear,
        _ => item,
    }
}

/// BT-5. What a cut makes of the steps.
pub closed spec fn spec_items_cut(items: Seq<Item>) -> Seq<Item> {
    Seq::new(items.len(), |i: int| spec_item_cut(items[i]))
}

/// BT-1. A task as it begins.
pub closed spec fn spec_begun(kind: Kind, items: nat) -> WorkModel {
    WorkModel { items: Seq::new(items, |i: int| Item::Waiting), kind, wish: Wish::Go, cut: false }
}

/// BT-5. A task that is read back after a restart: it counts as cut off when a
/// step was not finished then, or had not been when the task was cut before.
pub closed spec fn spec_read_back(kind: Kind, items: Seq<Item>) -> WorkModel {
    WorkModel {
        items: spec_items_cut(items),
        kind,
        wish: Wish::Go,
        cut: exists|i: int|
            0 <= i < items.len() && {
                ||| spec_goes_on(#[trigger] items[i])
                ||| items[i] is Unclear
                ||| items[i] is NotSent
            },
    }
}

/// BT-19. Whether so many steps may come to a task: only to the fetching of old
/// messages, while it goes on and was not cancelled, and only as many as a list
/// can hold.
pub closed spec fn spec_may_come(work: WorkModel, steps: nat) -> bool {
    &&& work.kind is Fetch
    &&& !spec_over(work)
    &&& !(work.wish is End)
    &&& work.items.len() + steps <= usize::MAX
}

/// BT-1, BT-4, BT-5 and BT-19. A task after one of the six things that happen to
/// it. What is not legal, or not offered, changes nothing.
pub closed spec fn spec_after(work: WorkModel, act: Act) -> WorkModel {
    match act {
        Act::Hear(at, item) => if spec_may_hear(work, at, item) {
            WorkModel { items: work.items.update(at, item), ..work }
        } else {
            work
        },
        Act::More(steps) => if spec_may_come(work, steps) {
            WorkModel { items: work.items + Seq::new(steps, |i: int| Item::Waiting), ..work }
        } else {
            work
        },
        Act::Hold => if spec_offers(work).hold {
            WorkModel { wish: Wish::Hold, ..work }
        } else {
            work
        },
        Act::GoOn => if spec_offers(work).go_on {
            WorkModel { wish: Wish::Go, ..work }
        } else {
            work
        },
        Act::End => if spec_offers(work).end {
            WorkModel { wish: Wish::End, ..work }
        } else {
            work
        },
        Act::Cut => if spec_over(work) {
            work
        } else {
            WorkModel { items: spec_items_cut(work.items), cut: true, ..work }
        },
    }
}

/// BT-1 to BT-5 and BT-19. A task after things that happened to it, one after
/// the other.
pub open spec fn spec_lived(work: WorkModel, acts: Seq<Act>) -> WorkModel
    decreases acts.len(),
{
    if acts.len() == 0 {
        work
    } else {
        spec_after(spec_lived(work, acts.drop_last()), acts.last())
    }
}

/// BT-3 to BT-5. What holds of a task whatever happened to it: it is held or
/// ended only where that was offered, and one that was cut off is over and
/// left something unfinished.
pub closed spec fn spec_holds(work: WorkModel) -> bool {
    &&& work.wish is Hold ==> spec_can(work.kind).hold
    &&& work.wish is End ==> spec_can(work.kind).end
    &&& work.cut ==> spec_over(work) && exists|i: int|
        0 <= i < work.items.len() && (#[trigger] work.items[i] is Unclear
            || work.items[i] is NotSent)
}

/// BT-8. Whether the next request may begin.
pub closed spec fn spec_gate(wish: Wish, now_ms: u64, until_ms: Option<u64>) -> Gate {
    if wish is End {
        Gate::End
    } else if wish is Hold {
        Gate::Hold
    } else if until_ms is Some && until_ms->0 > now_ms {
        Gate::Wait((until_ms->0 - now_ms) as u64)
    } else {
        Gate::Go
    }
}

/// BT-18. How long a pause the homeserver gets that named one, or named none.
pub closed spec fn spec_pause(asked_ms: Option<u64>) -> u64 {
    match asked_ms {
        None => UNNAMED_PAUSE_MS,
        Some(ms) => if ms < LEAST_PAUSE_MS {
            LEAST_PAUSE_MS
        } else if ms > LONGEST_PAUSE_MS {
            LONGEST_PAUSE_MS
        } else {
            ms
        },
    }
}

/// BT-18. What becomes of a request that the homeserver put off, and of the
/// account's other bulk work.
pub closed spec fn spec_put_off(
    now_ms: u64,
    before: Option<u64>,
    asked_ms: Option<u64>,
    had: u32,
) -> PutOff {
    let own = now_ms + spec_pause(asked_ms);
    let own_ms = if own > u64::MAX {
        u64::MAX
    } else {
        own as u64
    };
    PutOff {
        until_ms: match before {
            Some(until_ms) if until_ms > own_ms => until_ms,
            _ => own_ms,
        },
        again: had < PAUSES && !(asked_ms is Some && asked_ms->0 > LONGEST_PAUSE_MS),
    }
}

/// BT-9. When a task that is listed once it is slow comes on the list, if it goes
/// on until then.
pub closed spec fn spec_comes(entry: Entry, limits: Limits) -> int {
    entry.began_ms + limits.after_ms
}

/// BT-9. Whether a task is on the list at a time.
pub closed spec fn spec_on_list(entry: Entry, limits: Limits, at_ms: int) -> bool {
    match entry.shows {
        Shows::AtOnce => true,
        Shows::Never => false,
        Shows::OnceSlow => match entry.over {
            None => spec_comes(entry, limits) <= at_ms,
            Some((over_ms, _)) => spec_comes(entry, limits) <= over_ms && at_ms < spec_comes(
                entry,
                limits,
            ) + LINGER_MS,
        },
    }
}

/// BT-10. Whether the entry at place `a` stands before the one at place `b`.
pub closed spec fn spec_before(entries: Seq<Entry>, a: int, b: int) -> bool {
    match (entries[a].over, entries[b].over) {
        (None, None) => entries[a].began_ms < entries[b].began_ms || (entries[a].began_ms
            == entries[b].began_ms && a < b),
        (None, Some(_)) => true,
        (Some(_), None) => false,
        (Some((one, _)), Some((other, _))) => one > other || (one == other && a < b),
    }
}

/// BT-10. Whether `order` holds the places of the entries on the list, in the
/// list's order.
pub closed spec fn spec_ordered(
    entries: Seq<Entry>,
    limits: Limits,
    now_ms: int,
    order: Seq<usize>,
) -> bool {
    &&& forall|at: usize| #[trigger]
        order.contains(at) <==> at < entries.len() && spec_on_list(
            entries[at as int],
            limits,
            now_ms,
        )
    &&& forall|p: int, q: int|
        #![trigger order[p], order[q]]
        0 <= p < q < order.len() ==> spec_before(entries, order[p] as int, order[q] as int)
}

/// BT-11. Whether, `after_ms` from now, some entry is on the list that is not
/// now, or the other way round. A time that a clock of 64 bits does not reach
/// never comes.
pub closed spec fn spec_turned(
    entries: Seq<Entry>,
    limits: Limits,
    now_ms: u64,
    after_ms: u64,
) -> bool {
    &&& now_ms + after_ms <= u64::MAX
    &&& exists|i: int|
        0 <= i < entries.len() && spec_on_list(#[trigger] entries[i], limits, now_ms + after_ms)
            != spec_on_list(entries[i], limits, now_ms as int)
}

/// BT-12. Whether an entry is one of those of which so many are kept: of a task
/// that is listed at once and has ended, and was not cut off.
pub closed spec fn spec_stays(entry: Entry) -> bool {
    entry.shows is AtOnce && entry.over is Some && !((entry.over->0).1 is Cut)
}

/// BT-12 and BT-21. How many of those may stand before one that ended so, for it
/// to be kept still: as many as was chosen, and before one with a part not done
/// fifty at least.
pub closed spec fn spec_keeps(over: Over, limits: Limits) -> nat {
    if over is Missed && limits.keep_ended < KEPT_MISSED {
        KEPT_MISSED as nat
    } else {
        limits.keep_ended as nat
    }
}

/// BT-12. How many of the first `n` entries are of those of which so many are
/// kept and stand before the one at place `at`.
pub closed spec fn spec_ahead(entries: Seq<Entry>, at: int, n: int) -> nat
    decreases n,
{
    if n <= 0 || n > entries.len() {
        0
    } else {
        spec_ahead(entries, at, n - 1) + if spec_stays(entries[n - 1]) && spec_before(
            entries,
            n - 1,
            at,
        ) {
            1nat
        } else {
            0nat
        }
    }
}

/// BT-12. Whether the entry at a place is forgotten.
pub closed spec fn spec_outlived(
    entries: Seq<Entry>,
    limits: Limits,
    at: int,
    now_ms: int,
) -> bool {
    let entry = entries[at];
    if entry.shows is AtOnce {
        spec_stays(entry) && spec_ahead(entries, at, entries.len() as int) >= spec_keeps(
            (entry.over->0).1,
            limits,
        )
    } else {
        entry.over is Some && !spec_on_list(entry, limits, now_ms)
    }
}

/// BT-13. Whether an entry counts as going on: it is on the list and not over.
pub closed spec fn spec_active(entry: Entry, limits: Limits, now_ms: int) -> bool {
    entry.over is None && spec_on_list(entry, limits, now_ms)
}

/// BT-13. Whether an entry ended with a part not done, or was cut off, and was
/// not looked at yet. One the user cancelled does not count.
pub closed spec fn spec_unseen(entry: Entry) -> bool {
    entry.shows is AtOnce && !entry.seen && match entry.over {
        Some((_, Over::Missed | Over::Cut)) => true,
        _ => false,
    }
}

/// BT-13. How many of the first `n` entries go on, and how many ended with a
/// part not done that was not looked at yet.
pub closed spec fn spec_summed(entries: Seq<Entry>, limits: Limits, now_ms: int, n: int) -> (
    nat,
    nat,
)
    decreases n,
{
    if n <= 0 || n > entries.len() {
        (0, 0)
    } else {
        let (active, missed) = spec_summed(entries, limits, now_ms, n - 1);
        let entry = entries[n - 1];
        (
            if spec_active(entry, limits, now_ms) {
                active + 1
            } else {
                active
            },
            if spec_unseen(entry) {
                missed + 1
            } else {
                missed
            },
        )
    }
}

/// BT-14. Whether a screen reader is told that a task ended, by its entry right
/// before that and by how it is listed after it.
pub closed spec fn spec_spoken(
    before: Entry,
    after: Shows,
    limits: Limits,
    now_ms: int,
    over: Over,
) -> bool {
    before.over is None && (after is AtOnce || (before.shows is OnceSlow && spec_on_list(
        before,
        limits,
        now_ms,
    ) && !(over is Done)))
}

/// What a task does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// It acts on people: it invites, removes or bans them, or changes their
    /// role.
    People,
    /// It acts on rooms: it joins, leaves or renames them.
    Rooms,
    /// It saves settings of a room.
    Settings,
    /// It acts on messages of a room: it deletes or reports them, reacts to
    /// them or saves their files.
    Messages,
    /// It sends a message to several rooms.
    Broadcast,
    /// It fetches a file to be saved.
    Save,
    /// It loads the images of a room.
    Images,
    /// It fetches the old messages of an account, a step for each of its rooms.
    /// Rooms may come later ([`Work::more`]).
    Fetch,
}

/// How one step of a task stands: a person in a room, a room, a setting, or a
/// message that is deleted.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Item {
    /// The request that acts is not on its way: the step has not begun, only
    /// reads something first, or was put off by the server's rate limit. What is
    /// only fetched waits until it ends, also while a request for it is out.
    Waiting,
    /// The request that acts is on its way. One that only reads never says so.
    Out,
    /// Done. Of a room whose old messages are fetched also when the homeserver
    /// refuses them for good: nothing is left to do about it (D683).
    Done,
    /// The rules said no before anything was sent, and asking again is pointless.
    Refused,
    /// Not done, and known not to be. It can be tried again.
    Failed,
    /// It may be done or not: no answer came that says which.
    Unclear,
    /// Never sent, since the task was cancelled or cut off before.
    NotSent,
}

/// What the user wants of a task.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    /// That it goes on.
    Go,
    /// That it pauses.
    Hold,
    /// That it is cancelled.
    End,
}

/// What a kind of task can do at all.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Can {
    /// It can pause between two steps.
    pub hold: bool,
    /// It can be cancelled.
    pub end: bool,
}

/// How a task ended.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Over {
    /// Every step was done.
    Done,
    /// Some step was not done, or is not known to be.
    Missed,
    /// The user cancelled it, and some step was never begun for that.
    Stopped,
    /// Its worker went away before it was finished.
    Cut,
}

/// How a task stands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// It goes on.
    Running,
    /// It pauses once the answer to the request on its way is in.
    Holding,
    /// It is paused, and nothing of it is on its way that changes anything.
    Held,
    /// It was cancelled, and its worker has not said yet what became of every
    /// step.
    Ending,
    /// It is over.
    Over(Over),
}

/// What a task offers the user now.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Offers {
    /// To pause it.
    pub hold: bool,
    /// To go on after a pause.
    pub go_on: bool,
    /// To cancel it.
    pub end: bool,
    /// To ask again about what is left ([`Work::left`]).
    pub again: bool,
}

/// How many steps of a task are in each state.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Tally {
    /// Not begun, or put off.
    pub waiting: usize,
    /// On their way.
    pub out: usize,
    /// Done.
    pub done: usize,
    /// Refused by the rules.
    pub refused: usize,
    /// Not done.
    pub failed: usize,
    /// Not known.
    pub unclear: usize,
    /// Never begun.
    pub not_sent: usize,
}

/// What happens to a task, as the specification names it.
pub ghost enum Act {
    /// The worker says how the step at a place stands ([`Work::hear`]).
    Hear(int, Item),
    /// So many steps come, at the end ([`Work::more`]).
    More(nat),
    /// The user pauses it ([`Work::hold`]).
    Hold,
    /// The user goes on with it ([`Work::go_on`]).
    GoOn,
    /// The user cancels it ([`Work::end`]).
    End,
    /// Its worker is gone ([`Work::cut`]).
    Cut,
}

/// A task, as the specification reads it.
pub ghost struct WorkModel {
    /// Its steps.
    pub items: Seq<Item>,
    /// What it does.
    pub kind: Kind,
    /// What the user wants of it.
    pub wish: Wish,
    /// Whether it was cut off.
    pub cut: bool,
}

/// A task: its steps, and what the user wants of it. Its fields are private, so
/// a step moves only as BT-1 allows, and the wish only where [`Work::offers`]
/// says so.
pub struct Work {
    /// Its steps.
    items: Vec<Item>,
    /// What it does.
    kind: Kind,
    /// What the user wants of it.
    wish: Wish,
    /// Whether it was cut off.
    cut: bool,
}

impl View for Work {
    type V = WorkModel;

    closed spec fn view(&self) -> WorkModel {
        WorkModel { items: self.items@, kind: self.kind, wish: self.wish, cut: self.cut }
    }
}

/// [`gate`]'s answer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    /// The next request may begin now.
    Go,
    /// Not before the user goes on.
    Hold,
    /// Not before this many milliseconds have passed: the homeserver asked for
    /// a pause. The gate is asked again then.
    Wait(u64),
    /// None may begin any more. What waits was never sent
    /// ([`Item::NotSent`]).
    End,
}

/// How long the pause is that a homeserver asks for without naming a time, in
/// milliseconds (D681).
pub const UNNAMED_PAUSE_MS: u64 = 5_000;

/// The shortest pause, in milliseconds, whatever the homeserver names.
pub const LEAST_PAUSE_MS: u64 = 100;

/// The longest pause a homeserver gets, in milliseconds (D681).
pub const LONGEST_PAUSE_MS: u64 = 3_600_000;

/// How often a step that was put off is sent again (D681).
pub const PAUSES: u32 = 5;

/// [`put_off`]'s answer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PutOff {
    /// Until when no bulk request of the account begins, for [`gate`].
    pub until_ms: u64,
    /// Whether the step waits for that ([`Item::Waiting`]). If not, it counts as
    /// not done ([`Item::Failed`]).
    pub again: bool,
}

/// How long a task that came on the list because it is slow stays there at least,
/// in milliseconds (D680).
pub const LINGER_MS: u64 = 2_000;

/// How many ended tasks may stand before one with a part not done for it to be
/// kept, where fewer were chosen ([`Limits::keep_ended`]): a setting about
/// clutter throws no failure away (D1362).
pub const KEPT_MISSED: usize = 50;

/// What the user chose of what is listed (D1362): settings of a profile
/// (`interface.tasks.*`). Any numbers will do.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// How long a task goes on before it is listed, where it is not at once, in
    /// milliseconds.
    pub after_ms: u64,
    /// From how many people, rooms, settings or messages on a command is listed
    /// at once. 0 is taken for 1.
    pub at_once_from: usize,
    /// From how many rooms on marking them read is (D1082). 0 is taken for 1.
    pub marked_read_from: usize,
    /// From how many bytes on a file is listed at all.
    pub files_from: u64,
    /// How many ended tasks that are listed at once are kept, not counting those
    /// that were cut off.
    pub keep_ended: usize,
}

/// What the list goes by of what a task does, for [`shows`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Does {
    /// Its kind.
    pub kind: Kind,
    /// Whether it marks rooms read.
    pub reads: bool,
    /// How many steps it has.
    pub steps: usize,
    /// How large the file is that it fetches, as far as that is known. Of any kind
    /// but [`Kind::Save`] nobody asks.
    pub bytes: Option<u64>,
}

/// How a task is listed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Shows {
    /// At once, and until it is cleared.
    AtOnce,
    /// Once it has gone on for a while, and gone soon after its end.
    OnceSlow,
    /// Never.
    Never,
}

/// What the list knows of a task. The times are of one clock that does not go
/// back, in milliseconds.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    /// What [`shows`] says of it: with its end once it has one, and none before.
    pub shows: Shows,
    /// When it began.
    pub began_ms: u64,
    /// When it was over and how it ended, or none while it goes on.
    pub over: Option<(u64, Over)>,
    /// Whether the view was on screen since it ended.
    pub seen: bool,
}

/// What the button in the status bar says.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    /// How many listed tasks go on.
    pub active: usize,
    /// How many ended with a part not done, or were cut off, since the view was
    /// last on screen.
    pub missed: usize,
}

impl Work {
    /// BT-3 to BT-5. What holds of a task whatever happened to it.
    #[verifier::type_invariant]
    spec fn holds(self) -> bool {
        spec_holds(self@)
    }

    /// A task of a kind and of so many steps, none of which has begun.
    ///
    /// - BT-1: every step waits, and the task goes on. One of no steps is over
    ///   at once, and done.
    /// - BT-15: the function has no precondition and never panics.
    pub fn begin(kind: Kind, items: usize) -> (work: Work)
        ensures
            work@ == spec_begun(kind, items as nat),
            work@.items.len() == items,
            forall|i: int| 0 <= i < items ==> #[trigger] work@.items[i] is Waiting,
            work@.kind == kind,
            work@.wish is Go,
            !work@.cut,
    {
        let mut waiting: Vec<Item> = Vec::new();
        while waiting.len() < items
            invariant
                waiting@.len() <= items,
                forall|i: int| 0 <= i < waiting@.len() ==> #[trigger] waiting@[i] is Waiting,
            decreases items - waiting@.len(),
        {
            waiting.push(Item::Waiting);
        }
        assert(waiting@ =~= spec_begun(kind, items as nat).items);
        Work { items: waiting, kind, wish: Wish::Go, cut: false }
    }

    /// A task that is read back after a restart, from its kind and what was kept
    /// of its steps.
    ///
    /// - BT-5: a step that waited was never sent, one on its way is unclear, and
    ///   the others are as they were. The task is over, and cut off exactly
    ///   when some step is not finished: it waited or was on its way, or a cut
    ///   before the restart had left it unclear or not sent.
    /// - BT-15: the function has no precondition and never panics.
    pub fn cut_off(kind: Kind, items: &[Item]) -> (work: Work)
        ensures
            work@ == spec_read_back(kind, items@),
            work@.kind == kind,
            work@.wish is Go,
            // Each step, in words of its own.
            work@.items.len() == items@.len(),
            forall|i: int|
                0 <= i < items@.len() ==> match items@[i] {
                    Item::Waiting => #[trigger] work@.items[i] is NotSent,
                    Item::Out => work@.items[i] is Unclear,
                    kept => work@.items[i] == kept,
                },
            // Nothing of it goes on, whatever was kept.
            forall|i: int|
                0 <= i < items@.len() ==> !(#[trigger] work@.items[i] is Waiting) && !(
                work@.items[i] is Out),
            work@.cut <==> exists|i: int|
                0 <= i < work@.items.len() && (#[trigger] work@.items[i] is Unclear
                    || work@.items[i] is NotSent),
    {
        let ghost back = spec_read_back(kind, items@);
        let mut cut = false;
        let mut at: usize = 0;
        while at < items.len()
            invariant
                at <= items@.len(),
                cut <==> exists|i: int|
                    0 <= i < at && {
                        ||| spec_goes_on(#[trigger] items@[i])
                        ||| items@[i] is Unclear
                        ||| items@[i] is NotSent
                    },
            decreases items.len() - at,
        {
            match items[at] {
                Item::Waiting | Item::Out | Item::Unclear | Item::NotSent => cut = true,
                Item::Done | Item::Refused | Item::Failed => {},
            }
            at += 1;
        }
        proof {
            assert forall|i: int| 0 <= i < items@.len() implies back.items[i] == spec_item_cut(
                #[trigger] items@[i],
            ) by {}
        }
        Work { items: items_cut(items), kind, wish: Wish::Go, cut }
    }

    /// What the task does, as it was begun with.
    pub fn kind(&self) -> (kind: Kind)
        ensures
            kind == self@.kind,
    {
        self.kind
    }

    /// Hears from the worker how the step at a place stands now, and says
    /// whether that was taken.
    ///
    /// - BT-1: a step that waits may go anywhere else. One whose request is on
    ///   its way may be done, not done or unclear, or wait again when the server
    ///   put it off; it can no longer be refused or never sent. What became of
    ///   any other is known for good. Of the fetching of old messages a room that
    ///   waits may only be done, or never sent once the user cancelled: never on
    ///   its way, refused, failed or unclear, so that a pause holds at once and
    ///   what failed is tried again. Nothing else is taken, and what is not taken
    ///   changes nothing.
    /// - BT-15: the function has no precondition and never panics, whatever the
    ///   place.
    pub fn hear(&mut self, at: usize, item: Item) -> (taken: bool)
        ensures
            final(self)@ == spec_after(old(self)@, Act::Hear(at as int, item)),
            // When it is taken, state by state: of the fetching of old messages,
            // and of every other kind.
            old(self)@.kind is Fetch ==> (taken <==> {
                &&& at < old(self)@.items.len()
                &&& old(self)@.items[at as int] is Waiting
                &&& item is Done || (item is NotSent && old(self)@.wish is End)
            }),
            !(old(self)@.kind is Fetch) ==> (taken <==> at < old(self)@.items.len() && {
                ||| old(self)@.items[at as int] is Waiting && !(item is Waiting)
                ||| old(self)@.items[at as int] is Out && (item is Waiting || item is Done
                    || item is Failed || item is Unclear)
            }),
            !taken ==> final(self)@ == old(self)@,
            // The one step moves, and nothing else.
            taken ==> final(self)@.items[at as int] == item,
            final(self)@.items.len() == old(self)@.items.len(),
            forall|i: int|
                0 <= i < old(self)@.items.len() && i != at ==> #[trigger] final(self)@.items[i]
                    == old(self)@.items[i],
            final(self)@.wish == old(self)@.wish,
            final(self)@.kind == old(self)@.kind,
            final(self)@.cut == old(self)@.cut,
    {
        if at >= self.items.len() || !may_move(self.items[at], item) {
            return false;
        }
        if matches!(self.kind, Kind::Fetch) && !match (self.items[at], item) {
            (Item::Waiting, Item::Done) => true,
            (Item::Waiting, Item::NotSent) => matches!(self.wish, Wish::End),
            _ => false,
        } {
            // A room is done, or never sent once the user cancelled. Any
            // other word leaves it as it is.
            return false;
        }
        proof {
            use_type_invariant(&*self);
        }
        let mut work = Work { items: Vec::new(), kind: self.kind, wish: Wish::Go, cut: false };
        core::mem::swap(self, &mut work);
        let mut items = work.items;
        items.set(at, item);
        *self = Work { items, ..work };
        true
    }

    /// So many steps come to the task, after those it has. Says whether they were
    /// taken.
    ///
    /// - BT-19: they are when the task fetches old messages, is not over and was
    ///   not cancelled, paused or not, and a list can hold so many. Each of them
    ///   waits; no step that was there changes, and neither does what the user
    ///   wants. Of no other kind, and of none that is over or was cancelled, does
    ///   the number of steps ever change.
    /// - BT-15: the function has no precondition and never panics, whatever the
    ///   number.
    pub fn more(&mut self, steps: usize) -> (taken: bool)
        ensures
            final(self)@ == spec_after(old(self)@, Act::More(steps as nat)),
            // When they are taken, by the kind, the wish and the steps themselves.
            taken <==> {
                &&& old(self)@.kind is Fetch
                &&& (old(self)@.wish is Go || old(self)@.wish is Hold)
                &&& old(self)@.items.len() + steps <= usize::MAX
                &&& exists|i: int|
                    0 <= i < old(self)@.items.len() && (#[trigger] old(self)@.items[i] is Waiting
                        || old(self)@.items[i] is Out)
            },
            // How many there are then, and how each stands.
            taken ==> final(self)@.items.len() == old(self)@.items.len() + steps,
            !taken ==> final(self)@.items.len() == old(self)@.items.len(),
            forall|i: int|
                0 <= i < old(self)@.items.len() ==> #[trigger] final(self)@.items[i] == old(
                    self,
                )@.items[i],
            forall|i: int|
                old(self)@.items.len() <= i < final(self)@.items.len()
                    ==> #[trigger] final(self)@.items[i] == Item::Waiting,
            final(self)@.wish == old(self)@.wish,
            final(self)@.kind == old(self)@.kind,
            final(self)@.cut == old(self)@.cut,
    {
        if !matches!(self.kind, Kind::Fetch) || self.is_over() || matches!(self.wish, Wish::End)
            || steps > usize::MAX - self.items.len() {
            return false;
        }
        proof {
            use_type_invariant(&*self);
        }
        let mut work = Work { items: Vec::new(), kind: self.kind, wish: Wish::Go, cut: false };
        core::mem::swap(self, &mut work);
        let ghost had = work.items@;
        let mut items = work.items;
        let mut come: usize = 0;
        while come < steps
            invariant
                come <= steps,
                had.len() + steps <= usize::MAX,
                items@ =~= had + Seq::new(come as nat, |i: int| Item::Waiting),
            decreases steps - come,
        {
            items.push(Item::Waiting);
            come += 1;
        }
        *self = Work { items, ..work };
        true
    }

    /// The user pauses the task. Says whether that was offered.
    ///
    /// - BT-4: it was offered when the task fetches no file and loads no images,
    ///   was neither paused nor cancelled, and a step waits. No step changes.
    /// - BT-15: the function has no precondition and never panics.
    pub fn hold(&mut self) -> (taken: bool)
        ensures
            final(self)@ == spec_after(old(self)@, Act::Hold),
            taken <==> !(old(self)@.kind is Save || old(self)@.kind is Images) && old(
                self,
            )@.wish is Go && exists|i: int|
                0 <= i < old(self)@.items.len() && #[trigger] old(self)@.items[i] is Waiting,
            taken ==> final(self)@.wish is Hold,
            !taken ==> final(self)@.wish == old(self)@.wish,
            final(self)@.items == old(self)@.items,
            final(self)@.kind == old(self)@.kind,
            final(self)@.cut == old(self)@.cut,
    {
        proof {
            use_type_invariant(&*self);
        }
        if !self.offers().hold {
            return false;
        }
        self.wish = Wish::Hold;
        true
    }

    /// The user goes on with a paused task. Says whether that was offered.
    ///
    /// - BT-4: it was offered when the task was paused and is not over, also
    ///   while the pause waits for an answer. No step changes, and a cancelled
    ///   task does not go on.
    /// - BT-15: the function has no precondition and never panics.
    pub fn go_on(&mut self) -> (taken: bool)
        ensures
            final(self)@ == spec_after(old(self)@, Act::GoOn),
            taken <==> old(self)@.wish is Hold && exists|i: int|
                0 <= i < old(self)@.items.len() && (#[trigger] old(self)@.items[i] is Waiting
                    || old(self)@.items[i] is Out),
            taken ==> final(self)@.wish is Go,
            !taken ==> final(self)@.wish == old(self)@.wish,
            final(self)@.items == old(self)@.items,
            final(self)@.kind == old(self)@.kind,
            final(self)@.cut == old(self)@.cut,
    {
        proof {
            use_type_invariant(&*self);
        }
        if !self.offers().go_on {
            return false;
        }
        self.wish = Wish::Go;
        true
    }

    /// The user cancels the task. Says whether that was offered.
    ///
    /// - BT-4: it was offered when the task does not load images, is not over and
    ///   was not cancelled yet, paused or not. No step changes: what waits is
    ///   not sent only once the worker says so, which may be beginning one just
    ///   now.
    /// - BT-15: the function has no precondition and never panics.
    pub fn end(&mut self) -> (taken: bool)
        ensures
            final(self)@ == spec_after(old(self)@, Act::End),
            taken <==> !(old(self)@.kind is Images) && !(old(self)@.wish is End) && exists|i: int|
                0 <= i < old(self)@.items.len() && (#[trigger] old(self)@.items[i] is Waiting
                    || old(self)@.items[i] is Out),
            taken ==> final(self)@.wish is End,
            !taken ==> final(self)@.wish == old(self)@.wish,
            final(self)@.items == old(self)@.items,
            final(self)@.kind == old(self)@.kind,
            final(self)@.cut == old(self)@.cut,
    {
        proof {
            use_type_invariant(&*self);
        }
        if !self.offers().end {
            return false;
        }
        self.wish = Wish::End;
        true
    }

    /// The task's worker is gone: its account stopped, or all of a broadcast's
    /// did, or kyubi quits.
    ///
    /// - BT-5: a step that waits was never sent, one on its way is unclear, and
    ///   the others stay as they are; the task is then cut off. A task that was
    ///   over already does not change.
    /// - BT-15: the function has no precondition and never panics.
    pub fn cut(&mut self)
        ensures
            final(self)@ == spec_after(old(self)@, Act::Cut),
            // Each step, in words of its own.
            final(self)@.items.len() == old(self)@.items.len(),
            forall|i: int|
                0 <= i < old(self)@.items.len() ==> match old(self)@.items[i] {
                    Item::Waiting => #[trigger] final(self)@.items[i] is NotSent,
                    Item::Out => final(self)@.items[i] is Unclear,
                    kept => final(self)@.items[i] == kept,
                },
            final(self)@.cut <==> old(self)@.cut || exists|i: int|
                0 <= i < old(self)@.items.len() && (#[trigger] old(self)@.items[i] is Waiting
                    || old(self)@.items[i] is Out),
            final(self)@.wish == old(self)@.wish,
            final(self)@.kind == old(self)@.kind,
    {
        if self.is_over() {
            return;
        }
        proof {
            use_type_invariant(&*self);
            lemma_bt2_the_end_is_for_good(self@, Act::Cut);
        }
        self.items = items_cut(self.items.as_slice());
        self.cut = true;
    }

    /// What the user wants of the task, for [`gate`].
    ///
    /// - BT-8: that nothing more of it begins once it is over, however it ended,
    ///   so a worker that outlives a cut is told to end. Until then, what
    ///   [`Work::hold`], [`Work::go_on`] and [`Work::end`] made of it.
    /// - BT-15: the function has no precondition and never panics.
    pub fn wish(&self) -> (wish: Wish)
        ensures
            wish == if spec_over(self@) {
                Wish::End
            } else {
                self@.wish
            },
            self@.cut ==> wish is End,
            (exists|i: int|
                0 <= i < self@.items.len() && (#[trigger] self@.items[i] is Waiting
                    || self@.items[i] is Out)) ==> wish == self@.wish,
    {
        proof {
            use_type_invariant(self);
        }
        if self.is_over() {
            Wish::End
        } else {
            self.wish
        }
    }

    /// How the task stands.
    ///
    /// - BT-2: it is over exactly when no step waits or is on its way. Until
    ///   then it runs, pauses, is paused or ends, as the user wants it, and it
    ///   is paused only once nothing is on its way. A task that is over was cut
    ///   off; or is done, when every step is; or was stopped, when the user
    ///   cancelled it and a step was never sent; or has missed something.
    /// - BT-15: the function has no precondition and never panics.
    pub fn phase(&self) -> (phase: Phase)
        ensures
            phase == spec_phase(self@),
            // Each phase, by the steps themselves.
            phase is Over <==> forall|i: int|
                0 <= i < self@.items.len() ==> !(#[trigger] self@.items[i] is Waiting) && !(
                self@.items[i] is Out),
            phase is Running ==> self@.wish is Go,
            phase is Ending ==> self@.wish is End,
            phase is Holding <==> self@.wish is Hold && exists|i: int|
                0 <= i < self@.items.len() && #[trigger] self@.items[i] is Out,
            phase is Held <==> {
                &&& self@.wish is Hold
                &&& forall|i: int|
                    0 <= i < self@.items.len() ==> !(#[trigger] self@.items[i] is Out)
                &&& exists|i: int|
                    0 <= i < self@.items.len() && #[trigger] self@.items[i] is Waiting
            },
            // How it ended.
            phase == Phase::Over(Over::Cut) <==> self@.cut,
            phase == Phase::Over(Over::Done) <==> forall|i: int|
                0 <= i < self@.items.len() ==> #[trigger] self@.items[i] is Done,
            phase == Phase::Over(Over::Stopped) <==> {
                &&& phase is Over
                &&& !self@.cut
                &&& self@.wish is End
                &&& exists|i: int|
                    0 <= i < self@.items.len() && #[trigger] self@.items[i] is NotSent
            },
    {
        proof {
            use_type_invariant(self);
        }
        let tally = self.tally();
        proof {
            lemma_tallied(tally, self@);
        }
        self.stands(tally)
    }

    /// BT-2. Whether no step goes on.
    fn is_over(&self) -> (over: bool)
        ensures
            over == spec_over(self@),
    {
        let mut at: usize = 0;
        while at < self.items.len()
            invariant
                at <= self@.items.len(),
                forall|i: int| 0 <= i < at ==> spec_ended(#[trigger] self@.items[i]),
            decreases self.items.len() - at,
        {
            if matches!(self.items[at], Item::Waiting | Item::Out) {
                return false;
            }
            at += 1;
        }
        true
    }

    /// BT-2. How the task stands, from its counts.
    fn stands(&self, tally: Tally) -> (phase: Phase)
        requires
            spec_tallied(tally, self@.items, self@.items.len() as int),
        ensures
            phase == spec_phase(self@),
    {
        proof {
            lemma_tallied(tally, self@);
        }
        if tally.waiting > 0 || tally.out > 0 {
            match self.wish {
                Wish::Go => Phase::Running,
                Wish::Hold => if tally.out > 0 {
                    Phase::Holding
                } else {
                    Phase::Held
                },
                Wish::End => Phase::Ending,
            }
        } else if self.cut {
            Phase::Over(Over::Cut)
        } else if tally.done == self.items.len() {
            Phase::Over(Over::Done)
        } else if matches!(self.wish, Wish::End) && tally.not_sent > 0 {
            Phase::Over(Over::Stopped)
        } else {
            Phase::Over(Over::Missed)
        }
    }

    /// What the task offers the user now.
    ///
    /// - BT-3: exactly what [`Work::hold`], [`Work::go_on`] and [`Work::end`]
    ///   would take, and to ask again once the task is over and something is
    ///   left.
    /// - BT-15: the function has no precondition and never panics.
    pub fn offers(&self) -> (offers: Offers)
        ensures
            offers == spec_offers(self@),
            // Each offer, by the wish and the steps themselves.
            offers.hold <==> !(self@.kind is Save || self@.kind is Images) && self@.wish is Go
                && exists|i: int|
                0 <= i < self@.items.len() && #[trigger] self@.items[i] is Waiting,
            offers.go_on <==> self@.wish is Hold && exists|i: int|
                0 <= i < self@.items.len() && (#[trigger] self@.items[i] is Waiting
                    || self@.items[i] is Out),
            offers.end <==> !(self@.kind is Images) && !(self@.wish is End) && exists|i: int|
                0 <= i < self@.items.len() && (#[trigger] self@.items[i] is Waiting
                    || self@.items[i] is Out),
            offers.again <==> {
                &&& forall|i: int|
                    0 <= i < self@.items.len() ==> !(#[trigger] self@.items[i] is Waiting) && !(
                    self@.items[i] is Out)
                &&& match self@.kind {
                    Kind::People | Kind::Rooms | Kind::Settings | Kind::Messages => exists|i: int|
                        0 <= i < self@.items.len() && (#[trigger] self@.items[i] is Failed
                            || self@.items[i] is Unclear || self@.items[i] is NotSent),
                    Kind::Broadcast => exists|i: int|
                        0 <= i < self@.items.len() && #[trigger] self@.items[i] is Failed,
                    Kind::Save | Kind::Images | Kind::Fetch => false,
                }
            },
            // Going on is offered only where pausing was.
            offers.go_on ==> !(self@.kind is Save || self@.kind is Images),
    {
        proof {
            use_type_invariant(self);
        }
        let tally = self.tally();
        proof {
            assert(self.items.len() == self@.items.len());
            lemma_tallied(tally, self@);
            lemma_something_left(tally, self@);
        }
        let can = can(self.kind);
        let left = match self.kind {
            Kind::People | Kind::Rooms | Kind::Settings | Kind::Messages => tally.failed > 0
                || tally.unclear > 0 || tally.not_sent > 0,
            Kind::Broadcast => tally.failed > 0,
            Kind::Save | Kind::Images | Kind::Fetch => false,
        };
        match self.stands(tally) {
            Phase::Running => Offers {
                hold: can.hold && tally.waiting > 0,
                go_on: false,
                end: can.end,
                again: false,
            },
            Phase::Holding | Phase::Held => Offers {
                hold: false,
                go_on: true,
                end: can.end,
                again: false,
            },
            Phase::Ending => Offers { hold: false, go_on: false, end: false, again: false },
            Phase::Over(_) => Offers { hold: false, go_on: false, end: false, again: left },
        }
    }

    /// How many steps are in each state.
    ///
    /// - BT-6: each step is counted once, by its state, so the seven add up to
    ///   the number of steps.
    /// - BT-15: the function has no precondition and never panics.
    pub fn tally(&self) -> (tally: Tally)
        ensures
            tally.waiting as nat == spec_all_of(self@.items, Item::Waiting),
            tally.out as nat == spec_all_of(self@.items, Item::Out),
            tally.done as nat == spec_all_of(self@.items, Item::Done),
            tally.refused as nat == spec_all_of(self@.items, Item::Refused),
            tally.failed as nat == spec_all_of(self@.items, Item::Failed),
            tally.unclear as nat == spec_all_of(self@.items, Item::Unclear),
            tally.not_sent as nat == spec_all_of(self@.items, Item::NotSent),
            tally.waiting + tally.out + tally.done + tally.refused + tally.failed + tally.unclear
                + tally.not_sent == self@.items.len(),
    {
        let mut tally = Tally {
            waiting: 0,
            out: 0,
            done: 0,
            refused: 0,
            failed: 0,
            unclear: 0,
            not_sent: 0,
        };
        let mut at: usize = 0;
        while at < self.items.len()
            invariant
                at <= self@.items.len(),
                spec_tallied(tally, self@.items, at as int),
            decreases self.items.len() - at,
        {
            match self.items[at] {
                Item::Waiting => tally.waiting += 1,
                Item::Out => tally.out += 1,
                Item::Done => tally.done += 1,
                Item::Refused => tally.refused += 1,
                Item::Failed => tally.failed += 1,
                Item::Unclear => tally.unclear += 1,
                Item::NotSent => tally.not_sent += 1,
            }
            at += 1;
        }
        tally
    }

    /// How the step at a place stands, or none where there is none.
    pub fn item(&self, at: usize) -> (item: Option<Item>)
        ensures
            item == if at < self@.items.len() {
                Some(self@.items[at as int])
            } else {
                None
            },
    {
        if at < self.items.len() {
            Some(self.items[at])
        } else {
            None
        }
    }

    /// The places that "Go on" and "Try again" ask about, rising.
    ///
    /// - BT-7: once the task is over, every step that failed, is unclear or was
    ///   never sent, and no other, of a deletion of messages too; none that was
    ///   refused. Of a broadcast only
    ///   what failed, since what is unclear may still go out by itself, and none
    ///   of what was fetched. While the task goes on, none.
    /// - BT-15: the function has no precondition and never panics.
    pub fn left(&self) -> (left: Vec<usize>)
        ensures
            left@ == spec_left(self@),
            // The places, by the steps themselves.
            forall|i: int, j: int|
                #![trigger left@[i], left@[j]]
                0 <= i < j < left@.len() ==> left@[i] < left@[j],
            forall|at: usize| #[trigger]
                left@.contains(at) <==> {
                    &&& at < self@.items.len()
                    &&& match self@.kind {
                        Kind::People
                        | Kind::Rooms
                        | Kind::Settings
                        | Kind::Messages => self@.items[at as int] is Failed
                            || self@.items[at as int] is Unclear
                            || self@.items[at as int] is NotSent,
                        Kind::Broadcast => self@.items[at as int] is Failed,
                        Kind::Save | Kind::Images | Kind::Fetch => false,
                    }
                    &&& forall|i: int|
                        0 <= i < self@.items.len() ==> !(#[trigger] self@.items[i] is Waiting) && !(
                        self@.items[i] is Out)
                },
    {
        let mut left: Vec<usize> = Vec::new();
        if !self.is_over() {
            return left;
        }
        let mut at: usize = 0;
        while at < self.items.len()
            invariant
                at <= self@.items.len(),
                left@ == spec_left_first(self@.kind, self@.items, at as int),
            decreases self.items.len() - at,
        {
            if asked_again(self.kind, self.items[at]) {
                left.push(at);
            }
            at += 1;
        }
        proof {
            lemma_left_first(self@.kind, self@.items, at as int);
        }
        left
    }
}

/// BT-1. Whether a step may go from one state to another.
fn may_move(from: Item, to: Item) -> (may: bool)
    ensures
        may == spec_may_move(from, to),
{
    match from {
        Item::Waiting => !matches!(to, Item::Waiting),
        Item::Out => matches!(to, Item::Waiting | Item::Done | Item::Failed | Item::Unclear),
        Item::Done | Item::Refused | Item::Failed | Item::Unclear | Item::NotSent => false,
    }
}

/// BT-7. Whether a step that ended so may be asked about again.
fn asked_again(kind: Kind, item: Item) -> (again: bool)
    ensures
        again == spec_asked_again(kind, item),
{
    match kind {
        Kind::People
        | Kind::Rooms
        | Kind::Settings
        | Kind::Messages => matches!(
            item,
            Item::Failed | Item::Unclear | Item::NotSent
        ),
        Kind::Broadcast => matches!(item, Item::Failed),
        Kind::Save | Kind::Images | Kind::Fetch => false,
    }
}

/// BT-5. What a cut makes of the steps.
fn items_cut(items: &[Item]) -> (cut: Vec<Item>)
    ensures
        cut@ == spec_items_cut(items@),
{
    let mut cut: Vec<Item> = Vec::new();
    let mut at: usize = 0;
    while at < items.len()
        invariant
            at <= items@.len(),
            cut@.len() == at,
            forall|i: int| 0 <= i < at ==> #[trigger] cut@[i] == spec_item_cut(items@[i]),
        decreases items.len() - at,
    {
        cut.push(
            match items[at] {
                Item::Waiting => Item::NotSent,
                Item::Out => Item::Unclear,
                ended => ended,
            },
        );
        at += 1;
    }
    cut
}

/// BT-6. Whether the seven counts are those of the first `n` steps.
spec fn spec_tallied(tally: Tally, items: Seq<Item>, n: int) -> bool {
    &&& tally.waiting as nat == spec_count(items, Item::Waiting, n)
    &&& tally.out as nat == spec_count(items, Item::Out, n)
    &&& tally.done as nat == spec_count(items, Item::Done, n)
    &&& tally.refused as nat == spec_count(items, Item::Refused, n)
    &&& tally.failed as nat == spec_count(items, Item::Failed, n)
    &&& tally.unclear as nat == spec_count(items, Item::Unclear, n)
    &&& tally.not_sent as nat == spec_count(items, Item::NotSent, n)
    &&& tally.waiting + tally.out + tally.done + tally.refused + tally.failed + tally.unclear
        + tally.not_sent == n
}

/// What a kind of task can do at all.
///
/// - BT-16: all but a file and images can pause, and all but images can be
///   cancelled.
/// - BT-15: the function has no precondition and never panics.
pub fn can(kind: Kind) -> (can: Can)
    ensures
        can == spec_can(kind),
        // Each flag, by the kinds that lack it.
        !can.hold <==> kind is Save || kind is Images,
        !can.end <==> kind is Images,
{
    match kind {
        Kind::People
        | Kind::Rooms
        | Kind::Settings
        | Kind::Messages
        | Kind::Broadcast
        | Kind::Fetch => Can { hold: true, end: true },
        Kind::Save => Can { hold: false, end: true },
        Kind::Images => Can { hold: false, end: false },
    }
}

/// How a task is listed, from what it does and how it ended, if it has, for
/// [`Entry::shows`]. `limits` are what the user chose.
///
/// - BT-20: what is only fetched is listed once it is slow, however much of it
///   there is; a file whose size is known and below the one chosen never is. A
///   command is listed at once from as many steps on as was chosen, for marking
///   rooms read from the number for that, and from one step at least; one on
///   fewer once it is slow.
/// - BT-21: a command on two or more that ended with a part not done, or was cut
///   off, is listed at once whatever was chosen. Marking rooms read is not: what
///   it left is still unread in the inbox.
/// - BT-15: the function has no precondition and never panics, whatever the
///   limits.
pub fn shows(does: Does, over: Option<Over>, limits: Limits) -> (shows: Shows)
    ensures
        shows == spec_shows(does, over, limits),
        // Which are never listed.
        shows is Never <==> does.kind is Save && (does.bytes matches Some(bytes) && bytes
            < limits.files_from),
        // Which at once, by the kinds that are and the numbers.
        shows is AtOnce <==> {
            &&& does.kind is People || does.kind is Rooms || does.kind is Settings
                || does.kind is Messages || does.kind is Broadcast
            &&& does.steps >= 1
            &&& {
                ||| !does.reads && does.steps >= limits.at_once_from
                ||| does.reads && does.steps >= limits.marked_read_from
                ||| !does.reads && does.steps != 1 && (over == Some(Over::Missed) || over == Some(
                    Over::Cut,
                ))
            }
        },
{
    match does.kind {
        Kind::Save => match does.bytes {
            Some(bytes) if bytes < limits.files_from => Shows::Never,
            _ => Shows::OnceSlow,
        },
        Kind::Images | Kind::Fetch => Shows::OnceSlow,
        Kind::People | Kind::Rooms | Kind::Settings | Kind::Messages | Kind::Broadcast => {
            let from = if does.reads {
                limits.marked_read_from
            } else {
                limits.at_once_from
            };
            let failed = matches!(over, Some(Over::Missed | Over::Cut));
            if (does.steps >= 1 && does.steps >= from) || (failed && !does.reads && does.steps
                >= 2) {
                Shows::AtOnce
            } else {
                Shows::OnceSlow
            }
        },
    }
}

/// Whether a task is written to the session file, from its kind, how many
/// steps it has and how it stands.
///
/// - BT-17: one on two people or rooms or more, while it is not over and when
///   it was cut off, whatever the user chose of what is listed. No other ever: an
///   act on one is soon asked for again, a broadcast's rooms would link the
///   accounts it goes through, the messages a deletion left can be found again,
///   and the fetching of old messages goes on by itself.
/// - BT-15: the function has no precondition and never panics.
pub fn kept(kind: Kind, steps: usize, phase: Phase) -> (kept: bool)
    ensures
        kept == spec_kept(kind, steps as nat, phase),
        // Never, and else by the end alone.
        kind is Settings || kind is Messages || kind is Broadcast || kind is Save || kind is Images
            || kind is Fetch ==> !kept,
        steps == 0 || steps == 1 ==> !kept,
        steps >= 2 && (kind is People || kind is Rooms) ==> (!kept <==> phase == Phase::Over(
            Over::Done,
        ) || phase == Phase::Over(Over::Missed) || phase == Phase::Over(Over::Stopped)),
{
    steps >= 2 && matches!(kind, Kind::People | Kind::Rooms) && match phase {
        Phase::Over(over) => matches!(over, Over::Cut),
        Phase::Running | Phase::Holding | Phase::Held | Phase::Ending => true,
    }
}

/// What becomes of a request that the homeserver put off, and until when the
/// account's bulk work waits. `before` is until when it had to wait already,
/// `asked_ms` how long the homeserver asked for, if it named a time, and `had`
/// how often this step was put off before.
///
/// - BT-18: the account waits from now for as long as was asked, for a tenth of
///   a second at least and an hour at most, and for five seconds where no time
///   was named; never for less than it had to already. The step is sent again
///   after that unless it was put off five times before, or for longer than an
///   hour.
/// - BT-15: the function has no precondition and never panics. A sum past the
///   end of the clock is its end.
pub fn put_off(now_ms: u64, before: Option<u64>, asked_ms: Option<u64>, had: u32) -> (put: PutOff)
    ensures
        put == spec_put_off(now_ms, before, asked_ms, had),
        // The later of the two times, in numbers.
        ({
            let asked = match asked_ms {
                None => 5_000int,
                Some(ms) => if ms <= 100 {
                    100
                } else if ms <= 3_600_000 {
                    ms as int
                } else {
                    3_600_000
                },
            };
            let own = if now_ms + asked <= u64::MAX {
                now_ms + asked
            } else {
                u64::MAX as int
            };
            &&& put.until_ms >= own
            &&& before is Some ==> put.until_ms >= before->0
            &&& put.until_ms == own || (before is Some && put.until_ms == before->0)
        }),
        // Whether it is sent again.
        put.again <==> had < 5 && match asked_ms {
            None => true,
            Some(ms) => ms <= 3_600_000,
        },
{
    let (pause_ms, short) = match asked_ms {
        None => (UNNAMED_PAUSE_MS, true),
        Some(ms) => if ms < LEAST_PAUSE_MS {
            (LEAST_PAUSE_MS, true)
        } else if ms > LONGEST_PAUSE_MS {
            (LONGEST_PAUSE_MS, false)
        } else {
            (ms, true)
        },
    };
    let own_ms = now_ms.saturating_add(pause_ms);
    let until_ms = match before {
        Some(until_ms) if until_ms > own_ms => until_ms,
        _ => own_ms,
    };
    PutOff { until_ms, again: had < PAUSES && short }
}

/// Whether the worker may go on with a step, asked before it begins one, which
/// may first read something, and again right before the request that acts.
///
/// - BT-8: none any more once the task was cancelled; none while it is paused;
///   while the pause the homeserver asked for lasts, none for as long as is left
///   of it; else at once. So neither pausing nor going on shortens that pause.
/// - BT-15: the function has no precondition and never panics.
pub fn gate(wish: Wish, now_ms: u64, until_ms: Option<u64>) -> (gate: Gate)
    ensures
        gate == spec_gate(wish, now_ms, until_ms),
        // Each answer, exactly when.
        gate is End <==> wish is End,
        gate is Hold <==> wish is Hold,
        gate is Go <==> wish is Go && match until_ms {
            None => true,
            Some(until) => until <= now_ms,
        },
        gate matches Gate::Wait(ms) ==> ms > 0 && until_ms is Some && now_ms + ms == until_ms->0,
{
    match wish {
        Wish::End => Gate::End,
        Wish::Hold => Gate::Hold,
        Wish::Go => match until_ms {
            Some(until) if until > now_ms => Gate::Wait(until - now_ms),
            _ => Gate::Go,
        },
    }
}

/// Whether a task is on the list now.
///
/// - BT-9: one that is listed at once always, and one that never is never. One
///   that is once it is slow: while it goes on, from so long after it began as
///   was chosen; once it is over, only if it was over that long or longer after it
///   began, and then until two seconds after it came on the list.
/// - BT-15: the function has no precondition and never panics, whatever the
///   times and the limits.
pub fn on_list(entry: Entry, limits: Limits, now_ms: u64) -> (listed: bool)
    ensures
        listed == spec_on_list(entry, limits, now_ms as int),
        // The four cases, by how long each time is after the beginning.
        entry.shows is AtOnce ==> listed,
        entry.shows is Never ==> !listed,
        entry.shows is OnceSlow && entry.over is None ==> (listed <==> now_ms - entry.began_ms
            >= limits.after_ms),
        entry.shows is OnceSlow && entry.over is Some ==> (listed <==> (entry.over->0).0
            - entry.began_ms >= limits.after_ms && now_ms - entry.began_ms - limits.after_ms
            < 2_000),
{
    match entry.shows {
        Shows::AtOnce => true,
        Shows::Never => false,
        Shows::OnceSlow => match entry.over {
            None => been(entry.began_ms, now_ms, limits.after_ms),
            // It came on the list by its end, so that moment is on the clock.
            Some((over_ms, _)) => been(entry.began_ms, over_ms, limits.after_ms) && !been(
                entry.began_ms + limits.after_ms,
                now_ms,
                LINGER_MS,
            ),
        },
    }
}

/// BT-9. Whether so many milliseconds have passed from one time to another,
/// which may also be before it.
fn been(from_ms: u64, to_ms: u64, wait_ms: u64) -> (passed: bool)
    ensures
        passed == (to_ms - from_ms >= wait_ms),
{
    to_ms >= from_ms && to_ms - from_ms >= wait_ms
}

/// BT-10. Whether the entry at place `a` stands before the one at place `b`.
fn before(entries: &[Entry], a: usize, b: usize) -> (first: bool)
    requires
        a < entries@.len(),
        b < entries@.len(),
    ensures
        first == spec_before(entries@, a as int, b as int),
{
    match (entries[a].over, entries[b].over) {
        (None, None) => entries[a].began_ms < entries[b].began_ms || (entries[a].began_ms
            == entries[b].began_ms && a < b),
        (None, Some(_)) => true,
        (Some(_), None) => false,
        (Some((one, _)), Some((other, _))) => one > other || (one == other && a < b),
    }
}

/// BT-10. Whether some places are of the entries, and each stands before every
/// later one.
spec fn spec_ranked(entries: Seq<Entry>, places: Seq<usize>) -> bool {
    &&& forall|p: int| 0 <= p < places.len() ==> #[trigger] places[p] < entries.len()
    &&& forall|p: int, q: int|
        #![trigger places[p], places[q]]
        0 <= p < q < places.len() ==> spec_before(entries, places[p] as int, places[q] as int)
}

/// BT-10 and BT-12. Puts a place that is not there yet among some that stand in
/// the list's order. It looks for where by halves.
fn put_in(entries: &[Entry], places: &mut Vec<usize>, place: usize)
    requires
        spec_ranked(entries@, old(places)@),
        !old(places)@.contains(place),
        place < entries@.len(),
    ensures
        spec_ranked(entries@, final(places)@),
        forall|at: usize| #[trigger]
            final(places)@.contains(at) <==> at == place || old(places)@.contains(at),
{
    let ghost was = places@;
    let mut low: usize = 0;
    let mut high: usize = places.len();
    while low < high
        invariant
            places@ == was,
            low <= high <= was.len(),
            place < entries@.len(),
            !was.contains(place),
            spec_ranked(entries@, was),
            forall|p: int|
                0 <= p < low ==> spec_before(entries@, #[trigger] was[p] as int, place as int),
            forall|p: int|
                high <= p < was.len() ==> spec_before(
                    entries@,
                    place as int,
                    #[trigger] was[p] as int,
                ),
        decreases high - low,
    {
        let middle = low + (high - low) / 2;
        if before(entries, places[middle], place) {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    proof {
        lemma_put_in(entries@, was, was.insert(low as int, place), low as int, place);
    }
    places.insert(low, place);
}

/// The places of the entries on the list, in the order they are drawn.
///
/// - BT-10: those that go on first, the one that began first ahead; then the
///   ended, the one that ended last ahead; of two alike the one with the lower
///   place. Each entry on the list once, and no other.
/// - BT-15: the function has no precondition and never panics.
pub fn order(entries: &[Entry], limits: Limits, now_ms: u64) -> (order: Vec<usize>)
    ensures
        spec_ordered(entries@, limits, now_ms as int, order@),
        // The order, by the times themselves.
        forall|p: int, q: int|
            #![trigger order@[p], order@[q]]
            0 <= p < q < order@.len() ==> {
                let one = entries@[order@[p] as int];
                let other = entries@[order@[q] as int];
                &&& one.over is Some ==> other.over is Some && (one.over->0).0 >= (other.over->0).0
                &&& one.over is None && other.over is None ==> one.began_ms <= other.began_ms
                &&& one.over is Some && other.over is Some && (one.over->0).0 == (other.over->0).0
                    ==> order@[p] < order@[q]
                &&& one.over is None && other.over is None && one.began_ms == other.began_ms
                    ==> order@[p] < order@[q]
            },
{
    let mut order: Vec<usize> = Vec::new();
    let mut at: usize = 0;
    while at < entries.len()
        invariant
            at <= entries@.len(),
            spec_ranked(entries@, order@),
            forall|place: usize| #[trigger]
                order@.contains(place) <==> place < at && spec_on_list(
                    entries@[place as int],
                    limits,
                    now_ms as int,
                ),
        decreases entries.len() - at,
    {
        if on_list(entries[at], limits, now_ms) {
            put_in(entries, &mut order, at);
        }
        at += 1;
    }
    order
}

/// BT-11. When an entry comes on the list or leaves it, if it does after a
/// time though nothing is told, by a clock that has no end.
spec fn spec_turn(entry: Entry, limits: Limits, now_ms: u64) -> Option<int> {
    let turns_ms = if entry.over is None {
        spec_comes(entry, limits)
    } else {
        spec_comes(entry, limits) + LINGER_MS
    };
    if entry.shows is OnceSlow && now_ms < turns_ms && (entry.over is Some ==> spec_comes(
        entry,
        limits,
    ) <= (entry.over->0).0) {
        Some(turns_ms)
    } else {
        None
    }
}

/// BT-11. How many milliseconds from now an entry comes on the list or leaves
/// it, if the clock gets there.
fn turn(entry: Entry, limits: Limits, now_ms: u64) -> (turns: Option<u64>)
    ensures
        turns matches Some(after) ==> after > 0 && now_ms + after <= u64::MAX && spec_turn(
            entry,
            limits,
            now_ms,
        ) == Some(now_ms + after),
        turns is None ==> (spec_turn(entry, limits, now_ms) matches Some(ms) ==> ms > u64::MAX),
{
    if !matches!(entry.shows, Shows::OnceSlow) {
        return None;
    }
    // A moment past the end of the clock never comes.

    let comes_ms = entry.began_ms.checked_add(limits.after_ms);
    let turns_ms = match (comes_ms, entry.over) {
        (Some(comes_ms), Some((over_ms, _))) => if comes_ms <= over_ms {
            comes_ms.checked_add(LINGER_MS)
        } else {
            None
        },
        _ => comes_ms,
    };
    match turns_ms {
        Some(ms) if ms > now_ms => Some(ms - now_ms),
        _ => None,
    }
}

/// How many milliseconds from now the list changes though nothing is reported,
/// or none if it does not. The shell draws again then.
///
/// - BT-11: the least number of milliseconds, never 0, after which some entry is
///   on the list that is not now, or the other way round. A time that the clock
///   does not reach never comes.
/// - BT-15: the function has no precondition and never panics.
pub fn turns_in(entries: &[Entry], limits: Limits, now_ms: u64) -> (turns: Option<u64>)
    ensures
        turns matches Some(after) ==> spec_turned(entries@, limits, now_ms, after) && forall|
            sooner: u64,
        |
            sooner < after ==> !#[trigger] spec_turned(entries@, limits, now_ms, sooner),
        turns is None ==> forall|after: u64|
            !#[trigger] spec_turned(entries@, limits, now_ms, after),
        turns != Some(0u64),
        // What turns: a task that is listed once it is slow comes so long after
        // it began as was chosen, and once it is over goes two seconds later.
        turns matches Some(after) ==> exists|i: int|
            0 <= i < entries@.len() && (#[trigger] entries@[i]).shows is OnceSlow && now_ms + after
                == entries@[i].began_ms + if entries@[i].over is None {
                limits.after_ms as int
            } else {
                limits.after_ms + 2_000
            },
        // And none that does is waited past.
        forall|i: int|
            0 <= i < entries@.len() && (#[trigger] entries@[i]).shows is OnceSlow
                && entries@[i].over is None && now_ms < entries@[i].began_ms + limits.after_ms
                <= u64::MAX ==> turns is Some && now_ms + turns->0 <= entries@[i].began_ms
                + limits.after_ms,
        forall|i: int|
            0 <= i < entries@.len() && (#[trigger] entries@[i]).shows is OnceSlow
                && entries@[i].over is Some && (entries@[i].over->0).0 >= entries@[i].began_ms
                + limits.after_ms && now_ms < entries@[i].began_ms + limits.after_ms + 2_000
                <= u64::MAX ==> turns is Some && now_ms + turns->0 <= entries@[i].began_ms
                + limits.after_ms + 2_000,
{
    let mut turns: Option<u64> = None;
    let mut at: usize = 0;
    while at < entries.len()
        invariant
            at <= entries@.len(),
            turns matches Some(after) ==> after > 0 && now_ms + after <= u64::MAX && exists|i: int|
                0 <= i < at && spec_turn(#[trigger] entries@[i], limits, now_ms) == Some(
                    now_ms + after,
                ),
            forall|i: int|
                0 <= i < at ==> (spec_turn(#[trigger] entries@[i], limits, now_ms) matches Some(ms)
                    ==> ms > u64::MAX || (turns is Some && now_ms + turns->0 <= ms)),
        decreases entries.len() - at,
    {
        let own = turn(entries[at], limits, now_ms);
        turns =
        match (turns, own) {
            (Some(first), Some(after)) if after >= first => Some(first),
            (Some(first), None) => Some(first),
            _ => own,
        };
        at += 1;
    }
    turns
}

/// The places of the entries the shell forgets, rising.
///
/// - BT-12: of those that are not listed at once, each that is over and not on the
///   list, which never comes back to it. Of those that are, ended and were not
///   cut off, each before which as many of them stand as are kept: the one that
///   ended last stands first, of two alike the one with the lower place. None
///   that is listed at once and was cut off, and such a one takes no place among
///   the kept. None that goes on.
/// - BT-21: one that ended with a part not done only where fifty stand before it,
///   if fewer are kept.
/// - BT-15: the function has no precondition and never panics, whatever the
///   limits.
pub fn outlived(entries: &[Entry], limits: Limits, now_ms: u64) -> (gone: Vec<usize>)
    ensures
        forall|i: int, j: int|
            #![trigger gone@[i], gone@[j]]
            0 <= i < j < gone@.len() ==> gone@[i] < gone@[j],
        forall|at: usize| #[trigger]
            gone@.contains(at) <==> at < entries@.len() && spec_outlived(
                entries@,
                limits,
                at as int,
                now_ms as int,
            ),
        // None that goes on, whatever the rest says.
        forall|at: usize| #[trigger]
            gone@.contains(at) ==> at < entries@.len() && entries@[at as int].over is Some,
        // Nor one that is listed at once and was cut off.
        forall|at: usize| #[trigger]
            gone@.contains(at) && entries@[at as int].shows is AtOnce ==> !((
            entries@[at as int].over->0).1 is Cut),
        // One that is listed once it is slow, by how long each time is after the
        // beginning; and one that never is, as soon as it is over.
        forall|at: usize|
            at < entries@.len() && entries@[at as int].shows is OnceSlow
                && entries@[at as int].over is Some ==> (#[trigger] gone@.contains(at) <==> (
            entries@[at as int].over->0).0 - entries@[at as int].began_ms < limits.after_ms
                || now_ms - entries@[at as int].began_ms - limits.after_ms >= 2_000),
        forall|at: usize|
            at < entries@.len() && entries@[at as int].shows is Never
                && entries@[at as int].over is Some ==> #[trigger] gone@.contains(at),
        // None that is listed at once while there are no more than are kept, and
        // none with a part not done while there are no more than fifty. Where
        // none is kept, each that was done or cancelled.
        forall|at: usize| #[trigger]
            gone@.contains(at) && entries@[at as int].shows is AtOnce ==> entries@.len()
                > limits.keep_ended && ((entries@[at as int].over->0).1 is Missed ==> entries@.len()
                > 50),
        limits.keep_ended == 0 ==> forall|at: usize|
            at < entries@.len() && entries@[at as int].shows is AtOnce
                && entries@[at as int].over is Some && ((entries@[at as int].over->0).1 is Done || (
            entries@[at as int].over->0).1 is Stopped) ==> #[trigger] gone@.contains(at),
        // Of those, none goes before one that ended sooner, but that one with a
        // part not done outlasts those without.
        forall|a: usize, b: usize|
            #![trigger gone@.contains(a), gone@.contains(b)]
            gone@.contains(a) && b < entries@.len() && !gone@.contains(b)
                && entries@[a as int].shows is AtOnce && entries@[b as int].shows is AtOnce
                && entries@[b as int].over is Some && !((entries@[b as int].over->0).1 is Cut) && ((
            entries@[b as int].over->0).1 is Missed ==> (entries@[a as int].over->0).1 is Missed)
                ==> (entries@[a as int].over->0).0 <= (entries@[b as int].over->0).0,
{
    // The places of those of which so many are kept, the last ended first.
    let mut stay: Vec<usize> = Vec::new();
    let mut at: usize = 0;
    while at < entries.len()
        invariant
            at <= entries@.len(),
            spec_ranked(entries@, stay@),
            forall|place: usize| #[trigger]
                stay@.contains(place) <==> place < at && spec_stays(entries@[place as int]),
        decreases entries.len() - at,
    {
        if stays(entries[at]) {
            put_in(entries, &mut stay, at);
        }
        at += 1;
    }
    let mut gone: Vec<usize> = Vec::new();
    let mut at: usize = 0;
    while at < entries.len()
        invariant
            at <= entries@.len(),
            spec_ranked(entries@, stay@),
            forall|place: usize| #[trigger]
                stay@.contains(place) <==> place < entries@.len() && spec_stays(
                    entries@[place as int],
                ),
            forall|i: int| 0 <= i < gone@.len() ==> #[trigger] gone@[i] < at,
            forall|i: int, j: int|
                #![trigger gone@[i], gone@[j]]
                0 <= i < j < gone@.len() ==> gone@[i] < gone@[j],
            forall|place: usize| #[trigger]
                gone@.contains(place) <==> place < at && spec_outlived(
                    entries@,
                    limits,
                    place as int,
                    now_ms as int,
                ),
        decreases entries.len() - at,
    {
        let entry = entries[at];
        let goes = if !matches!(entry.shows, Shows::AtOnce) {
            entry.over.is_some() && !on_list(entry, limits, now_ms)
        } else if stays(entry) {
            let keep = if matches!(entry.over, Some((_, Over::Missed))) && limits.keep_ended
                < KEPT_MISSED {
                KEPT_MISSED
            } else {
                limits.keep_ended
            };
            behind(entries, &stay, keep, at)
        } else {
            false
        };
        proof {
            broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

        }
        if goes {
            gone.push(at);
        }
        at += 1;
    }
    proof {
        let all = entries@.len() as int;
        assert forall|at: usize| #[trigger]
            gone@.contains(at) && entries@[at as int].shows is AtOnce implies entries@.len()
            > limits.keep_ended && ((entries@[at as int].over->0).1 is Missed ==> entries@.len()
            > 50) by {
            lemma_ahead_of_few(entries@, at as int, all, all);
        }
        assert forall|a: usize, b: usize|
            #![trigger gone@.contains(a), gone@.contains(b)]
            gone@.contains(a) && b < entries@.len() && !gone@.contains(b)
                && entries@[a as int].shows is AtOnce && entries@[b as int].shows is AtOnce
                && entries@[b as int].over is Some && !((entries@[b as int].over->0).1 is Cut) && ((
            entries@[b as int].over->0).1 is Missed ==> (
            entries@[a as int].over->0).1 is Missed) implies (entries@[a as int].over->0).0 <= (
        entries@[b as int].over->0).0 by {
            if spec_before(entries@, a as int, b as int) {
                lemma_ahead_grows(entries@, a as int, b as int, all);
            }
        }
    }
    gone
}

/// BT-12. Whether so many or more of those that are kept stand before one of
/// them. `stay` holds the places of them all, in the list's order.
fn behind(entries: &[Entry], stay: &[usize], keep: usize, at: usize) -> (behind: bool)
    requires
        spec_ranked(entries@, stay@),
        forall|place: usize| #[trigger]
            stay@.contains(place) <==> place < entries@.len() && spec_stays(entries@[place as int]),
        at < entries@.len(),
        spec_stays(entries@[at as int]),
    ensures
        behind == (spec_ahead(entries@, at as int, entries@.len() as int) >= keep),
{
    if keep == 0 {
        return true;
    }
    proof {
        assert(entries.len() == entries@.len());
        lemma_behind_the_last(entries@, stay@, keep as int, at);
    }
    stay.len() >= keep && before(entries, stay[keep - 1], at)
}

/// BT-12. Whether an entry is one of those of which so many are kept.
fn stays(entry: Entry) -> (stays: bool)
    ensures
        stays == spec_stays(entry),
{
    matches!(entry.shows, Shows::AtOnce) && match entry.over {
        Some((_, over)) => !matches!(over, Over::Cut),
        None => false,
    }
}

/// What the button in the status bar counts.
///
/// - BT-13: `active` counts the entries on the list that are not over; `missed`
///   those that are listed at once, ended with a part not done or were cut off,
///   and that the view has not shown since. One the user cancelled is not counted.
/// - BT-15: the function has no precondition and never panics.
pub fn summary(entries: &[Entry], limits: Limits, now_ms: u64) -> (summary: Summary)
    ensures
        summary.active as nat == spec_summed(
            entries@,
            limits,
            now_ms as int,
            entries@.len() as int,
        ).0,
        summary.missed as nat == spec_summed(
            entries@,
            limits,
            now_ms as int,
            entries@.len() as int,
        ).1,
        // When there is something to say, in words of its own.
        summary.active == 0 <==> forall|i: int|
            0 <= i < entries@.len() && (#[trigger] entries@[i]).over is None
                ==> entries@[i].shows is Never || (entries@[i].shows is OnceSlow && now_ms
                - entries@[i].began_ms < limits.after_ms),
        summary.missed == 0 <==> forall|i: int|
            0 <= i < entries@.len() && (#[trigger] entries@[i]).shows is AtOnce
                && entries@[i].over is Some && ((entries@[i].over->0).1 is Missed || (
            entries@[i].over->0).1 is Cut) ==> entries@[i].seen,
        summary.active + summary.missed <= entries@.len(),
{
    let mut active: usize = 0;
    let mut missed: usize = 0;
    let mut at: usize = 0;
    while at < entries.len()
        invariant
            at <= entries@.len(),
            active as nat == spec_summed(entries@, limits, now_ms as int, at as int).0,
            missed as nat == spec_summed(entries@, limits, now_ms as int, at as int).1,
            active + missed <= at,
            active == 0 <==> forall|i: int|
                0 <= i < at ==> !spec_active(#[trigger] entries@[i], limits, now_ms as int),
            missed == 0 <==> forall|i: int| 0 <= i < at ==> !spec_unseen(#[trigger] entries@[i]),
        decreases entries.len() - at,
    {
        let entry = entries[at];
        match entry.over {
            None => if on_list(entry, limits, now_ms) {
                active += 1;
            },
            Some((_, over)) => if matches!(entry.shows, Shows::AtOnce) && !entry.seen
                && matches!(
                over,
                Over::Missed | Over::Cut
            ) {
                missed += 1;
            },
        }
        at += 1;
    }
    Summary { active, missed }
}

/// Whether a screen reader is told that a task ended. `before` is its entry as
/// it stood right before the end was entered, `after` what [`shows`] says of it
/// with that end, `now_ms` the time of the end and `over` how it ended.
///
/// - BT-14: exactly when the entry had no end yet, and the task is listed at once
///   with that end, or was on the list for being slow and is not done.
/// - BT-15: the function has no precondition and never panics.
pub fn spoken(before: Entry, after: Shows, limits: Limits, now_ms: u64, over: Over) -> (said: bool)
    ensures
        said == spec_spoken(before, after, limits, now_ms as int, over),
        // Only once.
        said ==> before.over is None,
        // Which ends, by how long the task went on.
        before.over is None ==> {
            &&& after is AtOnce ==> said
            &&& !(after is AtOnce) && before.shows is OnceSlow ==> (said <==> now_ms
                - before.began_ms >= limits.after_ms && over != Over::Done)
            &&& !(after is AtOnce) && !(before.shows is OnceSlow) ==> !said
        },
{
    before.over.is_none() && (matches!(after, Shows::AtOnce) || (
    matches!(
        before.shows,
        Shows::OnceSlow
    ) && on_list(before, limits, now_ms)
        && !matches!(over, Over::Done)))
}

/// BT-1, in values: where a step may go from each state.
pub proof fn lemma_bt1_moves_in_values()
    ensures
// One that waits: to its request, to any end at once, never to itself.

        !spec_may_move(Item::Waiting, Item::Waiting),
        spec_may_move(Item::Waiting, Item::Out),
        spec_may_move(Item::Waiting, Item::Done),
        spec_may_move(Item::Waiting, Item::Refused),
        spec_may_move(Item::Waiting, Item::Failed),
        spec_may_move(Item::Waiting, Item::Unclear),
        spec_may_move(Item::Waiting, Item::NotSent),
        // One on its way: back, when the server put it off, or to what came of
        // it. It was sent, so it cannot be refused or never sent.
        spec_may_move(Item::Out, Item::Waiting),
        !spec_may_move(Item::Out, Item::Out),
        spec_may_move(Item::Out, Item::Done),
        !spec_may_move(Item::Out, Item::Refused),
        spec_may_move(Item::Out, Item::Failed),
        spec_may_move(Item::Out, Item::Unclear),
        !spec_may_move(Item::Out, Item::NotSent),
        // The others stay.
        forall|to: Item| !spec_may_move(Item::Done, to),
        forall|to: Item| !spec_may_move(Item::Refused, to),
        forall|to: Item| !spec_may_move(Item::Failed, to),
        forall|to: Item| !spec_may_move(Item::Unclear, to),
        forall|to: Item| !spec_may_move(Item::NotSent, to),
{
}

/// BT-1, in values: what is taken of a room whose old messages are fetched. While
/// the task goes on or is paused only that it is done; once the user cancelled
/// also that it was never sent; and nothing after that. The same step of a
/// command takes all of it.
pub proof fn lemma_bt1_what_a_fetch_is_told_in_values()
    ensures
        ({
            let begun = spec_begun(Kind::Fetch, 1);
            let held = spec_after(begun, Act::Hold);
            let ending = spec_after(begun, Act::End);
            let done = spec_after(begun, Act::Hear(0, Item::Done));
            let stopped = spec_after(ending, Act::Hear(0, Item::NotSent));
            let command = spec_begun(Kind::Rooms, 1);
            &&& forall|item: Item|
                #![trigger spec_after(begun, Act::Hear(0, item))]
                !(item is Done) ==> spec_after(begun, Act::Hear(0, item)) == begun
            &&& forall|item: Item|
                #![trigger spec_after(held, Act::Hear(0, item))]
                !(item is Done) ==> spec_after(held, Act::Hear(0, item)) == held
            &&& forall|item: Item|
                #![trigger spec_after(ending, Act::Hear(0, item))]
                !(item is Done) && !(item is NotSent) ==> spec_after(ending, Act::Hear(0, item))
                    == ending
            &&& done.items == seq![Item::Done]
            &&& spec_phase(done) == Phase::Over(Over::Done)
            &&& spec_after(held, Act::Hear(0, Item::Done)).items == seq![Item::Done]
            &&& spec_after(ending, Act::Hear(0, Item::Done)).items == seq![Item::Done]
            &&& stopped.items == seq![Item::NotSent]
            &&& spec_phase(stopped) == Phase::Over(Over::Stopped)
            &&& spec_after(command, Act::Hear(0, Item::Out)).items == seq![Item::Out]
            &&& spec_after(command, Act::Hear(0, Item::Refused)).items == seq![Item::Refused]
            &&& spec_after(command, Act::Hear(0, Item::Failed)).items == seq![Item::Failed]
            &&& spec_after(command, Act::Hear(0, Item::Unclear)).items == seq![Item::Unclear]
            &&& spec_after(command, Act::Hear(0, Item::NotSent)).items == seq![Item::NotSent]
        }),
{
    let begun = spec_begun(Kind::Fetch, 1);
    let held = spec_after(begun, Act::Hold);
    let ending = spec_after(begun, Act::End);
    let command = spec_begun(Kind::Rooms, 1);
    reveal_with_fuel(spec_count, 2);
    assert(begun.items[0] is Waiting);
    assert(held.items[0] is Waiting);
    assert(ending.items[0] is Waiting);
    assert(ending.wish is End);
    assert(begun.items.update(0, Item::Done) =~= seq![Item::Done]);
    assert(ending.items.update(0, Item::NotSent) =~= seq![Item::NotSent]);
    assert(command.items.update(0, Item::Out) =~= seq![Item::Out]);
    assert(command.items.update(0, Item::Refused) =~= seq![Item::Refused]);
    assert(command.items.update(0, Item::Failed) =~= seq![Item::Failed]);
    assert(command.items.update(0, Item::Unclear) =~= seq![Item::Unclear]);
    assert(command.items.update(0, Item::NotSent) =~= seq![Item::NotSent]);
}

/// BT-1. Nothing that happens to a task says of a request on its way that it
/// was refused or never sent, not even a cancel or a cut.
pub proof fn lemma_bt1_what_is_on_its_way_was_sent(work: WorkModel, act: Act, at: int)
    requires
        0 <= at < work.items.len(),
        work.items[at] is Out,
    ensures
        ({
            let item = spec_after(work, act).items[at];
            !(item is NotSent) && !(item is Refused)
        }),
{
}

/// BT-1. Whatever happens to a task, each of its steps keeps its place, and
/// stays or moves as it may; no step goes, and steps come only to the fetching
/// of old messages and only by [`Work::more`]. So how a task is listed is
/// known for good as it begins.
pub proof fn lemma_bt1_steps_only_come_and_only_to_a_fetch(work: WorkModel, act: Act)
    ensures
        ({
            let after = spec_after(work, act);
            &&& after.kind == work.kind
            &&& after.items.len() >= work.items.len()
            &&& after.items.len() > work.items.len() ==> work.kind is Fetch && act is More
            &&& forall|i: int|
                0 <= i < work.items.len() ==> #[trigger] after.items[i] == work.items[i]
                    || spec_may_move(work.items[i], after.items[i])
            &&& forall|does: Does, over: Option<Over>, limits: Limits|
                #![trigger spec_shows(does, over, limits)]
                does.kind == work.kind && does.steps == work.items.len() ==> spec_shows(
                    Does { steps: after.items.len() as usize, ..does },
                    over,
                    limits,
                ) == spec_shows(does, over, limits)
        }),
{
}

/// BT-2. The fetching of old messages, begun with any number of rooms and
/// whatever happened to it since, in any order: each room waits, is done, or was
/// never sent, the last only once the user cancelled or the task was cut off. So
/// the task is never waiting for an answer to be paused, and never ends with a
/// part missed; while it goes on a pause is offered and holds at once; a cut
/// leaves no room unclear; and nothing of it is asked about again.
pub proof fn lemma_bt2_a_fetch_pauses_at_once_and_misses_nothing(rooms: nat, acts: Seq<Act>)
    ensures
        ({
            let work = spec_lived(spec_begun(Kind::Fetch, rooms), acts);
            let phase = spec_phase(work);
            let held = spec_after(work, Act::Hold);
            let cut = spec_after(work, Act::Cut);
            &&& forall|i: int|
                0 <= i < work.items.len() ==> {
                    ||| #[trigger] work.items[i] is Waiting
                    ||| work.items[i] is Done
                    ||| work.items[i] is NotSent && (work.wish is End || work.cut)
                }
            &&& phase != Phase::Holding
            &&& phase != Phase::Over(Over::Missed)
            &&& phase == Phase::Running ==> spec_offers(work).hold && spec_phase(held)
                == Phase::Held
            &&& forall|i: int|
                0 <= i < cut.items.len() ==> #[trigger] cut.items[i] is Done
                    || cut.items[i] is NotSent
            &&& !spec_offers(work).again
        }),
{
    let work = spec_lived(spec_begun(Kind::Fetch, rooms), acts);
    lemma_fetched(rooms, acts);
    let len = work.items.len() as int;
    lemma_count_bounds(work.items, Item::Waiting, len);
    lemma_count_bounds(work.items, Item::Out, len);
    lemma_count_bounds(work.items, Item::Done, len);
    lemma_count_bounds(work.items, Item::NotSent, len);
    lemma_left_nothing(work.items, len);
}

/// BT-2. What holds of the fetching of old messages whatever happened to it.
spec fn spec_fetched(work: WorkModel) -> bool {
    &&& work.kind is Fetch
    &&& work.cut ==> spec_over(work)
    &&& forall|i: int|
        0 <= i < work.items.len() ==> {
            ||| #[trigger] work.items[i] is Waiting
            ||| work.items[i] is Done
            ||| work.items[i] is NotSent && (work.wish is End || work.cut)
        }
}

/// BT-2. It holds of every one that was begun.
proof fn lemma_fetched(rooms: nat, acts: Seq<Act>)
    ensures
        spec_fetched(spec_lived(spec_begun(Kind::Fetch, rooms), acts)),
    decreases acts.len(),
{
    if acts.len() > 0 {
        lemma_fetched(rooms, acts.drop_last());
    }
}

/// BT-1 to BT-7, in values: a command on three people. The first is asked
/// for; the user pauses, and it is paused only when the first answer is in. They
/// go on; the second request is put off by the server, so a pause then holds at
/// once. They cancel; the worker, which had just begun the second, says so, and
/// then that it is done. The third was never sent.
pub proof fn lemma_bt2_a_command_in_values()
    ensures
        ({
            let begun = spec_begun(Kind::People, 3);
            let first = spec_after(begun, Act::Hear(0, Item::Out));
            let pausing = spec_after(first, Act::Hold);
            let paused = spec_after(pausing, Act::Hear(0, Item::Done));
            let going = spec_after(paused, Act::GoOn);
            let second = spec_after(going, Act::Hear(1, Item::Out));
            let put_off = spec_after(second, Act::Hear(1, Item::Waiting));
            let held = spec_after(put_off, Act::Hold);
            let ending = spec_after(held, Act::End);
            let crossed = spec_after(ending, Act::Hear(1, Item::Out));
            let answered = spec_after(crossed, Act::Hear(1, Item::Done));
            let over = spec_after(answered, Act::Hear(2, Item::NotSent));
            &&& spec_phase(begun) == Phase::Running
            &&& spec_phase(first) == Phase::Running
            &&& spec_phase(pausing) == Phase::Holding
            &&& spec_offers(pausing) == (Offers {
                hold: false,
                go_on: true,
                end: true,
                again: false,
            })
            &&& spec_phase(paused) == Phase::Held
            &&& spec_phase(going) == Phase::Running
            &&& spec_phase(put_off) == Phase::Running
            &&& spec_offers(put_off) == (Offers {
                hold: true,
                go_on: false,
                end: true,
                again: false,
            })
            &&& spec_phase(held) == Phase::Held
            &&& spec_phase(ending) == Phase::Ending
            &&& ending.items == seq![Item::Done, Item::Waiting, Item::Waiting]
            &&& spec_offers(ending) == (Offers {
                hold: false,
                go_on: false,
                end: false,
                again: false,
            })
            &&& spec_after(ending, Act::GoOn) == ending
            &&& spec_phase(crossed) == Phase::Ending
            &&& spec_left(answered) == Seq::<usize>::empty()
            &&& spec_phase(over) == Phase::Over(Over::Stopped)
            &&& spec_left(over) == seq![2usize]
            &&& spec_offers(over) == (Offers { hold: false, go_on: false, end: false, again: true })
        }),
{
    let begun = spec_begun(Kind::People, 3);
    let first = spec_after(begun, Act::Hear(0, Item::Out));
    let pausing = spec_after(first, Act::Hold);
    let paused = spec_after(pausing, Act::Hear(0, Item::Done));
    let going = spec_after(paused, Act::GoOn);
    let second = spec_after(going, Act::Hear(1, Item::Out));
    let put_off = spec_after(second, Act::Hear(1, Item::Waiting));
    let held = spec_after(put_off, Act::Hold);
    let ending = spec_after(held, Act::End);
    let crossed = spec_after(ending, Act::Hear(1, Item::Out));
    let answered = spec_after(crossed, Act::Hear(1, Item::Done));
    let over = spec_after(answered, Act::Hear(2, Item::NotSent));
    reveal_with_fuel(spec_count, 4);
    reveal_with_fuel(spec_left_first, 4);
    assert(begun.items[0] is Waiting && begun.items[2] is Waiting);
    assert(first.items[2] is Waiting);
    assert(pausing.items[2] is Waiting);
    assert(paused.items[2] is Waiting);
    assert(going.items[2] is Waiting);
    assert(put_off.items[2] is Waiting);
    assert(held.items[2] is Waiting);
    assert(ending.items =~= seq![Item::Done, Item::Waiting, Item::Waiting]);
    assert(ending.items[2] is Waiting);
    assert(crossed.items[2] is Waiting);
    assert(answered.items[2] is Waiting);
    assert(over.items =~= seq![Item::Done, Item::Done, Item::NotSent]);
    assert(spec_left(over) =~= seq![2usize]);
}

/// BT-2 to BT-4, in values: the last step of a command, while its worker still
/// reads and once its request is on its way. Until then a pause is offered and
/// holds at once, and a cancel leaves the step never sent; after that neither.
pub proof fn lemma_bt4_a_read_is_not_a_request()
    ensures
        ({
            let reading = WorkModel {
                items: seq![Item::Done, Item::Waiting],
                kind: Kind::Rooms,
                wish: Wish::Go,
                cut: false,
            };
            let held = spec_after(reading, Act::Hold);
            let stopped = spec_after(spec_after(reading, Act::End), Act::Hear(1, Item::NotSent));
            let asked = spec_after(reading, Act::Hear(1, Item::Out));
            let ending = spec_after(asked, Act::End);
            &&& spec_offers(reading).hold
            &&& spec_phase(held) == Phase::Held
            &&& spec_after(held, Act::GoOn) == reading
            &&& spec_phase(stopped) == Phase::Over(Over::Stopped)
            &&& !spec_offers(asked).hold
            &&& spec_after(asked, Act::Hold) == asked
            &&& spec_phase(ending) == Phase::Ending
            &&& spec_after(ending, Act::Hear(1, Item::NotSent)) == ending
            &&& spec_phase(spec_after(ending, Act::Hear(1, Item::Unclear))) == Phase::Over(
                Over::Missed,
            )
        }),
{
    let reading = WorkModel {
        items: seq![Item::Done, Item::Waiting],
        kind: Kind::Rooms,
        wish: Wish::Go,
        cut: false,
    };
    let held = spec_after(reading, Act::Hold);
    let cancelled = spec_after(reading, Act::End);
    let stopped = spec_after(cancelled, Act::Hear(1, Item::NotSent));
    let asked = spec_after(reading, Act::Hear(1, Item::Out));
    let ending = spec_after(asked, Act::End);
    let given_up = spec_after(ending, Act::Hear(1, Item::Unclear));
    reveal_with_fuel(spec_count, 3);
    assert(reading.items[1] is Waiting);
    assert(held.items[1] is Waiting);
    assert(cancelled.items[1] is Waiting);
    assert(stopped.items =~= seq![Item::Done, Item::NotSent]);
    assert(asked.items =~= seq![Item::Done, Item::Out]);
    assert(asked.items[1] is Out);
    assert(ending.items[1] is Out);
    assert(given_up.items =~= seq![Item::Done, Item::Unclear]);
}

/// BT-2, BT-3 and BT-7, in values: how tasks of two steps end, what is left of
/// them and whether they can be tried again; a task of none; and the last step
/// on its way, which cannot be paused and can be cancelled.
pub proof fn lemma_bt2_ends_in_values()
    ensures
        ({
            let ended = |one: Item, other: Item, wish: Wish|
                WorkModel { items: seq![one, other], kind: Kind::Settings, wish, cut: false };
            let done = ended(Item::Done, Item::Done, Wish::Go);
            let refused = ended(Item::Done, Item::Refused, Wish::Go);
            let failed = ended(Item::Failed, Item::Refused, Wish::Go);
            let last = ended(Item::Done, Item::Out, Wish::Go);
            &&& spec_phase(done) == Phase::Over(Over::Done)
            &&& !spec_offers(
                done,
            ).again
            // What the rules refused is a part not done, and is not asked again.
            &&& spec_phase(refused) == Phase::Over(Over::Missed)
            &&& spec_left(refused) == Seq::<usize>::empty()
            &&& !spec_offers(refused).again
            &&& spec_phase(failed) == Phase::Over(Over::Missed)
            &&& spec_left(failed) == seq![0usize]
            &&& spec_offers(
                failed,
            ).again
            // Cancelled, and all was done all the same.
            &&& spec_phase(ended(Item::Done, Item::Done, Wish::End)) == Phase::Over(
                Over::Done,
            )
            // Cancelled when nothing waited any more.
            &&& spec_phase(ended(Item::Done, Item::Unclear, Wish::End)) == Phase::Over(
                Over::Missed,
            )
            // Never sent, and not because the user cancelled.
            &&& spec_phase(ended(Item::Done, Item::NotSent, Wish::Go)) == Phase::Over(Over::Missed)
            &&& spec_phase(ended(Item::Failed, Item::NotSent, Wish::End)) == Phase::Over(
                Over::Stopped,
            )
            &&& spec_phase(spec_begun(Kind::Settings, 0)) == Phase::Over(Over::Done)
            &&& spec_offers(last) == (Offers { hold: false, go_on: false, end: true, again: false })
        }),
{
    let last = WorkModel {
        items: seq![Item::Done, Item::Out],
        kind: Kind::Settings,
        wish: Wish::Go,
        cut: false,
    };
    assert(last.items[1] is Out);
    reveal_with_fuel(spec_count, 3);
    reveal_with_fuel(spec_left_first, 3);
    assert(spec_left_first(Kind::Settings, seq![Item::Failed, Item::Refused], 2) =~= seq![0usize]);
}

/// BT-3 and BT-4. Pausing a task and going on again leaves it as it was, and
/// one that was cancelled stays so whatever happens to it.
pub proof fn lemma_bt4_a_pause_leaves_no_trace(work: WorkModel, act: Act)
    requires
        spec_holds(work),
    ensures
        spec_offers(work).hold ==> spec_after(spec_after(work, Act::Hold), Act::GoOn) == work,
        work.wish is End ==> spec_after(work, act).wish is End,
{
}

/// BT-3 and BT-7, in values: what is offered again of each kind. A broadcast
/// with one message that may still go out offers nothing, stopped or not; one
/// with one that failed offers that one alone. A command offers all three, one
/// that deletes messages too, and what is fetched nothing.
pub proof fn lemma_bt7_what_is_offered_again_by_kind()
    ensures
        ({
            let ended = |kind: Kind, items: Seq<Item>, wish: Wish|
                WorkModel { items, kind, wish, cut: false };
            let none = Seq::<usize>::empty();
            let some = seq![Item::Failed, Item::Done, Item::Unclear, Item::NotSent];
            let unclear = ended(Kind::Broadcast, seq![Item::Done, Item::Unclear], Wish::Go);
            let stopped = ended(Kind::Broadcast, seq![Item::Done, Item::NotSent], Wish::End);
            &&& spec_phase(unclear) == Phase::Over(Over::Missed)
            &&& spec_left(unclear) == none
            &&& !spec_offers(unclear).again
            &&& spec_phase(stopped) == Phase::Over(Over::Stopped)
            &&& spec_left(stopped) == none
            &&& !spec_offers(stopped).again
            &&& spec_left(ended(Kind::Broadcast, some, Wish::End)) == seq![0usize]
            &&& spec_offers(ended(Kind::Broadcast, some, Wish::End)).again
            &&& spec_left(ended(Kind::People, some, Wish::End)) == seq![0usize, 2usize, 3usize]
            &&& spec_left(ended(Kind::Rooms, some, Wish::End)) == seq![0usize, 2usize, 3usize]
            &&& spec_left(ended(Kind::Settings, some, Wish::End)) == seq![0usize, 2usize, 3usize]
            &&& spec_left(ended(Kind::Messages, some, Wish::End)) == seq![0usize, 2usize, 3usize]
            &&& spec_offers(ended(Kind::Messages, some, Wish::End)).again
            &&& spec_left(ended(Kind::Save, some, Wish::End)) == none
            &&& !spec_offers(ended(Kind::Save, some, Wish::End)).again
            &&& spec_left(ended(Kind::Images, some, Wish::Go)) == none
            &&& !spec_offers(ended(Kind::Images, some, Wish::Go)).again
            &&& spec_left(ended(Kind::Fetch, some, Wish::Go)) == none
            &&& !spec_offers(ended(Kind::Fetch, some, Wish::Go)).again
            &&& spec_left(ended(Kind::Fetch, some, Wish::End)) == none
            &&& !spec_offers(ended(Kind::Fetch, some, Wish::End)).again
        }),
{
    let some = seq![Item::Failed, Item::Done, Item::Unclear, Item::NotSent];
    reveal_with_fuel(spec_count, 5);
    reveal_with_fuel(spec_left_first, 5);
    assert(spec_left_first(Kind::Broadcast, some, 4) =~= seq![0usize]);
    assert(spec_left_first(Kind::People, some, 4) =~= seq![0usize, 2usize, 3usize]);
    assert(spec_left_first(Kind::Rooms, some, 4) =~= seq![0usize, 2usize, 3usize]);
    assert(spec_left_first(Kind::Settings, some, 4) =~= seq![0usize, 2usize, 3usize]);
    assert(spec_left_first(Kind::Messages, some, 4) =~= seq![0usize, 2usize, 3usize]);
}

/// BT-5. What is kept of a task says the same after a restart whenever it was
/// kept: before its worker was gone, after, or after a restart before that. It
/// is what the task itself says once it is cut.
pub proof fn lemma_bt5_a_restart_is_a_cut(work: WorkModel)
    requires
        spec_holds(work),
        !spec_over(work) || work.cut,
    ensures
        ({
            let cut = spec_after(work, Act::Cut);
            let before = spec_read_back(work.kind, work.items);
            let after = spec_read_back(work.kind, cut.items);
            &&& spec_phase(cut) == Phase::Over(Over::Cut)
            &&& before.items == cut.items
            &&& after == before
            &&& spec_phase(before) == Phase::Over(Over::Cut)
            &&& spec_left(before) == spec_left(cut)
            &&& work.kind is People || work.kind is Rooms || work.kind is Settings
                || work.kind is Messages ==> spec_offers(before).again
        }),
{
    let cut = spec_after(work, Act::Cut);
    let before = spec_read_back(work.kind, work.items);
    let after = spec_read_back(work.kind, cut.items);
    assert(before.items =~= cut.items);
    assert(after.items =~= before.items);
    let i = if work.cut {
        choose|i: int|
            0 <= i < work.items.len() && (#[trigger] work.items[i] is Unclear
                || work.items[i] is NotSent)
    } else {
        choose|i: int| 0 <= i < work.items.len() && !spec_ended(#[trigger] work.items[i])
    };
    assert(cut.items[i] is Unclear || cut.items[i] is NotSent);
    if work.kind is People || work.kind is Rooms || work.kind is Settings || work.kind is Messages {
        lemma_left_some(work.kind, before.items, i, before.items.len() as int);
    }
}

/// BT-5, in values: a command with one step of each state, cut off.
pub proof fn lemma_bt5_a_cut_in_values(wish: Wish)
    ensures
        ({
            let kind = Kind::People;
            let work = WorkModel {
                items: seq![
                    Item::Done,
                    Item::Out,
                    Item::Waiting,
                    Item::Failed,
                    Item::Refused,
                    Item::NotSent,
                    Item::Unclear,
                ],
                kind,
                wish,
                cut: false,
            };
            let cut = spec_after(work, Act::Cut);
            &&& cut.items == seq![
                Item::Done,
                Item::Unclear,
                Item::NotSent,
                Item::Failed,
                Item::Refused,
                Item::NotSent,
                Item::Unclear,
            ]
            &&& spec_left(cut) == seq![
                1usize,
                2usize,
                3usize,
                5usize,
                6usize,
            ]
            // What had ended before was not cut off, now or at a restart.
            &&& spec_after(spec_begun(kind, 0), Act::Cut) == spec_begun(kind, 0)
            &&& !spec_read_back(kind, seq![Item::Done, Item::Failed, Item::Refused]).cut
        }),
{
    let kind = Kind::People;
    let items = seq![
        Item::Done,
        Item::Out,
        Item::Waiting,
        Item::Failed,
        Item::Refused,
        Item::NotSent,
        Item::Unclear,
    ];
    let work = WorkModel { items, kind, wish, cut: false };
    let cut = spec_after(work, Act::Cut);
    assert(work.items[1] is Out);
    assert(cut.items =~= seq![
        Item::Done,
        Item::Unclear,
        Item::NotSent,
        Item::Failed,
        Item::Refused,
        Item::NotSent,
        Item::Unclear,
    ]);
    reveal_with_fuel(spec_left_first, 8);
    assert(spec_left(cut) =~= seq![1usize, 2usize, 3usize, 5usize, 6usize]);
}

/// BT-6. A step that moves is counted where it goes and no longer where it
/// was, and no other count changes.
pub proof fn lemma_bt6_a_step_moves_from_count_to_count(
    work: WorkModel,
    at: int,
    to: Item,
    item: Item,
)
    requires
        spec_may_hear(work, at, to),
    ensures
        ({
            let after = spec_after(work, Act::Hear(at, to));
            let before = spec_all_of(work.items, item);
            spec_all_of(after.items, item) == if item == to {
                before + 1int
            } else if item == work.items[at] {
                before - 1
            } else {
                before as int
            }
        }),
{
    lemma_count_moved(work.items, at, to, item, work.items.len() as int);
}

/// BT-2. A task that is over is over for good: nothing that happens to it
/// changes it. And what holds of every task still does, whatever happens.
pub proof fn lemma_bt2_the_end_is_for_good(work: WorkModel, act: Act)
    requires
        spec_holds(work),
    ensures
        spec_over(work) ==> spec_after(work, act) == work,
        spec_holds(spec_after(work, act)),
{
    if act is Cut && !spec_over(work) {
        let i = choose|i: int| 0 <= i < work.items.len() && !spec_ended(#[trigger] work.items[i]);
        let after = spec_after(work, act);
        assert(after.items[i] is Unclear || after.items[i] is NotSent);
    }
}

/// BT-8, in values: the homeserver asks for a pause until 60,000. The worker
/// waits what is left of it; the user pauses and goes on, and what is left then
/// is waited; the request goes at 60,000.
pub proof fn lemma_bt8_a_pause_of_the_servers_in_values()
    ensures
        spec_gate(Wish::Go, 10_000, Some(60_000)) == Gate::Wait(50_000),
        spec_gate(Wish::Hold, 20_000, Some(60_000)) == Gate::Hold,
        spec_gate(Wish::Go, 30_000, Some(60_000)) == Gate::Wait(30_000),
        spec_gate(Wish::Go, 59_999, Some(60_000)) == Gate::Wait(1),
        spec_gate(Wish::Go, 60_000, Some(60_000)) == Gate::Go,
        spec_gate(Wish::Go, 0, None) == Gate::Go,
        spec_gate(Wish::Hold, 70_000, Some(60_000)) == Gate::Hold,
        spec_gate(Wish::End, 10_000, Some(60_000)) == Gate::End,
{
}

/// The limits before they could be chosen (D680, D1082), which are the defaults
/// (D1362), for the lemmas in values.
pub open spec fn spec_defaults() -> Limits {
    Limits { after_ms: 5_000, at_once_from: 2, marked_read_from: 20, files_from: 0, keep_ended: 50 }
}

/// BT-9, in values: a task that is listed once it is slow and began at 1,000. By
/// the defaults it comes on the list at 6,000. Over at 5,999 it never does; over
/// at 6,000 or 7,000 it stays until 8,000; over at 9,000 it goes at once. How it
/// ended changes nothing of that. Where no time at all was chosen it is there
/// from its beginning, and for two seconds; where the longest was, never. And
/// one that is listed at once, and one that never is, at any time.
pub proof fn lemma_bt9_a_slow_task_in_values(how: Over, limits: Limits)
    ensures
        ({
            let slow = |over: Option<(u64, Over)>|
                Entry { shows: Shows::OnceSlow, began_ms: 1_000, over, seen: false };
            let listed = |over: Option<(u64, Over)>, at_ms: int|
                spec_on_list(slow(over), spec_defaults(), at_ms);
            let soon = Limits { after_ms: 0, ..limits };
            let late = Limits { after_ms: u64::MAX, ..limits };
            let at_once = Entry {
                shows: Shows::AtOnce,
                began_ms: 1_000,
                over: Some((1_001, how)),
                seen: true,
            };
            let never = Entry { shows: Shows::Never, ..at_once };
            &&& !listed(None, 5_999)
            &&& listed(None, 6_000)
            &&& listed(None, 1_000_000)
            &&& !listed(Some((5_999, how)), 5_999)
            &&& !listed(Some((5_999, how)), 6_500)
            &&& listed(Some((6_000, how)), 6_000)
            &&& listed(Some((6_000, how)), 7_999)
            &&& listed(Some((7_000, how)), 7_999)
            &&& !listed(Some((7_000, how)), 8_000)
            &&& !listed(Some((9_000, how)), 9_000)
            &&& spec_on_list(slow(None), soon, 1_000)
            &&& spec_on_list(slow(Some((1_000, how))), soon, 2_999)
            &&& !spec_on_list(slow(Some((1_000, how))), soon, 3_000)
            &&& !spec_on_list(slow(None), late, u64::MAX as int)
            &&& spec_on_list(at_once, limits, 0)
            &&& spec_on_list(at_once, limits, 1_000_000)
            &&& !spec_on_list(never, limits, 1_001)
            &&& !spec_on_list(never, limits, 1_000_000)
            &&& !spec_on_list(Entry { over: None, ..never }, limits, 1_000_000)
        }),
{
}

/// BT-9. No end of a task that is listed as before brings it on the list, a task
/// that goes on does not leave it, and one that is over does not come back.
pub proof fn lemma_bt9_a_task_comes_once_and_goes_once(
    entry: Entry,
    limits: Limits,
    over_ms: u64,
    how: Over,
    now_ms: int,
    later_ms: int,
)
    requires
        now_ms <= later_ms,
    ensures
        entry.over is None && spec_on_list(
            Entry { over: Some((over_ms, how)), ..entry },
            limits,
            over_ms as int,
        ) ==> spec_on_list(entry, limits, over_ms as int),
        entry.over is None && spec_on_list(entry, limits, now_ms) ==> spec_on_list(
            entry,
            limits,
            later_ms,
        ),
        entry.over is Some && !spec_on_list(entry, limits, now_ms) ==> !spec_on_list(
            entry,
            limits,
            later_ms,
        ),
{
}

/// BT-10 and BT-13, in values: seven entries at 10,000, by the defaults. Places 1
/// and 4 go on and began at the same time, 5 is a slow image that began before
/// them, 3 one that is not slow yet; 0 was cut off, and 2 has missed something
/// after that; 6 is a file that is never listed, though it has gone on the
/// longest.
pub proof fn lemma_bt10_an_order_in_values()
    ensures
        ({
            let entry = |shows: Shows, began_ms: u64, over: Option<(u64, Over)>|
                Entry { shows, began_ms, over, seen: false };
            let entries = seq![
                entry(Shows::AtOnce, 1_000, Some((8_000, Over::Cut))),
                entry(Shows::AtOnce, 4_000, None),
                entry(Shows::AtOnce, 2_000, Some((9_000, Over::Missed))),
                entry(Shows::OnceSlow, 5_001, None),
                entry(Shows::AtOnce, 4_000, None),
                entry(Shows::OnceSlow, 3_000, None),
                entry(Shows::Never, 500, None),
            ];
            let limits = spec_defaults();
            &&& spec_ordered(entries, limits, 10_000, seq![5usize, 1usize, 4usize, 2usize, 0usize])
            &&& spec_summed(entries, limits, 10_000, 7) == (
                3nat,
                2nat,
            )
            // One millisecond later the other image is slow too.
            &&& spec_turned(entries, limits, 10_000, 1)
            &&& spec_ordered(
                entries,
                limits,
                10_001,
                seq![5usize, 1usize, 4usize, 3usize, 2usize, 0usize],
            )
            // Where seven seconds were chosen, the first image is only just slow.
            &&& spec_ordered(
                entries,
                Limits { after_ms: 7_000, ..limits },
                10_000,
                seq![5usize, 1usize, 4usize, 2usize, 0usize],
            )
            &&& spec_ordered(
                entries,
                Limits { after_ms: 7_001, ..limits },
                10_000,
                seq![1usize, 4usize, 2usize, 0usize],
            )
        }),
{
    let entry = |shows: Shows, began_ms: u64, over: Option<(u64, Over)>|
        Entry { shows, began_ms, over, seen: false };
    let entries = seq![
        entry(Shows::AtOnce, 1_000, Some((8_000, Over::Cut))),
        entry(Shows::AtOnce, 4_000, None),
        entry(Shows::AtOnce, 2_000, Some((9_000, Over::Missed))),
        entry(Shows::OnceSlow, 5_001, None),
        entry(Shows::AtOnce, 4_000, None),
        entry(Shows::OnceSlow, 3_000, None),
        entry(Shows::Never, 500, None),
    ];
    let limits = spec_defaults();
    reveal_with_fuel(spec_summed, 8);
    let now = seq![5usize, 1usize, 4usize, 2usize, 0usize];
    assert(now[0] == 5 && now[1] == 1 && now[2] == 4 && now[3] == 2 && now[4] == 0);
    let then = seq![5usize, 1usize, 4usize, 3usize, 2usize, 0usize];
    assert(then[0] == 5 && then[1] == 1 && then[2] == 4 && then[3] == 3 && then[4] == 2 && then[5]
        == 0);
    let fewer = seq![1usize, 4usize, 2usize, 0usize];
    assert(fewer[0] == 1 && fewer[1] == 4 && fewer[2] == 2 && fewer[3] == 0);
    assert(spec_on_list(entries[3], limits, 10_001) != spec_on_list(entries[3], limits, 10_000));
}

/// BT-10. The entries and the time leave no choice of the order.
pub proof fn lemma_bt10_the_order_is_the_only_one(
    entries: Seq<Entry>,
    limits: Limits,
    now_ms: int,
    one: Seq<usize>,
    other: Seq<usize>,
)
    requires
        spec_ordered(entries, limits, now_ms, one),
        spec_ordered(entries, limits, now_ms, other),
    ensures
        one == other,
{
    lemma_same_prefix(entries, limits, now_ms, one, other, one.len() as int);
    lemma_same_prefix(entries, limits, now_ms, other, one, other.len() as int);
    assert(one =~= other);
}

/// BT-12 and BT-21, in values: tasks that are listed at once and ended one after
/// the other, and as many that ended at once. One that was done or cancelled is
/// kept while fewer stand before it than was chosen, and one with a part not
/// done while fewer do than that or than fifty: in the first case those that
/// ended last stand before it, in the second those at lower places. How the
/// others ended makes no difference, but for a cut.
pub proof fn lemma_bt12_so_many_are_kept_in_values(
    n: nat,
    at: int,
    limits: Limits,
    now_ms: int,
    how: Over,
    others: Over,
)
    requires
        0 <= at < n <= 1_000,
        how != Over::Cut,
        others != Over::Cut,
    ensures
        ({
            let ended = |i: int, over_ms: int|
                Entry {
                    shows: Shows::AtOnce,
                    began_ms: 0,
                    over: Some(
                        (
                            over_ms as u64,
                            if i == at {
                                how
                            } else {
                                others
                            },
                        ),
                    ),
                    seen: false,
                };
            let in_turn = Seq::new(n, |i: int| ended(i, i));
            let at_once = Seq::new(n, |i: int| ended(i, 7));
            let kept = limits.keep_ended;
            &&& how == Over::Done || how == Over::Stopped ==> {
                &&& spec_outlived(in_turn, limits, at, now_ms) <==> at + kept < n
                &&& spec_outlived(at_once, limits, at, now_ms) <==> at >= kept
            }
            &&& how == Over::Missed ==> {
                &&& spec_outlived(in_turn, limits, at, now_ms) <==> at + kept < n && at + 50 < n
                &&& spec_outlived(at_once, limits, at, now_ms) <==> at >= kept && at >= 50
            }
        }),
{
    let ended = |i: int, over_ms: int|
        Entry {
            shows: Shows::AtOnce,
            began_ms: 0,
            over: Some(
                (
                    over_ms as u64,
                    if i == at {
                        how
                    } else {
                        others
                    },
                ),
            ),
            seen: false,
        };
    let in_turn = Seq::new(n, |i: int| ended(i, i));
    let at_once = Seq::new(n, |i: int| ended(i, 7));
    lemma_ahead_in_turn(in_turn, at, n as int);
    lemma_ahead_at_once(at_once, at, n as int);
    assert(spec_stays(in_turn[at]) && spec_stays(at_once[at]));
}

/// BT-12 and BT-21, in values: a task with a part not done ended first, then one
/// that was done, one that was cancelled and one that was done. Where one is to
/// be kept, the last is, and where none is, none of the three; the first stays
/// each time, and by the defaults all do.
pub proof fn lemma_bt12_a_failure_outlasts_the_others_in_values(limits: Limits, now_ms: int)
    ensures
        ({
            let ended = |over_ms: u64, how: Over|
                Entry { shows: Shows::AtOnce, began_ms: 0, over: Some((over_ms, how)), seen: true };
            let entries = seq![
                ended(1, Over::Missed),
                ended(2, Over::Done),
                ended(3, Over::Stopped),
                ended(4, Over::Done),
            ];
            let goes = |keep_ended: usize, at: int|
                spec_outlived(entries, Limits { keep_ended, ..limits }, at, now_ms);
            &&& !goes(1, 0) && goes(1, 1) && goes(1, 2) && !goes(1, 3)
            &&& !goes(0, 0) && goes(0, 1) && goes(0, 2) && goes(0, 3)
            &&& !goes(50, 0) && !goes(50, 1) && !goes(50, 2) && !goes(50, 3)
        }),
{
    reveal_with_fuel(spec_ahead, 5);
}

/// BT-12, in values: tasks that go on, those that are not listed at once and
/// those that were cut off take no place among the kept. Fifty are, and before
/// one that ended first stand forty-nine that ended later; fifty more go on, are
/// not listed at once, or were cut off.
pub proof fn lemma_bt12_only_ended_ones_listed_at_once_count(
    other: Entry,
    limits: Limits,
    now_ms: int,
)
    requires
        !(other.shows is AtOnce) || other.over is None || (other.over->0).1 is Cut,
        limits.keep_ended == 50,
    ensures
        ({
            let done = |over_ms: u64|
                Entry {
                    shows: Shows::AtOnce,
                    began_ms: 0,
                    over: Some((over_ms, Over::Done)),
                    seen: false,
                };
            let entries = Seq::new(
                100,
                |i: int|
                    if i == 0 {
                        done(1)
                    } else if i < 50 {
                        done(2)
                    } else {
                        other
                    },
            );
            !spec_outlived(entries, limits, 0, now_ms)
        }),
{
    let done = |over_ms: u64|
        Entry { shows: Shows::AtOnce, began_ms: 0, over: Some((over_ms, Over::Done)), seen: false };
    let entries = Seq::new(
        100,
        |i: int|
            if i == 0 {
                done(1)
            } else if i < 50 {
                done(2)
            } else {
                other
            },
    );
    lemma_ahead_of_few(entries, 0, 50, 100);
}

/// BT-12 and BT-13, in values: a task that was cut off first, and any number
/// that ended after it. Whatever was chosen it is not forgotten, and the button
/// counts it until it was looked at.
pub proof fn lemma_bt12_a_cut_off_task_outlives_the_others(
    n: nat,
    limits: Limits,
    now_ms: int,
    how: Over,
)
    ensures
        ({
            let entries = Seq::new(
                n + 1,
                |i: int|
                    Entry {
                        shows: Shows::AtOnce,
                        began_ms: 0,
                        over: Some(
                            if i == 0 {
                                (1u64, Over::Cut)
                            } else {
                                (2u64, how)
                            },
                        ),
                        seen: i != 0,
                    },
            );
            &&& !spec_outlived(entries, limits, 0, now_ms)
            &&& spec_summed(entries, limits, now_ms, n as int + 1) == (0nat, 1nat)
        }),
{
    let entries = Seq::new(
        n + 1,
        |i: int|
            Entry {
                shows: Shows::AtOnce,
                began_ms: 0,
                over: Some(
                    if i == 0 {
                        (1u64, Over::Cut)
                    } else {
                        (2u64, how)
                    },
                ),
                seen: i != 0,
            },
    );
    assert(entries[0].over == Some((1u64, Over::Cut)));
    lemma_summed_the_first(entries, limits, now_ms, n as int + 1);
}

/// BT-13, in values: which ends of a task that is listed at once the button
/// counts before the view was on screen. After that none, and of any other task
/// none ever.
pub proof fn lemma_bt13_which_ends_count(began_ms: u64, over_ms: u64, how: Over)
    ensures
        ({
            let entry = |shows: Shows, how: Over, seen: bool|
                Entry { shows, began_ms, over: Some((over_ms, how)), seen };
            &&& !spec_unseen(entry(Shows::AtOnce, Over::Done, false))
            &&& spec_unseen(entry(Shows::AtOnce, Over::Missed, false))
            &&& !spec_unseen(entry(Shows::AtOnce, Over::Stopped, false))
            &&& spec_unseen(entry(Shows::AtOnce, Over::Cut, false))
            &&& !spec_unseen(entry(Shows::AtOnce, how, true))
            &&& !spec_unseen(entry(Shows::OnceSlow, how, false))
            &&& !spec_unseen(entry(Shows::Never, how, false))
        }),
{
}

/// BT-14, in values, by the defaults: each end of a task that is listed at once
/// is said, also where it is only for how it ended. Of one that is listed once it
/// is slow and began at 1,000, each at 6,000 or later but that it is done, also
/// when its line goes at that very moment; none at 5,999. Of one that is never
/// listed none.
pub proof fn lemma_bt14_what_is_said_in_values(how: Over)
    ensures
        ({
            let at_once = Entry { shows: Shows::AtOnce, began_ms: 1_000, over: None, seen: false };
            let slow = Entry { shows: Shows::OnceSlow, ..at_once };
            let never = Entry { shows: Shows::Never, ..at_once };
            let gone = Entry { over: Some((10_000, Over::Missed)), ..slow };
            let limits = spec_defaults();
            let said = |before: Entry, at_ms: int, how: Over|
                spec_spoken(before, before.shows, limits, at_ms, how);
            &&& said(at_once, 1_000, how)
            &&& said(at_once, 10_000, how)
            &&& !said(slow, 5_999, how)
            &&& !said(slow, 6_000, Over::Done)
            &&& said(slow, 6_000, Over::Missed)
            &&& said(slow, 6_000, Over::Stopped)
            &&& said(slow, 6_000, Over::Cut)
            &&& said(slow, 10_000, Over::Missed)
            &&& !spec_on_list(gone, limits, 10_000)
            &&& !said(never, 1_000, how)
            &&& !said(
                never,
                1_000_000,
                how,
            )
            // A command on two where three were chosen, which failed at once.
            &&& spec_spoken(slow, Shows::AtOnce, limits, 1_000, Over::Missed)
        }),
{
}

/// BT-14. The end of a task is said once: not again once its entry has it,
/// whatever is told then.
pub proof fn lemma_bt14_the_end_is_said_once(
    before: Entry,
    shows: Shows,
    limits: Limits,
    now_ms: u64,
    over: Over,
    seen: bool,
    later_ms: int,
    again: Over,
)
    ensures
        !spec_spoken(
            Entry { shows, over: Some((now_ms, over)), seen, ..before },
            shows,
            limits,
            later_ms,
            again,
        ),
{
}

/// BT-20, in values. By the defaults: a command on one person is listed once it
/// is slow and one on two at once, marking 19 rooms read once it is slow and 20
/// at once, and no file is too small. By limits of somebody who wants to see
/// less; and by the least there are, where a command on one is listed at once,
/// but not one that has nothing to do.
pub proof fn lemma_bt20_what_is_listed_at_once_in_values()
    ensures
        ({
            let by = |limits: Limits, kind: Kind, steps: usize|
                spec_shows(Does { kind, reads: false, steps, bytes: None }, None, limits);
            let reading = |limits: Limits, steps: usize|
                spec_shows(
                    Does { kind: Kind::Rooms, reads: true, steps, bytes: None },
                    None,
                    limits,
                );
            let file = |limits: Limits, bytes: Option<u64>|
                spec_shows(Does { kind: Kind::Save, reads: false, steps: 1, bytes }, None, limits);
            let now = spec_defaults();
            let few = Limits {
                after_ms: 60_000,
                at_once_from: 10,
                marked_read_from: 100,
                files_from: 1_000_000,
                keep_ended: 5,
            };
            let least = Limits {
                after_ms: 0,
                at_once_from: 0,
                marked_read_from: 0,
                files_from: 0,
                keep_ended: 0,
            };
            &&& by(now, Kind::Rooms, 0) is OnceSlow
            &&& by(now, Kind::People, 1) is OnceSlow
            &&& by(now, Kind::People, 2) is AtOnce
            &&& by(now, Kind::Rooms, 2) is AtOnce
            &&& by(now, Kind::Settings, 2) is AtOnce
            &&& by(now, Kind::Messages, 2) is AtOnce
            &&& by(now, Kind::Broadcast, 2) is AtOnce
            &&& reading(now, 2) is OnceSlow
            &&& reading(now, 19) is OnceSlow
            &&& reading(now, 20) is AtOnce
            &&& by(now, Kind::Save, 100) is OnceSlow
            &&& by(now, Kind::Images, 100) is OnceSlow
            &&& by(now, Kind::Fetch, 5_000) is OnceSlow
            &&& file(now, None) is OnceSlow
            &&& file(now, Some(0)) is OnceSlow
            &&& by(few, Kind::People, 9) is OnceSlow
            &&& by(few, Kind::People, 10) is AtOnce
            &&& reading(few, 99) is OnceSlow
            &&& reading(few, 100) is AtOnce
            &&& file(few, Some(999_999)) is Never
            &&& file(few, Some(1_000_000)) is OnceSlow
            &&& file(
                few,
                None,
            ) is OnceSlow
            // Rooms marked read that are fewer stay so, also when some were not or
            // the task was cut off; a command on as many does not.
            &&& spec_shows(
                Does { kind: Kind::Rooms, reads: true, steps: 99, bytes: None },
                Some(Over::Missed),
                few,
            ) is OnceSlow
            &&& spec_shows(
                Does { kind: Kind::Rooms, reads: true, steps: 2, bytes: None },
                Some(Over::Cut),
                few,
            ) is OnceSlow
            &&& spec_shows(
                Does { kind: Kind::Rooms, reads: false, steps: 2, bytes: None },
                Some(Over::Cut),
                few,
            ) is AtOnce
            // Images have no size that anybody asks for.
            &&& spec_shows(
                Does { kind: Kind::Images, reads: false, steps: 3, bytes: Some(1) },
                None,
                few,
            ) is OnceSlow
            &&& by(least, Kind::People, 0) is OnceSlow
            &&& by(least, Kind::People, 1) is AtOnce
            &&& reading(least, 0) is OnceSlow
            &&& reading(least, 1) is AtOnce
            &&& by(least, Kind::Save, 1) is OnceSlow
            &&& by(least, Kind::Fetch, 5_000) is OnceSlow
        }),
{
}

/// BT-20 and BT-21. By the defaults a task is listed as it was before there were
/// any settings (D680, D1082), however it ended: no exception.
pub proof fn lemma_bt20_the_defaults_list_as_before(does: Does, over: Option<Over>)
    ensures
        spec_shows(does, over, spec_defaults()) == if does.kind is Save || does.kind is Images
            || does.kind is Fetch || does.steps < 2 || (does.reads && does.steps < 20) {
            Shows::OnceSlow
        } else {
            Shows::AtOnce
        },
{
}

/// BT-20 and BT-21. What an end changes of how a task is listed: a command on
/// several that was to be listed once it is slow, and failed, is at once.
/// Nothing else, and nothing of a file, so that no end takes a task off the list
/// that was on it at once.
pub proof fn lemma_bt20_an_end_only_brings_a_failure_up(does: Does, over: Over, limits: Limits)
    ensures
        ({
            let before = spec_shows(does, None, limits);
            let after = spec_shows(does, Some(over), limits);
            &&& before is AtOnce ==> after is AtOnce
            &&& before is Never <==> after is Never
            &&& before != after ==> before is OnceSlow && does.steps >= 2 && !does.reads && (
            over is Missed || over is Cut)
        }),
{
}

/// BT-20 and BT-9 to BT-14. A file below the size that was chosen is never heard
/// of: it is not on the list, the button does not count it, its end is not said
/// however it ended, and it is forgotten then.
pub proof fn lemma_bt20_a_small_file_is_never_heard_of(
    steps: usize,
    reads: bool,
    bytes: u64,
    limits: Limits,
    began_ms: u64,
    over_ms: u64,
    how: Over,
    now_ms: int,
)
    requires
        bytes < limits.files_from,
    ensures
        ({
            let does = Does { kind: Kind::Save, reads, steps, bytes: Some(bytes) };
            let goes_on = Entry {
                shows: spec_shows(does, None, limits),
                began_ms,
                over: None,
                seen: false,
            };
            let after = spec_shows(does, Some(how), limits);
            let ended = Entry { shows: after, over: Some((over_ms, how)), ..goes_on };
            &&& !spec_on_list(goes_on, limits, now_ms) && !spec_on_list(ended, limits, now_ms)
            &&& !spec_active(goes_on, limits, now_ms) && !spec_unseen(ended)
            &&& !spec_spoken(goes_on, after, limits, now_ms, how)
            &&& spec_outlived(seq![ended], limits, 0, now_ms)
        }),
{
}

/// BT-21. No limit hides a failure: a command on two or more that ended with a
/// part not done, or was cut off, and that does not mark rooms read, is on the list at any time, its end is said,
/// the button counts it until the view was on screen, and it is not forgotten
/// while it is one of fifty tasks or fewer; one that was cut off never is.
pub proof fn lemma_bt21_no_limit_hides_a_failure(
    does: Does,
    limits: Limits,
    how: Over,
    entries: Seq<Entry>,
    at: int,
    now_ms: int,
)
    requires
        does.steps >= 2,
        !does.reads,
        does.kind != Kind::Save && does.kind != Kind::Images && does.kind != Kind::Fetch,
        how == Over::Missed || how == Over::Cut,
        0 <= at < entries.len(),
        entries[at].shows == spec_shows(does, Some(how), limits),
        entries[at].over is Some && (entries[at].over->0).1 == how,
    ensures
        ({
            let ended = entries[at];
            let before = Entry {
                shows: spec_shows(does, None, limits),
                over: None,
                seen: false,
                ..ended
            };
            &&& spec_on_list(ended, limits, now_ms)
            &&& spec_spoken(before, ended.shows, limits, now_ms, how)
            &&& spec_unseen(ended) <==> !ended.seen
            &&& entries.len() <= 50 || how == Over::Cut ==> !spec_outlived(
                entries,
                limits,
                at,
                now_ms,
            )
        }),
{
    lemma_ahead_of_few(entries, at, entries.len() as int, entries.len() as int);
}

/// BT-21 and BT-17. What the session file holds of a task that was cut off is on
/// the list after a restart, whatever was chosen. Of rooms that are marked read it
/// holds nothing (D1082), which is the shell's.
pub proof fn lemma_bt21_what_was_kept_is_listed(does: Does, limits: Limits)
    requires
        spec_kept(does.kind, does.steps as nat, Phase::Over(Over::Cut)),
        !does.reads,
    ensures
        spec_shows(does, Some(Over::Cut), limits) is AtOnce,
{
}

/// BT-16, in values: each kind.
pub proof fn lemma_bt16_kinds_in_values()
    ensures
        spec_can(Kind::People) == (Can { hold: true, end: true }),
        spec_can(Kind::Rooms) == (Can { hold: true, end: true }),
        spec_can(Kind::Settings) == (Can { hold: true, end: true }),
        spec_can(Kind::Messages) == (Can { hold: true, end: true }),
        spec_can(Kind::Broadcast) == (Can { hold: true, end: true }),
        spec_can(Kind::Save) == (Can { hold: false, end: true }),
        spec_can(Kind::Images) == (Can { hold: false, end: false }),
        spec_can(Kind::Fetch) == (Can { hold: true, end: true }),
{
}

/// BT-16 and BT-20. Whatever is listed at once offers to pause and to cancel as it
/// begins, whatever was chosen.
pub proof fn lemma_bt16_what_is_listed_at_once_can_be_stopped(does: Does, limits: Limits)
    ensures
        spec_shows(does, None, limits) is AtOnce ==> spec_offers(
            spec_begun(does.kind, does.steps as nat),
        ) == (Offers { hold: true, go_on: false, end: true, again: false }),
{
    let begun = spec_begun(does.kind, does.steps as nat);
    if spec_shows(does, None, limits) is AtOnce {
        assert(begun.items[0] is Waiting);
        assert(!spec_ended(begun.items[0]));
        lemma_count_bounds(begun.items, Item::Waiting, does.steps as int);
    }
}

/// BT-17. What is kept of a task is one that can be gone on with: read back it
/// is cut off, is kept again, and offers to ask about what is left. And a task
/// that is kept stays so until it ends otherwise than by a cut.
pub proof fn lemma_bt17_what_is_kept_can_be_gone_on_with(work: WorkModel)
    requires
        spec_holds(work),
        spec_kept(work.kind, work.items.len(), spec_phase(work)),
    ensures
        ({
            let back = spec_read_back(work.kind, work.items);
            &&& spec_phase(back) == Phase::Over(Over::Cut)
            &&& spec_kept(back.kind, back.items.len(), spec_phase(back))
            &&& spec_offers(back).again
            &&& spec_kept(work.kind, work.items.len(), spec_phase(spec_after(work, Act::Cut)))
        }),
{
    lemma_bt5_a_restart_is_a_cut(work);
}

/// BT-17, in values: commands on people and rooms with one step done and one
/// that waits, is on its way or has ended, whatever the user wants of them; the
/// same of settings, of messages that are deleted, of a broadcast and of the
/// fetching of old messages, which are never kept, cut off or not; and an act
/// on one person or room, which is not either, however it stands.
pub proof fn lemma_bt17_kept_in_values(wish: Wish)
    ensures
        ({
            let kept = |kind: Kind, items: Seq<Item>, cut: bool|
                spec_kept(kind, items.len(), spec_phase(WorkModel { items, kind, wish, cut }));
            &&& kept(Kind::Rooms, seq![Item::Done, Item::Waiting], false)
            &&& kept(Kind::People, seq![Item::Done, Item::Out], false)
            &&& kept(Kind::Rooms, seq![Item::Done, Item::NotSent], true)
            &&& !kept(Kind::Rooms, seq![Item::Done, Item::Done], false)
            &&& !kept(Kind::Rooms, seq![Item::Done, Item::Failed], false)
            &&& !kept(Kind::Rooms, seq![Item::Done, Item::NotSent], false)
            &&& !kept(Kind::Settings, seq![Item::Done, Item::Waiting], false)
            &&& !kept(Kind::Messages, seq![Item::Done, Item::Waiting], false)
            &&& !kept(Kind::Messages, seq![Item::Done, Item::NotSent], true)
            &&& !kept(Kind::Broadcast, seq![Item::Done, Item::Waiting], false)
            &&& !kept(Kind::Broadcast, seq![Item::Done, Item::NotSent], true)
            &&& !kept(Kind::Fetch, seq![Item::Done, Item::Waiting], false)
            &&& !kept(Kind::Fetch, seq![Item::Done, Item::NotSent], true)
            &&& !kept(Kind::People, seq![Item::Waiting], false)
            &&& !kept(Kind::People, seq![Item::Out], false)
            &&& !kept(Kind::People, seq![Item::Unclear], true)
            &&& !kept(Kind::Rooms, seq![Item::Waiting], false)
            &&& !kept(Kind::Rooms, seq![Item::NotSent], true)
        }),
{
    assert(seq![Item::Done, Item::Waiting][1] is Waiting);
    assert(seq![Item::Done, Item::Out][1] is Out);
}

/// BT-19 and BT-2 to BT-7, in values: the old messages of an account with two
/// rooms. The first is done; the account joins a third. The user pauses, and the
/// task is paused at once, since the rooms wait between their requests; a fourth
/// comes and the task stays paused. They go on; the homeserver refuses the
/// second for good, which is told as done. A page of the third fails, and that
/// changes nothing. They cancel, and a room that comes then is not taken, nor one
/// that comes after the end. Nothing is asked about again.
pub proof fn lemma_bt19_rooms_that_come_in_values()
    ensures
        ({
            let begun = spec_begun(Kind::Fetch, 2);
            let first = spec_after(begun, Act::Hear(0, Item::Done));
            let joined = spec_after(first, Act::More(1));
            let held = spec_after(joined, Act::Hold);
            let fourth = spec_after(held, Act::More(1));
            let going = spec_after(fourth, Act::GoOn);
            let refused = spec_after(going, Act::Hear(1, Item::Done));
            let ending = spec_after(refused, Act::End);
            let third = spec_after(ending, Act::Hear(2, Item::NotSent));
            let over = spec_after(third, Act::Hear(3, Item::NotSent));
            let all = Offers { hold: true, go_on: false, end: true, again: false };
            let none = Offers { hold: false, go_on: false, end: false, again: false };
            &&& spec_phase(begun) == Phase::Running
            &&& spec_offers(begun) == all
            &&& joined.items == seq![Item::Done, Item::Waiting, Item::Waiting]
            &&& spec_phase(joined) == Phase::Running
            &&& spec_offers(joined) == all
            &&& spec_phase(held) == Phase::Held
            &&& fourth.items == seq![Item::Done, Item::Waiting, Item::Waiting, Item::Waiting]
            &&& spec_phase(fourth) == Phase::Held
            &&& spec_offers(fourth) == (Offers {
                hold: false,
                go_on: true,
                end: true,
                again: false,
            })
            &&& spec_phase(going) == Phase::Running
            &&& spec_phase(refused) == Phase::Running
            &&& spec_after(refused, Act::Hear(2, Item::Failed)) == refused
            &&& spec_phase(ending) == Phase::Ending
            &&& spec_after(ending, Act::More(1)) == ending
            &&& over.items == seq![Item::Done, Item::Done, Item::NotSent, Item::NotSent]
            &&& spec_phase(over) == Phase::Over(Over::Stopped)
            &&& spec_offers(over) == none
            &&& spec_after(over, Act::More(1)) == over
        }),
{
    reveal_with_fuel(spec_count, 5);
    reveal_with_fuel(spec_left_first, 5);
}

/// BT-19, in values: when steps are not taken. Not of a task that is over, be
/// it done, of no rooms or cut off; not of any other kind; and not more than a
/// list can hold. No step at all changes nothing either.
pub proof fn lemma_bt19_what_is_not_taken_in_values()
    ensures
        ({
            let two = |kind: Kind| spec_begun(kind, 2);
            let done = spec_after(spec_begun(Kind::Fetch, 1), Act::Hear(0, Item::Done));
            let cut = spec_after(two(Kind::Fetch), Act::Cut);
            &&& spec_phase(done) == Phase::Over(Over::Done)
            &&& spec_after(done, Act::More(1)) == done
            &&& spec_after(spec_begun(Kind::Fetch, 0), Act::More(3)) == spec_begun(Kind::Fetch, 0)
            &&& cut.items == seq![Item::NotSent, Item::NotSent]
            &&& spec_phase(cut) == Phase::Over(Over::Cut)
            &&& spec_after(cut, Act::More(1)) == cut
            &&& spec_left(cut) == Seq::<usize>::empty()
            &&& spec_after(two(Kind::People), Act::More(1)) == two(Kind::People)
            &&& spec_after(two(Kind::Rooms), Act::More(1)) == two(Kind::Rooms)
            &&& spec_after(two(Kind::Settings), Act::More(1)) == two(Kind::Settings)
            &&& spec_after(two(Kind::Messages), Act::More(1)) == two(Kind::Messages)
            &&& spec_after(two(Kind::Broadcast), Act::More(1)) == two(Kind::Broadcast)
            &&& spec_after(two(Kind::Save), Act::More(1)) == two(Kind::Save)
            &&& spec_after(two(Kind::Images), Act::More(1)) == two(Kind::Images)
            &&& spec_after(two(Kind::Fetch), Act::More(0)) == two(Kind::Fetch)
            &&& spec_after(two(Kind::Fetch), Act::More(usize::MAX as nat)) == two(Kind::Fetch)
        }),
{
    reveal_with_fuel(spec_count, 3);
    reveal_with_fuel(spec_left_first, 3);
}

/// BT-19. A task to which rooms come is the one that would have begun with
/// them; and it makes no difference whether they come before a pause or in it,
/// or before or after something is told of a room that is there.
pub proof fn lemma_bt19_steps_that_come_are_like_the_others(
    had: nat,
    steps: nat,
    work: WorkModel,
    act: Act,
)
    requires
        0 < had,
        had + steps <= usize::MAX,
    ensures
        spec_after(spec_begun(Kind::Fetch, had), Act::More(steps)) == spec_begun(
            Kind::Fetch,
            had + steps,
        ),
        ({
            &&& !spec_over(work)
            &&& !spec_over(spec_after(work, act))
            &&& act is Hear || act is GoOn || (act is Hold && spec_offers(work).hold)
            &&& act matches Act::Hear(at, _) ==> at < work.items.len()
        }) ==> spec_after(spec_after(work, Act::More(steps)), act) == spec_after(
            spec_after(work, act),
            Act::More(steps),
        ),
{
    let begun = spec_begun(Kind::Fetch, had);
    assert(begun.items[0] is Waiting);
    assert(spec_after(begun, Act::More(steps)).items =~= spec_begun(
        Kind::Fetch,
        had + steps,
    ).items);
    let more = spec_after(work, Act::More(steps));
    let told = match act {
        Act::Hear(at, _) => at < work.items.len(),
        _ => act is GoOn || act is Hold && spec_offers(work).hold,
    };
    if told && spec_may_come(work, steps) && !spec_over(spec_after(work, act)) {
        let after = spec_after(work, act);
        assert(spec_after(more, act).items =~= spec_after(after, Act::More(steps)).items);
    }
}

/// BT-18, in values: the answer comes at 10,000. What is waited for a time that
/// is not named, short, exactly an hour, a millisecond more and a day; how often
/// a step is sent again; and what the account had to wait already.
pub proof fn lemma_bt18_a_pause_in_values()
    ensures
        ({
            let put = |before: Option<u64>, asked_ms: Option<u64>, had: u32|
                spec_put_off(10_000, before, asked_ms, had);
            &&& put(None, None, 0) == (PutOff { until_ms: 15_000, again: true })
            &&& put(None, Some(0), 0) == (PutOff { until_ms: 10_100, again: true })
            &&& put(None, Some(2_000), 0) == (PutOff { until_ms: 12_000, again: true })
            &&& put(None, Some(60_001), 0) == (PutOff { until_ms: 70_001, again: true })
            &&& put(None, Some(3_600_000), 0) == (PutOff { until_ms: 3_610_000, again: true })
            &&& put(None, Some(3_600_001), 0) == (PutOff { until_ms: 3_610_000, again: false })
            &&& put(None, Some(86_400_000), 0) == (PutOff { until_ms: 3_610_000, again: false })
            &&& put(None, Some(2_000), 4) == (PutOff { until_ms: 12_000, again: true })
            &&& put(None, Some(2_000), 5) == (PutOff { until_ms: 12_000, again: false })
            &&& put(Some(30_000), Some(2_000), 0) == (PutOff { until_ms: 30_000, again: true })
            &&& put(Some(11_000), Some(2_000), 0) == (PutOff { until_ms: 12_000, again: true })
            &&& put(Some(9_000), None, 5) == (PutOff { until_ms: 15_000, again: false })
        }),
        spec_put_off((u64::MAX - 1) as u64, None, None, 0) == (PutOff {
            until_ms: u64::MAX,
            again: true,
        }),
{
}

/// BT-18 and BT-8. After a request was put off nothing of the account begins at
/// once, whether that step is sent again or not; whatever had to wait already
/// waits as long as before; and no pause is longer than an hour from the last
/// answer.
pub proof fn lemma_bt18_the_account_waits(
    now_ms: u64,
    before: Option<u64>,
    asked_ms: Option<u64>,
    had: u32,
    at_ms: u64,
)
    ensures
        ({
            let until_ms = spec_put_off(now_ms, before, asked_ms, had).until_ms;
            &&& now_ms < u64::MAX ==> spec_gate(Wish::Go, now_ms, Some(until_ms)) is Wait
            &&& spec_gate(Wish::Go, at_ms, Some(until_ms)) is Go ==> spec_gate(
                Wish::Go,
                at_ms,
                before,
            ) is Go
            &&& (before is Some ==> before->0 <= now_ms + 3_600_000) ==> until_ms <= now_ms
                + 3_600_000
        }),
{
}

/// BT-13. Only the first of the entries counts, where all have ended and the
/// others were looked at.
proof fn lemma_summed_the_first(entries: Seq<Entry>, limits: Limits, now_ms: int, n: int)
    requires
        1 <= n <= entries.len(),
        forall|i: int| 0 <= i < entries.len() ==> (#[trigger] entries[i]).over is Some,
        forall|i: int| 1 <= i < entries.len() ==> (#[trigger] entries[i]).seen,
        spec_unseen(entries[0]),
    ensures
        spec_summed(entries, limits, now_ms, n) == (0nat, 1nat),
    decreases n,
{
    reveal_with_fuel(spec_summed, 2);
    if n > 1 {
        lemma_summed_the_first(entries, limits, now_ms, n - 1);
    }
}

/// BT-6. A count of none says that no step is in the state, and the count of
/// every step that every one is.
proof fn lemma_count_bounds(items: Seq<Item>, item: Item, n: int)
    requires
        0 <= n <= items.len(),
    ensures
        spec_count(items, item, n) <= n,
        spec_count(items, item, n) == 0 <==> forall|i: int|
            0 <= i < n ==> #[trigger] items[i] != item,
        spec_count(items, item, n) == n <==> forall|i: int|
            0 <= i < n ==> #[trigger] items[i] == item,
    decreases n,
{
    if n > 0 {
        lemma_count_bounds(items, item, n - 1);
    }
}

/// BT-6. The count after one step moved.
proof fn lemma_count_moved(items: Seq<Item>, at: int, to: Item, item: Item, n: int)
    requires
        0 <= at < items.len(),
        0 <= n <= items.len(),
        items[at] != to,
    ensures
        spec_count(items.update(at, to), item, n) == spec_count(items, item, n) + if at >= n {
            0int
        } else if item == to {
            1int
        } else if item == items[at] {
            -1int
        } else {
            0int
        },
    decreases n,
{
    if n > 0 {
        lemma_count_moved(items, at, to, item, n - 1);
    }
}

/// BT-7. What the places among the first steps say of each step, and that they
/// rise.
proof fn lemma_left_first(kind: Kind, items: Seq<Item>, n: int)
    requires
        0 <= n <= items.len(),
        items.len() <= usize::MAX,
    ensures
        forall|i: int|
            0 <= i < spec_left_first(kind, items, n).len() ==> #[trigger] spec_left_first(
                kind,
                items,
                n,
            )[i] < n,
        forall|i: int, j: int|
            #![trigger spec_left_first(kind, items, n)[i], spec_left_first(kind, items, n)[j]]
            0 <= i < j < spec_left_first(kind, items, n).len() ==> spec_left_first(
                kind,
                items,
                n,
            )[i] < spec_left_first(kind, items, n)[j],
        forall|at: usize| #[trigger]
            spec_left_first(kind, items, n).contains(at) <==> at < n && spec_asked_again(
                kind,
                items[at as int],
            ),
    decreases n,
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    if n > 0 {
        lemma_left_first(kind, items, n - 1);
        let before = spec_left_first(kind, items, n - 1);
        let all = spec_left_first(kind, items, n);
        assert(all == before || all == before.push((n - 1) as usize));
        assert forall|i: int| 0 <= i < all.len() implies #[trigger] all[i] < n by {
            if i < before.len() {
                assert(all[i] == before[i]);
            }
        }
        assert forall|i: int, j: int|
            #![trigger all[i], all[j]]
            0 <= i < j < all.len() implies all[i] < all[j] by {
            assert(all[i] == before[i]);
            if j < before.len() {
                assert(all[j] == before[j]);
            }
        }
    }
}

/// BT-2 and BT-6. What the counts say of the steps.
proof fn lemma_tallied(tally: Tally, work: WorkModel)
    requires
        spec_tallied(tally, work.items, work.items.len() as int),
    ensures
        spec_over(work) <==> tally.waiting == 0 && tally.out == 0,
        tally.waiting == 0 <==> forall|i: int|
            0 <= i < work.items.len() ==> !(#[trigger] work.items[i] is Waiting),
        tally.out == 0 <==> forall|i: int|
            0 <= i < work.items.len() ==> !(#[trigger] work.items[i] is Out),
        tally.failed == 0 <==> forall|i: int|
            0 <= i < work.items.len() ==> !(#[trigger] work.items[i] is Failed),
        tally.unclear == 0 <==> forall|i: int|
            0 <= i < work.items.len() ==> !(#[trigger] work.items[i] is Unclear),
        tally.not_sent == 0 <==> forall|i: int|
            0 <= i < work.items.len() ==> !(#[trigger] work.items[i] is NotSent),
        tally.done == work.items.len() <==> forall|i: int|
            0 <= i < work.items.len() ==> #[trigger] work.items[i] is Done,
{
    let n = work.items.len() as int;
    lemma_count_bounds(work.items, Item::Waiting, n);
    lemma_count_bounds(work.items, Item::Out, n);
    lemma_count_bounds(work.items, Item::Failed, n);
    lemma_count_bounds(work.items, Item::Unclear, n);
    lemma_count_bounds(work.items, Item::NotSent, n);
    lemma_count_bounds(work.items, Item::Done, n);
}

/// BT-3 and BT-7. Something is left exactly where a count of what may be asked
/// about again is not 0.
proof fn lemma_something_left(tally: Tally, work: WorkModel)
    requires
        spec_tallied(tally, work.items, work.items.len() as int),
        work.items.len() <= usize::MAX,
    ensures
        spec_over(work) ==> (spec_left(work).len() > 0 <==> {
            ||| spec_asked_again(work.kind, Item::Failed) && tally.failed > 0
            ||| spec_asked_again(work.kind, Item::Unclear) && tally.unclear > 0
            ||| spec_asked_again(work.kind, Item::NotSent) && tally.not_sent > 0
        }),
{
    let n = work.items.len() as int;
    lemma_count_bounds(work.items, Item::Failed, n);
    lemma_count_bounds(work.items, Item::Unclear, n);
    lemma_count_bounds(work.items, Item::NotSent, n);
    let left = spec_left(work);
    if left.len() > 0 {
        lemma_left_first(work.kind, work.items, n);
        assert(left.contains(left[0]));
    } else if spec_over(work) {
        assert forall|i: int| 0 <= i < n implies !spec_asked_again(
            work.kind,
            #[trigger] work.items[i],
        ) by {
            if spec_asked_again(work.kind, work.items[i]) {
                lemma_left_some(work.kind, work.items, i, n);
            }
        }
    }
}

/// BT-7. Something is left where a step was not done and may be asked again.
proof fn lemma_left_some(kind: Kind, items: Seq<Item>, i: int, n: int)
    requires
        0 <= i < n <= items.len(),
        spec_asked_again(kind, items[i]),
    ensures
        spec_left_first(kind, items, n).len() > 0,
    decreases n,
{
    if i < n - 1 {
        lemma_left_some(kind, items, i, n - 1);
    }
}

/// BT-7. Of the fetching of old messages nothing is left.
proof fn lemma_left_nothing(items: Seq<Item>, n: int)
    ensures
        spec_left_first(Kind::Fetch, items, n).len() == 0,
    decreases n,
{
    if 0 < n <= items.len() {
        lemma_left_nothing(items, n - 1);
    }
}

/// BT-10. A place that goes in between those that stand before it and those that
/// stand behind it leaves the places in order.
proof fn lemma_put_in(entries: Seq<Entry>, was: Seq<usize>, now: Seq<usize>, at: int, place: usize)
    requires
        spec_ranked(entries, was),
        place < entries.len(),
        0 <= at <= was.len(),
        now.len() == was.len() + 1,
        now[at] == place,
        forall|p: int| 0 <= p < at ==> #[trigger] now[p] == was[p],
        forall|p: int| at < p < now.len() ==> #[trigger] now[p] == was[p - 1],
        forall|p: int| 0 <= p < at ==> spec_before(entries, #[trigger] was[p] as int, place as int),
        forall|p: int|
            at <= p < was.len() ==> spec_before(entries, place as int, #[trigger] was[p] as int),
    ensures
        spec_ranked(entries, now),
        forall|x: usize| #[trigger] now.contains(x) <==> x == place || was.contains(x),
{
    assert forall|x: usize| #[trigger] now.contains(x) <==> x == place || was.contains(x) by {
        if was.contains(x) {
            let p = choose|p: int| 0 <= p < was.len() && was[p] == x;
            assert(now[if p < at {
                p
            } else {
                p + 1
            }] == x);
        }
    }
}

/// BT-12. As many entries stand before one as the places say that hold them all
/// in order.
proof fn lemma_ahead_is_a_place(entries: Seq<Entry>, places: Seq<usize>, at: int, p: int, n: int)
    requires
        0 <= n <= entries.len() <= usize::MAX,
        0 <= at < entries.len(),
        spec_ranked(entries, places),
        forall|x: usize| #[trigger] places.contains(x) <==> x < n && spec_stays(entries[x as int]),
        0 <= p <= places.len(),
        forall|q: int| 0 <= q < p ==> spec_before(entries, #[trigger] places[q] as int, at),
        forall|q: int|
            p <= q < places.len() ==> !spec_before(entries, #[trigger] places[q] as int, at),
    ensures
        spec_ahead(entries, at, n) == p,
    decreases n,
{
    if n == 0 {
        if places.len() > 0 {
            assert(places.contains(places[0]));
        }
    } else {
        let own = (n - 1) as usize;
        if spec_stays(entries[n - 1]) {
            assert(places.contains(own));
            let q = choose|q: int| 0 <= q < places.len() && places[q] == own;
            let less = places.remove(q);
            assert forall|x: usize| #[trigger]
                less.contains(x) <==> x < n - 1 && spec_stays(entries[x as int]) by {
                if less.contains(x) {
                    assert(places.contains(x));
                }
                if x < n - 1 && spec_stays(entries[x as int]) {
                    assert(places.contains(x));
                    let k = choose|k: int| 0 <= k < places.len() && places[k] == x;
                    assert(less[if k < q {
                        k
                    } else {
                        k - 1
                    }] == x);
                }
            }
            lemma_ahead_is_a_place(
                entries,
                less,
                at,
                if q < p {
                    p - 1
                } else {
                    p
                },
                n - 1,
            );
        } else {
            lemma_ahead_is_a_place(entries, places, at, p, n - 1);
        }
    }
}

/// BT-12. So many or more stand before an entry exactly where it stands behind
/// the last of so many.
proof fn lemma_behind_the_last(entries: Seq<Entry>, stay: Seq<usize>, keep: int, at: usize)
    requires
        keep >= 1,
        entries.len() <= usize::MAX,
        spec_ranked(entries, stay),
        forall|x: usize| #[trigger]
            stay.contains(x) <==> x < entries.len() && spec_stays(entries[x as int]),
        at < entries.len(),
        spec_stays(entries[at as int]),
    ensures
        spec_ahead(entries, at as int, entries.len() as int) >= keep <==> stay.len() >= keep
            && spec_before(entries, stay[keep - 1] as int, at as int),
{
    assert(stay.contains(at));
    let p = choose|p: int| 0 <= p < stay.len() && stay[p] == at;
    lemma_ahead_is_a_place(entries, stay, at as int, p, entries.len() as int);
}

/// BT-12. How many that ended stand before one, where they are all listed at once
/// and ended one after the other.
proof fn lemma_ahead_in_turn(entries: Seq<Entry>, at: int, n: int)
    requires
        0 <= at < entries.len(),
        0 <= n <= entries.len(),
        forall|i: int|
            0 <= i < entries.len() ==> spec_stays(#[trigger] entries[i]) && (entries[i].over->0).0
                == i,
        entries.len() <= 1_000,
    ensures
        spec_ahead(entries, at, n) == if n > at + 1 {
            n - at - 1
        } else {
            0
        },
    decreases n,
{
    if n > 0 {
        lemma_ahead_in_turn(entries, at, n - 1);
        assert(spec_stays(entries[n - 1]) && spec_stays(entries[at]));
    }
}

/// BT-12. The same, where they ended at once.
proof fn lemma_ahead_at_once(entries: Seq<Entry>, at: int, n: int)
    requires
        0 <= at < entries.len(),
        0 <= n <= entries.len(),
        forall|i: int|
            0 <= i < entries.len() ==> spec_stays(#[trigger] entries[i]) && (entries[i].over->0).0
                == 7,
    ensures
        spec_ahead(entries, at, n) == if n > at {
            at
        } else {
            n
        },
    decreases n,
{
    if n > 0 {
        lemma_ahead_at_once(entries, at, n - 1);
        assert(spec_stays(entries[n - 1]) && spec_stays(entries[at]));
    }
}

/// BT-12. No more stand before an entry than are of ended tasks that
/// are listed at once.
proof fn lemma_ahead_of_few(entries: Seq<Entry>, at: int, few: int, n: int)
    requires
        0 <= at < few <= entries.len(),
        0 <= n <= entries.len(),
        forall|i: int| few <= i < entries.len() ==> !spec_stays(#[trigger] entries[i]),
    ensures
        spec_ahead(entries, at, n) <= if n > few {
            few
        } else {
            n
        } - if n > at {
            1int
        } else {
            0int
        },
    decreases n,
{
    if n > 0 {
        lemma_ahead_of_few(entries, at, few, n - 1);
    }
}

/// BT-12. No fewer stand before the later of two entries.
proof fn lemma_ahead_grows(entries: Seq<Entry>, a: int, b: int, n: int)
    requires
        spec_before(entries, a, b),
    ensures
        spec_ahead(entries, a, n) <= spec_ahead(entries, b, n),
    decreases n,
{
    if 0 < n <= entries.len() {
        lemma_ahead_grows(entries, a, b, n - 1);
    }
}

/// BT-10. Two answers have the same first places, as many as one likes.
proof fn lemma_same_prefix(
    entries: Seq<Entry>,
    limits: Limits,
    now_ms: int,
    one: Seq<usize>,
    other: Seq<usize>,
    n: int,
)
    requires
        spec_ordered(entries, limits, now_ms, one),
        spec_ordered(entries, limits, now_ms, other),
        0 <= n <= one.len(),
    ensures
        n <= other.len(),
        forall|k: int| 0 <= k < n ==> #[trigger] one[k] == other[k],
    decreases n,
{
    if n > 0 {
        lemma_same_prefix(entries, limits, now_ms, one, other, n - 1);
        let own = one[n - 1];
        assert(one.contains(own));
        assert(other.contains(own));
        let q = choose|q: int| 0 <= q < other.len() && other[q] == own;
        if q < n - 1 {
            assert(one[q] == other[q]);
            assert(spec_before(entries, one[q] as int, one[n - 1] as int));
        }
        if q > n - 1 {
            let theirs = other[n - 1];
            assert(other.contains(theirs));
            assert(one.contains(theirs));
            let p = choose|p: int| 0 <= p < one.len() && one[p] == theirs;
            assert(spec_before(entries, other[n - 1] as int, other[q] as int));
            if p < n - 1 {
                assert(one[p] == other[p]);
                assert(spec_before(entries, other[p] as int, other[n - 1] as int));
            } else if p > n - 1 {
                assert(spec_before(entries, one[n - 1] as int, one[p] as int));
            }
        }
    }
}

} // verus!
