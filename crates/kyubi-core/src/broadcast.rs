// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Sending one message to several rooms: which rooms a relation of the window
//! names, which of them can receive, what a checkbox of the picker does,
//! whether the user is asked first, and in which order the sends go.
//!
//! Component 49 of [verification.md](../../../docs/verification.md),
//! properties BR-1 to BR-20 (D132;
//! [plans/multi-room-send.md](../../../docs/plans/multi-room-send.md)). The
//! shell
//!
//! - reads the command's flags with [`read_flags`], and asks
//!   [`relation_targets`] which targets a tab group, the shown panels or all
//!   open panels are;
//! - lists each target with what is known of it ([`Listed::new`]), which says
//!   why it cannot receive, if it cannot ([`barred`]);
//! - keeps the picker's checks in a [`Selection`], which never holds one room
//!   through two accounts;
//! - asks [`plan`] whether the selection may be sent: the answer is a [`Plan`],
//!   a [`Question`] that gives the plan only once the user has confirmed it, or
//!   a refusal; and, before that and again when the question is confirmed, asks
//!   [`calls_unseen`] whether the message notifies somebody the user was not
//!   shown;
//! - starts a [`Run`] from the plan, sends to the targets it names, tells it
//!   how each send ended, and sends to the target each answer names;
//! - holds the run with [`Heard::Hold`], and sends to the targets that
//!   [`Run::go_on`] names.
//!
//! What a run that is held does is BR-16 to BR-18 (D681).
//!
//! Which rooms are kept out of such messages is BR-19 and BR-20 (D237): [`keeps_out`] reads the
//! setting, and [`room_kept_out`] says whom it holds for.
//!
//! A target's account is the layout's interned account, its room is the
//! window's number for the room, and its thread the interned key of the
//! thread's root: never a Matrix identifier. One number is one room whichever
//! account it is seen through, which BR-5 rests on.
//!
//! A run is a list of rooms that ties accounts together. It lives in memory
//! alone, and no target is written to a log.
use crate::layout::AcctRef;
use crate::send::PrivacyRead;
use crate::settings::bytes_eq;
use vstd::prelude::*;
use vstd::slice::slice_subrange;

verus! {

/// BR-1. Whether a panel is one a relation asked for names: any panel of the
/// tab group for the group, the active panel of a tab group on screen for what
/// is shown, and every panel for what is open.
pub closed spec fn spec_named(panel: PanelAt, group: u64, wanted: Relations) -> bool {
    ||| wanted.group && panel.group == group
    ||| wanted.shown && panel.active && panel.shown
    ||| wanted.open
}

/// BR-1. The targets of the panels the relations name, each once, in the order
/// of the first panel that shows it.
pub closed spec fn spec_relation_targets(
    panels: Seq<PanelAt>,
    group: u64,
    wanted: Relations,
) -> Seq<Target>
    decreases panels.len(),
{
    if panels.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_relation_targets(panels.drop_last(), group, wanted);
        match panels.last().target {
            Some(target) => if spec_named(panels.last(), group, wanted) && !before.contains(
                target,
            ) {
                before.push(target)
            } else {
                before
            },
            None => before,
        }
    }
}

/// BR-3. Whether the account may send the event type the server will see:
/// `m.room.encrypted` in an encrypted room, `m.room.message` in another.
pub closed spec fn spec_may_send(facts: TargetFacts) -> bool {
    if facts.encrypted {
        facts.may_send_encrypted
    } else {
        facts.may_send_message
    }
}

/// BR-3. Why a target cannot receive: the first reason that holds, in the
/// order of [`Barred`].
pub closed spec fn spec_barred(target: Target, facts: TargetFacts) -> Option<Barred> {
    if !facts.joined {
        Some(Barred::NotJoined)
    } else if facts.space {
        Some(Barred::Space)
    } else if facts.upgraded {
        Some(Barred::Upgraded)
    } else if !spec_may_send(facts) {
        Some(Barred::CannotSend)
    } else if target.thread is Some && !facts.threads_active {
        Some(Barred::NoThreads)
    } else {
        match facts.kept_out {
            Some(why) => Some(Barred::KeptOut(why)),
            None => if !facts.online {
                Some(Barred::Offline)
            } else {
                None
            },
        }
    }
}

/// BR-19. Why a room is kept out by what reading `writing.several_rooms.keep_out` gave: the
/// setting is on, or it could not be read. None where it is off, which is also
/// its default and so the answer where there are no settings.
pub closed spec fn spec_keeps_out(read: PrivacyRead) -> Option<KeepsOut> {
    match read {
        PrivacyRead::Value(true) => Some(KeepsOut::Set),
        PrivacyRead::Value(false) => None,
        PrivacyRead::Failed => Some(KeepsOut::Unread),
        PrivacyRead::Absent => None,
    }
}

/// BR-20. Why a room is kept out by what the accounts told of it, one entry after
/// the other: an entry for another room changes nothing, and neither does one
/// that gives no reason. That the setting is on stands whatever comes after it;
/// that it could not be read stands until an entry says that it is on.
pub closed spec fn spec_room_kept_out(told: Seq<Told>, room: u64) -> Option<KeepsOut>
    decreases told.len(),
{
    if told.len() == 0 {
        None
    } else {
        let before = spec_room_kept_out(told.drop_last(), room);
        if told.last().room != room || before == Some(KeepsOut::Set) {
            before
        } else {
            match spec_keeps_out(told.last().read) {
                Some(why) => Some(why),
                None => before,
            }
        }
    }
}

/// Whether a list names a target at all.
pub closed spec fn spec_lists(listed: Seq<Listed>, target: Target) -> bool {
    exists|i: int| 0 <= i < listed.len() && (#[trigger] listed[i])@.target == target
}

/// BR-3. Whether a list offers a target: it names it, and each entry that does
/// says that it can receive.
pub closed spec fn spec_offers(listed: Seq<Listed>, target: Target) -> bool {
    &&& spec_lists(listed, target)
    &&& forall|i: int|
        0 <= i < listed.len() && (#[trigger] listed[i])@.target == target
            ==> listed[i]@.barred is None
}

/// BR-3, for the contracts' second statements, which do not name
/// [`spec_offers`]: whether no entry of a list gives a reason against a target.
pub open spec fn spec_unbarred(listed: Seq<Listed>, target: Target) -> bool {
    !exists|i: int|
        0 <= i < listed.len() && (#[trigger] listed[i])@.target == target
            && listed[i]@.barred is Some
}

/// BR-5. Whether a list offers a room, or a thread of it, through an account.
pub closed spec fn spec_offers_room(listed: Seq<Listed>, room: u64, account: AcctRef) -> bool {
    exists|i: int|
        0 <= i < listed.len() && (#[trigger] listed[i])@.target.room == room
            && listed[i]@.target.account == account && spec_offers(listed, listed[i]@.target)
}

/// BR-5. Whether targets hold a room, or a thread of it, through any account.
pub closed spec fn spec_holds_room(held: Seq<Target>, room: u64) -> bool {
    exists|k: int| 0 <= k < held.len() && (#[trigger] held[k]).room == room
}

/// BR-5. Whether targets hold a room, or a thread of it, through an account.
pub closed spec fn spec_holds_through(held: Seq<Target>, room: u64, account: AcctRef) -> bool {
    exists|k: int|
        0 <= k < held.len() && (#[trigger] held[k]).room == room && held[k].account == account
}

/// BR-5. Whether no room, main timeline and threads together, is held through
/// two accounts.
pub open spec fn spec_one_account_a_room(targets: Seq<Target>) -> bool {
    forall|i: int, j: int|
        #![trigger targets[i], targets[j]]
        0 <= i < targets.len() && 0 <= j < targets.len() && targets[i].room == targets[j].room
            ==> targets[i].account == targets[j].account
}

/// BR-5. The first of `accounts` through which a list offers a room.
pub closed spec fn spec_first_offering(
    accounts: Seq<AcctRef>,
    listed: Seq<Listed>,
    room: u64,
) -> Option<AcctRef>
    decreases accounts.len(),
{
    if accounts.len() == 0 {
        None
    } else if spec_offers_room(listed, room, accounts[0]) {
        Some(accounts[0])
    } else {
        spec_first_offering(accounts.drop_first(), listed, room)
    }
}

/// BR-5. The account a room that is not held yet goes through, of those the
/// list offers it through: the composer's, else the first in the rail's order,
/// else, for accounts the rail does not name, the first the list names.
pub closed spec fn spec_goes_through(
    listed: Seq<Listed>,
    composer: AcctRef,
    rail: Seq<AcctRef>,
    room: u64,
) -> Option<AcctRef> {
    spec_first_offering(
        seq![composer] + rail + listed.map_values(|entry: Listed| entry@.target.account),
        listed,
        room,
    )
}

/// BR-2 and BR-5. Whether checking a list adds a target: the list offers it,
/// it is not held, and its account is the one its room goes through, which is
/// the account that holds the room already when one does.
pub closed spec fn spec_adds(
    held: Seq<Target>,
    listed: Seq<Listed>,
    composer: AcctRef,
    rail: Seq<AcctRef>,
    target: Target,
) -> bool {
    &&& spec_offers(listed, target)
    &&& !held.contains(target)
    &&& if spec_holds_room(held, target.room) {
        spec_holds_through(held, target.room, target.account)
    } else {
        spec_goes_through(listed, composer, rail, target.room) == Some(target.account)
    }
}

/// BR-2. The targets that checking a list adds because of its first `n`
/// entries, each once and in the list's order.
pub closed spec fn spec_added_first(
    held: Seq<Target>,
    listed: Seq<Listed>,
    composer: AcctRef,
    rail: Seq<AcctRef>,
    n: int,
) -> Seq<Target>
    decreases n,
{
    if n <= 0 || n > listed.len() {
        Seq::empty()
    } else {
        let before = spec_added_first(held, listed, composer, rail, n - 1);
        let target = listed[n - 1]@.target;
        if spec_adds(held, listed, composer, rail, target) && !before.contains(target) {
            before.push(target)
        } else {
            before
        }
    }
}

/// BR-2. The targets that checking a list adds.
pub closed spec fn spec_added(
    held: Seq<Target>,
    listed: Seq<Listed>,
    composer: AcctRef,
    rail: Seq<AcctRef>,
) -> Seq<Target> {
    spec_added_first(held, listed, composer, rail, listed.len() as int)
}

/// BR-4. Whether a target could be checked without moving a room: the list
/// offers it, it is not held, and nothing of its room is held through another
/// account.
pub closed spec fn spec_free(held: Seq<Target>, listed: Seq<Listed>, target: Target) -> bool {
    &&& spec_offers(listed, target)
    &&& !held.contains(target)
    &&& forall|k: int|
        0 <= k < held.len() && (#[trigger] held[k]).room == target.room ==> held[k].account
            == target.account
}

/// BR-4. Whether some target of a list could be checked without moving a room.
pub closed spec fn spec_any_free(held: Seq<Target>, listed: Seq<Listed>) -> bool {
    exists|i: int| 0 <= i < listed.len() && spec_free(held, listed, (#[trigger] listed[i])@.target)
}

/// BR-4. Whether some target a list names is held.
pub closed spec fn spec_any_held(held: Seq<Target>, listed: Seq<Listed>) -> bool {
    exists|i: int| 0 <= i < listed.len() && held.contains((#[trigger] listed[i])@.target)
}

/// BR-4. The state of the checkbox of a parent with these targets under it.
pub closed spec fn spec_checks(held: Seq<Target>, listed: Seq<Listed>) -> Checks {
    if !spec_any_held(held, listed) {
        Checks::None
    } else if spec_any_free(held, listed) {
        Checks::Some
    } else {
        Checks::All
    }
}

/// BR-2 and BR-5. What is held after one leaf is toggled.
pub closed spec fn spec_toggled_one(held: Seq<Target>, leaf: Listed) -> Seq<Target> {
    if held.contains(leaf@.target) {
        held.filter(|target: Target| target != leaf@.target)
    } else if leaf@.barred is Some {
        held
    } else {
        held.filter(
            |target: Target|
                target.room != leaf@.target.room || target.account == leaf@.target.account,
        ).push(leaf@.target)
    }
}

/// BR-2. What is held after a parent, or a list of matches, is toggled.
pub closed spec fn spec_toggled_all(
    held: Seq<Target>,
    listed: Seq<Listed>,
    composer: AcctRef,
    rail: Seq<AcctRef>,
) -> Seq<Target> {
    if spec_any_free(held, listed) {
        held + spec_added(held, listed, composer, rail)
    } else {
        held.filter(|target: Target| !spec_lists(listed, target))
    }
}

/// BR-5. The rooms that checking a list leaves with the account that holds
/// them, because of its first `n` entries: the list offers them through
/// another account. Each once, in the list's order.
pub closed spec fn spec_left_first(held: Seq<Target>, listed: Seq<Listed>, n: int) -> Seq<u64>
    decreases n,
{
    if n <= 0 || n > listed.len() {
        Seq::empty()
    } else {
        let before = spec_left_first(held, listed, n - 1);
        let target = listed[n - 1]@.target;
        if spec_offers(listed, target) && spec_holds_room(held, target.room) && !spec_holds_through(
            held,
            target.room,
            target.account,
        ) && !before.contains(target.room) {
            before.push(target.room)
        } else {
            before
        }
    }
}

/// BR-5. The rooms that checking a list leaves with the account that holds
/// them.
pub closed spec fn spec_left(held: Seq<Target>, listed: Seq<Listed>) -> Seq<u64> {
    spec_left_first(held, listed, listed.len() as int)
}

/// BR-8. Those of `names` that have a target, each once, in the order given.
pub closed spec fn spec_accounts_among(names: Seq<AcctRef>, targets: Seq<Target>) -> Seq<AcctRef>
    decreases names.len(),
{
    if names.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_accounts_among(names.drop_last(), targets);
        if !before.contains(names.last()) && spec_of(targets, names.last()).len() > 0 {
            before.push(names.last())
        } else {
            before
        }
    }
}

/// BR-8. The accounts of some targets, each once: in the rail's order, and
/// those the rail does not name after them, in the targets' order.
pub closed spec fn spec_accounts(targets: Seq<Target>, rail: Seq<AcctRef>) -> Seq<AcctRef> {
    spec_accounts_among(rail + targets.map_values(|target: Target| target.account), targets)
}

/// BR-8. The targets of one account, in the order given.
pub closed spec fn spec_of(targets: Seq<Target>, account: AcctRef) -> Seq<Target> {
    targets.filter(|target: Target| target.account == account)
}

/// BR-8. The targets of each account in turn.
pub closed spec fn spec_grouped(targets: Seq<Target>, accounts: Seq<AcctRef>) -> Seq<Target>
    decreases accounts.len(),
{
    if accounts.len() == 0 {
        Seq::empty()
    } else {
        spec_grouped(targets, accounts.drop_last()) + spec_of(targets, accounts.last())
    }
}

/// BR-8. The order of a plan: the accounts in the rail's order, and within
/// each its targets in the order they were checked.
pub closed spec fn spec_plan_order(targets: Seq<Target>, rail: Seq<AcctRef>) -> Seq<Target> {
    spec_grouped(targets, spec_accounts(targets, rail))
}

/// BR-6. Whether targets span more than one account.
pub closed spec fn spec_several_accounts(targets: Seq<Target>) -> bool {
    exists|i: int, j: int|
        #![trigger targets[i], targets[j]]
        0 <= i < j < targets.len() && targets[i].account != targets[j].account
}

/// BR-6. Whether some target goes through another account than the composer's,
/// where there is one to compare with.
pub closed spec fn spec_leaves_composer(targets: Seq<Target>, composer: Option<AcctRef>) -> bool {
    match composer {
        Some(own) => exists|i: int|
            0 <= i < targets.len() && (#[trigger] targets[i]).account != own,
        None => false,
    }
}

/// BR-6. Whether the user is asked before a plan runs: its targets span more
/// than one account, or leave the composer's, and the setting is not known to
/// allow that; or one of them is not known to go without a confirmation of its
/// own.
pub closed spec fn spec_asks(
    targets: Seq<Target>,
    composer: Option<AcctRef>,
    confirm: Option<ConfirmAccounts>,
    quiet: Seq<Target>,
) -> bool {
    ||| spec_several_accounts(targets) && confirm != Some(ConfirmAccounts::Allow)
    ||| spec_leaves_composer(targets, composer) && confirm != Some(ConfirmAccounts::Allow)
    ||| exists|i: int| 0 <= i < targets.len() && !quiet.contains(#[trigger] targets[i])
}

/// BR-15. Whether a message notifies somebody in a target that the user was not
/// last shown there: a person when no person was shown, or everyone when that was
/// not shown. Where nothing was shown for the target, whoever it notifies.
pub closed spec fn spec_calls_unseen(now: Calls, shown: Option<Calls>) -> bool {
    match shown {
        Some(seen) => (now.people && !seen.people) || (now.everyone && !seen.everyone),
        None => now.people || now.everyone,
    }
}

/// BR-8. Whether every target's account is one of the profile's, which the rail
/// names.
pub open spec fn spec_of_profile(targets: Seq<Target>, rail: Seq<AcctRef>) -> bool {
    forall|i: int| 0 <= i < targets.len() ==> rail.contains((#[trigger] targets[i]).account)
}

/// BR-9. Whether no target before place `i` is of the same account.
pub closed spec fn spec_first_of_account(targets: Seq<Target>, i: int) -> bool {
    forall|j: int| 0 <= j < i ==> (#[trigger] targets[j]).account != targets[i].account
}

/// BR-9. A run as it starts: each account's first target is being sent, and
/// the others wait.
pub closed spec fn spec_started(targets: Seq<Target>, confirmed: bool) -> RunModel {
    RunModel {
        targets,
        states: Seq::new(
            targets.len(),
            |i: int|
                if spec_first_of_account(targets, i) {
                    Progress::Sending
                } else {
                    Progress::Waiting
                },
        ),
        stopped: false,
        held: false,
        confirmed,
    }
}

/// BR-9. Whether a run is sending to a target now.
pub closed spec fn spec_sending(run: RunModel, target: Target) -> bool {
    exists|i: int|
        0 <= i < run.targets.len() && (#[trigger] run.targets[i]) == target
            && run.states[i] is Sending
}

/// BR-9. Whether the target at place `i` is the next one of an account: it
/// waits, and none of the account's before it does.
pub closed spec fn spec_next_of(run: RunModel, account: AcctRef, i: int) -> bool {
    &&& run.targets[i].account == account
    &&& run.states[i] is Waiting
    &&& forall|j: int|
        0 <= j < i && (#[trigger] run.targets[j]).account == account ==> !(run.states[j] is Waiting)
}

/// BR-9 to BR-11 and BR-16. The state of the target at place `i` after the send
/// to `target` ended as `ended`.
pub closed spec fn spec_state_after(
    run: RunModel,
    target: Target,
    ended: Progress,
    i: int,
) -> Progress {
    if !spec_sending(run, target) {
        run.states[i]
    } else if run.targets[i] == target {
        ended
    } else if !run.stopped && !run.held && spec_next_of(run, target.account, i) {
        Progress::Sending
    } else {
        run.states[i]
    }
}

/// BR-9 to BR-11 and BR-16. A run after what it heard. A stop ends a hold, and
/// a run that was stopped is not held any more.
pub closed spec fn spec_heard(run: RunModel, heard: Heard) -> RunModel {
    match heard {
        Heard::Sent(target) => RunModel {
            states: Seq::new(
                run.targets.len(),
                |i: int| spec_state_after(run, target, Progress::Sent, i),
            ),
            ..run
        },
        Heard::Failed(target) => RunModel {
            states: Seq::new(
                run.targets.len(),
                |i: int| spec_state_after(run, target, Progress::Failed, i),
            ),
            ..run
        },
        Heard::Hold => RunModel { held: !run.stopped, ..run },
        Heard::Stop => RunModel { stopped: true, held: false, ..run },
    }
}

/// BR-17. Whether going on asks for the target at place `i`: it is the next one
/// of its account, which is sending to none.
pub closed spec fn spec_begins(run: RunModel, i: int) -> bool {
    &&& spec_next_of(run, run.targets[i].account, i)
    &&& forall|j: int|
        0 <= j < run.targets.len() && (#[trigger] run.targets[j]).account == run.targets[i].account
            ==> !(run.states[j] is Sending)
}

/// BR-17. A run after it went on.
pub closed spec fn spec_went_on(run: RunModel) -> RunModel {
    if run.held {
        RunModel {
            states: Seq::new(
                run.targets.len(),
                |i: int|
                    if spec_begins(run, i) {
                        Progress::Sending
                    } else {
                        run.states[i]
                    },
            ),
            held: false,
            ..run
        }
    } else {
        run
    }
}

/// BR-17. The targets among a run's first `n` that going on asks for, in the
/// plan's order.
pub closed spec fn spec_asked_for(run: RunModel, n: int) -> Seq<Target>
    decreases n,
{
    if n <= 0 || n > run.targets.len() || !run.held {
        Seq::empty()
    } else {
        let before = spec_asked_for(run, n - 1);
        if spec_begins(run, n - 1) {
            before.push(run.targets[n - 1])
        } else {
            before
        }
    }
}

/// BR-11. The targets among a run's first `n` that are in a state, in the
/// plan's order.
pub closed spec fn spec_in_state(run: RunModel, state: Progress, n: int) -> Seq<Target>
    decreases n,
{
    if n <= 0 || n > run.targets.len() {
        Seq::empty()
    } else {
        let before = spec_in_state(run, state, n - 1);
        if run.states[n - 1] == state {
            before.push(run.targets[n - 1])
        } else {
            before
        }
    }
}

/// BR-13. Whether a byte ends a word: a space, a tab, a line feed or a
/// carriage return, the four that end a command's name (SL-3).
pub open spec fn spec_breaks(byte: u8) -> bool {
    byte == 0x20u8 || byte == 0x09u8 || byte == 0x0au8 || byte == 0x0du8
}

/// BR-13. Where the next word from `from` on starts, or the text's length.
pub closed spec fn spec_word_start(args: Seq<u8>, from: int) -> int
    decreases args.len() - from,
{
    if from < 0 || from >= args.len() {
        args.len() as int
    } else if spec_breaks(args[from]) {
        spec_word_start(args, from + 1)
    } else {
        from
    }
}

/// BR-13. Where the word that holds `from` ends, or the text's length.
pub closed spec fn spec_word_end(args: Seq<u8>, from: int) -> int
    decreases args.len() - from,
{
    if from < 0 || from >= args.len() {
        args.len() as int
    } else if spec_breaks(args[from]) {
        from
    } else {
        spec_word_end(args, from + 1)
    }
}

/// BR-13. What follows a word that ends at `end`: the text after the one
/// byte that ends it, or after both bytes of a CR LF.
pub closed spec fn spec_past(args: Seq<u8>, end: int) -> int {
    if 0 <= end < args.len() - 1 && args[end] == 0x0du8 && args[end + 1] == 0x0au8 {
        end + 2
    } else if 0 <= end < args.len() {
        end + 1
    } else {
        args.len() as int
    }
}

/// BR-13. The word `--group`.
pub open spec fn spec_group_word() -> Seq<u8> {
    seq![b'-', b'-', b'g', b'r', b'o', b'u', b'p']
}

/// BR-13. The word `--shown`.
pub open spec fn spec_shown_word() -> Seq<u8> {
    seq![b'-', b'-', b's', b'h', b'o', b'w', b'n']
}

/// BR-13. The word `--open`.
pub open spec fn spec_open_word() -> Seq<u8> {
    seq![b'-', b'-', b'o', b'p', b'e', b'n']
}

/// BR-13. The word `--`, which ends the flags.
pub open spec fn spec_end_word() -> Seq<u8> {
    seq![b'-', b'-']
}

/// BR-13. The answer once the flags `wanted` are read and the text starts at
/// `text`: without a flag, the picker.
pub closed spec fn spec_flags_done(wanted: Relations, text: int) -> FlagsModel {
    if wanted.group || wanted.shown || wanted.open {
        FlagsModel::Relations(wanted, text)
    } else {
        FlagsModel::Pick(text)
    }
}

/// BR-13. The arguments read from `from` on, after the flags `wanted`.
pub closed spec fn spec_flags_from(args: Seq<u8>, from: int, wanted: Relations) -> FlagsModel
    decreases args.len() - from,
{
    let start = spec_word_start(args, from);
    let end = spec_word_end(args, start);
    let word = args.subrange(start, end);
    let past = spec_past(args, end);
    if from < past && word == spec_group_word() {
        spec_flags_from(args, past, Relations { group: true, ..wanted })
    } else if from < past && word == spec_shown_word() {
        spec_flags_from(args, past, Relations { shown: true, ..wanted })
    } else if from < past && word == spec_open_word() {
        spec_flags_from(args, past, Relations { open: true, ..wanted })
    } else if word == spec_end_word() {
        spec_flags_done(wanted, past)
    } else if spec_end_word().is_prefix_of(word) {
        FlagsModel::Bad(start, end)
    } else {
        spec_flags_done(wanted, from)
    }
}

/// Somewhere a message can go: the main timeline of a room, or one of its
/// threads, through one account.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Target {
    /// The account that sends.
    pub account: AcctRef,
    /// The window's number for the room, the same through every account.
    pub room: u64,
    /// The thread's root as an interned key, or none for the main timeline.
    pub thread: Option<u64>,
}

/// A panel of the window, for the relations.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PanelAt {
    /// Its tab group, as a number the shell gives each group.
    pub group: u64,
    /// Whether it is its tab group's active panel.
    pub active: bool,
    /// Whether its tab group is on screen: not hidden by a zoom, and not in a
    /// dock that is hidden.
    pub shown: bool,
    /// What it shows, or none for a panel that is neither a timeline nor a
    /// thread.
    pub target: Option<Target>,
}

/// Which relations are asked for. Several are taken together.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Relations {
    /// The panels of the composer's tab group.
    pub group: bool,
    /// The panel each tab group on screen shows.
    pub shown: bool,
    /// Every panel of the window.
    pub open: bool,
}

/// What an account's local state says of a target.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TargetFacts {
    /// The account has joined the room.
    pub joined: bool,
    /// The room is a space.
    pub space: bool,
    /// The room has a tombstone.
    pub upgraded: bool,
    /// The room is encrypted.
    pub encrypted: bool,
    /// The account may send `m.room.message` there.
    pub may_send_message: bool,
    /// The account may send `m.room.encrypted` there.
    pub may_send_encrypted: bool,
    /// The threads module is active for the room.
    pub threads_active: bool,
    /// Why the room is kept out of messages to several rooms, whichever account
    /// says so: [`room_kept_out`]'s answer for the target's room, also where the
    /// target is a thread.
    pub kept_out: Option<KeepsOut>,
    /// The account's sync runs and, for a Tor account, its route is up.
    pub online: bool,
}

/// Why a target cannot receive. Of several reasons the first in this order is
/// given: what the room is comes before what the account may do in it, then what
/// the user chose for it, and an account that is offline, which passes, comes
/// last.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Barred {
    /// The account has not joined the room.
    NotJoined,
    /// The room is a space.
    Space,
    /// The room was replaced by another.
    Upgraded,
    /// The account may not send messages there.
    CannotSend,
    /// The target is a thread, and threads are off for the room.
    NoThreads,
    /// The room, its threads included, is kept out of messages to several rooms.
    /// Only what could not be read is worth trying again.
    KeptOut(KeepsOut),
    /// The account is not connected.
    Offline,
}

/// Why a room is kept out of messages to several rooms.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KeepsOut {
    /// `writing.several_rooms.keep_out` is on for it.
    Set,
    /// Whether the setting is on could not be read.
    Unread,
}

/// One account's reading of `writing.several_rooms.keep_out` for one of its rooms.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Told {
    /// The window's number for the room, the same through every account.
    pub room: u64,
    /// What the read gave. A read that failed is told of too.
    pub read: PrivacyRead,
}

/// A target as the picker lists it, with [`barred`]'s answer for it. Its fields
/// are private: only [`Listed::new`] makes one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Listed {
    /// The target.
    target: Target,
    /// Why it cannot receive, or none when it can.
    barred: Option<Barred>,
}

/// [`Listed`], as the specification reads it.
pub ghost struct ListedModel {
    /// The target.
    pub target: Target,
    /// Why it cannot receive, or none when it can.
    pub barred: Option<Barred>,
}

impl View for Listed {
    type V = ListedModel;

    closed spec fn view(&self) -> ListedModel {
        ListedModel { target: self.target, barred: self.barred }
    }
}

/// The state of a parent's checkbox. [`Selection::toggle_all`] unchecks what
/// is under the parent exactly when it is `All`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Checks {
    /// Nothing under the parent is checked.
    None,
    /// Something is, and something more could be.
    Some,
    /// Something is, and nothing more could be: whatever else can receive has
    /// its room checked through another account.
    All,
}

/// How many targets an account has.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Share {
    /// The account.
    pub account: AcctRef,
    /// The number of its targets, a room and a thread of it counting as two.
    pub targets: usize,
}

/// The resolved `writing.several_rooms.confirm_accounts`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConfirmAccounts {
    /// Sending through more than one account asks first, and so does sending
    /// through another than the composer's with no picker shown.
    Ask,
    /// Neither does.
    Allow,
}

/// What a message notifies in one target.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Calls {
    /// It mentions a person.
    pub people: bool,
    /// It holds `@room`, and the account may notify the room. Where it is not
    /// known whether the account may, this is true, so that a doubt asks.
    pub everyone: bool,
}

/// Why a selection is not sent. Of two reasons the first in this order is
/// given.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Another run of the profile has not ended.
    Running,
    /// Nothing is selected.
    Empty,
    /// A target's account is not one of the window's profile.
    OutsideProfile,
    /// Since the question was asked, one of its targets stopped being one that
    /// can receive.
    Changed,
}

/// The targets checked in the picker, or picked by a flag. It holds no target
/// twice and no room through two accounts.
pub struct Selection {
    /// The targets, in the order they were checked.
    targets: Vec<Target>,
}

impl View for Selection {
    type V = Seq<Target>;

    closed spec fn view(&self) -> Seq<Target> {
        self.targets@
    }
}

/// What a plan holds, as the specification reads it.
pub ghost struct PlanModel {
    /// The targets, account by account.
    pub targets: Seq<Target>,
    /// Whether the user confirmed it.
    pub confirmed: bool,
}

/// The settings a plan was made under.
pub ghost struct PlanIssue {
    /// The profile's accounts.
    pub rail: Seq<AcctRef>,
    /// The composer's account, or none when the picker showed the accounts.
    pub composer: Option<AcctRef>,
    /// What was read of `writing.several_rooms.confirm_accounts`.
    pub confirm: Option<ConfirmAccounts>,
    /// The targets known to go without a confirmation of their own.
    pub quiet: Seq<Target>,
}

/// The permission to send one message to a selection's targets. Its fields are
/// private and it cannot be copied: the only ways to one are [`plan`], when
/// nothing has to be asked, and [`Question::confirm`] (BR-14). [`Run::start`]
/// takes it by value.
pub struct Plan {
    /// The targets, account by account.
    targets: Vec<Target>,
    /// Whether the user confirmed it.
    confirmed: bool,
    /// The settings it was made under. Ghost state, erased from the built
    /// code; the underscore tells rustc that the field is unread there on
    /// purpose.
    _issued: Ghost<PlanIssue>,
}

impl View for Plan {
    type V = PlanModel;

    closed spec fn view(&self) -> PlanModel {
        PlanModel { targets: self.targets@, confirmed: self.confirmed }
    }
}

/// A plan the user has to confirm first. It names the accounts, and gives the
/// plan only to [`Question::confirm`].
pub struct Question {
    /// The plan's targets, account by account.
    targets: Vec<Target>,
    /// The settings it was made under, erased as [`Plan`]'s are.
    _issued: Ghost<PlanIssue>,
}

impl View for Question {
    type V = Seq<Target>;

    closed spec fn view(&self) -> Seq<Target> {
        self.targets@
    }
}

/// [`plan`]'s answer.
pub enum Planned {
    /// Nothing has to be asked: the plan may run.
    Ready(Plan),
    /// The user has to confirm it first.
    Ask(Question),
    /// The selection is not sent.
    Refused(Refusal),
}

/// How far a run is with one target. A target only ever moves on: from
/// waiting to sending, and from sending to sent or failed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// Not asked for yet. When the run has ended, not reached.
    Waiting,
    /// Asked for, and its outcome not heard.
    Sending,
    /// Sent.
    Sent,
    /// Failed.
    Failed,
}

/// What a run hears.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Heard {
    /// The send to a target ended with the event sent.
    Sent(Target),
    /// It ended without.
    Failed(Target),
    /// The user pauses the run.
    Hold,
    /// The user stopped the run.
    Stop,
}

/// What follows from what a run heard.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// Send to this target now.
    Send(Target),
    /// Nothing: other sends have not ended, or the run is held and targets
    /// wait.
    Wait,
    /// The run has ended.
    Done,
}

/// How many of a run's targets are in each state.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Tally {
    /// Sent.
    pub sent: usize,
    /// Failed.
    pub failed: usize,
    /// Being sent.
    pub sending: usize,
    /// Waiting, and not reached once the run has ended.
    pub waiting: usize,
}

/// A run, as the specification reads it.
pub ghost struct RunModel {
    /// The plan's targets.
    pub targets: Seq<Target>,
    /// The state of each.
    pub states: Seq<Progress>,
    /// Whether the user stopped it.
    pub stopped: bool,
    /// Whether it is held.
    pub held: bool,
    /// Whether the user confirmed the plan.
    pub confirmed: bool,
}

/// A plan being sent.
pub struct Run {
    /// The plan's targets.
    targets: Vec<Target>,
    /// The state of each.
    states: Vec<Progress>,
    /// Whether the user stopped it.
    stopped: bool,
    /// Whether it is held.
    held: bool,
    /// Whether the user confirmed the plan.
    confirmed: bool,
}

impl View for Run {
    type V = RunModel;

    closed spec fn view(&self) -> RunModel {
        RunModel {
            targets: self.targets@,
            states: self.states@,
            stopped: self.stopped,
            held: self.held,
            confirmed: self.confirmed,
        }
    }
}

/// [`read_flags`]' answer. The places are byte offsets into the arguments, and
/// fall between characters of a UTF-8 text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Flags {
    /// No flag: the picker opens, with the text from `text` on as the message.
    Pick {
        /// Where the text starts.
        text: usize,
    },
    /// The text goes to what the flags name, without the picker.
    Relations {
        /// The relations named, at least one.
        wanted: Relations,
        /// Where the text starts.
        text: usize,
    },
    /// The word at `from..to` starts with two dashes and is no flag.
    Bad {
        /// Where the word starts.
        from: usize,
        /// Where it ends.
        to: usize,
    },
}

/// [`Flags`], as the specification reads it.
pub ghost enum FlagsModel {
    /// The picker, and where the text starts.
    Pick(int),
    /// The relations, and where the text starts.
    Relations(Relations, int),
    /// Where the word that is no flag starts and ends.
    Bad(int, int),
}

impl View for Flags {
    type V = FlagsModel;

    open spec fn view(&self) -> FlagsModel {
        match *self {
            Flags::Pick { text } => FlagsModel::Pick(text as int),
            Flags::Relations { wanted, text } => FlagsModel::Relations(wanted, text as int),
            Flags::Bad { from, to } => FlagsModel::Bad(from as int, to as int),
        }
    }
}

/// Whether two targets are the same.
fn same_target(a: Target, b: Target) -> (same: bool)
    ensures
        same == (a == b),
{
    let thread = match (a.thread, b.thread) {
        (Some(one), Some(other)) => one == other,
        (None, None) => true,
        _ => false,
    };
    a.account.same(b.account) && a.room == b.room && thread
}

/// Whether a target is among some.
fn among(targets: &[Target], target: Target) -> (found: bool)
    ensures
        found == targets@.contains(target),
{
    let mut at: usize = 0;
    while at < targets.len()
        invariant
            at <= targets@.len(),
            forall|k: int| 0 <= k < at ==> #[trigger] targets@[k] != target,
        decreases targets.len() - at,
    {
        if same_target(targets[at], target) {
            return true;
        }
        at += 1;
    }
    false
}

/// A copy of some targets, for an edit that puts a new list in place whole.
fn copy_of(targets: &[Target]) -> (copy: Vec<Target>)
    ensures
        copy@ == targets@,
{
    let mut copy: Vec<Target> = Vec::new();
    let mut at: usize = 0;
    while at < targets.len()
        invariant
            at <= targets@.len(),
            copy@ =~= targets@.take(at as int),
        decreases targets.len() - at,
    {
        copy.push(targets[at]);
        at += 1;
    }
    copy
}

/// BR-3. Whether a list offers a target.
fn offered(listed: &[Listed], target: Target) -> (offers: bool)
    ensures
        offers == spec_offers(listed@, target),
{
    let mut named = false;
    let mut at: usize = 0;
    while at < listed.len()
        invariant
            at <= listed@.len(),
            named ==> exists|i: int| 0 <= i < at && (#[trigger] listed@[i])@.target == target,
            !named ==> forall|i: int| 0 <= i < at ==> (#[trigger] listed@[i])@.target != target,
            forall|i: int|
                0 <= i < at && (#[trigger] listed@[i])@.target == target
                    ==> listed@[i]@.barred is None,
        decreases listed.len() - at,
    {
        let entry = listed[at];
        if same_target(entry.target, target) {
            if entry.barred.is_some() {
                return false;
            }
            named = true;
        }
        at += 1;
    }
    named
}

/// BR-5. Whether a list offers a room, or a thread of it, through an account.
fn offers_room(listed: &[Listed], room: u64, account: AcctRef) -> (offers: bool)
    ensures
        offers == spec_offers_room(listed@, room, account),
{
    let mut at: usize = 0;
    while at < listed.len()
        invariant
            at <= listed@.len(),
            forall|i: int|
                0 <= i < at && (#[trigger] listed@[i])@.target.room == room
                    && listed@[i]@.target.account == account ==> !spec_offers(
                    listed@,
                    listed@[i]@.target,
                ),
        decreases listed.len() - at,
    {
        let entry = listed[at];
        if entry.target.room == room && entry.target.account.same(account) && offered(
            listed,
            entry.target,
        ) {
            return true;
        }
        at += 1;
    }
    false
}

/// BR-5. The account that holds a room, or a thread of it, if one does.
fn holder(held: &[Target], room: u64) -> (account: Option<AcctRef>)
    requires
        spec_one_account_a_room(held@),
    ensures
        account is Some <==> spec_holds_room(held@, room),
        account matches Some(own) ==> forall|other: AcctRef| #[trigger]
            spec_holds_through(held@, room, other) <==> other == own,
        account matches Some(own) ==> forall|k: int|
            0 <= k < held@.len() && (#[trigger] held@[k]).room == room ==> held@[k].account == own,
{
    let mut at: usize = 0;
    while at < held.len()
        invariant
            at <= held@.len(),
            spec_one_account_a_room(held@),
            forall|k: int| 0 <= k < at ==> (#[trigger] held@[k]).room != room,
        decreases held.len() - at,
    {
        if held[at].room == room {
            return Some(held[at].account);
        }
        at += 1;
    }
    None
}

/// BR-4. Whether a target could be checked without moving a room.
fn is_free(held: &[Target], listed: &[Listed], target: Target) -> (free: bool)
    requires
        spec_one_account_a_room(held@),
    ensures
        free == spec_free(held@, listed@, target),
{
    if among(held, target) || !offered(listed, target) {
        return false;
    }
    match holder(held, target.room) {
        Some(account) => account.same(target.account),
        None => true,
    }
}

/// BR-4. Whether some target of a list could be checked without moving a room.
fn any_free(held: &[Target], listed: &[Listed]) -> (free: bool)
    requires
        spec_one_account_a_room(held@),
    ensures
        free == spec_any_free(held@, listed@),
{
    let mut at: usize = 0;
    while at < listed.len()
        invariant
            at <= listed@.len(),
            spec_one_account_a_room(held@),
            forall|i: int|
                0 <= i < at ==> !spec_free(held@, listed@, (#[trigger] listed@[i])@.target),
        decreases listed.len() - at,
    {
        let entry = listed[at];
        if is_free(held, listed, entry.target) {
            return true;
        }
        at += 1;
    }
    false
}

/// BR-4. Whether some target a list names is held.
fn any_held(held: &[Target], listed: &[Listed]) -> (found: bool)
    ensures
        found == spec_any_held(held@, listed@),
{
    let mut at: usize = 0;
    while at < listed.len()
        invariant
            at <= listed@.len(),
            forall|i: int| 0 <= i < at ==> !held@.contains((#[trigger] listed@[i])@.target),
        decreases listed.len() - at,
    {
        let entry = listed[at];
        if among(held, entry.target) {
            return true;
        }
        at += 1;
    }
    false
}

/// BR-5. The account a room that is not held yet goes through.
fn goes_through(listed: &[Listed], composer: AcctRef, rail: &[AcctRef], room: u64) -> (account:
    Option<AcctRef>)
    ensures
        account == spec_goes_through(listed@, composer, rail@, room),
{
    if offers_room(listed, room, composer) {
        return Some(composer);
    }
    let mut at: usize = 0;
    while at < rail.len()
        invariant
            at <= rail@.len(),
            forall|q: int|
                0 <= q <= at ==> !spec_offers_room(
                    listed@,
                    room,
                    #[trigger] spec_preferred(listed@, composer, rail@, q),
                ),
        decreases rail.len() - at,
    {
        if offers_room(listed, room, rail[at]) {
            proof {
                lemma_goes_through(listed@, composer, rail@, room, at + 1);
            }
            return Some(rail[at]);
        }
        at += 1;
    }
    let mut seen: usize = 0;
    while seen < listed.len()
        invariant
            seen <= listed@.len(),
            forall|q: int|
                0 <= q <= rail@.len() + seen ==> !spec_offers_room(
                    listed@,
                    room,
                    #[trigger] spec_preferred(listed@, composer, rail@, q),
                ),
        decreases listed.len() - seen,
    {
        let account = listed[seen].target.account;
        if offers_room(listed, room, account) {
            proof {
                lemma_goes_through(listed@, composer, rail@, room, rail@.len() + seen + 1);
            }
            return Some(account);
        }
        seen += 1;
    }
    proof {
        lemma_goes_through(
            listed@,
            composer,
            rail@,
            room,
            (rail@.len() + listed@.len() + 1) as int,
        );
    }
    None
}

/// BR-2 and BR-5. Whether checking a list adds a target.
fn adds(
    held: &[Target],
    listed: &[Listed],
    composer: AcctRef,
    rail: &[AcctRef],
    target: Target,
) -> (added: bool)
    requires
        spec_one_account_a_room(held@),
    ensures
        added == spec_adds(held@, listed@, composer, rail@, target),
{
    if among(held, target) || !offered(listed, target) {
        return false;
    }
    let account = match holder(held, target.room) {
        Some(account) => Some(account),
        None => goes_through(listed, composer, rail, target.room),
    };
    match account {
        Some(account) => account.same(target.account),
        None => false,
    }
}

/// BR-2. The targets that checking a list adds.
fn added(held: &[Target], listed: &[Listed], composer: AcctRef, rail: &[AcctRef]) -> (added: Vec<
    Target,
>)
    requires
        spec_one_account_a_room(held@),
    ensures
        added@ == spec_added(held@, listed@, composer, rail@),
{
    let mut added: Vec<Target> = Vec::new();
    let mut at: usize = 0;
    while at < listed.len()
        invariant
            at <= listed@.len(),
            spec_one_account_a_room(held@),
            added@ == spec_added_first(held@, listed@, composer, rail@, at as int),
        decreases listed.len() - at,
    {
        let target = listed[at].target;
        if !among(added.as_slice(), target) && adds(held, listed, composer, rail, target) {
            added.push(target);
        }
        at += 1;
    }
    added
}

/// Whether a room is among some.
fn room_among(rooms: &[u64], room: u64) -> (found: bool)
    ensures
        found == rooms@.contains(room),
{
    let mut at: usize = 0;
    while at < rooms.len()
        invariant
            at <= rooms@.len(),
            forall|k: int| 0 <= k < at ==> #[trigger] rooms@[k] != room,
        decreases rooms.len() - at,
    {
        if rooms[at] == room {
            return true;
        }
        at += 1;
    }
    false
}

/// BR-5. How many rooms checking a list leaves with the account that holds
/// them.
fn left_behind(held: &[Target], listed: &[Listed]) -> (left: usize)
    requires
        spec_one_account_a_room(held@),
    ensures
        left as nat == spec_left(held@, listed@).len(),
{
    let mut rooms: Vec<u64> = Vec::new();
    let mut at: usize = 0;
    while at < listed.len()
        invariant
            at <= listed@.len(),
            spec_one_account_a_room(held@),
            rooms@ == spec_left_first(held@, listed@, at as int),
        decreases listed.len() - at,
    {
        let target = listed[at].target;
        let elsewhere = match holder(held, target.room) {
            Some(account) => !account.same(target.account),
            None => false,
        };
        if elsewhere && !room_among(rooms.as_slice(), target.room) && offered(listed, target) {
            rooms.push(target.room);
        }
        at += 1;
    }
    rooms.len()
}

/// Which targets an edit of a selection keeps.
#[derive(Clone, Copy)]
enum Stays<'a> {
    /// Every one but this.
    But(Target),
    /// Every one but those of this one's room through another account.
    With(Target),
    /// Those a list does not name.
    Outside(&'a [Listed]),
    /// Those a list offers.
    Offered(&'a [Listed]),
}

impl Stays<'_> {
    /// Whether the edit keeps a target.
    spec fn spec_keeps(self, target: Target) -> bool {
        match self {
            Stays::But(gone) => target != gone,
            Stays::With(leaf) => target.room != leaf.room || target.account == leaf.account,
            Stays::Outside(listed) => !spec_lists(listed@, target),
            Stays::Offered(listed) => spec_offers(listed@, target),
        }
    }

    /// Whether the edit keeps a target.
    fn keeps(self, target: Target) -> (kept: bool)
        ensures
            kept == self.spec_keeps(target),
    {
        match self {
            Stays::But(gone) => !same_target(target, gone),
            Stays::With(leaf) => target.room != leaf.room || target.account.same(leaf.account),
            Stays::Outside(listed) => !lists(listed, target),
            Stays::Offered(listed) => offered(listed, target),
        }
    }
}

/// Whether a list names a target at all.
fn lists(listed: &[Listed], target: Target) -> (named: bool)
    ensures
        named == spec_lists(listed@, target),
{
    let mut at: usize = 0;
    while at < listed.len()
        invariant
            at <= listed@.len(),
            forall|i: int| 0 <= i < at ==> (#[trigger] listed@[i])@.target != target,
        decreases listed.len() - at,
    {
        let entry = listed[at];
        if same_target(entry.target, target) {
            return true;
        }
        at += 1;
    }
    false
}

/// The targets an edit keeps, in their order.
fn staying(held: &[Target], stays: Stays<'_>) -> (kept: Vec<Target>)
    ensures
        forall|keep: spec_fn(Target) -> bool|
            (forall|target: Target| #[trigger] keep(target) == stays.spec_keeps(target)) ==> kept@
                == #[trigger] held@.filter(keep),
{
    let ghost keep = |target: Target| stays.spec_keeps(target);
    let mut kept: Vec<Target> = Vec::new();
    let mut at: usize = 0;
    while at < held.len()
        invariant
            at <= held@.len(),
            forall|target: Target| #[trigger] keep(target) == stays.spec_keeps(target),
            kept@ == held@.take(at as int).filter(keep),
        decreases held.len() - at,
    {
        proof {
            assert(held@.take(at + 1) =~= held@.take(at as int).push(held@[at as int]));
            held@.take(at as int).lemma_filter_push(held@[at as int], keep);
        }
        if stays.keeps(held[at]) {
            kept.push(held[at]);
        }
        at += 1;
    }
    proof {
        assert(held@.take(at as int) =~= held@);
        assert forall|other: spec_fn(Target) -> bool|
            (forall|target: Target| #[trigger]
                other(target) == stays.spec_keeps(target)) implies kept@ == #[trigger] held@.filter(
            other,
        ) by {
            lemma_filter_same(held@, keep, other);
        }
    }
    kept
}

/// Whether an account is among some.
fn account_among(accounts: &[AcctRef], account: AcctRef) -> (found: bool)
    ensures
        found == accounts@.contains(account),
{
    let mut at: usize = 0;
    while at < accounts.len()
        invariant
            at <= accounts@.len(),
            forall|k: int| 0 <= k < at ==> #[trigger] accounts@[k] != account,
        decreases accounts.len() - at,
    {
        if accounts[at].same(account) {
            return true;
        }
        at += 1;
    }
    false
}

/// BR-6. Whether an account has its share already.
fn has_share(shares: &[Share], account: AcctRef) -> (found: bool)
    ensures
        found <==> exists|i: int|
            0 <= i < shares@.len() && (#[trigger] shares@[i]).account == account,
{
    let mut at: usize = 0;
    while at < shares.len()
        invariant
            at <= shares@.len(),
            forall|k: int| 0 <= k < at ==> (#[trigger] shares@[k]).account != account,
        decreases shares.len() - at,
    {
        if shares[at].account.same(account) {
            return true;
        }
        at += 1;
    }
    false
}

/// BR-6. How many of some targets go through an account.
fn count_of(targets: &[Target], account: AcctRef) -> (count: usize)
    ensures
        count as nat == spec_of(targets@, account).len(),
{
    let ghost own = |target: Target| target.account == account;
    let mut count: usize = 0;
    let mut at: usize = 0;
    while at < targets.len()
        invariant
            at <= targets@.len(),
            count <= at,
            own == (|target: Target| target.account == account),
            count as nat == targets@.take(at as int).filter(own).len(),
        decreases targets.len() - at,
    {
        proof {
            assert(targets@.take(at + 1) =~= targets@.take(at as int).push(targets@[at as int]));
            targets@.take(at as int).lemma_filter_push(targets@[at as int], own);
        }
        if targets[at].account.same(account) {
            count += 1;
        }
        at += 1;
    }
    proof {
        assert(targets@.take(at as int) =~= targets@);
    }
    count
}

/// BR-6. Whether `shares` are those of the accounts among `names`.
spec fn spec_shared(shares: Seq<Share>, targets: Seq<Target>, names: Seq<AcctRef>) -> bool {
    &&& shares.len() == spec_accounts_among(names, targets).len()
    &&& forall|i: int|
        0 <= i < shares.len() ==> (#[trigger] shares[i]).account == spec_accounts_among(
            names,
            targets,
        )[i] && shares[i].targets as nat == spec_of(targets, shares[i].account).len()
}

/// BR-6. Gives the next account its share, unless it has one or no target.
fn give_share(
    shares: &mut Vec<Share>,
    targets: &[Target],
    account: AcctRef,
    Ghost(names): Ghost<Seq<AcctRef>>,
)
    requires
        spec_shared(old(shares)@, targets@, names),
    ensures
        spec_shared(final(shares)@, targets@, names.push(account)),
{
    proof {
        let all = names.push(account);
        assert(all.drop_last() =~= names);
        let before = spec_accounts_among(names, targets@);
        assert(before.contains(account) <==> exists|i: int|
            0 <= i < shares@.len() && (#[trigger] shares@[i]).account == account) by {
            if before.contains(account) {
                let i = choose|i: int| 0 <= i < before.len() && before[i] == account;
                assert(shares@[i].account == account);
            }
        }
    }
    let given = has_share(shares.as_slice(), account);
    let count = count_of(targets, account);
    if !given && count > 0 {
        shares.push(Share { account, targets: count });
    }
}

/// BR-6. The accounts of some targets in the rail's order, and how many each
/// has.
fn share_out(targets: &[Target], rail: &[AcctRef]) -> (shares: Vec<Share>)
    ensures
        spec_shares(shares@, targets@, rail@),
{
    let ghost own = targets@.map_values(|target: Target| target.account);
    let mut shares: Vec<Share> = Vec::new();
    let mut at: usize = 0;
    while at < rail.len()
        invariant
            at <= rail@.len(),
            spec_shared(shares@, targets@, (rail@ + own).take(at as int)),
        decreases rail.len() - at,
    {
        let ghost names = (rail@ + own).take(at as int);
        assert((rail@ + own).take(at + 1) =~= names.push(rail@[at as int]));
        give_share(&mut shares, targets, rail[at], Ghost(names));
        at += 1;
    }
    let mut seen: usize = 0;
    while seen < targets.len()
        invariant
            seen <= targets@.len(),
            own == targets@.map_values(|target: Target| target.account),
            spec_shared(shares@, targets@, (rail@ + own).take(rail@.len() + seen)),
        decreases targets.len() - seen,
    {
        let ghost names = (rail@ + own).take(rail@.len() + seen);
        assert((rail@ + own).take(rail@.len() + seen + 1) =~= names.push(
            targets@[seen as int].account,
        ));
        give_share(&mut shares, targets, targets[seen].account, Ghost(names));
        seen += 1;
    }
    proof {
        assert((rail@ + own).take(rail@.len() + seen) =~= rail@ + own);
        lemma_shares(shares@, targets@, rail@);
    }
    shares
}

/// BR-8. The order of a plan.
fn ordered(targets: &[Target], rail: &[AcctRef]) -> (order: Vec<Target>)
    ensures
        order@ == spec_plan_order(targets@, rail@),
{
    let shares = share_out(targets, rail);
    let ghost accounts = spec_accounts(targets@, rail@);
    let mut order: Vec<Target> = Vec::new();
    let mut at: usize = 0;
    while at < shares.len()
        invariant
            at <= shares@.len(),
            accounts.len() == shares@.len(),
            accounts == shares@.map_values(|share: Share| share.account),
            order@ == spec_grouped(targets@, accounts.take(at as int)),
        decreases shares.len() - at,
    {
        assert(accounts.take(at + 1).drop_last() =~= accounts.take(at as int));
        put_after(&mut order, targets, shares[at].account);
        at += 1;
    }
    assert(accounts.take(at as int) =~= accounts);
    order
}

/// BR-8. Puts the targets of an account after some others.
fn put_after(order: &mut Vec<Target>, targets: &[Target], account: AcctRef)
    ensures
        final(order)@ == old(order)@ + spec_of(targets@, account),
{
    let ghost own = |target: Target| target.account == account;
    let ghost before = order@;
    let mut at: usize = 0;
    while at < targets.len()
        invariant
            at <= targets@.len(),
            own == (|target: Target| target.account == account),
            order@ == before + targets@.take(at as int).filter(own),
        decreases targets.len() - at,
    {
        proof {
            assert(targets@.take(at + 1) =~= targets@.take(at as int).push(targets@[at as int]));
            targets@.take(at as int).lemma_filter_push(targets@[at as int], own);
        }
        if targets[at].account.same(account) {
            order.push(targets[at]);
        }
        at += 1;
    }
    assert(targets@.take(at as int) =~= targets@);
}

/// BR-8. Whether every target's account is one of the profile's.
fn of_profile(targets: &[Target], rail: &[AcctRef]) -> (inside: bool)
    ensures
        inside == spec_of_profile(targets@, rail@),
{
    let mut at: usize = 0;
    while at < targets.len()
        invariant
            at <= targets@.len(),
            forall|i: int| 0 <= i < at ==> rail@.contains((#[trigger] targets@[i]).account),
        decreases targets.len() - at,
    {
        if !account_among(rail, targets[at].account) {
            return false;
        }
        at += 1;
    }
    true
}

/// BR-6. Whether a target goes through another account than the first one's
/// or, where there is one to compare with, the composer's.
fn strays(target: Target, first: Target, composer: Option<AcctRef>) -> (stray: bool)
    ensures
        stray <==> target.account != first.account || (composer is Some && composer != Some(
            target.account,
        )),
{
    let elsewhere = match composer {
        Some(own) => !own.same(target.account),
        None => false,
    };
    elsewhere || !target.account.same(first.account)
}

/// BR-6. Whether the user is asked before a plan runs.
fn asks(
    targets: &[Target],
    composer: Option<AcctRef>,
    confirm: Option<ConfirmAccounts>,
    quiet: &[Target],
) -> (asked: bool)
    ensures
        asked == spec_asks(targets@, composer, confirm, quiet@),
{
    let allowed = matches!(confirm, Some(ConfirmAccounts::Allow));
    let mut at: usize = 0;
    while at < targets.len()
        invariant
            at <= targets@.len(),
            allowed == (confirm == Some(ConfirmAccounts::Allow)),
            forall|i: int| 0 <= i < at ==> quiet@.contains(#[trigger] targets@[i]),
            !allowed ==> forall|i: int|
                0 <= i < at ==> (#[trigger] targets@[i]).account == targets@[0].account && (
                composer is Some ==> composer == Some(targets@[i].account)),
        decreases targets.len() - at,
    {
        let target = targets[at];
        if !among(quiet, target) || (!allowed && strays(target, targets[0], composer)) {
            return true;
        }
        at += 1;
    }
    false
}

/// BR-3. Whether a list offers every one of some targets.
fn all_offered(targets: &[Target], listed: &[Listed]) -> (offers: bool)
    ensures
        offers <==> forall|k: int|
            0 <= k < targets@.len() ==> spec_offers(listed@, #[trigger] targets@[k]),
{
    let mut at: usize = 0;
    while at < targets.len()
        invariant
            at <= targets@.len(),
            forall|k: int| 0 <= k < at ==> spec_offers(listed@, #[trigger] targets@[k]),
        decreases targets.len() - at,
    {
        if !offered(listed, targets[at]) {
            return false;
        }
        at += 1;
    }
    true
}

/// BR-9. Whether no target before a place is of the same account.
fn first_of_account(targets: &[Target], place: usize) -> (first: bool)
    requires
        place < targets@.len(),
    ensures
        first == spec_first_of_account(targets@, place as int),
{
    let account = targets[place].account;
    let mut at: usize = 0;
    while at < place
        invariant
            at <= place < targets@.len(),
            account == targets@[place as int].account,
            forall|j: int| 0 <= j < at ==> (#[trigger] targets@[j]).account != account,
        decreases place - at,
    {
        if targets[at].account.same(account) {
            return false;
        }
        at += 1;
    }
    true
}

/// BR-9. Where a run is sending to a target now, if it is.
fn sending_at(targets: &[Target], states: &[Progress], target: Target) -> (place: Option<usize>)
    requires
        targets@.len() == states@.len(),
    ensures
        place matches Some(at) ==> at < targets@.len() && targets@[at as int] == target
            && states@[at as int] is Sending,
        place is None ==> forall|i: int|
            0 <= i < targets@.len() && (#[trigger] targets@[i]) == target ==> !(
            states@[i] is Sending),
{
    let mut at: usize = 0;
    while at < targets.len()
        invariant
            at <= targets@.len(),
            targets@.len() == states@.len(),
            forall|i: int|
                0 <= i < at && (#[trigger] targets@[i]) == target ==> !(states@[i] is Sending),
        decreases targets.len() - at,
    {
        if matches!(states[at], Progress::Sending) && same_target(targets[at], target) {
            return Some(at);
        }
        at += 1;
    }
    None
}

/// BR-17. The accounts a run is sending through now.
fn sending_accounts(targets: &[Target], states: &[Progress]) -> (accounts: Vec<AcctRef>)
    requires
        targets@.len() == states@.len(),
    ensures
        forall|account: AcctRef| #[trigger]
            accounts@.contains(account) <==> exists|j: int|
                0 <= j < targets@.len() && (#[trigger] targets@[j]).account == account
                    && states@[j] is Sending,
{
    let mut accounts: Vec<AcctRef> = Vec::new();
    let mut at: usize = 0;
    while at < targets.len()
        invariant
            at <= targets@.len(),
            targets@.len() == states@.len(),
            forall|account: AcctRef| #[trigger]
                accounts@.contains(account) <==> exists|j: int|
                    0 <= j < at && (#[trigger] targets@[j]).account == account
                        && states@[j] is Sending,
        decreases targets.len() - at,
    {
        proof {
            broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

        }
        if matches!(states[at], Progress::Sending) {
            accounts.push(targets[at].account);
        }
        at += 1;
    }
    accounts
}

/// BR-9. The place of an account's next target, if one waits.
fn next_of(targets: &[Target], states: &[Progress], account: AcctRef) -> (place: Option<usize>)
    requires
        targets@.len() == states@.len(),
    ensures
        place matches Some(at) ==> {
            &&& at < targets@.len()
            &&& targets@[at as int].account == account
            &&& states@[at as int] is Waiting
            &&& forall|j: int|
                0 <= j < at && (#[trigger] targets@[j]).account == account ==> !(
                states@[j] is Waiting)
        },
        place is None ==> forall|j: int|
            0 <= j < targets@.len() && (#[trigger] targets@[j]).account == account ==> !(
            states@[j] is Waiting),
{
    let mut at: usize = 0;
    while at < targets.len()
        invariant
            at <= targets@.len(),
            targets@.len() == states@.len(),
            forall|j: int|
                0 <= j < at && (#[trigger] targets@[j]).account == account ==> !(
                states@[j] is Waiting),
        decreases targets.len() - at,
    {
        if matches!(states[at], Progress::Waiting) && targets[at].account.same(account) {
            return Some(at);
        }
        at += 1;
    }
    None
}

/// BR-9 to BR-11. The states after the send at a place ended, and the one at
/// `next` began.
fn moved_on(states: &[Progress], ended_at: usize, ended: Progress, next: Option<usize>) -> (after:
    Vec<Progress>)
    ensures
        after@.len() == states@.len(),
        forall|i: int|
            0 <= i < states@.len() ==> #[trigger] after@[i] == spec_moved(
                states@,
                ended_at as int,
                ended,
                next,
                i,
            ),
{
    let mut after: Vec<Progress> = Vec::new();
    let mut at: usize = 0;
    while at < states.len()
        invariant
            at <= states@.len(),
            after@.len() == at,
            forall|i: int|
                0 <= i < at ==> #[trigger] after@[i] == spec_moved(
                    states@,
                    ended_at as int,
                    ended,
                    next,
                    i,
                ),
        decreases states.len() - at,
    {
        let begins = match next {
            Some(place) => place == at,
            None => false,
        };
        let state = if at == ended_at {
            ended
        } else if begins {
            Progress::Sending
        } else {
            states[at]
        };
        after.push(state);
        at += 1;
    }
    after
}

/// BR-9 to BR-11. The state at place `i` after the send at `ended_at` ended,
/// and the one at `next` began.
spec fn spec_moved(
    states: Seq<Progress>,
    ended_at: int,
    ended: Progress,
    next: Option<usize>,
    i: int,
) -> Progress {
    if i == ended_at {
        ended
    } else if next is Some && next->0 as int == i {
        Progress::Sending
    } else {
        states[i]
    }
}

/// BR-13. Whether a byte ends a word.
fn breaks(byte: u8) -> (ends: bool)
    ensures
        ends == spec_breaks(byte),
{
    byte == 0x20 || byte == 0x09 || byte == 0x0a || byte == 0x0d
}

/// BR-13. Where the next word starts, or the text's length.
fn word_start(args: &[u8], from: usize) -> (start: usize)
    requires
        from <= args@.len(),
    ensures
        start as int == spec_word_start(args@, from as int),
        from <= start <= args@.len(),
        start == args@.len() || !spec_breaks(args@[start as int]),
        start > from ==> spec_breaks(args@[start - 1]),
{
    let mut at: usize = from;
    while at < args.len() && breaks(args[at])
        invariant
            from <= at <= args@.len(),
            spec_word_start(args@, at as int) == spec_word_start(args@, from as int),
            at > from ==> spec_breaks(args@[at - 1]),
        decreases args.len() - at,
    {
        at += 1;
    }
    at
}

/// BR-13. Where the word that holds a place ends, or the text's length.
fn word_end(args: &[u8], from: usize) -> (end: usize)
    requires
        from <= args@.len(),
    ensures
        end as int == spec_word_end(args@, from as int),
        from <= end <= args@.len(),
        end == args@.len() || spec_breaks(args@[end as int]),
        forall|i: int| from <= i < end ==> !spec_breaks(#[trigger] args@[i]),
{
    let mut at: usize = from;
    while at < args.len() && !breaks(args[at])
        invariant
            from <= at <= args@.len(),
            spec_word_end(args@, at as int) == spec_word_end(args@, from as int),
            forall|i: int| from <= i < at ==> !spec_breaks(#[trigger] args@[i]),
        decreases args.len() - at,
    {
        at += 1;
    }
    at
}

/// BR-13. What follows a word that ends at `end`.
fn past_word(args: &[u8], end: usize) -> (past: usize)
    requires
        end <= args@.len(),
    ensures
        past as int == spec_past(args@, end as int),
        end <= past <= args@.len(),
        end < args@.len() ==> end < past,
{
    if end == args.len() {
        end
    } else if args.len() - end > 1 && args[end] == 0x0d && args[end + 1] == 0x0a {
        end + 2
    } else {
        end + 1
    }
}

/// BR-13. What a word at the start of the arguments is.
enum Word {
    /// The flag `--group`.
    Group,
    /// The flag `--shown`.
    Shown,
    /// The flag `--open`.
    Open,
    /// The word `--`.
    End,
    /// Another that starts with two dashes.
    Bad,
    /// Any other, or none.
    Text,
}

/// BR-13. What a word at the start of the arguments is.
#[expect(
    clippy::byte_char_slices,
    reason = "Verus gives a byte-string literal no value in a specification, and an array of byte literals has one"
)]
fn read_word(word: &[u8]) -> (what: Word)
    ensures
        what is Group <==> word@ == spec_group_word(),
        what is Shown <==> word@ == spec_shown_word(),
        what is Open <==> word@ == spec_open_word(),
        what is End <==> word@ == spec_end_word(),
        what is Text <==> !spec_end_word().is_prefix_of(word@),
        what is Bad ==> word@.len() > 2,
{
    proof {
        lemma_words(word@);
    }
    if bytes_eq(word, [b'-', b'-', b'g', b'r', b'o', b'u', b'p'].as_slice()) {
        Word::Group
    } else if bytes_eq(word, [b'-', b'-', b's', b'h', b'o', b'w', b'n'].as_slice()) {
        Word::Shown
    } else if bytes_eq(word, [b'-', b'-', b'o', b'p', b'e', b'n'].as_slice()) {
        Word::Open
    } else if bytes_eq(word, [b'-', b'-'].as_slice()) {
        Word::End
    } else if word.len() > 1 && word[0] == b'-' && word[1] == b'-' {
        Word::Bad
    } else {
        Word::Text
    }
}

/// BR-13. The answer once the flags are read and the text starts at `text`.
fn flags_done(wanted: Relations, text: usize) -> (flags: Flags)
    ensures
        flags@ == spec_flags_done(wanted, text as int),
{
    if wanted.group || wanted.shown || wanted.open {
        Flags::Relations { wanted, text }
    } else {
        Flags::Pick { text }
    }
}

/// Says which targets the relations asked for name, over the window's panels.
/// `group` is the tab group of the composer's panel.
///
/// - BR-1: the group's are the targets of every panel of that tab group,
///   active or not; what is shown, those of the active panels of the tab
///   groups on screen; what is open, those of every panel. Several relations
///   give what any of them does, and none gives nothing. Each target is given
///   once, in the order of the first panel that shows it.
/// - BR-12: the function has no precondition and never panics.
pub fn relation_targets(panels: &[PanelAt], group: u64, wanted: Relations) -> (targets: Vec<Target>)
    ensures
        targets@ == spec_relation_targets(panels@, group, wanted),
        targets@.no_duplicates(),
        // BR-1, in the panels' own terms.
        forall|target: Target| #[trigger]
            targets@.contains(target) <==> exists|i: int|
                {
                    &&& 0 <= i < panels@.len()
                    &&& (#[trigger] panels@[i]).target == Some(target)
                    &&& (wanted.group && panels@[i].group == group) || (wanted.shown
                        && panels@[i].active && panels@[i].shown) || wanted.open
                },
        !wanted.group && !wanted.shown && !wanted.open ==> targets@.len() == 0,
{
    let mut targets: Vec<Target> = Vec::new();
    let mut at: usize = 0;
    while at < panels.len()
        invariant
            at <= panels@.len(),
            targets@ == spec_relation_targets(panels@.take(at as int), group, wanted),
        decreases panels.len() - at,
    {
        assert(panels@.take(at + 1).drop_last() =~= panels@.take(at as int));
        let panel = panels[at];
        let named = (wanted.group && panel.group == group) || (wanted.shown && panel.active
            && panel.shown) || wanted.open;
        match panel.target {
            Some(target) if named && !among(targets.as_slice(), target) => targets.push(target),
            _ => {},
        }
        at += 1;
    }
    proof {
        assert(panels@.take(at as int) =~= panels@);
        lemma_relation_targets(panels@, group, wanted);
    }
    targets
}

/// Says why a target cannot receive, or none when it can. `facts` are those of
/// the target's room as the target's account sees it.
///
/// - BR-3: a target can receive exactly when the account has joined the room,
///   the room is no space and was not replaced, the account may send there the
///   event type the server will see, threads are on if the target is a thread,
///   the room is not kept out, which counts for a thread of it alike, and the
///   account is connected. That type is `m.room.encrypted` in an
///   encrypted room and `m.room.message` in another; whether the account may
///   send the other one is not asked. Of several reasons the first in
///   [`Barred`]'s order is given.
/// - BR-12: the function has no precondition and never panics.
pub fn barred(target: Target, facts: TargetFacts) -> (reason: Option<Barred>)
    ensures
        reason == spec_barred(target, facts),
        // BR-3. Each answer, exactly when.
        ({
            let room = facts.joined && !facts.space && !facts.upgraded;
            let sends = (facts.encrypted ==> facts.may_send_encrypted) && (!facts.encrypted
                ==> facts.may_send_message);
            let threads = target.thread is Some ==> facts.threads_active;
            &&& reason is None <==> room && sends && threads && facts.kept_out is None
                && facts.online
            &&& reason == Some(Barred::NotJoined) <==> !facts.joined
            &&& reason == Some(Barred::Space) <==> facts.joined && facts.space
            &&& reason == Some(Barred::Upgraded) <==> facts.joined && !facts.space && facts.upgraded
            &&& reason == Some(Barred::CannotSend) <==> room && !sends
            &&& reason == Some(Barred::NoThreads) <==> room && sends && !threads
            &&& reason == Some(Barred::KeptOut(KeepsOut::Set)) <==> room && sends && threads
                && facts.kept_out == Some(KeepsOut::Set)
            &&& reason == Some(Barred::KeptOut(KeepsOut::Unread)) <==> room && sends && threads
                && facts.kept_out == Some(KeepsOut::Unread)
            &&& reason == Some(Barred::Offline) <==> room && sends && threads
                && facts.kept_out is None && !facts.online
        }),
{
    let may_send = if facts.encrypted {
        facts.may_send_encrypted
    } else {
        facts.may_send_message
    };
    if !facts.joined {
        Some(Barred::NotJoined)
    } else if facts.space {
        Some(Barred::Space)
    } else if facts.upgraded {
        Some(Barred::Upgraded)
    } else if !may_send {
        Some(Barred::CannotSend)
    } else if target.thread.is_some() && !facts.threads_active {
        Some(Barred::NoThreads)
    } else if let Some(why) = facts.kept_out {
        Some(Barred::KeptOut(why))
    } else if !facts.online {
        Some(Barred::Offline)
    } else {
        None
    }
}

/// Says whether a room is kept out of messages to several rooms, and why, by
/// what reading `writing.several_rooms.keep_out` for the room gave.
///
/// - BR-19: it is while the setting is on, and while it cannot be read. Where it
///   is off, or there are no settings to read, it is not.
/// - BR-12: the function has no precondition and never panics.
pub fn keeps_out(read: PrivacyRead) -> (why: Option<KeepsOut>)
    ensures
        why == spec_keeps_out(read),
        // BR-19. Each answer, exactly when.
        why == Some(KeepsOut::Set) <==> read == PrivacyRead::Value(true),
        why == Some(KeepsOut::Unread) <==> read is Failed,
        why is None <==> read == PrivacyRead::Value(false) || read is Absent,
{
    match read {
        PrivacyRead::Value(true) => Some(KeepsOut::Set),
        PrivacyRead::Failed => Some(KeepsOut::Unread),
        PrivacyRead::Value(false) | PrivacyRead::Absent => None,
    }
}

/// Says whether a room is kept out of messages to several rooms, and why, by what
/// the accounts of the window's profile read of `writing.several_rooms.keep_out` for it.
///
/// - BR-20: it is as `Set` exactly when some account read that the setting is
///   on, and as `Unread` exactly when none did and some account's read failed,
///   whatever the others read. Entries for other rooms do not count, and a room
///   without an entry is not kept out.
/// - BR-12: the function has no precondition and never panics.
pub fn room_kept_out(told: &[Told], room: u64) -> (why: Option<KeepsOut>)
    ensures
        why == spec_room_kept_out(told@, room),
        // BR-20. Each answer, exactly when, by the entries' own reads.
        why == Some(KeepsOut::Set) <==> exists|i: int|
            0 <= i < told@.len() && (#[trigger] told@[i]).room == room && told@[i].read
                == PrivacyRead::Value(true),
        why == Some(KeepsOut::Unread) <==> {
            &&& exists|i: int|
                0 <= i < told@.len() && (#[trigger] told@[i]).room == room
                    && told@[i].read is Failed
            &&& forall|i: int|
                0 <= i < told@.len() && (#[trigger] told@[i]).room == room ==> told@[i].read
                    != PrivacyRead::Value(true)
        },
        why is None <==> forall|i: int|
            0 <= i < told@.len() && (#[trigger] told@[i]).room == room ==> told@[i].read
                == PrivacyRead::Value(false) || told@[i].read is Absent,
{
    let mut why: Option<KeepsOut> = None;
    let mut at: usize = 0;
    while at < told.len()
        invariant
            at <= told@.len(),
            why == spec_room_kept_out(told@.take(at as int), room),
        decreases told.len() - at,
    {
        let entry = told[at];
        proof {
            assert(told@.take(at + 1) =~= told@.take(at as int).push(entry));
            lemma_told_next(told@.take(at as int), entry, room);
        }
        if entry.room == room && !matches!(why, Some(KeepsOut::Set)) {
            let found = keeps_out(entry.read);
            if found.is_some() {
                why = found;
            }
        }
        at += 1;
    }
    proof {
        assert(told@.take(at as int) =~= told@);
        lemma_room_kept_out(told@, room);
    }
    why
}

impl Listed {
    /// Lists a target with [`barred`]'s answer for it.
    ///
    /// - BR-3: the reason is that answer, for the target itself.
    /// - BR-12: the function has no precondition and never panics.
    pub fn new(target: Target, facts: TargetFacts) -> (listed: Listed)
        ensures
            listed@.target == target,
            listed@.barred == spec_barred(target, facts),
            // BR-3. What a target that can receive was told of.
            listed@.barred is None ==> {
                &&& facts.joined && !facts.space && !facts.upgraded && facts.online
                &&& facts.may_send_message || facts.encrypted
                &&& facts.may_send_encrypted || !facts.encrypted
                &&& facts.threads_active || target.thread is None
                &&& facts.kept_out is None
            },
    {
        Listed { target, barred: barred(target, facts) }
    }

    /// The target.
    pub fn target(&self) -> (target: Target)
        ensures
            target == self@.target,
    {
        self.target
    }

    /// Why it cannot receive, or none when it can.
    pub fn barred(&self) -> (reason: Option<Barred>)
        ensures
            reason == self@.barred,
    {
        self.barred
    }
}

impl Selection {
    /// BR-5. No target twice, and no room through two accounts.
    #[verifier::type_invariant]
    spec fn holds_each_once(self) -> bool {
        self@.no_duplicates() && spec_one_account_a_room(self@)
    }

    /// A selection with nothing in it.
    pub fn empty() -> (selection: Selection)
        ensures
            selection@.len() == 0,
    {
        Selection { targets: Vec::new() }
    }

    /// The targets checked, in the order they were.
    ///
    /// BR-5: none stands there twice, and no room through two accounts.
    pub fn targets(&self) -> (targets: &[Target])
        ensures
            targets@ == self@,
            targets@.no_duplicates(),
            spec_one_account_a_room(targets@),
    {
        proof {
            use_type_invariant(self);
        }
        self.targets.as_slice()
    }

    /// Whether a target is checked: a leaf's checkbox.
    pub fn holds(&self, target: Target) -> (held: bool)
        ensures
            held <==> self@.contains(target),
    {
        among(self.targets.as_slice(), target)
    }

    /// The state of the checkbox of a parent with the targets `listed` under
    /// it, at any depth. A target may be listed more than once, and can receive
    /// when every entry says so (BR-3).
    ///
    /// - BR-4: `None` exactly when none of them is checked. `All` exactly when
    ///   one is and no other could be: each that can receive is checked, or its
    ///   room is checked through another account. `Some` otherwise.
    /// - BR-12: the function has no precondition and never panics.
    pub fn checks(&self, listed: &[Listed]) -> (checks: Checks)
        ensures
            checks == spec_checks(self@, listed@),
            // BR-4. None: nothing under the parent is checked.
            checks is None <==> forall|i: int|
                0 <= i < listed@.len() ==> !self@.contains((#[trigger] listed@[i])@.target),
            // BR-4. All: whatever can receive is checked itself, or its room is
            // through another account.
            checks is All <==> {
                &&& exists|i: int|
                    0 <= i < listed@.len() && self@.contains((#[trigger] listed@[i])@.target)
                &&& forall|i: int|
                    0 <= i < listed@.len() && spec_unbarred(
                        listed@,
                        (#[trigger] listed@[i])@.target,
                    ) ==> {
                        ||| self@.contains(listed@[i]@.target)
                        ||| exists|k: int|
                            0 <= k < self@.len() && (#[trigger] self@[k]).room
                                == listed@[i]@.target.room && self@[k].account
                                != listed@[i]@.target.account
                    }
            },
    {
        proof {
            use_type_invariant(self);
        }
        let held = self.targets.as_slice();
        if !any_held(held, listed) {
            Checks::None
        } else if any_free(held, listed) {
            Checks::Some
        } else {
            Checks::All
        }
    }

    /// Toggles one leaf.
    ///
    /// - BR-2: a leaf that is checked is unchecked, and nothing else changes.
    /// - BR-3: one that is not checked and cannot receive stays so.
    /// - BR-5: any other is checked, after the ones checked before it. Whatever
    ///   of its room was checked through another account, the main timeline and
    ///   the threads, is unchecked: the room moves to this account.
    /// - BR-12: the function has no precondition and never panics.
    pub fn toggle_one(&mut self, leaf: Listed)
        ensures
            final(self)@ == spec_toggled_one(old(self)@, leaf),
            // BR-2 and BR-3. The leaf itself.
            final(self)@.contains(leaf@.target) <==> !old(self)@.contains(leaf@.target)
                && leaf@.barred is None,
            // BR-5. Every other target stays as it was, but one of the same
            // room through another account when the leaf becomes checked.
            forall|target: Target|
                target != leaf@.target ==> (#[trigger] final(self)@.contains(target) <==> {
                    &&& old(self)@.contains(target)
                    &&& !(final(self)@.contains(leaf@.target) && target.room == leaf@.target.room
                        && target.account != leaf@.target.account)
                }),
    {
        proof {
            use_type_invariant(&*self);
            lemma_toggled_one(self@, leaf);
        }
        let target = leaf.target;
        if among(self.targets.as_slice(), target) {
            self.targets = staying(self.targets.as_slice(), Stays::But(target));
        } else if leaf.barred.is_none() {
            let mut targets = staying(self.targets.as_slice(), Stays::With(target));
            targets.push(target);
            self.targets = targets;
        }
    }

    /// Toggles a parent with the targets `listed` under it, at any depth, or a
    /// list of filter matches. `composer` is the account of the composer the
    /// message was written in, and `rail` the profile's accounts in the rail's
    /// order. The answer is how many rooms were left with another account, for
    /// the summary line: 0 when the parent was unchecked.
    ///
    /// - BR-2: when something under the parent could be checked, everything that
    ///   could be is, as [`Selection::check_all`] does it. Otherwise everything
    ///   under it is unchecked. Nothing that is not under it changes.
    /// - BR-4: so it unchecks exactly a parent whose [`Selection::checks`] is
    ///   `All`, which is `None` afterwards, and any other is `All` afterwards
    ///   unless nothing under it could be checked.
    /// - BR-12: the function has no precondition and never panics.
    pub fn toggle_all(&mut self, listed: &[Listed], composer: AcctRef, rail: &[AcctRef]) -> (left:
        usize)
        ensures
            final(self)@ == spec_toggled_all(old(self)@, listed@, composer, rail@),
            left as nat == if spec_checks(old(self)@, listed@) is All {
                0
            } else {
                spec_left(old(self)@, listed@).len()
            },
            // BR-4. The state before says what the toggle does.
            spec_checks(old(self)@, listed@) is All ==> spec_checks(final(self)@, listed@) is None,
            spec_checks(old(self)@, listed@) is Some ==> spec_checks(final(self)@, listed@) is All,
            spec_checks(old(self)@, listed@) is None ==> spec_checks(final(self)@, listed@) is All
                || (final(self)@ == old(self)@ && !spec_any_free(old(self)@, listed@)),
            // BR-2. Nothing outside the list changes.
            forall|target: Target|
                (forall|i: int|
                    0 <= i < listed@.len() ==> (#[trigger] listed@[i])@.target != target) ==> (
                #[trigger] final(self)@.contains(target) <==> old(self)@.contains(target)),
            // BR-3. Nothing that cannot receive becomes checked.
            forall|target: Target| #[trigger]
                final(self)@.contains(target) && !old(self)@.contains(target) ==> spec_unbarred(
                    listed@,
                    target,
                ) && exists|i: int|
                    0 <= i < listed@.len() && (#[trigger] listed@[i])@.target == target,
    {
        proof {
            use_type_invariant(&*self);
            lemma_toggled_all(self@, listed@, composer, rail@);
        }
        if any_free(self.targets.as_slice(), listed) {
            return self.check_all(listed, composer, rail);
        }
        let left = if any_held(self.targets.as_slice(), listed) {
            0
        } else {
            left_behind(self.targets.as_slice(), listed)
        };
        self.targets = staying(self.targets.as_slice(), Stays::Outside(listed));
        left
    }

    /// Checks everything in a list that can receive: the targets of a relation,
    /// of a flag or a preselection on an empty selection, or those a run
    /// failed to reach. The arguments and the answer are as for
    /// [`Selection::toggle_all`].
    ///
    /// - BR-2: nothing is unchecked. What is added stands after what was
    ///   checked before, each target once and in the list's order.
    /// - BR-3: a target that cannot receive is left out.
    /// - BR-5: a room that is checked already keeps its account, and the list's
    ///   targets of that room through another are left out. A room that is not,
    ///   and that the list offers through several accounts, goes through the
    ///   composer's account when that is one of them, else through the first of
    ///   them in the rail's order. An account the rail does not name comes after
    ///   those it does; [`plan`] refuses it later.
    /// - BR-12: the function has no precondition and never panics.
    pub fn check_all(&mut self, listed: &[Listed], composer: AcctRef, rail: &[AcctRef]) -> (left:
        usize)
        ensures
            final(self)@ == old(self)@ + spec_added(old(self)@, listed@, composer, rail@),
            left as nat == spec_left(old(self)@, listed@).len(),
            // BR-5. Every room that can receive is checked through some account.
            forall|i: int|
                0 <= i < listed@.len() && spec_unbarred(listed@, (#[trigger] listed@[i])@.target)
                    ==> exists|k: int|
                    0 <= k < final(self)@.len() && (#[trigger] final(self)@[k]).room
                        == listed@[i]@.target.room,
            // BR-5. Every target of the account its room goes through is checked,
            // the main timeline and the threads.
            forall|i: int, k: int|
                #![trigger listed@[i], final(self)@[k]]
                0 <= i < listed@.len() && 0 <= k < final(self)@.len() && spec_unbarred(
                    listed@,
                    listed@[i]@.target,
                ) && final(self)@[k].room == listed@[i]@.target.room && final(self)@[k].account
                    == listed@[i]@.target.account ==> final(self)@.contains(listed@[i]@.target),
            // BR-3. Nothing that cannot receive becomes checked.
            forall|target: Target| #[trigger]
                final(self)@.contains(target) && !old(self)@.contains(target) ==> spec_unbarred(
                    listed@,
                    target,
                ) && exists|i: int|
                    0 <= i < listed@.len() && (#[trigger] listed@[i])@.target == target,
            // BR-5. No room was left exactly when none is offered through
            // another account than the one that held it.
            left == 0 <==> forall|i: int, k: int|
                #![trigger listed@[i], old(self)@[k]]
                0 <= i < listed@.len() && 0 <= k < old(self)@.len() && spec_unbarred(
                    listed@,
                    listed@[i]@.target,
                ) && old(self)@[k].room == listed@[i]@.target.room ==> old(self)@[k].account
                    == listed@[i]@.target.account,
    {
        proof {
            use_type_invariant(&*self);
            lemma_check_all(self@, listed@, composer, rail@);
            lemma_left_none(self@, listed@);
        }
        let left = left_behind(self.targets.as_slice(), listed);
        let mut more = added(self.targets.as_slice(), listed, composer, rail);
        let mut targets = copy_of(self.targets.as_slice());
        targets.append(&mut more);
        self.targets = targets;
        left
    }

    /// Drops what can no longer receive. `listed` is every leaf of the picker's
    /// tree as it is now, whatever the filter shows: a target it does not name
    /// is dropped too, since its room or its thread panel is gone.
    ///
    /// - BR-3: afterwards every target checked is one the list says can
    ///   receive, and each such target that was checked still is, in the same
    ///   order.
    /// - BR-12: the function has no precondition and never panics.
    pub fn keep_offered(&mut self, listed: &[Listed])
        ensures
            final(self)@ == old(self)@.filter(|target: Target| spec_offers(listed@, target)),
            forall|target: Target| #[trigger]
                final(self)@.contains(target) <==> old(self)@.contains(target) && spec_unbarred(
                    listed@,
                    target,
                ) && exists|i: int|
                    0 <= i < listed@.len() && (#[trigger] listed@[i])@.target == target,
    {
        proof {
            use_type_invariant(&*self);
            lemma_filtered(self@, |target: Target| spec_offers(listed@, target));
        }
        self.targets = staying(self.targets.as_slice(), Stays::Offered(listed));
    }

    /// The accounts the selection spans and how many targets each has, for the
    /// summary line. `rail` is the profile's accounts in the rail's order.
    ///
    /// - BR-6: every account of a target is named, once, and no other, in the
    ///   rail's order, with the number of its targets.
    /// - BR-12: the function has no precondition and never panics.
    pub fn shares(&self, rail: &[AcctRef]) -> (shares: Vec<Share>)
        ensures
            spec_shares(shares@, self@, rail@),
    {
        share_out(self.targets.as_slice(), rail)
    }
}

/// BR-6. Whether `shares` names the accounts of `targets` in the rail's order
/// with the number of targets of each.
pub open spec fn spec_shares(shares: Seq<Share>, targets: Seq<Target>, rail: Seq<AcctRef>) -> bool {
    &&& shares.map_values(|share: Share| share.account) == spec_accounts(targets, rail)
    &&& forall|i: int|
        0 <= i < shares.len() ==> (#[trigger] shares[i]).targets as nat == spec_of(
            targets,
            shares[i].account,
        ).len()
    // Every target's account is named, and named once.
    &&& forall|k: int|
        0 <= k < targets.len() ==> exists|i: int|
            0 <= i < shares.len() && (#[trigger] shares[i]).account == (
            #[trigger] targets[k]).account
    &&& forall|i: int, j: int|
        #![trigger shares[i], shares[j]]
        0 <= i < j < shares.len() ==> shares[i].account
            != shares[j].account
    // None is named without a target.
    &&& forall|i: int| 0 <= i < shares.len() ==> (#[trigger] shares[i]).targets > 0
}

/// Whether the message notifies somebody in a target that the user was not last
/// shown there. `now` is what it notifies there as things stand, and `shown`
/// what the last list or question that named the target said of it, or none when
/// no list or question was shown for it, as after a flag and at a second try.
///
/// The shell leaves a target for which this is true out of [`plan`]'s `quiet`,
/// and when a question is confirmed it asks again if this is true of any target.
///
/// - BR-15: true exactly when `now` holds a person or everyone and `shown` does
///   not. Less than was shown is nothing unseen, and neither of the two stands
///   for the other.
/// - BR-12: the function has no precondition and never panics.
pub fn calls_unseen(now: Calls, shown: Option<Calls>) -> (unseen: bool)
    ensures
        unseen == spec_calls_unseen(now, shown),
        // BR-15. Nothing is unseen exactly when whatever the message notifies
        // was shown.
        !unseen <==> {
            &&& now.people ==> (shown matches Some(seen) && seen.people)
            &&& now.everyone ==> (shown matches Some(seen) && seen.everyone)
        },
{
    match shown {
        Some(seen) => (now.people && !seen.people) || (now.everyone && !seen.everyone),
        None => now.people || now.everyone,
    }
}

/// Decides whether a selection may be sent, and how.
///
/// - `rail` is the profile's accounts in the rail's order.
/// - `composer` is the account of the composer the message was written in, when
///   a flag picked the targets; none when the picker did, which showed each
///   target's account.
/// - `confirm` is the resolved `writing.several_rooms.confirm_accounts`, and none when it
///   could not be read, which asks.
/// - `quiet` holds the targets that do not ask for themselves: their
///   `writing.composer.confirm_send` is known not to ask for this send, and the message
///   notifies nobody there whom the user was not shown ([`calls_unseen`]). A
///   target it does not hold asks: one whose setting asks or could not be read,
///   and one for which [`calls_unseen`] is true.
/// - `running` says whether a run of the window's profile has not ended, in
///   whichever window it was started.
///
/// The answer:
///
/// - BR-7: refused while a run is going, and otherwise when nothing is
///   selected.
/// - BR-8: refused, otherwise, when a target's account is not in `rail`: the
///   window shows its profile alone (D37). No target is left out instead.
/// - BR-6: a question exactly when `confirm` is not `Allow` and the selection
///   spans more than one account or, with a composer's account given, goes
///   anywhere through another (D230); or when a target asks for itself, of
///   which `Allow` says nothing.
/// - BR-8: the plan, or the question's, holds every target selected exactly
///   once and no other: the accounts in the rail's order, and within each its
///   targets as they were checked.
/// - BR-14: a plan given without a question is not confirmed.
/// - BR-12: the function has no precondition and never panics.
///
/// A plan that is ready is started before anything else can run, so that no two
/// plans of a profile start.
pub fn plan(
    selection: &Selection,
    rail: &[AcctRef],
    composer: Option<AcctRef>,
    confirm: Option<ConfirmAccounts>,
    quiet: &[Target],
    running: bool,
) -> (planned: Planned)
    ensures
// BR-7 and BR-8. The refusals.

        planned matches Planned::Refused(refusal) ==> match refusal {
            Refusal::Running => running,
            Refusal::Empty => !running && selection@.len() == 0,
            Refusal::OutsideProfile => !running && exists|i: int|
                0 <= i < selection@.len() && !rail@.contains((#[trigger] selection@[i]).account),
            Refusal::Changed => false,
        },
        planned is Refused <==> {
            ||| running
            ||| selection@.len() == 0
            ||| !spec_of_profile(selection@, rail@)
        },
        // BR-6. The question.
        planned is Ask <==> {
            &&& !running
            &&& selection@.len() > 0
            &&& spec_of_profile(selection@, rail@)
            &&& spec_asks(selection@, composer, confirm, quiet@)
        },
        planned is Ready ==> forall|i: int|
            0 <= i < selection@.len() ==> quiet@.contains(#[trigger] selection@[i]),
        planned is Ready && confirm != Some(ConfirmAccounts::Allow) ==> forall|i: int, j: int|
            #![trigger selection@[i], selection@[j]]
            0 <= i < selection@.len() && 0 <= j < selection@.len() ==> selection@[i].account
                == selection@[j].account,
        planned is Ready && confirm != Some(ConfirmAccounts::Allow) && composer is Some ==> forall|
            i: int,
        |
            0 <= i < selection@.len() ==> composer == Some((#[trigger] selection@[i]).account),
        planned is Ask && confirm == Some(ConfirmAccounts::Allow) ==> exists|i: int|
            0 <= i < selection@.len() && !quiet@.contains(#[trigger] selection@[i]),
        // BR-6. What is asked about when no target asks for itself: an account
        // that is not the composer's or, after the picker, not the first's.
        planned is Ask && (forall|i: int|
            0 <= i < selection@.len() ==> quiet@.contains(#[trigger] selection@[i])) ==> exists|
            i: int,
        |
            0 <= i < selection@.len() && (#[trigger] selection@[i]).account != match composer {
                Some(own) => own,
                None => selection@[0].account,
            },
        // BR-8 and BR-14. What is to be sent, and that the settings a plan or a
        // question names are those it was made under.
        planned matches Planned::Ready(plan) ==> {
            &&& plan@.targets == spec_plan_order(selection@, rail@)
            &&& !plan@.confirmed
            &&& spec_covers(plan@.targets, selection@)
            &&& spec_of_profile(plan@.targets, rail@)
            &&& plan.issued_under() == spec_issue(rail@, composer, confirm, quiet@)
        },
        planned matches Planned::Ask(question) ==> {
            &&& question@ == spec_plan_order(selection@, rail@)
            &&& spec_covers(question@, selection@)
            &&& spec_of_profile(question@, rail@)
            &&& question.issued_under() == spec_issue(rail@, composer, confirm, quiet@)
        },
{
    let targets = selection.targets.as_slice();
    if running {
        return Planned::Refused(Refusal::Running);
    }
    if targets.is_empty() {
        return Planned::Refused(Refusal::Empty);
    }
    if !of_profile(targets, rail) {
        return Planned::Refused(Refusal::OutsideProfile);
    }
    proof {
        use_type_invariant(selection);
        lemma_plan(selection@, rail@, composer, confirm, quiet@);
    }
    let order = ordered(targets, rail);
    let ghost issue = spec_issue(rail@, composer, confirm, quiet@);
    if asks(targets, composer, confirm, quiet) {
        Planned::Ask(Question { targets: order, _issued: Ghost(issue) })
    } else {
        Planned::Ready(Plan { targets: order, confirmed: false, _issued: Ghost(issue) })
    }
}

/// BR-14. The settings [`plan`] was given.
pub open spec fn spec_issue(
    rail: Seq<AcctRef>,
    composer: Option<AcctRef>,
    confirm: Option<ConfirmAccounts>,
    quiet: Seq<Target>,
) -> PlanIssue {
    PlanIssue { rail, composer, confirm, quiet }
}

/// BR-8. Whether `targets` holds every target selected exactly once, and no
/// other.
pub open spec fn spec_covers(targets: Seq<Target>, selected: Seq<Target>) -> bool {
    &&& targets.len() == selected.len()
    &&& targets.no_duplicates()
    &&& forall|target: Target| #[trigger] targets.contains(target) <==> selected.contains(target)
}

impl Plan {
    /// The settings the plan was made under.
    pub closed spec fn issued_under(self) -> PlanIssue {
        self._issued@
    }

    /// BR-8 and BR-14. There is something to send, no target twice, no room
    /// through two accounts and no account outside the profile, and the user
    /// confirmed it or did not have to.
    #[verifier::type_invariant]
    spec fn may_run(self) -> bool {
        &&& self@.targets.len() > 0
        &&& self@.targets.no_duplicates()
        &&& spec_one_account_a_room(self@.targets)
        &&& spec_of_profile(self@.targets, self.issued_under().rail)
        &&& self@.confirmed || !spec_asks(
            self@.targets,
            self.issued_under().composer,
            self.issued_under().confirm,
            self.issued_under().quiet,
        )
    }

    /// The targets, account by account in the rail's order.
    ///
    /// BR-8: every account is one of the profile the plan was made for.
    ///
    /// BR-14: the user confirmed the plan, or nothing had to be asked under the
    /// settings it was made under.
    pub fn targets(&self) -> (targets: &[Target])
        ensures
            targets@ == self@.targets,
            targets@.len() > 0,
            targets@.no_duplicates(),
            spec_one_account_a_room(targets@),
            spec_of_profile(targets@, self.issued_under().rail),
            self@.confirmed || !spec_asks(
                targets@,
                self.issued_under().composer,
                self.issued_under().confirm,
                self.issued_under().quiet,
            ),
    {
        proof {
            use_type_invariant(self);
        }
        self.targets.as_slice()
    }

    /// The accounts of the plan in the rail's order, and how many targets each
    /// has (BR-6).
    pub fn shares(&self) -> (shares: Vec<Share>)
        ensures
            spec_shares(shares@, self@.targets, Seq::empty()),
            forall|i: int|
                0 <= i < shares@.len() ==> self.issued_under().rail.contains(
                    (#[trigger] shares@[i]).account,
                ),
    {
        proof {
            use_type_invariant(self);
        }
        let rail: Vec<AcctRef> = Vec::new();
        let shares = share_out(self.targets.as_slice(), rail.as_slice());
        proof {
            lemma_shares_of_profile(shares@, self@.targets, self.issued_under().rail);
        }
        shares
    }
}

impl Question {
    /// The settings the question's plan was made under.
    pub closed spec fn issued_under(self) -> PlanIssue {
        self._issued@
    }

    /// BR-8. There is something to send, no target twice, no room through two
    /// accounts and no account outside the profile.
    #[verifier::type_invariant]
    spec fn may_be_confirmed(self) -> bool {
        &&& self@.len() > 0
        &&& self@.no_duplicates()
        &&& spec_one_account_a_room(self@)
        &&& spec_of_profile(self@, self.issued_under().rail)
    }

    /// The targets, account by account in the rail's order, for the dialog to
    /// name them. Knowing them sends nothing: only [`Question::confirm`] gives
    /// a plan.
    pub fn targets(&self) -> (targets: &[Target])
        ensures
            targets@ == self@,
            targets@.len() > 0,
            targets@.no_duplicates(),
            spec_one_account_a_room(targets@),
            spec_of_profile(targets@, self.issued_under().rail),
    {
        proof {
            use_type_invariant(self);
        }
        self.targets.as_slice()
    }

    /// The accounts the confirmation names, all of them, in the rail's order,
    /// and how many targets each has (BR-6).
    pub fn shares(&self) -> (shares: Vec<Share>)
        ensures
            spec_shares(shares@, self@, Seq::empty()),
            forall|i: int|
                0 <= i < shares@.len() ==> self.issued_under().rail.contains(
                    (#[trigger] shares@[i]).account,
                ),
    {
        proof {
            use_type_invariant(self);
        }
        let rail: Vec<AcctRef> = Vec::new();
        let shares = share_out(self.targets.as_slice(), rail.as_slice());
        proof {
            lemma_shares_of_profile(shares@, self@, self.issued_under().rail);
        }
        shares
    }

    /// The plan, once the user has confirmed the dialog that names every
    /// account. `running` is as for [`plan`]: another window of the profile can
    /// have started a run while the dialog was open. `listed` is every target
    /// the user could pick now, with what is known of it now, the question's
    /// among them: an account can have gone offline or left a room meanwhile,
    /// and a target it does not name is gone. A question the user cancels is
    /// dropped, and so is one that is refused: the shell keeps the selection,
    /// drops what [`Selection::keep_offered`] says, and asks [`plan`] again.
    ///
    /// - BR-14: the plan is the question's own targets in their order, made
    ///   under the same settings, and confirmed.
    /// - BR-12: the function has no precondition and never panics.
    ///
    /// # Errors
    ///
    /// - BR-7: [`Refusal::Running`], exactly while a run of the profile is
    ///   going.
    /// - BR-3: [`Refusal::Changed`], otherwise, exactly when `listed` no longer
    ///   offers a target of the question. None is left out instead: the user
    ///   confirmed all of them.
    pub fn confirm(self, running: bool, listed: &[Listed]) -> (plan: Result<Plan, Refusal>)
        ensures
            plan is Ok <==> !running && forall|k: int|
                0 <= k < self@.len() ==> spec_offers(listed@, #[trigger] self@[k]),
            // BR-3 and BR-7. The refusals, in the list's own terms.
            plan matches Err(refusal) ==> match refusal {
                Refusal::Running => running,
                Refusal::Changed => !running && exists|k: int|
                    0 <= k < self@.len() && {
                        ||| !spec_unbarred(listed@, #[trigger] self@[k])
                        ||| forall|i: int|
                            0 <= i < listed@.len() ==> (#[trigger] listed@[i])@.target != self@[k]
                    },
                Refusal::Empty => false,
                Refusal::OutsideProfile => false,
            },
            plan matches Ok(plan) ==> {
                &&& plan@.targets == self@
                &&& plan@.confirmed
                &&& plan.issued_under() == self.issued_under()
            },
    {
        proof {
            use_type_invariant(&self);
        }
        if running {
            return Err(Refusal::Running);
        }
        if !all_offered(self.targets.as_slice(), listed) {
            return Err(Refusal::Changed);
        }
        let ghost issue = self.issued_under();
        Ok(Plan { targets: self.targets, confirmed: true, _issued: Ghost(issue) })
    }
}

/// BR-9 to BR-11. What holds of a run whatever it heard: every target has a
/// state, none is there twice, an account's targets are taken in order, one at
/// a time, no account that has targets left stands still unless the run was
/// stopped or is held, and a stopped run is not held.
pub closed spec fn spec_run_holds(run: RunModel) -> bool {
    &&& run.states.len() == run.targets.len()
    &&& run.targets.no_duplicates()
    &&& forall|i: int, j: int|
        #![trigger run.targets[i], run.targets[j]]
        0 <= i < j < run.targets.len() && run.targets[i].account == run.targets[j].account && !(
        run.states[j] is Waiting) ==> run.states[i] is Sent || run.states[i] is Failed
    &&& spec_no_account_idles(run)
    &&& run.stopped ==> !run.held
}

/// BR-9. Whether every account with a target that waits has a send under way,
/// unless the run was stopped or is held.
pub open spec fn spec_no_account_idles(run: RunModel) -> bool {
    !run.stopped && !run.held ==> forall|i: int|
        0 <= i < run.targets.len() && run.states[i] is Waiting ==> exists|j: int|
            0 <= j < run.targets.len() && (#[trigger] run.targets[j]).account == (
            #[trigger] run.targets[i]).account && run.states[j] is Sending
}

/// BR-9. Whether no account has two sends that have not ended.
pub open spec fn spec_one_send_an_account(run: RunModel) -> bool {
    forall|i: int, j: int|
        #![trigger run.targets[i], run.targets[j]]
        0 <= i < j < run.targets.len() && run.states[i] is Sending && run.states[j] is Sending
            ==> run.targets[i].account != run.targets[j].account
}

/// BR-9 and BR-11. Whether a target's state only moved on: what had ended
/// stays as it ended, what was being sent does not wait again, and what waited
/// was not passed over.
pub open spec fn spec_moved_on(before: Progress, after: Progress) -> bool {
    match before {
        Progress::Waiting => after is Waiting || after is Sending,
        Progress::Sending => !(after is Waiting),
        Progress::Sent => after is Sent,
        Progress::Failed => after is Failed,
    }
}

impl Run {
    /// BR-9 to BR-11. What holds of a run whatever it heard.
    #[verifier::type_invariant]
    spec fn holds(self) -> bool {
        spec_run_holds(self@)
    }

    /// Starts a plan. The answer's second part is the targets to send to now,
    /// all at once.
    ///
    /// - BR-9: they are the first target of each account, so every account
    ///   starts and has one send under way.
    /// - BR-14: the run is confirmed exactly when the plan was.
    /// - BR-12: the function has no precondition and never panics.
    pub fn start(plan: Plan) -> (started: (Run, Vec<Target>))
        ensures
            started.0@ == spec_started(plan@.targets, plan@.confirmed),
            started.1@ == spec_in_state(started.0@, Progress::Sending, plan@.targets.len() as int),
            // BR-9. One of each account, and none left out.
            started.1@.len() > 0,
            forall|i: int, j: int|
                #![trigger started.1@[i], started.1@[j]]
                0 <= i < j < started.1@.len() ==> started.1@[i].account != started.1@[j].account,
            forall|k: int|
                0 <= k < plan@.targets.len() ==> exists|i: int|
                    0 <= i < started.1@.len() && (#[trigger] started.1@[i]).account == (
                    #[trigger] plan@.targets[k]).account,
    {
        proof {
            use_type_invariant(&plan);
        }
        let ghost run = spec_started(plan@.targets, plan@.confirmed);
        let targets = plan.targets;
        let mut states: Vec<Progress> = Vec::new();
        let mut now: Vec<Target> = Vec::new();
        let mut at: usize = 0;
        while at < targets.len()
            invariant
                at <= targets@.len(),
                run == spec_started(targets@, plan.confirmed),
                states@ =~= run.states.take(at as int),
                now@ == spec_in_state(run, Progress::Sending, at as int),
            decreases targets.len() - at,
        {
            if first_of_account(targets.as_slice(), at) {
                states.push(Progress::Sending);
                now.push(targets[at]);
            } else {
                states.push(Progress::Waiting);
            }
            at += 1;
        }
        proof {
            assert(states@ =~= run.states);
            lemma_started(targets@, plan.confirmed);
        }
        (Run { targets, states, stopped: false, held: false, confirmed: plan.confirmed }, now)
    }

    /// Takes what the run heard and says what follows. The shell reports the
    /// end of every send the run asked for, once, also of one it could not
    /// make: a run waits for ever for one it is not told of.
    ///
    /// - BR-9: when a send ends, the next target of the same account that waits
    ///   is to be sent to, and no other. Until then that account has no other
    ///   send. An outcome of a target that is not being sent, or not of the run,
    ///   changes nothing.
    /// - BR-10: once the run was stopped no target is asked for. The sends
    ///   under way still end, and are counted.
    /// - BR-11: the run has ended exactly when no send is under way and it is
    ///   not held with a target that waits: then each target is sent, failed or,
    ///   only if the run was stopped, not reached.
    /// - BR-16: nor is a target asked for while the run is held. A stop ends the
    ///   hold, and a run that was stopped is not held again.
    /// - BR-12: the function has no precondition and never panics.
    pub fn step(&mut self, heard: Heard) -> (next: Next)
        ensures
            final(self)@ == spec_heard(old(self)@, heard),
            // BR-9. What is asked for is what began to be sent just now.
            next matches Next::Send(target) ==> exists|i: int|
                {
                    &&& 0 <= i < old(self)@.targets.len()
                    &&& (#[trigger] old(self)@.targets[i]) == target
                    &&& old(self)@.states[i] is Waiting
                    &&& final(self)@.states[i] is Sending
                },
            forall|i: int|
                0 <= i < old(self)@.targets.len() && old(self)@.states[i] is Waiting && (
                #[trigger] final(self)@.states[i]) is Sending ==> next == Next::Send(
                    old(self)@.targets[i],
                ),
            // BR-11 and BR-18. The end.
            next is Done <==> forall|i: int|
                0 <= i < final(self)@.states.len() ==> !((
                #[trigger] final(self)@.states[i]) is Sending) && (final(self)@.held ==> !(
                final(self)@.states[i] is Waiting)),
            next is Done && !final(self)@.stopped ==> forall|i: int|
                0 <= i < final(self)@.states.len() ==> !((
                #[trigger] final(self)@.states[i]) is Waiting),
            // BR-9. One at a time, each target once, and no account forgotten.
            spec_one_send_an_account(final(self)@),
            spec_no_account_idles(final(self)@),
            final(self)@.targets == old(self)@.targets,
            final(self)@.states.len() == old(self)@.states.len(),
            forall|i: int|
                0 <= i < old(self)@.states.len() ==> spec_moved_on(
                    #[trigger] old(self)@.states[i],
                    final(self)@.states[i],
                ),
            // BR-9. The account that ended a send goes on, and no other.
            next matches Next::Send(target) ==> match heard {
                Heard::Sent(ended) => target.account == ended.account,
                Heard::Failed(ended) => target.account == ended.account,
                Heard::Hold => false,
                Heard::Stop => false,
            },
            // BR-10. Nothing more once stopped, and a stop is for good.
            final(self)@.stopped <==> old(self)@.stopped || heard is Stop,
            final(self)@.stopped ==> !(next is Send),
            // BR-16. Nothing more while held, and nothing but a stop ends that
            // here.
            final(self)@.held <==> !final(self)@.stopped && (old(self)@.held || heard is Hold),
            final(self)@.held ==> !(next is Send),
            // BR-11. The outcome that was heard is the one that is kept.
            forall|i: int|
                0 <= i < old(self)@.targets.len() && old(self)@.states[i] is Sending
                    ==> match heard {
                    Heard::Sent(ended) => ended == #[trigger] old(self)@.targets[i]
                        ==> final(self)@.states[i] is Sent,
                    Heard::Failed(ended) => ended == old(self)@.targets[i]
                        ==> final(self)@.states[i] is Failed,
                    Heard::Hold => final(self)@.states[i] is Sending,
                    Heard::Stop => final(self)@.states[i] is Sending,
                },
            final(self)@.confirmed == old(self)@.confirmed,
    {
        hide(spec_run_holds);
        proof {
            use_type_invariant(&*self);
            lemma_run_facts(self@);
        }
        let ghost before = self@;
        let (target, ended) = match heard {
            Heard::Sent(target) => (target, Progress::Sent),
            Heard::Failed(target) => (target, Progress::Failed),
            Heard::Hold => {
                proof {
                    let after = RunModel { held: !before.stopped, ..before };
                    lemma_held(before);
                    lemma_run_facts(after);
                }
                if !self.stopped {
                    self.held = true;
                }
                return self.rest();
            },
            Heard::Stop => {
                proof {
                    let after = RunModel { stopped: true, held: false, ..before };
                    lemma_stopped(before);
                    lemma_run_facts(after);
                }
                // The two flags change at once, since neither order of changing
                // them keeps what holds of a run.
                let run = self.taken();
                *self = Run { stopped: true, held: false, ..run };
                return self.rest();
            },
        };
        let Some(at) = sending_at(self.targets.as_slice(), self.states.as_slice(), target) else {
            assert(spec_heard(before, heard).states =~= before.states);
            return self.rest();
        };
        let next = if self.stopped || self.held {
            None
        } else {
            next_of(self.targets.as_slice(), self.states.as_slice(), target.account)
        };
        let states = moved_on(self.states.as_slice(), at, ended, next);
        proof {
            let after = RunModel { states: states@, ..before };
            lemma_step_states(before, after, target, ended, at as int, next);
            lemma_step(before, after, target, ended, at as int, next);
            lemma_run_facts(after);
        }
        self.states = states;
        match next {
            Some(place) => Next::Send(self.targets[place]),
            None => self.rest(),
        }
    }

    /// Goes on with a held run. The answer is the targets to send to now, all at
    /// once, and may be empty.
    ///
    /// - BR-17: they are the next target of each account that is sending to none,
    ///   in the plan's order, so afterwards every account with a target that
    ///   waits has one send under way, and none has two. An account whose send
    ///   did not end meanwhile goes on when that ends, as ever. A run that is
    ///   not held, which a stopped one never is, does not change, and nothing is
    ///   asked for.
    /// - BR-12: the function has no precondition and never panics.
    pub fn go_on(&mut self) -> (now: Vec<Target>)
        ensures
            final(self)@ == spec_went_on(old(self)@),
            now@ == spec_asked_for(old(self)@, old(self)@.targets.len() as int),
            !old(self)@.held ==> now@.len() == 0 && final(self)@ == old(self)@,
            !final(self)@.held,
            // What is asked for is what began to be sent just now, and nothing
            // else moved.
            forall|target: Target| #[trigger]
                now@.contains(target) <==> exists|i: int|
                    {
                        &&& 0 <= i < old(self)@.targets.len()
                        &&& (#[trigger] old(self)@.targets[i]) == target
                        &&& old(self)@.states[i] is Waiting
                        &&& final(self)@.states[i] is Sending
                    },
            final(self)@.states.len() == old(self)@.states.len(),
            forall|i: int|
                0 <= i < old(self)@.states.len() ==> {
                    ||| #[trigger] final(self)@.states[i] == old(self)@.states[i]
                    ||| old(self)@.states[i] is Waiting && final(self)@.states[i] is Sending
                },
            // Each is the first of its account that waited.
            forall|i: int, j: int|
                #![trigger old(self)@.targets[i], old(self)@.targets[j]]
                0 <= j < i < old(self)@.targets.len() && old(self)@.states[i] is Waiting
                    && final(self)@.states[i] is Sending && old(self)@.targets[j].account == old(
                    self,
                )@.targets[i].account ==> !(old(self)@.states[j] is Waiting),
            // One at a time, and no account forgotten.
            spec_one_send_an_account(final(self)@),
            spec_no_account_idles(final(self)@),
            forall|i: int, j: int|
                #![trigger now@[i], now@[j]]
                0 <= i < j < now@.len() ==> now@[i].account != now@[j].account,
            final(self)@.targets == old(self)@.targets,
            final(self)@.stopped == old(self)@.stopped,
            final(self)@.confirmed == old(self)@.confirmed,
    {
        proof {
            use_type_invariant(&*self);
            lemma_run_facts(self@);
        }
        let ghost before = self@;
        let ghost after = spec_went_on(before);
        let mut now: Vec<Target> = Vec::new();
        if !self.held {
            return now;
        }
        let mut busy = sending_accounts(self.targets.as_slice(), self.states.as_slice());
        let mut states: Vec<Progress> = Vec::new();
        let mut at: usize = 0;
        while at < self.targets.len()
            invariant
                at <= self@.targets.len(),
                self@ == before,
                before.held,
                before.states.len() == before.targets.len(),
                after == spec_went_on(before),
                states@ =~= after.states.take(at as int),
                now@ == spec_asked_for(before, at as int),
                forall|account: AcctRef| #[trigger]
                    busy@.contains(account) <==> spec_busy(before, account, at as int),
            decreases self.targets.len() - at,
        {
            let target = self.targets[at];
            let waits = matches!(self.states[at], Progress::Waiting);
            let begins = waits && !account_among(busy.as_slice(), target.account);
            if begins {
                busy.push(target.account);
                now.push(target);
                states.push(Progress::Sending);
            } else {
                states.push(self.states[at]);
            }
            proof {
                broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

            }
            at += 1;
        }
        proof {
            assert(states@ =~= after.states);
            lemma_went_on(before);
            lemma_run_facts(after);
            lemma_asked_for(before, at as int);
        }
        self.states = states;
        self.held = false;
        now
    }

    /// Takes the run out of its place and leaves one without targets there.
    fn taken(&mut self) -> (run: Run)
        ensures
            run@ == old(self)@,
    {
        let mut run = Run {
            targets: Vec::new(),
            states: Vec::new(),
            stopped: false,
            held: false,
            confirmed: false,
        };
        core::mem::swap(self, &mut run);
        run
    }

    /// Whether the run is held.
    ///
    /// - BR-16: it is from the hold on until it goes on or is stopped.
    pub fn held(&self) -> (held: bool)
        ensures
            held == self@.held,
            self@.stopped ==> !held,
    {
        proof {
            use_type_invariant(self);
            lemma_run_facts(self@);
        }
        self.held
    }

    /// BR-11 and BR-18. What follows when nothing is to be sent: the end, or a
    /// wait for the sends under way or, while the run is held, for what waits.
    fn rest(&self) -> (next: Next)
        ensures
            next is Done || next is Wait,
            next is Done <==> forall|i: int|
                0 <= i < self@.states.len() ==> !((#[trigger] self@.states[i]) is Sending) && (
                self@.held ==> !(self@.states[i] is Waiting)),
    {
        let mut at: usize = 0;
        while at < self.states.len()
            invariant
                at <= self@.states.len(),
                forall|i: int|
                    0 <= i < at ==> !((#[trigger] self@.states[i]) is Sending) && (self@.held ==> !(
                    self@.states[i] is Waiting)),
            decreases self.states.len() - at,
        {
            let goes_on = match self.states[at] {
                Progress::Sending => true,
                Progress::Waiting => self.held,
                Progress::Sent | Progress::Failed => false,
            };
            if goes_on {
                return Next::Wait;
            }
            at += 1;
        }
        Next::Done
    }

    /// How many targets are sent, failed, being sent and waiting, for the
    /// status line and for the end of the run, when those that wait were not
    /// reached.
    ///
    /// - BR-11: every target of the plan is counted once, so the four add up to
    ///   the plan's length.
    /// - BR-12: the function has no precondition and never panics.
    pub fn tally(&self) -> (tally: Tally)
        ensures
            tally.sent as nat == spec_in_state(
                self@,
                Progress::Sent,
                self@.targets.len() as int,
            ).len(),
            tally.failed as nat == spec_in_state(
                self@,
                Progress::Failed,
                self@.targets.len() as int,
            ).len(),
            tally.sending as nat == spec_in_state(
                self@,
                Progress::Sending,
                self@.targets.len() as int,
            ).len(),
            tally.waiting as nat == spec_in_state(
                self@,
                Progress::Waiting,
                self@.targets.len() as int,
            ).len(),
            tally.sent + tally.failed + tally.sending + tally.waiting == self@.targets.len(),
    {
        proof {
            use_type_invariant(self);
        }
        let mut tally = Tally { sent: 0, failed: 0, sending: 0, waiting: 0 };
        let mut at: usize = 0;
        while at < self.states.len()
            invariant
                at <= self@.states.len(),
                self@.states.len() == self@.targets.len(),
                tally.sent as nat == spec_in_state(self@, Progress::Sent, at as int).len(),
                tally.failed as nat == spec_in_state(self@, Progress::Failed, at as int).len(),
                tally.sending as nat == spec_in_state(self@, Progress::Sending, at as int).len(),
                tally.waiting as nat == spec_in_state(self@, Progress::Waiting, at as int).len(),
                tally.sent + tally.failed + tally.sending + tally.waiting == at,
            decreases self.states.len() - at,
        {
            match self.states[at] {
                Progress::Sent => tally.sent += 1,
                Progress::Failed => tally.failed += 1,
                Progress::Sending => tally.sending += 1,
                Progress::Waiting => tally.waiting += 1,
            }
            at += 1;
        }
        tally
    }

    /// The targets whose send failed, in the plan's order: what a retry starts
    /// from, through [`Listed::new`], [`Selection::check_all`] and [`plan`]
    /// again.
    ///
    /// - BR-11: exactly those, each once.
    /// - BR-12: the function has no precondition and never panics.
    pub fn failed(&self) -> (failed: Vec<Target>)
        ensures
            failed@ == spec_in_state(self@, Progress::Failed, self@.targets.len() as int),
            failed@.no_duplicates(),
            forall|target: Target| #[trigger]
                failed@.contains(target) <==> exists|i: int|
                    0 <= i < self@.targets.len() && (#[trigger] self@.targets[i]) == target
                        && self@.states[i] is Failed,
    {
        proof {
            use_type_invariant(self);
        }
        let mut failed: Vec<Target> = Vec::new();
        let mut at: usize = 0;
        while at < self.targets.len()
            invariant
                at <= self@.targets.len(),
                self@.states.len() == self@.targets.len(),
                failed@ == spec_in_state(self@, Progress::Failed, at as int),
            decreases self.targets.len() - at,
        {
            if matches!(self.states[at], Progress::Failed) {
                failed.push(self.targets[at]);
            }
            at += 1;
        }
        proof {
            lemma_in_state(self@, Progress::Failed, at as int);
        }
        failed
    }

    /// Whether the user confirmed the plan in the dialog that names every
    /// account: exactly then a send of the run carries `confirmed_for` its
    /// account to the send-as check (BR-14).
    pub fn confirmed(&self) -> (confirmed: bool)
        ensures
            confirmed == self@.confirmed,
    {
        self.confirmed
    }
}

/// Reads the flags at the start of the command's arguments, which are what
/// [`split_draft`](crate::composer::split_draft) puts after the name. Words end
/// where a command's name does: at a space, a tab, a line feed or a carriage
/// return.
///
/// - BR-13: the words `--group`, `--shown` and `--open` are flags, in any order
///   and number, up to the first other word. A word `--` ends them and is left
///   out of the text. Any other word that starts with two dashes, where a flag
///   could stand, is bad. After a flag or `--` the text is what follows the one
///   byte that ends that word, or both bytes of a CR LF, which is one line end;
///   with neither, it is the arguments whole. No flag opens the picker.
/// - BR-12: the function has no precondition and never panics.
pub fn read_flags(args: &[u8]) -> (flags: Flags)
    ensures
        flags@ == spec_flags_from(args@, 0, Relations { group: false, shown: false, open: false }),
        // BR-13. The text starts at the start, after a byte that ends a word,
        // or at the end.
        flags matches Flags::Pick { text } ==> text <= args@.len() && (text == 0 || text
            == args@.len() || spec_breaks(args@[text - 1])),
        flags matches Flags::Relations { wanted, text } ==> {
            &&& wanted.group || wanted.shown || wanted.open
            &&& 0 < text <= args@.len()
            &&& text == args@.len() || spec_breaks(args@[text - 1])
        },
        // BR-13. It never starts between the two bytes of a CR LF.
        flags matches Flags::Pick { text } ==> !(0 < text < args@.len() && args@[text - 1] == 0x0du8
            && args@[text as int] == 0x0au8),
        flags matches Flags::Relations { wanted, text } ==> !(text < args@.len() && args@[text - 1]
            == 0x0du8 && args@[text as int] == 0x0au8),
        // BR-13. A bad word is a whole word, starts with two dashes and is none
        // of the four.
        flags matches Flags::Bad { from, to } ==> {
            &&& from + 2 < to <= args@.len()
            &&& args@[from as int] == b'-' && args@[from + 1] == b'-'
            &&& forall|i: int| from <= i < to ==> !spec_breaks(#[trigger] args@[i])
            &&& from == 0 || spec_breaks(args@[from - 1])
            &&& to == args@.len() || spec_breaks(args@[to as int])
            &&& args@.subrange(from as int, to as int) != spec_group_word()
            &&& args@.subrange(from as int, to as int) != spec_shown_word()
            &&& args@.subrange(from as int, to as int) != spec_open_word()
        },
        // BR-13. Arguments that do not start with two dashes are a message.
        args@.len() == 0 ==> flags == (Flags::Pick { text: 0 }),
        args@.len() > 0 && !spec_breaks(args@[0]) && args@[0] != b'-' ==> flags == (Flags::Pick {
            text: 0,
        }),
        args@.len() > 1 && args@[0] == b'-' && args@[1] != b'-' ==> flags == (Flags::Pick {
            text: 0,
        }),
{
    let ghost none = Relations { group: false, shown: false, open: false };
    proof {
        if spec_is_a_message(args@) {
            lemma_a_message(args@);
        }
    }
    let mut wanted = Relations { group: false, shown: false, open: false };
    let mut from: usize = 0;
    loop
        invariant
            from <= args@.len(),
            none == (Relations { group: false, shown: false, open: false }),
            spec_flags_from(args@, 0, none) == spec_flags_from(args@, from as int, wanted),
            spec_is_a_message(args@) ==> spec_flags_from(args@, 0, none) == FlagsModel::Pick(0),
            spec_starts_a_text(args@, from as int),
            from > 0 <==> wanted.group || wanted.shown || wanted.open,
        decreases args.len() - from,
    {
        let start = word_start(args, from);
        let end = word_end(args, start);
        let past = past_word(args, end);
        match read_word(slice_subrange(args, start, end)) {
            Word::Group => wanted.group = true,
            Word::Shown => wanted.shown = true,
            Word::Open => wanted.open = true,
            Word::End => return flags_done(wanted, past),
            Word::Bad => return Flags::Bad { from: start, to: end },
            Word::Text => return flags_done(wanted, from),
        }
        from = past;
    }
}

/// BR-13. Whether a text can start at a place: at the start, after a byte that
/// ends a word or at the end, and never between a CR and its LF.
spec fn spec_starts_a_text(args: Seq<u8>, text: int) -> bool {
    &&& text == 0 || text == args.len() || spec_breaks(args[text - 1])
    &&& !(0 < text < args.len() && args[text - 1] == 0x0du8 && args[text] == 0x0au8)
}

/// BR-13. The four words differ, and each starts with two dashes.
proof fn lemma_words(word: Seq<u8>)
    ensures
        word == spec_group_word() ==> word.len() == 7 && word[2] == b'g',
        word == spec_shown_word() ==> word.len() == 7 && word[2] == b's',
        word == spec_open_word() ==> word.len() == 6,
        word == spec_end_word() <==> word.len() == 2 && word[0] == b'-' && word[1] == b'-',
        spec_end_word().is_prefix_of(word) <==> word.len() >= 2 && word[0] == b'-' && word[1]
            == b'-',
        word == spec_group_word() || word == spec_shown_word() || word == spec_open_word() || word
            == spec_end_word() ==> spec_end_word().is_prefix_of(word),
{
    let end = spec_end_word();
    if word.len() == 2 && word[0] == b'-' && word[1] == b'-' {
        assert(word =~= end);
    }
}

/// BR-13. Whether the arguments do not start with two dashes.
spec fn spec_is_a_message(args: Seq<u8>) -> bool {
    ||| args.len() == 0
    ||| !spec_breaks(args[0]) && args[0] != b'-'
    ||| args.len() > 1 && args[0] == b'-' && args[1] != b'-'
}

/// BR-13. Arguments that do not start with two dashes are a message.
proof fn lemma_a_message(args: Seq<u8>)
    requires
        spec_is_a_message(args),
    ensures
        spec_flags_from(args, 0, Relations { group: false, shown: false, open: false })
            == FlagsModel::Pick(0),
{
    let start = spec_word_start(args, 0);
    let end = spec_word_end(args, start);
    let word = args.subrange(start, end);
    assert(start == 0);
    lemma_word_end(args, 0);
    if args.len() > 0 {
        assert(end == spec_word_end(args, 1));
        lemma_word_end(args, 1);
        assert(word[0] == args[0]);
        if word.len() > 1 {
            assert(word[1] == args[1]);
        }
    }
    lemma_words(word);
    assert(!spec_end_word().is_prefix_of(word));
    let none = Relations { group: false, shown: false, open: false };
    assert(spec_flags_from(args, 0, none) == spec_flags_done(none, 0));
}

/// BR-13. A word ends no earlier than it starts, and within the text.
proof fn lemma_word_end(args: Seq<u8>, from: int)
    requires
        0 <= from <= args.len(),
    ensures
        from <= spec_word_end(args, from) <= args.len(),
    decreases args.len() - from,
{
    if from < args.len() && !spec_breaks(args[from]) {
        lemma_word_end(args, from + 1);
    }
}

/// A list without a repeat has none after an item it lacks.
proof fn lemma_push_once<A>(list: Seq<A>, item: A)
    requires
        list.no_duplicates(),
        !list.contains(item),
    ensures
        list.push(item).no_duplicates(),
{
}

/// Two lists of the same items, each without a repeat, are as long.
proof fn lemma_same_length<A>(one: Seq<A>, other: Seq<A>)
    requires
        one.no_duplicates(),
        other.no_duplicates(),
        forall|item: A|
            #![trigger one.contains(item)]
            #![trigger other.contains(item)]
            one.contains(item) <==> other.contains(item),
    ensures
        one.len() == other.len(),
{
    one.unique_seq_to_set();
    other.unique_seq_to_set();
    assert(one.to_set() =~= other.to_set());
}

/// Two tests that agree keep the same targets.
proof fn lemma_filter_same(
    targets: Seq<Target>,
    one: spec_fn(Target) -> bool,
    other: spec_fn(Target) -> bool,
)
    requires
        forall|target: Target| #[trigger] one(target) == other(target),
    ensures
        targets.filter(one) == targets.filter(other),
    decreases targets.len(),
{
    reveal(Seq::filter);
    if targets.len() > 0 {
        lemma_filter_same(targets.drop_last(), one, other);
    }
}

/// A test that every target passes keeps them all.
proof fn lemma_filter_all(targets: Seq<Target>, keep: spec_fn(Target) -> bool)
    requires
        forall|i: int| 0 <= i < targets.len() ==> keep(#[trigger] targets[i]),
    ensures
        targets.filter(keep) == targets,
    decreases targets.len(),
{
    reveal(Seq::filter);
    if targets.len() > 0 {
        let front = targets.drop_last();
        lemma_filter_all(front, keep);
    }
}

/// What a test keeps: the targets that pass it, each as often as it was there,
/// and so no room through two accounts where there was none.
proof fn lemma_filtered(targets: Seq<Target>, keep: spec_fn(Target) -> bool)
    ensures
        forall|target: Target| #[trigger]
            targets.filter(keep).contains(target) <==> targets.contains(target) && keep(target),
        targets.no_duplicates() ==> targets.filter(keep).no_duplicates(),
        spec_one_account_a_room(targets) ==> spec_one_account_a_room(targets.filter(keep)),
    decreases targets.len(),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    reveal(Seq::filter);
    if targets.len() > 0 {
        let front = targets.drop_last();
        let last = targets.last();
        lemma_filtered(front, keep);
        if targets.no_duplicates() {
            if keep(last) {
                lemma_push_once(front.filter(keep), last);
            }
        }
    }
    if spec_one_account_a_room(targets) {
        lemma_one_account_within(targets.filter(keep), targets);
    }
}

/// BR-5. Targets that are all among others hold no room through two accounts
/// where those do not.
proof fn lemma_one_account_within(part: Seq<Target>, whole: Seq<Target>)
    requires
        spec_one_account_a_room(whole),
        forall|target: Target| #[trigger] part.contains(target) ==> whole.contains(target),
    ensures
        spec_one_account_a_room(part),
{
    assert forall|i: int, j: int|
        #![trigger part[i], part[j]]
        0 <= i < part.len() && 0 <= j < part.len() && part[i].room
            == part[j].room implies part[i].account == part[j].account by {
        assert(part.contains(part[i]) && part.contains(part[j]));
    }
}

/// BR-1. What the relations name, panel by panel.
proof fn lemma_relation_targets(panels: Seq<PanelAt>, group: u64, wanted: Relations)
    ensures
        spec_relation_targets(panels, group, wanted).no_duplicates(),
        forall|target: Target| #[trigger]
            spec_relation_targets(panels, group, wanted).contains(target) <==> exists|i: int|
                0 <= i < panels.len() && (#[trigger] panels[i]).target == Some(target)
                    && spec_named(panels[i], group, wanted),
        !wanted.group && !wanted.shown && !wanted.open ==> spec_relation_targets(
            panels,
            group,
            wanted,
        ).len() == 0,
    decreases panels.len(),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    let named = spec_relation_targets(panels, group, wanted);
    if panels.len() > 0 {
        let front = panels.drop_last();
        lemma_relation_targets(front, group, wanted);
        let before = spec_relation_targets(front, group, wanted);
        assert forall|target: Target| #[trigger]
            named.contains(target) <==> exists|i: int|
                0 <= i < panels.len() && (#[trigger] panels[i]).target == Some(target)
                    && spec_named(panels[i], group, wanted) by {
            if before.contains(target) {
                let i = choose|i: int|
                    0 <= i < front.len() && (#[trigger] front[i]).target == Some(target)
                        && spec_named(front[i], group, wanted);
            }
            if exists|i: int|
                0 <= i < panels.len() && (#[trigger] panels[i]).target == Some(target)
                    && spec_named(panels[i], group, wanted) {
                let i = choose|i: int|
                    0 <= i < panels.len() && (#[trigger] panels[i]).target == Some(target)
                        && spec_named(panels[i], group, wanted);
                if i < front.len() {
                    assert(front[i] == panels[i]);
                }
            }
        }
    }
}

/// BR-4. The state of a checkbox, in the selection's own terms.
proof fn lemma_checks(held: Seq<Target>, listed: Seq<Listed>)
    ensures
        spec_checks(held, listed) is None <==> forall|i: int|
            0 <= i < listed.len() ==> !held.contains((#[trigger] listed[i])@.target),
        spec_checks(held, listed) is All <==> {
            &&& exists|i: int|
                0 <= i < listed.len() && held.contains((#[trigger] listed[i])@.target)
            &&& forall|i: int|
                0 <= i < listed.len() && spec_unbarred(listed, (#[trigger] listed[i])@.target) ==> {
                    ||| held.contains(listed[i]@.target)
                    ||| exists|k: int|
                        0 <= k < held.len() && (#[trigger] held[k]).room == listed[i]@.target.room
                            && held[k].account != listed[i]@.target.account
                }
        },
{
}

/// BR-3. A list offers a target exactly when it names it and gives no reason
/// against it.
proof fn lemma_offers(listed: Seq<Listed>, target: Target)
    ensures
        spec_offers(listed, target) <==> spec_unbarred(listed, target) && exists|i: int|
            0 <= i < listed.len() && (#[trigger] listed[i])@.target == target,
{
}

/// BR-2 and BR-5. A leaf's toggle, target by target.
proof fn lemma_toggled_one(held: Seq<Target>, leaf: Listed)
    requires
        held.no_duplicates(),
        spec_one_account_a_room(held),
    ensures
        spec_toggled_one(held, leaf).no_duplicates(),
        spec_one_account_a_room(spec_toggled_one(held, leaf)),
        spec_toggled_one(held, leaf).contains(leaf@.target) <==> !held.contains(leaf@.target)
            && leaf@.barred is None,
        forall|target: Target|
            target != leaf@.target ==> (#[trigger] spec_toggled_one(held, leaf).contains(target)
                <==> {
                &&& held.contains(target)
                &&& !(spec_toggled_one(held, leaf).contains(leaf@.target) && target.room
                    == leaf@.target.room && target.account != leaf@.target.account)
            }),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    let own = leaf@.target;
    let but = |target: Target| target != leaf@.target;
    let with = |target: Target|
        target.room != leaf@.target.room || target.account == leaf@.target.account;
    lemma_filtered(held, but);
    lemma_filtered(held, with);
    if held.contains(own) {
    } else if leaf@.barred is None {
        let kept = held.filter(with);
        lemma_push_once(kept, own);
    }
}

/// BR-5. The account at a place in the order of preference: the composer's,
/// then the rail's, then the list's own.
spec fn spec_preferred(
    listed: Seq<Listed>,
    composer: AcctRef,
    rail: Seq<AcctRef>,
    place: int,
) -> AcctRef {
    if place <= 0 {
        composer
    } else if place <= rail.len() {
        rail[place - 1]
    } else {
        listed[place - 1 - rail.len()]@.target.account
    }
}

/// BR-5. The first account that offers a room is the one that does with none
/// before it.
proof fn lemma_first_offering(accounts: Seq<AcctRef>, listed: Seq<Listed>, room: u64, place: int)
    requires
        0 <= place <= accounts.len(),
        forall|q: int| 0 <= q < place ==> !spec_offers_room(listed, room, #[trigger] accounts[q]),
        place < accounts.len() ==> spec_offers_room(listed, room, accounts[place]),
    ensures
        spec_first_offering(accounts, listed, room) == if place < accounts.len() {
            Some(accounts[place])
        } else {
            None
        },
    decreases accounts.len(),
{
    if place > 0 {
        let rest = accounts.drop_first();
        lemma_first_offering(rest, listed, room, place - 1);
    }
}

/// BR-5. A room goes through the first account of the order of preference that
/// offers it.
proof fn lemma_goes_through(
    listed: Seq<Listed>,
    composer: AcctRef,
    rail: Seq<AcctRef>,
    room: u64,
    place: int,
)
    requires
        0 <= place <= rail.len() + listed.len() + 1,
        forall|q: int|
            0 <= q < place ==> !spec_offers_room(
                listed,
                room,
                #[trigger] spec_preferred(listed, composer, rail, q),
            ),
        place <= rail.len() + listed.len() ==> spec_offers_room(
            listed,
            room,
            spec_preferred(listed, composer, rail, place),
        ),
    ensures
        spec_goes_through(listed, composer, rail, room) == if place <= rail.len() + listed.len() {
            Some(spec_preferred(listed, composer, rail, place))
        } else {
            None
        },
{
    let accounts = seq![composer] + rail + listed.map_values(|entry: Listed| entry@.target.account);
    assert forall|q: int| 0 <= q < accounts.len() implies #[trigger] accounts[q] == spec_preferred(
        listed,
        composer,
        rail,
        q,
    ) by {}
    lemma_first_offering(accounts, listed, room, place);
}

/// BR-5. Where in the order of preference the account stands that a room goes
/// through, or the order's length for none.
proof fn lemma_goes_somewhere(
    listed: Seq<Listed>,
    composer: AcctRef,
    rail: Seq<AcctRef>,
    room: u64,
    from: int,
) -> (place: int)
    requires
        0 <= from <= rail.len() + listed.len() + 1,
        forall|q: int|
            0 <= q < from ==> !spec_offers_room(
                listed,
                room,
                #[trigger] spec_preferred(listed, composer, rail, q),
            ),
    ensures
        from <= place <= rail.len() + listed.len() + 1,
        forall|q: int|
            0 <= q < place ==> !spec_offers_room(
                listed,
                room,
                #[trigger] spec_preferred(listed, composer, rail, q),
            ),
        place <= rail.len() + listed.len() ==> spec_offers_room(
            listed,
            room,
            spec_preferred(listed, composer, rail, place),
        ) && spec_goes_through(listed, composer, rail, room) == Some(
            spec_preferred(listed, composer, rail, place),
        ),
        place == rail.len() + listed.len() + 1 ==> spec_goes_through(
            listed,
            composer,
            rail,
            room,
        ) is None,
    decreases rail.len() + listed.len() + 1 - from,
{
    if from == rail.len() + listed.len() + 1 || spec_offers_room(
        listed,
        room,
        spec_preferred(listed, composer, rail, from),
    ) {
        lemma_goes_through(listed, composer, rail, room, from);
        from
    } else {
        lemma_goes_somewhere(listed, composer, rail, room, from + 1)
    }
}

/// BR-5. A room that a list offers goes through an account that offers it.
proof fn lemma_offered_room_goes(
    listed: Seq<Listed>,
    composer: AcctRef,
    rail: Seq<AcctRef>,
    i: int,
) -> (through: int)
    requires
        0 <= i < listed.len(),
        spec_offers(listed, listed[i]@.target),
    ensures
        0 <= through < listed.len(),
        listed[through]@.target.room == listed[i]@.target.room,
        spec_offers(listed, listed[through]@.target),
        spec_goes_through(listed, composer, rail, listed[i]@.target.room) == Some(
            listed[through]@.target.account,
        ),
{
    let room = listed[i]@.target.room;
    let place = lemma_goes_somewhere(listed, composer, rail, room, 0);
    let own = rail.len() + i + 1;
    assert(spec_preferred(listed, composer, rail, own) == listed[i]@.target.account);
    let account = spec_preferred(listed, composer, rail, place);
    choose|m: int|
        0 <= m < listed.len() && (#[trigger] listed[m])@.target.room == room
            && listed[m]@.target.account == account && spec_offers(listed, listed[m]@.target)
}

/// BR-2. What checking a list adds because of its first `n` entries.
proof fn lemma_added_first(
    held: Seq<Target>,
    listed: Seq<Listed>,
    composer: AcctRef,
    rail: Seq<AcctRef>,
    n: int,
)
    requires
        0 <= n <= listed.len(),
    ensures
        spec_added_first(held, listed, composer, rail, n).no_duplicates(),
        forall|target: Target| #[trigger]
            spec_added_first(held, listed, composer, rail, n).contains(target) <==> spec_adds(
                held,
                listed,
                composer,
                rail,
                target,
            ) && exists|i: int| 0 <= i < n && (#[trigger] listed[i])@.target == target,
    decreases n,
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    if n > 0 {
        lemma_added_first(held, listed, composer, rail, n - 1);
    }
}

/// BR-2. What checking a list adds: each target it adds, once.
proof fn lemma_added(held: Seq<Target>, listed: Seq<Listed>, composer: AcctRef, rail: Seq<AcctRef>)
    ensures
        spec_added(held, listed, composer, rail).no_duplicates(),
        forall|target: Target| #[trigger]
            spec_added(held, listed, composer, rail).contains(target) <==> spec_adds(
                held,
                listed,
                composer,
                rail,
                target,
            ),
{
    lemma_added_first(held, listed, composer, rail, listed.len() as int);
}

/// BR-5. Two targets of one room, each held or added by a check, go through one
/// account.
proof fn lemma_adds_one_account(
    held: Seq<Target>,
    listed: Seq<Listed>,
    composer: AcctRef,
    rail: Seq<AcctRef>,
    one: Target,
    other: Target,
)
    requires
        spec_one_account_a_room(held),
        held.contains(one) || spec_adds(held, listed, composer, rail, one),
        spec_adds(held, listed, composer, rail, other),
        one.room == other.room,
    ensures
        one.account == other.account,
{
}

/// BR-2, BR-3 and BR-5. A selection after a list was checked.
proof fn lemma_check_all(
    held: Seq<Target>,
    listed: Seq<Listed>,
    composer: AcctRef,
    rail: Seq<AcctRef>,
)
    requires
        held.no_duplicates(),
        spec_one_account_a_room(held),
    ensures
        ({
            let after = held + spec_added(held, listed, composer, rail);
            &&& after.no_duplicates()
            &&& spec_one_account_a_room(after)
            &&& forall|target: Target| #[trigger]
                after.contains(target) <==> held.contains(target) || spec_adds(
                    held,
                    listed,
                    composer,
                    rail,
                    target,
                )
            &&& forall|i: int|
                0 <= i < listed.len() && spec_unbarred(listed, (#[trigger] listed[i])@.target)
                    ==> exists|k: int|
                    0 <= k < after.len() && (#[trigger] after[k]).room == listed[i]@.target.room
            &&& forall|i: int, k: int|
                #![trigger listed[i], after[k]]
                0 <= i < listed.len() && 0 <= k < after.len() && spec_unbarred(
                    listed,
                    listed[i]@.target,
                ) && after[k].room == listed[i]@.target.room && after[k].account
                    == listed[i]@.target.account ==> after.contains(listed[i]@.target)
            &&& forall|target: Target| #[trigger]
                after.contains(target) && !held.contains(target) ==> spec_unbarred(listed, target)
                    && exists|i: int|
                    0 <= i < listed.len() && (#[trigger] listed[i])@.target == target
        }),
{
    broadcast use vstd::seq_lib::lemma_seq_concat_contains_all_elements;

    let more = spec_added(held, listed, composer, rail);
    let after = held + more;
    lemma_added(held, listed, composer, rail);
    assert forall|i: int, j: int| 0 <= i < held.len() && 0 <= j < more.len() implies held[i]
        != more[j] by {
        assert(more.contains(more[j]));
    }
    assert forall|i: int, j: int|
        #![trigger after[i], after[j]]
        0 <= i < after.len() && 0 <= j < after.len() && after[i].room
            == after[j].room implies after[i].account == after[j].account by {
        assert(after.contains(after[i]) && after.contains(after[j]));
        if spec_adds(held, listed, composer, rail, after[j]) {
        } else if spec_adds(held, listed, composer, rail, after[i]) {
        }
    }
    assert forall|i: int|
        0 <= i < listed.len() && spec_unbarred(
            listed,
            (#[trigger] listed[i])@.target,
        ) implies exists|k: int|
        0 <= k < after.len() && (#[trigger] after[k]).room == listed[i]@.target.room by {
        let target = listed[i]@.target;
        if spec_holds_room(held, target.room) {
            let k = choose|k: int| 0 <= k < held.len() && (#[trigger] held[k]).room == target.room;
            assert(after[k] == held[k]);
        } else {
            let m = lemma_offered_room_goes(listed, composer, rail, i);
            let own = listed[m]@.target;
            assert(after.contains(own));
        }
    }
    assert forall|i: int, k: int|
        #![trigger listed[i], after[k]]
        0 <= i < listed.len() && 0 <= k < after.len() && spec_unbarred(listed, listed[i]@.target)
            && after[k].room == listed[i]@.target.room && after[k].account
            == listed[i]@.target.account implies after.contains(listed[i]@.target) by {
        assert(after.contains(after[k]));
    }
}

/// BR-4. When something can be checked, a check leaves something checked.
proof fn lemma_free_is_added(
    held: Seq<Target>,
    listed: Seq<Listed>,
    composer: AcctRef,
    rail: Seq<AcctRef>,
)
    requires
        held.no_duplicates(),
        spec_one_account_a_room(held),
        spec_any_free(held, listed),
    ensures
        spec_checks(held + spec_added(held, listed, composer, rail), listed) is All,
{
    let after = held + spec_added(held, listed, composer, rail);
    lemma_check_all(held, listed, composer, rail);
    let i = choose|i: int|
        0 <= i < listed.len() && spec_free(held, listed, (#[trigger] listed[i])@.target);
    let target = listed[i]@.target;
    if spec_holds_room(held, target.room) {
    } else {
        let m = lemma_offered_room_goes(listed, composer, rail, i);
    }
}

/// BR-2 to BR-4. A parent's toggle, target by target and as its checkbox shows
/// it.
proof fn lemma_toggled_all(
    held: Seq<Target>,
    listed: Seq<Listed>,
    composer: AcctRef,
    rail: Seq<AcctRef>,
)
    requires
        held.no_duplicates(),
        spec_one_account_a_room(held),
    ensures
        ({
            let after = spec_toggled_all(held, listed, composer, rail);
            &&& after.no_duplicates()
            &&& spec_one_account_a_room(after)
            &&& spec_checks(held, listed) is All ==> spec_checks(after, listed) is None
            &&& spec_checks(held, listed) is Some ==> spec_checks(after, listed) is All
            &&& spec_checks(held, listed) is None ==> spec_checks(after, listed) is All || (after
                == held && !spec_any_free(held, listed))
            &&& forall|target: Target|
                (forall|i: int| 0 <= i < listed.len() ==> (#[trigger] listed[i])@.target != target)
                    ==> (#[trigger] after.contains(target) <==> held.contains(target))
            &&& forall|target: Target| #[trigger]
                after.contains(target) && !held.contains(target) ==> spec_unbarred(listed, target)
                    && exists|i: int|
                    0 <= i < listed.len() && (#[trigger] listed[i])@.target == target
        }),
{
    if spec_any_free(held, listed) {
        lemma_check_all(held, listed, composer, rail);
        lemma_free_is_added(held, listed, composer, rail);
    } else {
        let outside = |target: Target| !spec_lists(listed, target);
        lemma_filtered(held, outside);
        if !spec_any_held(held, listed) {
            lemma_filter_all(held, outside);
        }
    }
}

/// BR-5. The rooms left because of a list's first `n` entries.
proof fn lemma_left_first(held: Seq<Target>, listed: Seq<Listed>, n: int)
    requires
        0 <= n <= listed.len(),
    ensures
        spec_left_first(held, listed, n).no_duplicates(),
        forall|room: u64| #[trigger]
            spec_left_first(held, listed, n).contains(room) <==> exists|i: int|
                0 <= i < n && spec_left_by(held, listed, #[trigger] listed[i], room),
    decreases n,
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    if n > 0 {
        lemma_left_first(held, listed, n - 1);
    }
}

/// BR-5. Whether an entry of a list leaves a room with the account that holds
/// it.
spec fn spec_left_by(held: Seq<Target>, listed: Seq<Listed>, entry: Listed, room: u64) -> bool {
    &&& entry@.target.room == room
    &&& spec_offers(listed, entry@.target)
    &&& spec_holds_room(held, room)
    &&& !spec_holds_through(held, room, entry@.target.account)
}

/// BR-5. No room is left exactly when none is offered through another account
/// than the one that holds it.
proof fn lemma_left_none(held: Seq<Target>, listed: Seq<Listed>)
    requires
        spec_one_account_a_room(held),
    ensures
        spec_left(held, listed).len() == 0 <==> forall|i: int, k: int|
            #![trigger listed[i], held[k]]
            0 <= i < listed.len() && 0 <= k < held.len() && spec_unbarred(listed, listed[i]@.target)
                && held[k].room == listed[i]@.target.room ==> held[k].account
                == listed[i]@.target.account,
{
    let left = spec_left(held, listed);
    lemma_br5_the_rooms_left(held, listed);
    if left.len() > 0 {
        assert(left.contains(left[0]));
    }
    if exists|i: int, k: int|
        #![trigger listed[i], held[k]]
        0 <= i < listed.len() && 0 <= k < held.len() && spec_unbarred(listed, listed[i]@.target)
            && held[k].room == listed[i]@.target.room && held[k].account
            != listed[i]@.target.account {
        let (i, k) = choose|i: int, k: int|
            #![trigger listed[i], held[k]]
            0 <= i < listed.len() && 0 <= k < held.len() && spec_unbarred(listed, listed[i]@.target)
                && held[k].room == listed[i]@.target.room && held[k].account
                != listed[i]@.target.account;
        assert(left.contains(listed[i]@.target.room));
    }
}

/// BR-8. The targets of one account.
proof fn lemma_of(targets: Seq<Target>, account: AcctRef)
    ensures
        forall|target: Target| #[trigger]
            spec_of(targets, account).contains(target) <==> targets.contains(target)
                && target.account == account,
        targets.no_duplicates() ==> spec_of(targets, account).no_duplicates(),
        spec_of(targets, account).len() > 0 <==> exists|k: int|
            0 <= k < targets.len() && (#[trigger] targets[k]).account == account,
{
    let own = spec_of(targets, account);
    lemma_filtered(targets, |target: Target| target.account == account);
    if own.len() > 0 {
        assert(own.contains(own[0]));
        let k = choose|k: int| 0 <= k < targets.len() && targets[k] == own[0];
    }
    if exists|k: int| 0 <= k < targets.len() && (#[trigger] targets[k]).account == account {
        let k = choose|k: int| 0 <= k < targets.len() && (#[trigger] targets[k]).account == account;
        assert(own.contains(targets[k]));
    }
}

/// BR-8. The accounts among some names: those with a target, each once.
proof fn lemma_accounts_among(names: Seq<AcctRef>, targets: Seq<Target>)
    ensures
        spec_accounts_among(names, targets).no_duplicates(),
        forall|account: AcctRef| #[trigger]
            spec_accounts_among(names, targets).contains(account) <==> names.contains(account)
                && spec_of(targets, account).len() > 0,
    decreases names.len(),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    if names.len() > 0 {
        let front = names.drop_last();
        lemma_accounts_among(front, targets);
        assert(names =~= front.push(names.last()));
    }
}

/// BR-8. The accounts of some targets: each target's, once, and no other.
proof fn lemma_accounts(targets: Seq<Target>, rail: Seq<AcctRef>)
    ensures
        spec_accounts(targets, rail).no_duplicates(),
        forall|account: AcctRef| #[trigger]
            spec_accounts(targets, rail).contains(account) <==> exists|k: int|
                0 <= k < targets.len() && (#[trigger] targets[k]).account == account,
{
    let own = targets.map_values(|target: Target| target.account);
    let names = rail + own;
    lemma_accounts_among(names, targets);
    assert forall|account: AcctRef| #[trigger]
        spec_accounts(targets, rail).contains(account) <==> exists|k: int|
            0 <= k < targets.len() && (#[trigger] targets[k]).account == account by {
        lemma_of(targets, account);
        if exists|k: int| 0 <= k < targets.len() && (#[trigger] targets[k]).account == account {
            let k = choose|k: int|
                0 <= k < targets.len() && (#[trigger] targets[k]).account == account;
            assert(names[rail.len() + k] == account);
        }
    }
}

/// BR-6. The shares of the accounts in order are the shares of the targets.
proof fn lemma_shares(shares: Seq<Share>, targets: Seq<Target>, rail: Seq<AcctRef>)
    requires
        spec_shared(shares, targets, rail + targets.map_values(|target: Target| target.account)),
    ensures
        spec_shares(shares, targets, rail),
{
    let accounts = spec_accounts(targets, rail);
    lemma_accounts(targets, rail);
    assert(shares.map_values(|share: Share| share.account) =~= accounts);
    assert forall|k: int| 0 <= k < targets.len() implies exists|i: int|
        0 <= i < shares.len() && (#[trigger] shares[i]).account == (
        #[trigger] targets[k]).account by {
        assert(accounts.contains(targets[k].account));
        let i = choose|i: int| 0 <= i < accounts.len() && accounts[i] == targets[k].account;
    }
    assert forall|i: int| 0 <= i < shares.len() implies (#[trigger] shares[i]).targets > 0 by {
        assert(accounts.contains(accounts[i]));
        lemma_of(targets, shares[i].account);
    }
}

/// BR-6 and BR-8. Shares name accounts of the profile where the targets go
/// through no other.
proof fn lemma_shares_of_profile(shares: Seq<Share>, targets: Seq<Target>, rail: Seq<AcctRef>)
    requires
        spec_shares(shares, targets, Seq::empty()),
        spec_of_profile(targets, rail),
    ensures
        forall|i: int| 0 <= i < shares.len() ==> rail.contains((#[trigger] shares[i]).account),
{
    assert forall|i: int| 0 <= i < shares.len() implies rail.contains(
        (#[trigger] shares[i]).account,
    ) by {
        lemma_of(targets, shares[i].account);
    }
}

/// BR-8. The targets of each account in turn: every one of an account named,
/// once.
proof fn lemma_grouped(targets: Seq<Target>, accounts: Seq<AcctRef>)
    requires
        accounts.no_duplicates(),
    ensures
        targets.no_duplicates() ==> spec_grouped(targets, accounts).no_duplicates(),
        forall|target: Target| #[trigger]
            spec_grouped(targets, accounts).contains(target) <==> targets.contains(target)
                && accounts.contains(target.account),
    decreases accounts.len(),
{
    broadcast use vstd::seq_lib::lemma_seq_concat_contains_all_elements;

    if accounts.len() > 0 {
        let front = accounts.drop_last();
        let last = accounts.last();
        assert(accounts =~= front.push(last));
        lemma_grouped(targets, front);
        lemma_of(targets, last);
        let before = spec_grouped(targets, front);
        let own = spec_of(targets, last);
        assert forall|i: int, j: int| 0 <= i < before.len() && 0 <= j < own.len() implies before[i]
            != own[j] by {
            assert(before.contains(before[i]) && own.contains(own[j]));
        }
    }
}

/// BR-8. A plan's order holds the targets selected, each once.
proof fn lemma_plan_order(selected: Seq<Target>, rail: Seq<AcctRef>)
    requires
        selected.no_duplicates(),
    ensures
        spec_covers(spec_plan_order(selected, rail), selected),
{
    let order = spec_plan_order(selected, rail);
    let accounts = spec_accounts(selected, rail);
    lemma_accounts(selected, rail);
    lemma_grouped(selected, accounts);
    lemma_same_length(order, selected);
}

/// BR-6. Targets that span several accounts still do among more.
proof fn lemma_several_within(part: Seq<Target>, whole: Seq<Target>)
    requires
        spec_several_accounts(part),
        forall|target: Target| #[trigger] part.contains(target) ==> whole.contains(target),
    ensures
        spec_several_accounts(whole),
{
    let (i, j) = choose|i: int, j: int|
        #![trigger part[i], part[j]]
        0 <= i < j < part.len() && part[i].account != part[j].account;
    assert(part.contains(part[i]) && part.contains(part[j]));
}

/// BR-6. What is asked about some targets is asked about more.
proof fn lemma_asks_within(
    part: Seq<Target>,
    whole: Seq<Target>,
    composer: Option<AcctRef>,
    confirm: Option<ConfirmAccounts>,
    quiet: Seq<Target>,
)
    requires
        spec_asks(part, composer, confirm, quiet),
        forall|target: Target| #[trigger] part.contains(target) ==> whole.contains(target),
    ensures
        spec_asks(whole, composer, confirm, quiet),
{
    if spec_several_accounts(part) {
        lemma_several_within(part, whole);
    }
    if spec_leaves_composer(part, composer) {
        let i = choose|i: int|
            0 <= i < part.len() && Some((#[trigger] part[i]).account) != composer;
        assert(part.contains(part[i]));
    }
    if exists|i: int| 0 <= i < part.len() && !quiet.contains(#[trigger] part[i]) {
        let i = choose|i: int| 0 <= i < part.len() && !quiet.contains(#[trigger] part[i]);
        assert(part.contains(part[i]));
    }
}

/// BR-6, BR-8 and BR-14. A plan's order meets what a plan and a question hold.
proof fn lemma_plan(
    selected: Seq<Target>,
    rail: Seq<AcctRef>,
    composer: Option<AcctRef>,
    confirm: Option<ConfirmAccounts>,
    quiet: Seq<Target>,
)
    requires
        selected.no_duplicates(),
        spec_one_account_a_room(selected),
        spec_of_profile(selected, rail),
    ensures
        spec_covers(spec_plan_order(selected, rail), selected),
        spec_one_account_a_room(spec_plan_order(selected, rail)),
        spec_of_profile(spec_plan_order(selected, rail), rail),
        spec_asks(spec_plan_order(selected, rail), composer, confirm, quiet) == spec_asks(
            selected,
            composer,
            confirm,
            quiet,
        ),
{
    let order = spec_plan_order(selected, rail);
    lemma_plan_order(selected, rail);
    lemma_one_account_within(order, selected);
    assert forall|i: int| 0 <= i < order.len() implies rail.contains(
        (#[trigger] order[i]).account,
    ) by {
        assert(order.contains(order[i]));
    }
    if spec_asks(selected, composer, confirm, quiet) {
        lemma_asks_within(selected, order, composer, confirm, quiet);
    }
    if spec_asks(order, composer, confirm, quiet) {
        lemma_asks_within(order, selected, composer, confirm, quiet);
    }
}

/// BR-6. What it means that a plan is asked about, and that it is not, in the
/// selection's own terms.
proof fn lemma_asks(
    selected: Seq<Target>,
    composer: Option<AcctRef>,
    confirm: Option<ConfirmAccounts>,
    quiet: Seq<Target>,
)
    ensures
        !spec_asks(selected, composer, confirm, quiet) ==> forall|i: int|
            0 <= i < selected.len() ==> quiet.contains(#[trigger] selected[i]),
        !spec_asks(selected, composer, confirm, quiet) && confirm != Some(ConfirmAccounts::Allow)
            ==> forall|i: int, j: int|
            #![trigger selected[i], selected[j]]
            0 <= i < selected.len() && 0 <= j < selected.len() ==> selected[i].account
                == selected[j].account,
        !spec_asks(selected, composer, confirm, quiet) && confirm != Some(ConfirmAccounts::Allow)
            && composer is Some ==> forall|i: int|
            0 <= i < selected.len() ==> composer == Some((#[trigger] selected[i]).account),
        spec_asks(selected, composer, confirm, quiet) && confirm == Some(ConfirmAccounts::Allow)
            ==> exists|i: int| 0 <= i < selected.len() && !quiet.contains(#[trigger] selected[i]),
        spec_asks(selected, composer, confirm, quiet) && (forall|i: int|
            0 <= i < selected.len() ==> quiet.contains(#[trigger] selected[i])) ==> exists|i: int|
            0 <= i < selected.len() && (#[trigger] selected[i]).account != match composer {
                Some(own) => own,
                None => selected[0].account,
            },
{
}

/// BR-9. Every target's account has a first target.
proof fn lemma_has_first(targets: Seq<Target>, i: int) -> (first: int)
    requires
        0 <= i < targets.len(),
    ensures
        0 <= first <= i,
        targets[first].account == targets[i].account,
        spec_first_of_account(targets, first),
    decreases i,
{
    if spec_first_of_account(targets, i) {
        i
    } else {
        let j = choose|j: int| 0 <= j < i && (#[trigger] targets[j]).account == targets[i].account;
        lemma_has_first(targets, j)
    }
}

/// BR-11. The targets in a state among a run's first `n`.
proof fn lemma_in_state(run: RunModel, state: Progress, n: int)
    requires
        0 <= n <= run.targets.len(),
        run.targets.no_duplicates(),
    ensures
        spec_in_state(run, state, n).no_duplicates(),
        forall|target: Target| #[trigger]
            spec_in_state(run, state, n).contains(target) <==> exists|i: int|
                0 <= i < n && (#[trigger] run.targets[i]) == target && run.states[i] == state,
    decreases n,
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    if n > 0 {
        lemma_in_state(run, state, n - 1);
        let before = spec_in_state(run, state, n - 1);
        let own = run.targets[n - 1];
        lemma_push_once(before, own);
    }
}

/// BR-9. A run as it starts, and the targets it asks for first.
proof fn lemma_started(targets: Seq<Target>, confirmed: bool)
    requires
        targets.len() > 0,
        targets.no_duplicates(),
    ensures
        ({
            let run = spec_started(targets, confirmed);
            let now = spec_in_state(run, Progress::Sending, targets.len() as int);
            &&& spec_run_holds(run)
            &&& now.len() > 0
            &&& forall|i: int, j: int|
                #![trigger now[i], now[j]]
                0 <= i < j < now.len() ==> now[i].account != now[j].account
            &&& forall|k: int|
                0 <= k < targets.len() ==> exists|i: int|
                    0 <= i < now.len() && (#[trigger] now[i]).account == (
                    #[trigger] targets[k]).account
        }),
{
    let run = spec_started(targets, confirmed);
    let now = spec_in_state(run, Progress::Sending, targets.len() as int);
    lemma_in_state(run, Progress::Sending, targets.len() as int);
    assert forall|i: int| 0 <= i < run.targets.len() && run.states[i] is Waiting implies exists|
        j: int,
    |
        0 <= j < run.targets.len() && (#[trigger] run.targets[j]).account == (
        #[trigger] run.targets[i]).account && run.states[j] is Sending by {
        let j = lemma_has_first(targets, i);
    }
    assert forall|k: int| 0 <= k < targets.len() implies exists|i: int|
        0 <= i < now.len() && (#[trigger] now[i]).account == (#[trigger] targets[k]).account by {
        let j = lemma_has_first(targets, k);
        assert(now.contains(targets[j]));
        let i = choose|i: int| 0 <= i < now.len() && now[i] == targets[j];
    }
    assert forall|i: int, j: int|
        #![trigger now[i], now[j]]
        0 <= i < j < now.len() implies now[i].account != now[j].account by {
        assert(now.contains(now[i]) && now.contains(now[j]));
    }
}

/// BR-9 to BR-11. Whether `after` is a run after the send to `target`, at place
/// `at`, ended as `ended`, and the send to the account's next target, if it has
/// one, began.
spec fn spec_stepped(
    run: RunModel,
    after: RunModel,
    target: Target,
    ended: Progress,
    at: int,
    next: Option<usize>,
) -> bool {
    &&& 0 <= at < run.targets.len()
    &&& run.targets[at] == target
    &&& run.states[at] is Sending
    &&& ended is Sent || ended is Failed
    &&& next is Some ==> !run.stopped && !run.held && next->0 < run.targets.len() && spec_next_of(
        run,
        target.account,
        next->0 as int,
    )
    &&& next is None && !run.stopped && !run.held ==> forall|i: int|
        0 <= i < run.targets.len() && (#[trigger] run.targets[i]).account == target.account ==> !(
        run.states[i] is Waiting)
    &&& after.targets == run.targets
    &&& after.stopped == run.stopped
    &&& after.held == run.held
    &&& after.states.len() == run.states.len()
    &&& forall|i: int|
        0 <= i < run.states.len() ==> #[trigger] after.states[i] == spec_moved(
            run.states,
            at,
            ended,
            next,
            i,
        )
}

/// BR-9 to BR-11. A step takes a run's states to what the specification says.
proof fn lemma_step_states(
    run: RunModel,
    after: RunModel,
    target: Target,
    ended: Progress,
    at: int,
    next: Option<usize>,
)
    requires
        run.states.len() == run.targets.len(),
        run.targets.no_duplicates(),
        spec_stepped(run, after, target, ended, at, next),
    ensures
        after.states =~= Seq::new(
            run.targets.len(),
            |i: int| spec_state_after(run, target, ended, i),
        ),
{
}

/// BR-9. In a run that holds, what stands before a target of the same account
/// that was asked for has ended.
proof fn lemma_ended_before(run: RunModel, i: int, j: int)
    requires
        spec_run_holds(run),
        0 <= i < j < run.targets.len(),
        run.targets[i].account == run.targets[j].account,
        !(run.states[j] is Waiting),
    ensures
        run.states[i] is Sent || run.states[i] is Failed,
{
}

/// BR-9. After a step an account's targets are still taken in order.
proof fn lemma_step_order(
    run: RunModel,
    after: RunModel,
    target: Target,
    ended: Progress,
    at: int,
    next: Option<usize>,
    i: int,
    j: int,
)
    requires
        spec_run_holds(run),
        spec_stepped(run, after, target, ended, at, next),
        0 <= i < j < run.targets.len(),
        run.targets[i].account == run.targets[j].account,
        !(after.states[j] is Waiting),
    ensures
        after.states[i] is Sent || after.states[i] is Failed,
{
    hide(spec_run_holds);
    lemma_run_facts(run);
    if next is Some && next->0 as int == j {
        if at < i {
        } else if i < at {
        }
    } else {
        lemma_ended_before(run, i, j);
    }
}

/// BR-9. After a step an account with a target that waits still has a send
/// under way.
proof fn lemma_step_idles(
    run: RunModel,
    after: RunModel,
    target: Target,
    ended: Progress,
    at: int,
    next: Option<usize>,
    i: int,
) -> (j: int)
    requires
        run.states.len() == run.targets.len(),
        spec_no_account_idles(run),
        spec_stepped(run, after, target, ended, at, next),
        !run.stopped,
        !run.held,
        0 <= i < run.targets.len(),
        after.states[i] is Waiting,
    ensures
        0 <= j < run.targets.len(),
        run.targets[j].account == run.targets[i].account,
        after.states[j] is Sending,
{
    if run.targets[i].account == target.account {
        next->0 as int
    } else {
        let j = choose|j: int|
            0 <= j < run.targets.len() && (#[trigger] run.targets[j]).account
                == run.targets[i].account && run.states[j] is Sending;
        j
    }
}

/// BR-9 to BR-11. A step leaves a run that holds, and moves each target on.
proof fn lemma_step(
    run: RunModel,
    after: RunModel,
    target: Target,
    ended: Progress,
    at: int,
    next: Option<usize>,
)
    requires
        spec_run_holds(run),
        spec_stepped(run, after, target, ended, at, next),
    ensures
        spec_run_holds(after),
        forall|i: int|
            0 <= i < run.states.len() ==> spec_moved_on(#[trigger] run.states[i], after.states[i]),
{
}

/// BR-10. A run that is stopped still holds.
proof fn lemma_stopped(run: RunModel)
    requires
        spec_run_holds(run),
    ensures
        spec_run_holds(RunModel { stopped: true, held: false, ..run }),
{
}

/// BR-16. A run that is held still holds, and one that was stopped is not held.
proof fn lemma_held(run: RunModel)
    requires
        spec_run_holds(run),
    ensures
        spec_run_holds(RunModel { held: !run.stopped, ..run }),
{
}

/// BR-17. Whether an account of a run has a send under way, or a target among
/// the first `n` that waits.
spec fn spec_busy(run: RunModel, account: AcctRef, n: int) -> bool {
    exists|j: int|
        0 <= j < run.targets.len() && (#[trigger] run.targets[j]).account == account && (
        run.states[j] is Sending || j < n && run.states[j] is Waiting)
}

/// BR-17. The first target of an account that waits.
proof fn lemma_first_waiting(run: RunModel, i: int) -> (first: int)
    requires
        0 <= i < run.targets.len(),
        run.states[i] is Waiting,
    ensures
        0 <= first <= i,
        spec_next_of(run, run.targets[i].account, first),
    decreases i,
{
    if spec_next_of(run, run.targets[i].account, i) {
        i
    } else {
        let j = choose|j: int|
            0 <= j < i && (#[trigger] run.targets[j]).account == run.targets[i].account
                && run.states[j] is Waiting;
        lemma_first_waiting(run, j)
    }
}

/// BR-17. A held run that went on holds, held still or not.
proof fn lemma_went_on(run: RunModel)
    requires
        spec_run_holds(run),
        run.held,
    ensures
        spec_run_holds(spec_went_on(run)),
        spec_run_holds(RunModel { held: true, ..spec_went_on(run) }),
{
    let after = spec_went_on(run);
    assert forall|i: int| 0 <= i < after.targets.len() && after.states[i] is Waiting implies exists|
        j: int,
    |
        0 <= j < after.targets.len() && (#[trigger] after.targets[j]).account == (
        #[trigger] after.targets[i]).account && after.states[j] is Sending by {
        // An account that is sending to none begins its first target that waits.
        if !exists|j: int|
            0 <= j < run.targets.len() && (#[trigger] run.targets[j]).account
                == run.targets[i].account && run.states[j] is Sending {
            let j = lemma_first_waiting(run, i);
        }
    }
}

/// BR-17. The targets that going on asks for among a run's first `n`, and that
/// no two are of one account.
proof fn lemma_asked_for(run: RunModel, n: int)
    requires
        0 <= n <= run.targets.len(),
    ensures
        forall|target: Target| #[trigger]
            spec_asked_for(run, n).contains(target) <==> run.held && exists|i: int|
                0 <= i < n && (#[trigger] run.targets[i]) == target && spec_begins(run, i),
        forall|i: int, j: int|
            #![trigger spec_asked_for(run, n)[i], spec_asked_for(run, n)[j]]
            0 <= i < j < spec_asked_for(run, n).len() ==> spec_asked_for(run, n)[i].account
                != spec_asked_for(run, n)[j].account,
    decreases n,
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    if n > 0 {
        lemma_asked_for(run, n - 1);
        let before = spec_asked_for(run, n - 1);
        let own = run.targets[n - 1];
        if run.held && spec_begins(run, n - 1) {
            assert forall|i: int| 0 <= i < before.len() implies (#[trigger] before[i]).account
                != own.account by {
                assert(before.contains(before[i]));
            }
        }
    }
}

/// BR-9 and BR-11. What a run that holds says of the sends under way, and of
/// one that has ended.
proof fn lemma_run_facts(run: RunModel)
    requires
        spec_run_holds(run),
    ensures
        run.states.len() == run.targets.len(),
        run.targets.no_duplicates(),
        spec_one_send_an_account(run),
        spec_no_account_idles(run),
        run.stopped ==> !run.held,
        !run.stopped && !run.held && (forall|i: int|
            0 <= i < run.states.len() ==> !((#[trigger] run.states[i]) is Sending)) ==> forall|
            i: int,
        |
            0 <= i < run.states.len() ==> !((#[trigger] run.states[i]) is Waiting),
{
    if !run.stopped && !run.held && exists|i: int|
        0 <= i < run.states.len() && (#[trigger] run.states[i]) is Waiting {
        let i = choose|i: int| 0 <= i < run.states.len() && (#[trigger] run.states[i]) is Waiting;
        let own = run.targets[i].account;
    }
}

/// BR-8. The accounts among the first names stand first among all.
proof fn lemma_among_prefix(names: Seq<AcctRef>, targets: Seq<Target>, n: int)
    requires
        0 <= n <= names.len(),
    ensures
        spec_accounts_among(names.take(n), targets).len() <= spec_accounts_among(
            names,
            targets,
        ).len(),
        forall|i: int|
            0 <= i < spec_accounts_among(names.take(n), targets).len()
                ==> #[trigger] spec_accounts_among(names, targets)[i] == spec_accounts_among(
                names.take(n),
                targets,
            )[i],
    decreases names.len(),
{
    if n == names.len() {
        assert(names.take(n) =~= names);
    } else {
        lemma_among_prefix(names.drop_last(), targets, n);
        assert(names.drop_last().take(n) =~= names.take(n));
    }
}

/// BR-8. The targets grouped by account stand in the accounts' order.
proof fn lemma_grouped_places(
    targets: Seq<Target>,
    accounts: Seq<AcctRef>,
    i: int,
    j: int,
    m: int,
    n: int,
)
    requires
        accounts.no_duplicates(),
        0 <= i <= j < spec_grouped(targets, accounts).len(),
        0 <= m < accounts.len(),
        0 <= n < accounts.len(),
        spec_grouped(targets, accounts)[i].account == accounts[m],
        spec_grouped(targets, accounts)[j].account == accounts[n],
    ensures
        m <= n,
    decreases accounts.len(),
{
    let front = accounts.drop_last();
    let before = spec_grouped(targets, front);
    if j < before.len() {
        lemma_grouped(targets, front);
        assert(before.contains(before[i]) && before.contains(before[j]));
        lemma_grouped_places(targets, front, i, j, m, n);
    }
}

/// BR-6. More names of one account add that account, once.
proof fn lemma_among_run(
    names: Seq<AcctRef>,
    more: Seq<AcctRef>,
    account: AcctRef,
    targets: Seq<Target>,
)
    requires
        more.len() > 0,
        forall|i: int| 0 <= i < more.len() ==> #[trigger] more[i] == account,
        spec_of(targets, account).len() > 0,
        !spec_accounts_among(names, targets).contains(account),
    ensures
        spec_accounts_among(names + more, targets) == spec_accounts_among(names, targets).push(
            account,
        ),
    decreases more.len(),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    let front = more.drop_last();
    assert((names + more).drop_last() =~= names + front);
    if front.len() > 0 {
        lemma_among_run(names, front, account, targets);
    }
}

/// BR-6. The accounts of the targets grouped by the first `n` accounts are
/// those, in their order.
proof fn lemma_grouped_accounts(
    selected: Seq<Target>,
    accounts: Seq<AcctRef>,
    order: Seq<Target>,
    n: int,
)
    requires
        0 <= n <= accounts.len(),
        accounts.no_duplicates(),
        order == spec_grouped(selected, accounts),
        forall|i: int|
            0 <= i < accounts.len() ==> spec_of(selected, #[trigger] accounts[i]).len() > 0
                && spec_of(order, accounts[i]).len() > 0,
    ensures
        spec_accounts_among(
            spec_grouped(selected, accounts.take(n)).map_values(|target: Target| target.account),
            order,
        ) == accounts.take(n),
    decreases n,
{
    let own = |target: Target| target.account;
    if n > 0 {
        lemma_grouped_accounts(selected, accounts, order, n - 1);
        let account = accounts[n - 1];
        let before = spec_grouped(selected, accounts.take(n - 1));
        let next = spec_of(selected, account);
        assert(accounts.take(n).drop_last() =~= accounts.take(n - 1));
        assert((before + next).map_values(own) =~= before.map_values(own) + next.map_values(own));
        lemma_among_run(before.map_values(own), next.map_values(own), account, order);
    }
}

/// BR-6. An account has a target in a plan's order where it has one among the
/// targets grouped.
proof fn lemma_grouped_has(selected: Seq<Target>, accounts: Seq<AcctRef>, i: int)
    requires
        0 <= i < accounts.len(),
        spec_of(selected, accounts[i]).len() > 0,
    ensures
        spec_of(spec_grouped(selected, accounts), accounts[i]).len() > 0,
    decreases accounts.len(),
{
    let front = accounts.drop_last();
    let last = accounts.last();
    let before = spec_grouped(selected, front);
    let own = spec_of(selected, last);
    let all = spec_grouped(selected, accounts);
    lemma_of(all, accounts[i]);
    if i < front.len() {
        lemma_grouped_has(selected, front, i);
        lemma_of(before, accounts[i]);
    } else {
        assert(all[before.len() as int] == own[0]);
    }
}

/// BR-8. Where the account of a grouped target stands among the accounts.
proof fn lemma_grouped_from(targets: Seq<Target>, accounts: Seq<AcctRef>, i: int) -> (place: int)
    requires
        0 <= i < spec_grouped(targets, accounts).len(),
    ensures
        0 <= place < accounts.len(),
        accounts[place] == spec_grouped(targets, accounts)[i].account,
    decreases accounts.len(),
{
    let front = accounts.drop_last();
    let before = spec_grouped(targets, front);
    if i < before.len() {
        let place = lemma_grouped_from(targets, front, i);
        place
    } else {
        accounts.len() - 1
    }
}

/// The list of BR-2's values for a parent.
spec fn spec_a_parent(a: AcctRef, b: AcctRef) -> Seq<Listed> {
    seq![
        open_to(main_of(a, 1)),
        open_to(main_of(b, 1)),
        open_to(main_of(b, 3)),
        shut_to(main_of(b, 4)),
        open_to(main_of(b, 3)),
    ]
}

/// What the list of BR-2's values offers.
proof fn lemma_a_parent_offers(a: AcctRef, b: AcctRef)
    requires
        a != b,
    ensures
        ({
            let listed = spec_a_parent(a, b);
            &&& listed.len() == 5
            &&& listed[0]@.target == main_of(a, 1)
            &&& listed[1]@.target == main_of(b, 1)
            &&& listed[2]@.target == main_of(b, 3)
            &&& listed[3]@.target == main_of(b, 4)
            &&& listed[4]@.target == main_of(b, 3)
            &&& spec_offers(listed, main_of(a, 1))
            &&& spec_offers(listed, main_of(b, 1))
            &&& spec_offers(listed, main_of(b, 3))
            &&& !spec_offers(listed, main_of(b, 4))
        }),
{
}

/// BR-2's values for a parent that is partly checked: its toggle.
proof fn lemma_a_parent_partly(a: AcctRef, b: AcctRef)
    requires
        a != b,
    ensures
        ({
            let held = seq![main_of(a, 1)];
            let listed = spec_a_parent(a, b);
            &&& spec_checks(held, listed) is Some
            &&& spec_toggled_all(held, listed, b, seq![a, b]) == seq![main_of(a, 1), main_of(b, 3)]
            &&& spec_left(held, listed).len() == 1
        }),
{
    hide(spec_a_parent);
    hide(spec_offers);
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    lemma_a_parent_offers(a, b);
    reveal_with_fuel(spec_added_first, 6);
    reveal_with_fuel(spec_left_first, 6);
}

/// BR-2's values for a parent under which nothing more could be checked: its
/// toggle.
proof fn lemma_a_parent_whole(a: AcctRef, b: AcctRef)
    requires
        a != b,
    ensures
        ({
            let more = seq![main_of(a, 1), main_of(b, 3)];
            let listed = spec_a_parent(a, b);
            &&& spec_checks(more, listed) is All
            &&& spec_toggled_all(more, listed, b, seq![a, b]) == Seq::<Target>::empty()
        }),
{
    hide(spec_a_parent);
    hide(spec_offers);
    lemma_a_parent_offers(a, b);
    reveal_with_fuel(Seq::filter, 3);
}

/// The main timeline of a room, for the lemmas in values.
pub open spec fn main_of(account: AcctRef, room: u64) -> Target {
    Target { account, room, thread: None }
}

/// A thread of a room, for the lemmas in values.
pub open spec fn thread_of(account: AcctRef, room: u64, root: u64) -> Target {
    Target { account, room, thread: Some(root) }
}

/// A target that can receive, for the lemmas in values.
pub closed spec fn open_to(target: Target) -> Listed {
    Listed { target, barred: None }
}

/// A target that cannot, for the lemmas in values.
pub closed spec fn shut_to(target: Target) -> Listed {
    Listed { target, barred: Some(Barred::Offline) }
}

/// BR-1, in values: group 1 shows room 1 and has a thread of it and a panel
/// that is no timeline behind; group 2 is on screen and shows the same room 1
/// through the same account, with room 2 behind; group 3 is in a hidden dock,
/// with room 3 active. The group's targets include the tabs behind, what is
/// shown leaves out the hidden dock and the tabs behind, and room 1 is there
/// once.
pub proof fn lemma_br1_relations_in_values(a: AcctRef, b: AcctRef)
    ensures
        ({
            let panels = seq![
                PanelAt { group: 1, active: false, shown: true, target: None },
                PanelAt { group: 1, active: false, shown: true, target: Some(thread_of(a, 1, 7)) },
                PanelAt { group: 1, active: true, shown: true, target: Some(main_of(a, 1)) },
                PanelAt { group: 2, active: true, shown: true, target: Some(main_of(a, 1)) },
                PanelAt { group: 2, active: false, shown: true, target: Some(main_of(b, 2)) },
                PanelAt { group: 3, active: true, shown: false, target: Some(main_of(b, 3)) },
            ];
            let group = Relations { group: true, shown: false, open: false };
            let shown = Relations { group: false, shown: true, open: false };
            let open = Relations { group: false, shown: false, open: true };
            let both = Relations { group: true, shown: true, open: false };
            &&& spec_relation_targets(panels, 1, group) == seq![thread_of(a, 1, 7), main_of(a, 1)]
            &&& spec_relation_targets(panels, 2, group) == seq![main_of(a, 1), main_of(b, 2)]
            &&& spec_relation_targets(panels, 3, group) == seq![main_of(b, 3)]
            &&& spec_relation_targets(panels, 2, shown) == seq![main_of(a, 1)]
            &&& spec_relation_targets(panels, 1, open) == seq![
                thread_of(a, 1, 7),
                main_of(a, 1),
                main_of(b, 2),
                main_of(b, 3),
            ]
            &&& spec_relation_targets(panels, 3, both) == seq![main_of(a, 1), main_of(b, 3)]
        }),
{
    reveal_with_fuel(spec_relation_targets, 7);
    let panels = seq![
        PanelAt { group: 1, active: false, shown: true, target: None },
        PanelAt { group: 1, active: false, shown: true, target: Some(thread_of(a, 1, 7)) },
        PanelAt { group: 1, active: true, shown: true, target: Some(main_of(a, 1)) },
        PanelAt { group: 2, active: true, shown: true, target: Some(main_of(a, 1)) },
        PanelAt { group: 2, active: false, shown: true, target: Some(main_of(b, 2)) },
        PanelAt { group: 3, active: true, shown: false, target: Some(main_of(b, 3)) },
    ];
    let group = Relations { group: true, shown: false, open: false };
    let shown = Relations { group: false, shown: true, open: false };
    let open = Relations { group: false, shown: false, open: true };
    let both = Relations { group: true, shown: true, open: false };
    assert(spec_relation_targets(panels, 1, group) =~= seq![thread_of(a, 1, 7), main_of(a, 1)]);
    assert(spec_relation_targets(panels, 2, group) =~= seq![main_of(a, 1), main_of(b, 2)]);
    assert(spec_relation_targets(panels, 3, group) =~= seq![main_of(b, 3)]);
    assert(spec_relation_targets(panels, 2, shown) =~= seq![main_of(a, 1)]);
}

/// BR-3, in values, for a list that gives a target two answers, in either order:
/// room 1 through `a` both can and cannot receive, and can through `b`.
///
/// It is not offered through `a`, so the room goes through `b` though the
/// composer is `a`'s; a list of the two answers alone adds nothing; a room held
/// through `b` is not counted as left; and one held through `a` is `All`, since
/// nothing more could be checked.
pub proof fn lemma_br3_two_answers_in_values(a: AcctRef, b: AcctRef)
    requires
        a != b,
    ensures
        ({
            let none = Seq::<Target>::empty();
            let can = open_to(main_of(a, 1));
            let cannot = shut_to(main_of(a, 1));
            let other = open_to(main_of(b, 1));
            let rail = seq![a, b];
            &&& !spec_offers(seq![can, cannot, other], main_of(a, 1))
            &&& !spec_offers(seq![cannot, can, other], main_of(a, 1))
            &&& spec_offers(seq![can, cannot, other], main_of(b, 1))
            &&& !spec_offers(seq![can, cannot, other], main_of(b, 2))
            &&& spec_offers(seq![can, can], main_of(a, 1))
            &&& spec_added(none, seq![can, cannot, other], a, rail) == seq![main_of(b, 1)]
            &&& spec_added(none, seq![cannot, can, other], a, rail) == seq![main_of(b, 1)]
            &&& spec_toggled_all(none, seq![can, cannot], a, rail) == none
            &&& spec_toggled_all(none, seq![cannot, can], a, rail) == none
            &&& spec_left(seq![main_of(b, 1)], seq![can, cannot]).len() == 0
            &&& spec_checks(seq![main_of(a, 1)], seq![can, cannot]) is All
        }),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;
    broadcast use vstd::seq_lib::lemma_seq_empty_contains_nothing;

    reveal_with_fuel(spec_added_first, 4);
    reveal_with_fuel(spec_left_first, 3);
    reveal(Seq::filter);
    let none = Seq::<Target>::empty();
    let can = open_to(main_of(a, 1));
    let cannot = shut_to(main_of(a, 1));
    let other = open_to(main_of(b, 1));
    let rail = seq![a, b];
    let one = seq![can, cannot, other];
    let two = seq![cannot, can, other];
    let pair = seq![can, cannot];
    let back = seq![cannot, can];
    assert(one[1]@ == cannot@ && one[2]@ == other@ && one[0]@ == can@);
    assert(two[0]@ == cannot@ && two[2]@ == other@ && two[1]@ == can@);
    assert(pair[1]@ == cannot@ && pair[0]@ == can@);
    assert(back[0]@ == cannot@ && back[1]@ == can@);
    assert(!spec_offers(two, main_of(a, 1)));
    assert(!spec_offers(pair, main_of(a, 1)));
    assert(spec_offers(one, main_of(b, 1)));
    assert(spec_offers(two, main_of(b, 1)));
    let same = seq![can, can];
    assert(spec_offers(same, main_of(a, 1)));
    assert(!spec_offers_room(one, 1, a));
    assert(!spec_offers_room(two, 1, a));
    lemma_goes_through(one, a, rail, 1, 2);
    lemma_goes_through(two, a, rail, 1, 2);
    let held = seq![main_of(a, 1)];
}

/// BR-2 and BR-5, in values, for a leaf. Checked are room 1, a thread of it and
/// room 2, through one account. Its own leaf unchecks room 1 alone. The leaf of
/// room 1 through another account takes the room over, thread and all. A thread
/// of room 2 through the same account is added. A leaf that cannot receive
/// changes nothing, and is still unchecked when it was checked.
pub proof fn lemma_br2_a_leaf_in_values(a: AcctRef, b: AcctRef)
    requires
        a != b,
    ensures
        ({
            let held = seq![main_of(a, 1), thread_of(a, 1, 7), main_of(a, 2)];
            &&& spec_toggled_one(held, open_to(main_of(a, 1))) == seq![
                thread_of(a, 1, 7),
                main_of(a, 2),
            ]
            &&& spec_toggled_one(held, open_to(main_of(b, 1))) == seq![main_of(a, 2), main_of(b, 1)]
            &&& spec_toggled_one(held, open_to(thread_of(b, 1, 7))) == seq![
                main_of(a, 2),
                thread_of(b, 1, 7),
            ]
            &&& spec_toggled_one(held, open_to(thread_of(a, 2, 9))) == seq![
                main_of(a, 1),
                thread_of(a, 1, 7),
                main_of(a, 2),
                thread_of(a, 2, 9),
            ]
            &&& spec_toggled_one(held, shut_to(main_of(b, 1))) == held
            &&& spec_toggled_one(held, shut_to(main_of(a, 2))) == seq![
                main_of(a, 1),
                thread_of(a, 1, 7),
            ]
        }),
{
    reveal_with_fuel(Seq::filter, 4);
}

/// The second part of [`lemma_br2_a_parent_in_values`]: the parent whose one room
/// is checked through another account.
proof fn lemma_a_parent_elsewhere(a: AcctRef, b: AcctRef)
    requires
        a != b,
    ensures
        ({
            let held = seq![main_of(a, 1)];
            let other = seq![open_to(main_of(b, 1))];
            &&& spec_checks(held, other) is None
            &&& spec_toggled_all(held, other, b, seq![a, b]) == held
            &&& spec_left(held, other).len() == 1
            &&& spec_toggled_one(held, open_to(main_of(b, 1))) == seq![main_of(b, 1)]
        }),
{
    let held = seq![main_of(a, 1)];
    let other = seq![open_to(main_of(b, 1))];
    assert(held[0] == main_of(a, 1));
    assert(other[0]@ == open_to(main_of(b, 1))@);
    assert(spec_offers(other, main_of(b, 1)));
    assert(!spec_any_free(held, other));
    assert(!spec_lists(other, main_of(a, 1)));
    reveal_with_fuel(Seq::filter, 2);
    reveal_with_fuel(spec_left_first, 2);
    assert(spec_toggled_all(held, other, b, seq![a, b]) =~= held);
    assert(spec_toggled_one(held, open_to(main_of(b, 1))) =~= seq![main_of(b, 1)]);
}

/// The third part of [`lemma_br2_a_parent_in_values`]: a parent with nothing under
/// it, with nothing that can receive, and with its one target checked.
proof fn lemma_a_parent_plain(a: AcctRef)
    ensures
        spec_checks(seq![main_of(a, 1)], Seq::empty()) is None,
        spec_checks(Seq::empty(), seq![shut_to(main_of(a, 1))]) is None,
        spec_checks(
            seq![main_of(a, 1)],
            seq![open_to(main_of(a, 1)), shut_to(main_of(a, 2))],
        ) is All,
{
    let held = seq![main_of(a, 1)];
    let two = seq![open_to(main_of(a, 1)), shut_to(main_of(a, 2))];
    assert(held[0] == main_of(a, 1));
    assert(two[0]@ == open_to(main_of(a, 1))@ && two[1]@ == shut_to(main_of(a, 2))@);
    assert(held.contains(two[0]@.target));
    assert(!spec_offers(two, main_of(a, 2)));
    assert(!spec_any_free(held, two));
}

/// BR-2, BR-4 and BR-5, in values, for a parent. Checked is room 1 through `a`.
/// Under the parent are room 1 through both accounts, room 3 through `b`, twice,
/// and room 4 through `b`, which cannot receive.
///
/// The parent is partly checked, and its toggle adds room 3 alone and leaves one
/// room with its account. Then it is checked, though room 1 through `b` and room
/// 4 are not, and its toggle unchecks both rooms. A parent with only room 1
/// through `b` under it, which could not be checked without moving the room, is
/// unchecked, and its toggle changes nothing, where the leaf's moves the room.
pub proof fn lemma_br2_a_parent_in_values(a: AcctRef, b: AcctRef)
    requires
        a != b,
    ensures
        ({
            let rail = seq![a, b];
            let held = seq![main_of(a, 1)];
            let listed = seq![
                open_to(main_of(a, 1)),
                open_to(main_of(b, 1)),
                open_to(main_of(b, 3)),
                shut_to(main_of(b, 4)),
                open_to(main_of(b, 3)),
            ];
            let more = seq![main_of(a, 1), main_of(b, 3)];
            &&& spec_checks(held, listed) is Some
            &&& spec_toggled_all(held, listed, b, rail) == more
            &&& spec_left(held, listed).len() == 1
            &&& spec_checks(more, listed) is All
            &&& spec_toggled_all(more, listed, b, rail) == Seq::<Target>::empty()
        }),
        ({
            let held = seq![main_of(a, 1)];
            let other = seq![open_to(main_of(b, 1))];
            &&& spec_checks(held, other) is None
            &&& spec_toggled_all(held, other, b, seq![a, b]) == held
            &&& spec_left(held, other).len() == 1
            &&& spec_toggled_one(held, open_to(main_of(b, 1))) == seq![main_of(b, 1)]
        }),
        // A parent with nothing under it, or nothing that can receive.
        spec_checks(seq![main_of(a, 1)], Seq::empty()) is None,
        spec_checks(Seq::empty(), seq![shut_to(main_of(a, 1))]) is None,
        // A parent whose one target that can receive is checked.
        spec_checks(
            seq![main_of(a, 1)],
            seq![open_to(main_of(a, 1)), shut_to(main_of(a, 2))],
        ) is All,
{
    hide(spec_checks);
    hide(spec_toggled_all);
    hide(spec_toggled_one);
    hide(spec_left);
    lemma_a_parent_partly(a, b);
    lemma_a_parent_whole(a, b);
    lemma_a_parent_elsewhere(a, b);
    lemma_a_parent_plain(a);
}

/// BR-5, in values, for a list that offers rooms through several accounts, on an
/// empty selection. Room 1 is offered through `b` and `a`, with a thread of it
/// through `a`; room 2 through `c` and `b`.
///
/// Room 1 goes through `a`, thread and all, when the composer is `a`'s, whatever
/// the rail says; and otherwise through `b`, the first of the two in the rail,
/// without `a`'s thread. A composer's account that cannot send there does not
/// count. Of accounts the rail does not name, the first the list names is taken.
pub proof fn lemma_br5_ties_in_values(a: AcctRef, b: AcctRef, c: AcctRef)
    requires
        a != b,
        b != c,
        a != c,
    ensures
        ({
            let none = Seq::<Target>::empty();
            let listed = seq![
                open_to(main_of(b, 1)),
                open_to(main_of(a, 1)),
                open_to(main_of(c, 2)),
                open_to(main_of(b, 2)),
                open_to(thread_of(a, 1, 7)),
            ];
            &&& spec_added(none, listed, a, seq![b, c, a]) == seq![
                main_of(a, 1),
                main_of(b, 2),
                thread_of(a, 1, 7),
            ]
            &&& spec_added(none, listed, c, seq![b, a, c]) == seq![main_of(b, 1), main_of(c, 2)]
            &&& spec_added(none, listed, c, seq![c]) == seq![main_of(b, 1), main_of(c, 2)]
            &&& spec_added(
                none,
                seq![shut_to(main_of(a, 1)), open_to(main_of(b, 1))],
                a,
                seq![a, b],
            ) == seq![main_of(b, 1)]
        }),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;
    broadcast use vstd::seq_lib::lemma_seq_empty_contains_nothing;

    reveal_with_fuel(spec_added_first, 6);
    let none = Seq::<Target>::empty();
    let listed = seq![
        open_to(main_of(b, 1)),
        open_to(main_of(a, 1)),
        open_to(main_of(c, 2)),
        open_to(main_of(b, 2)),
        open_to(thread_of(a, 1, 7)),
    ];
    assert(listed[0]@ == open_to(main_of(b, 1))@);
    assert(listed[1]@ == open_to(main_of(a, 1))@);
    assert(listed[2]@ == open_to(main_of(c, 2))@);
    assert(listed[3]@ == open_to(main_of(b, 2))@);
    assert(listed[4]@ == open_to(thread_of(a, 1, 7))@);
    assert forall|i: int| 0 <= i < 5 implies spec_offers(
        listed,
        (#[trigger] listed[i])@.target,
    ) by {}
    assert(spec_offers_room(listed, 1, a)) by {
        assert(spec_offers(listed, listed[1]@.target));
    }
    assert(spec_offers_room(listed, 1, b)) by {}
    assert(!spec_offers_room(listed, 1, c));
    assert(!spec_offers_room(listed, 2, a));
    assert(spec_offers_room(listed, 2, c)) by {
        assert(spec_offers(listed, listed[2]@.target));
    }
    let bca = seq![b, c, a];
    let bac = seq![b, a, c];
    let only = seq![c];
    assert(bca[0] == b && bac[0] == b && only[0] == c);
    lemma_goes_through(listed, a, bca, 2, 1);
    lemma_goes_through(listed, c, bac, 1, 1);
    assert(spec_preferred(listed, c, only, 1) == c);
    assert(spec_preferred(listed, c, only, 2) == b);
    lemma_goes_through(listed, c, only, 1, 2);
    let two = seq![shut_to(main_of(a, 1)), open_to(main_of(b, 1))];
    let ab = seq![a, b];
    lemma_goes_through(two, a, ab, 1, 2);
}

/// BR-5. A room that is held goes through the account that holds it, whoever's
/// composer it is and whatever the rail says: a target of the room through
/// another account is never added, and one through that account is.
pub proof fn lemma_br5_a_held_room_keeps_its_account(
    held: Seq<Target>,
    listed: Seq<Listed>,
    composer: AcctRef,
    rail: Seq<AcctRef>,
    k: int,
    i: int,
)
    requires
        spec_one_account_a_room(held),
        0 <= k < held.len(),
        0 <= i < listed.len(),
        spec_unbarred(listed, listed[i]@.target),
        held[k].room == listed[i]@.target.room,
        !held.contains(listed[i]@.target),
    ensures
        spec_added(held, listed, composer, rail).contains(listed[i]@.target) <==> held[k].account
            == listed[i]@.target.account,
{
    lemma_added(held, listed, composer, rail);
}

/// BR-5. A room that is not held goes through the composer's account when the
/// list offers it there, and otherwise through no account while an earlier one
/// of the rail offers it.
pub proof fn lemma_br5_the_composers_account_then_the_rail(
    held: Seq<Target>,
    listed: Seq<Listed>,
    composer: AcctRef,
    rail: Seq<AcctRef>,
    i: int,
    j: int,
)
    requires
        0 <= i < listed.len(),
        0 <= j < listed.len(),
        spec_unbarred(listed, listed[i]@.target),
        spec_unbarred(listed, listed[j]@.target),
        listed[i]@.target.room == listed[j]@.target.room,
        listed[i]@.target.account != listed[j]@.target.account,
        forall|k: int| 0 <= k < held.len() ==> (#[trigger] held[k]).room != listed[i]@.target.room,
    ensures
// The composer's.

        listed[i]@.target.account == composer ==> {
            &&& spec_added(held, listed, composer, rail).contains(listed[i]@.target)
            &&& !spec_added(held, listed, composer, rail).contains(listed[j]@.target)
        },
        // The rail's: `i`'s account stands before every place of `j`'s.
        listed[j]@.target.account != composer && (exists|r: int|
            {
                &&& 0 <= r < rail.len()
                &&& (#[trigger] rail[r]) == listed[i]@.target.account
                &&& forall|q: int| 0 <= q < r ==> (#[trigger] rail[q]) != listed[j]@.target.account
            }) ==> !spec_added(held, listed, composer, rail).contains(listed[j]@.target),
{
    let room = listed[i]@.target.room;
    let own = listed[i]@.target.account;
    let other = listed[j]@.target.account;
    lemma_added(held, listed, composer, rail);
    if other != composer && exists|r: int|
        {
            &&& 0 <= r < rail.len()
            &&& (#[trigger] rail[r]) == own
            &&& forall|q: int| 0 <= q < r ==> (#[trigger] rail[q]) != other
        } {
        let r = choose|r: int|
            {
                &&& 0 <= r < rail.len()
                &&& (#[trigger] rail[r]) == own
                &&& forall|q: int| 0 <= q < r ==> (#[trigger] rail[q]) != other
            };
        let place = lemma_goes_somewhere(listed, composer, rail, room, 0);
        assert(spec_preferred(listed, composer, rail, r + 1) == own);
    }
}

/// BR-5. The rooms left with their account are exactly those the list offers
/// through another one, each counted once.
pub proof fn lemma_br5_the_rooms_left(held: Seq<Target>, listed: Seq<Listed>)
    requires
        spec_one_account_a_room(held),
    ensures
        spec_left(held, listed).no_duplicates(),
        forall|room: u64| #[trigger]
            spec_left(held, listed).contains(room) <==> exists|i: int, k: int|
                #![trigger listed[i], held[k]]
                {
                    &&& 0 <= i < listed.len() && 0 <= k < held.len()
                    &&& spec_unbarred(listed, listed[i]@.target)
                    &&& listed[i]@.target.room == room && held[k].room == room
                    &&& listed[i]@.target.account != held[k].account
                },
{
    lemma_left_first(held, listed, listed.len() as int);
}

/// BR-6, in values. After the picker, one account whose targets all go quietly
/// is not asked about, whatever the setting; two are, unless the setting allows
/// it, also when it could not be read. After a flag, the composer's account
/// alone is not asked about, and another alone is, unless the setting allows it.
/// A target that asks for itself is asked about in each case. A room and a
/// thread of it through one account are not two accounts.
pub proof fn lemma_br6_asking_in_values(a: AcctRef, b: AcctRef)
    requires
        a != b,
    ensures
        ({
            let one = seq![main_of(a, 1), thread_of(a, 1, 7), main_of(a, 2)];
            let two = seq![main_of(a, 1), main_of(b, 2)];
            let picker = Option::<AcctRef>::None;
            let ask = Some(ConfirmAccounts::Ask);
            let allow = Some(ConfirmAccounts::Allow);
            &&& !spec_asks(one, picker, ask, one)
            &&& !spec_asks(one, picker, None, one)
            &&& !spec_asks(one, picker, allow, one)
            &&& spec_asks(two, picker, ask, two)
            &&& spec_asks(two, picker, None, two)
            &&& !spec_asks(two, picker, allow, two)
            &&& !spec_asks(one, Some(a), ask, one)
            &&& !spec_asks(one, Some(a), None, one)
            &&& spec_asks(one, Some(b), ask, one)
            &&& spec_asks(one, Some(b), None, one)
            &&& !spec_asks(one, Some(b), allow, one)
            &&& spec_asks(two, Some(a), ask, two)
            &&& spec_asks(two, Some(b), ask, two)
            &&& !spec_asks(two, Some(a), allow, two)
            &&& spec_asks(one, picker, allow, seq![main_of(a, 1), main_of(a, 2)])
            &&& spec_asks(two, picker, allow, seq![main_of(a, 1)])
            &&& spec_asks(one, Some(a), ask, Seq::empty())
            &&& spec_asks(one, Some(b), allow, Seq::empty())
        }),
{
}

/// BR-6, in values. Checked are room 1 and a thread of it through `b`, room 3
/// through `a` and room 2 through `b`. The shares name `a` with one target and
/// then `b` with three, since a thread is a target of its own; an account of the
/// rail with nothing checked is not named.
pub proof fn lemma_br6_shares_in_values(shares: Seq<Share>, a: AcctRef, b: AcctRef, c: AcctRef)
    requires
        a != b,
        b != c,
        a != c,
        spec_shares(
            shares,
            seq![main_of(b, 1), thread_of(b, 1, 7), main_of(a, 3), main_of(b, 2)],
            seq![c, a, b],
        ),
    ensures
        shares == seq![Share { account: a, targets: 1 }, Share { account: b, targets: 3 }],
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    let targets = seq![main_of(b, 1), thread_of(b, 1, 7), main_of(a, 3), main_of(b, 2)];
    let rail = seq![c, a, b];
    let names = rail + targets.map_values(|target: Target| target.account);
    reveal_with_fuel(Seq::filter, 5);
    assert(spec_of(targets, b).len() == 3);
    reveal_with_fuel(spec_accounts_among, 8);
    assert(spec_accounts(targets, rail) =~= seq![a, b]);
    let accounts = shares.map_values(|share: Share| share.account);
    assert(accounts[0] == shares[0].account && accounts[1] == shares[1].account);
}

/// BR-6. A question names a plan's accounts in the rail's order though it is
/// not given the rail: the plan's own order holds it.
pub proof fn lemma_br6_a_plan_names_its_accounts_in_order(selected: Seq<Target>, rail: Seq<AcctRef>)
    ensures
        spec_accounts(spec_plan_order(selected, rail), Seq::empty()) == spec_accounts(
            selected,
            rail,
        ),
{
    let accounts = spec_accounts(selected, rail);
    let order = spec_plan_order(selected, rail);
    lemma_accounts(selected, rail);
    assert forall|i: int| 0 <= i < accounts.len() implies spec_of(
        selected,
        #[trigger] accounts[i],
    ).len() > 0 && spec_of(order, accounts[i]).len() > 0 by {
        assert(accounts.contains(accounts[i]));
        lemma_of(selected, accounts[i]);
        lemma_grouped_has(selected, accounts, i);
    }
    lemma_grouped_accounts(selected, accounts, order, accounts.len() as int);
    assert(accounts.take(accounts.len() as int) =~= accounts);
}

/// BR-8, in values. Checked in turn were room 1 through `b`, room 2 through
/// `a`, room 3 through `b` and a thread of room 2 through `a`. The rail's order
/// puts `a`'s two first, in the order they were checked. The summary line of a
/// selection names an account the rail lacks after those it has; a plan of that
/// selection is refused.
pub proof fn lemma_br8_an_order_in_values(a: AcctRef, b: AcctRef, c: AcctRef)
    requires
        a != b,
        b != c,
        a != c,
    ensures
        ({
            let checked = seq![main_of(b, 1), main_of(a, 2), main_of(b, 3), thread_of(a, 2, 7)];
            let a_first = seq![main_of(a, 2), thread_of(a, 2, 7), main_of(b, 1), main_of(b, 3)];
            let b_first = seq![main_of(b, 1), main_of(b, 3), main_of(a, 2), thread_of(a, 2, 7)];
            &&& spec_plan_order(checked, seq![c, a, b]) == a_first
            &&& spec_plan_order(checked, seq![b, a]) == b_first
            &&& spec_accounts(checked, seq![c, a, b, a]) == seq![a, b]
            &&& spec_accounts(checked, seq![a]) == seq![a, b]
            &&& spec_of_profile(checked, seq![c, a, b])
            &&& !spec_of_profile(checked, seq![c, a])
            &&& !spec_of_profile(checked, Seq::empty())
        }),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;
    broadcast use vstd::seq_lib::lemma_seq_empty_contains_nothing;

    let checked = seq![main_of(b, 1), main_of(a, 2), main_of(b, 3), thread_of(a, 2, 7)];
    let a_first = seq![main_of(a, 2), thread_of(a, 2, 7), main_of(b, 1), main_of(b, 3)];
    let b_first = seq![main_of(b, 1), main_of(b, 3), main_of(a, 2), thread_of(a, 2, 7)];
    reveal_with_fuel(Seq::filter, 5);
    let of_a = spec_of(checked, a);
    let of_b = spec_of(checked, b);
    assert(of_a =~= seq![main_of(a, 2), thread_of(a, 2, 7)]);
    assert(of_b =~= seq![main_of(b, 1), main_of(b, 3)]);
    assert(spec_of(checked, c).len() == 0);
    let own = checked.map_values(|target: Target| target.account);
    assert(own =~= seq![b, a, b, a]);
    reveal_with_fuel(spec_accounts_among, 9);
    reveal_with_fuel(spec_grouped, 3);
    let ab = seq![a, b];
    let ba = seq![b, a];
    assert(seq![c, a, b] + own =~= seq![c, a, b, b, a, b, a]);
    assert(spec_accounts(checked, seq![c, a, b]) =~= ab);
    assert(seq![b, a] + own =~= seq![b, a, b, a, b, a]);
    assert(spec_accounts(checked, seq![b, a]) =~= ba);
    assert(seq![c, a, b, a] + own =~= seq![c, a, b, a, b, a, b, a]);
    assert(spec_accounts(checked, seq![c, a, b, a]) =~= ab);
    assert(spec_accounts(checked, seq![a]) =~= ab);
    assert(ab.drop_last() =~= seq![a] && ab.last() == b);
    assert(ba.drop_last() =~= seq![b] && ba.last() == a);
    assert(spec_plan_order(checked, seq![b, a]) =~= b_first);
    let cab = seq![c, a, b];
    assert(checked[0].account == b);
}

/// BR-8. In a plan every target of an account the rail names first comes before
/// every target of one it names later or not at all.
pub proof fn lemma_br8_the_rails_order(
    selected: Seq<Target>,
    rail: Seq<AcctRef>,
    i: int,
    j: int,
    r: int,
)
    requires
        0 <= i < spec_plan_order(selected, rail).len(),
        0 <= j < spec_plan_order(selected, rail).len(),
        0 <= r < rail.len(),
        rail[r] == spec_plan_order(selected, rail)[i].account,
        forall|q: int|
            0 <= q <= r ==> (#[trigger] rail[q]) != spec_plan_order(selected, rail)[j].account,
    ensures
        i < j,
{
    let accounts = spec_accounts(selected, rail);
    let own = selected.map_values(|target: Target| target.account);
    let names = rail + own;
    let first = names.take(r + 1);
    let early = spec_accounts_among(first, selected);
    lemma_accounts(selected, rail);
    lemma_among_prefix(names, selected, r + 1);
    lemma_accounts_among(first, selected);
    let m = lemma_grouped_from(selected, accounts, i);
    let n = lemma_grouped_from(selected, accounts, j);
    assert(accounts.contains(accounts[m]));
    lemma_of(selected, rail[r]);
    assert(early.contains(rail[r]));
    let p = choose|p: int| 0 <= p < early.len() && early[p] == rail[r];
    assert(accounts[p] == early[p]);
    if n < early.len() {
        assert(early.contains(early[n]));
    }
    if j <= i {
        lemma_grouped_places(selected, accounts, j, i, n, m);
    }
}

/// BR-9 to BR-11, in values: a run over rooms 1 and 2 of one account and room 3
/// of another. Rooms 1 and 3 start. Room 1's end starts room 2; its end heard
/// again, or room 2's before it started, changes nothing. Room 3's failure
/// starts nothing. Stopped at the start, room 1's end starts nothing, and room 2
/// is never reached.
pub proof fn lemma_br9_a_run_in_values(a: AcctRef, b: AcctRef)
    requires
        a != b,
    ensures
        ({
            let start = spec_started(seq![main_of(a, 1), main_of(a, 2), main_of(b, 3)], true);
            let one = spec_heard(start, Heard::Sent(main_of(a, 1)));
            let two = spec_heard(one, Heard::Failed(main_of(b, 3)));
            let end = spec_heard(two, Heard::Sent(main_of(a, 2)));
            let stopped = spec_heard(start, Heard::Stop);
            &&& start.states == seq![Progress::Sending, Progress::Waiting, Progress::Sending]
            &&& one.states == seq![Progress::Sent, Progress::Sending, Progress::Sending]
            &&& spec_heard(one, Heard::Failed(main_of(a, 1))).states == one.states
            &&& spec_heard(start, Heard::Sent(main_of(a, 2))).states == start.states
            &&& spec_heard(start, Heard::Sent(main_of(b, 1))).states == start.states
            &&& two.states == seq![Progress::Sent, Progress::Sending, Progress::Failed]
            &&& end.states == seq![Progress::Sent, Progress::Sent, Progress::Failed]
            &&& stopped.states == start.states
            &&& spec_heard(stopped, Heard::Sent(main_of(a, 1))).states == seq![
                Progress::Sent,
                Progress::Waiting,
                Progress::Sending,
            ]
            &&& spec_in_state(end, Progress::Sent, 3) == seq![main_of(a, 1), main_of(a, 2)]
            &&& spec_in_state(end, Progress::Failed, 3) == seq![main_of(b, 3)]
            &&& spec_in_state(end, Progress::Waiting, 3).len() == 0
        }),
{
    let targets = seq![main_of(a, 1), main_of(a, 2), main_of(b, 3)];
    let start = spec_started(targets, true);
    let one = spec_heard(start, Heard::Sent(main_of(a, 1)));
    let two = spec_heard(one, Heard::Failed(main_of(b, 3)));
    let stopped = spec_heard(start, Heard::Stop);
    assert(targets[0] == main_of(a, 1) && targets[1] == main_of(a, 2) && targets[2] == main_of(
        b,
        3,
    ));
    assert(!spec_first_of_account(targets, 1)) by {
        assert(targets[0].account == targets[1].account);
    }
    assert(spec_first_of_account(targets, 0));
    assert(start.targets == targets);
    assert(spec_sending(start, main_of(a, 1)));
    assert(one.states =~= seq![Progress::Sent, Progress::Sending, Progress::Sending]);
    assert(one.states[0] is Sent && one.states[1] is Sending && one.states[2] is Sending);
    assert(spec_heard(start, Heard::Sent(main_of(a, 2))).states =~= start.states);
    assert(!spec_sending(start, main_of(b, 1)));
    assert(stopped.targets[0] == main_of(a, 1));
    reveal_with_fuel(spec_in_state, 4);
}

/// The five targets of [`lemma_br17_a_held_run_in_values`].
spec fn spec_five(a: AcctRef, b: AcctRef) -> Seq<Target> {
    seq![main_of(a, 1), main_of(a, 2), main_of(a, 3), main_of(b, 4), main_of(b, 5)]
}

/// How a run over [`spec_five`] starts.
proof fn lemma_five_started(a: AcctRef, b: AcctRef)
    requires
        a != b,
    ensures
        spec_started(spec_five(a, b), true).states == seq![
            Progress::Sending,
            Progress::Waiting,
            Progress::Waiting,
            Progress::Sending,
            Progress::Waiting,
        ],
{
    let targets = spec_five(a, b);
    assert(spec_first_of_account(targets, 0));
    assert(!spec_first_of_account(targets, 1)) by {
        assert(targets[0].account == targets[1].account);
    }
    assert(!spec_first_of_account(targets, 2)) by {
        assert(targets[0].account == targets[2].account);
    }
    assert(spec_first_of_account(targets, 3));
    assert(!spec_first_of_account(targets, 4)) by {
        assert(targets[3].account == targets[4].account);
    }
    assert(spec_started(targets, true).states =~= seq![
        Progress::Sending,
        Progress::Waiting,
        Progress::Waiting,
        Progress::Sending,
        Progress::Waiting,
    ]);
}

/// Going on after the first account's send alone has ended.
proof fn lemma_five_go_on_early(a: AcctRef, b: AcctRef, one: RunModel)
    requires
        a != b,
        one.held,
        one.targets == spec_five(a, b),
        one.states == seq![
            Progress::Sent,
            Progress::Waiting,
            Progress::Waiting,
            Progress::Sending,
            Progress::Waiting,
        ],
        !one.stopped,
    ensures
        spec_went_on(one).states == seq![
            Progress::Sent,
            Progress::Sending,
            Progress::Waiting,
            Progress::Sending,
            Progress::Waiting,
        ],
        spec_asked_for(one, 5) == seq![main_of(a, 2)],
        spec_heard(spec_went_on(one), Heard::Sent(main_of(b, 4))).states[4] is Sending,
{
    let early = spec_went_on(one);
    assert(!spec_begins(one, 0) && spec_begins(one, 1) && !spec_begins(one, 3));
    assert(!spec_begins(one, 2)) by {
        assert(one.targets[1].account == one.targets[2].account && one.states[1] is Waiting);
    }
    assert(!spec_begins(one, 4)) by {
        assert(one.targets[3].account == one.targets[4].account);
    }
    assert(early.states =~= seq![
        Progress::Sent,
        Progress::Sending,
        Progress::Waiting,
        Progress::Sending,
        Progress::Waiting,
    ]);
    reveal_with_fuel(spec_asked_for, 6);
    assert(spec_asked_for(one, 5) =~= seq![main_of(a, 2)]);
    assert(early.targets[3] == main_of(b, 4) && early.states[3] is Sending);
    assert(spec_next_of(early, b, 4));
}

/// Going on after the sends of both accounts have ended.
proof fn lemma_five_go_on_late(a: AcctRef, b: AcctRef, both: RunModel)
    requires
        a != b,
        both.held,
        both.targets == spec_five(a, b),
        both.states == seq![
            Progress::Sent,
            Progress::Waiting,
            Progress::Waiting,
            Progress::Failed,
            Progress::Waiting,
        ],
    ensures
        spec_went_on(both).states == seq![
            Progress::Sent,
            Progress::Sending,
            Progress::Waiting,
            Progress::Failed,
            Progress::Sending,
        ],
        spec_asked_for(both, 5) == seq![main_of(a, 2), main_of(b, 5)],
{
    assert(!spec_begins(both, 0) && spec_begins(both, 1) && !spec_begins(both, 3) && spec_begins(
        both,
        4,
    ));
    assert(!spec_begins(both, 2)) by {
        assert(both.targets[1].account == both.targets[2].account && both.states[1] is Waiting);
    }
    assert(spec_went_on(both).states =~= seq![
        Progress::Sent,
        Progress::Sending,
        Progress::Waiting,
        Progress::Failed,
        Progress::Sending,
    ]);
    reveal_with_fuel(spec_asked_for, 6);
    assert(spec_asked_for(both, 5) =~= seq![main_of(a, 2), main_of(b, 5)]);
}

/// BR-16 to BR-18, in values: a run over rooms 1 to 3 of one account and 4 and 5
/// of another. Held while rooms 1 and 4 are being sent, it asks for nothing when
/// they end, and going on then asks for rooms 2 and 5. Going on after room 1
/// alone has ended asks for room 2, and room 4's end then for room 5. A second
/// hold changes nothing, nor does one after a stop; a stop ends the hold, and
/// going on after it does nothing.
pub proof fn lemma_br17_a_held_run_in_values(a: AcctRef, b: AcctRef)
    requires
        a != b,
    ensures
        ({
            let start = spec_started(
                seq![main_of(a, 1), main_of(a, 2), main_of(a, 3), main_of(b, 4), main_of(b, 5)],
                true,
            );
            let held = spec_heard(start, Heard::Hold);
            let one = spec_heard(held, Heard::Sent(main_of(a, 1)));
            let both = spec_heard(one, Heard::Failed(main_of(b, 4)));
            let early = spec_went_on(one);
            let stopped = spec_heard(both, Heard::Stop);
            &&& held.held && held.states == start.states
            &&& spec_heard(held, Heard::Hold) == held
            &&& one.held && one.states == seq![
                Progress::Sent,
                Progress::Waiting,
                Progress::Waiting,
                Progress::Sending,
                Progress::Waiting,
            ]
            &&& both.held && both.states == seq![
                Progress::Sent,
                Progress::Waiting,
                Progress::Waiting,
                Progress::Failed,
                Progress::Waiting,
            ]
            &&& spec_asked_for(both, 5) == seq![main_of(a, 2), main_of(b, 5)]
            &&& !spec_went_on(both).held && spec_went_on(both).states == seq![
                Progress::Sent,
                Progress::Sending,
                Progress::Waiting,
                Progress::Failed,
                Progress::Sending,
            ]
            &&& spec_asked_for(one, 5) == seq![main_of(a, 2)]
            &&& early.states == seq![
                Progress::Sent,
                Progress::Sending,
                Progress::Waiting,
                Progress::Sending,
                Progress::Waiting,
            ]
            &&& spec_heard(early, Heard::Sent(main_of(b, 4))).states[4] is Sending
            &&& stopped.stopped && !stopped.held && stopped.states == both.states
            &&& spec_heard(stopped, Heard::Hold) == stopped
            &&& spec_went_on(stopped) == stopped
            &&& spec_asked_for(stopped, 5).len() == 0
        }),
{
    let targets = spec_five(a, b);
    let start = spec_started(targets, true);
    let held = spec_heard(start, Heard::Hold);
    let one = spec_heard(held, Heard::Sent(main_of(a, 1)));
    let both = spec_heard(one, Heard::Failed(main_of(b, 4)));
    lemma_five_started(a, b);
    assert(held.targets[0] == main_of(a, 1) && held.states[0] is Sending);
    assert(one.states =~= seq![
        Progress::Sent,
        Progress::Waiting,
        Progress::Waiting,
        Progress::Sending,
        Progress::Waiting,
    ]);
    assert(one.targets[3] == main_of(b, 4) && one.states[3] is Sending);
    assert(both.states =~= seq![
        Progress::Sent,
        Progress::Waiting,
        Progress::Waiting,
        Progress::Failed,
        Progress::Waiting,
    ]);
    lemma_five_go_on_early(a, b, one);
    lemma_five_go_on_late(a, b, both);
    reveal_with_fuel(spec_asked_for, 1);
}

/// BR-16 and BR-17. A hold costs a run nothing but time: going on right after
/// it changes nothing, and going on after a send has ended meanwhile leaves the
/// run where that end would have left it without the hold.
pub proof fn lemma_br17_a_hold_leaves_no_trace(run: RunModel, target: Target, sent: bool)
    requires
        spec_run_holds(run),
        !run.stopped,
        !run.held,
    ensures
        ({
            let ended = if sent {
                Heard::Sent(target)
            } else {
                Heard::Failed(target)
            };
            let held = spec_heard(run, Heard::Hold);
            &&& spec_went_on(held) == run
            &&& spec_asked_for(held, run.targets.len() as int).len() == 0
            &&& spec_went_on(spec_heard(held, ended)) == spec_heard(run, ended)
        }),
{
    let ended = if sent {
        Heard::Sent(target)
    } else {
        Heard::Failed(target)
    };
    let held = spec_heard(run, Heard::Hold);
    assert forall|i: int| 0 <= i < run.targets.len() implies !spec_begins(held, i) by {
        lemma_begins_none(run, i);
    }
    assert(spec_went_on(held).states =~= run.states);
    lemma_asked_none(held, run.targets.len() as int);
    let one = spec_heard(held, ended);
    let whole = spec_heard(run, ended);
    if spec_sending(run, target) {
        let at = choose|at: int|
            0 <= at < run.targets.len() && (#[trigger] run.targets[at]) == target
                && run.states[at] is Sending;
        assert forall|i: int| 0 <= i < run.targets.len() implies spec_went_on(one).states[i]
            == whole.states[i] by {
            assert(run.targets[i] == run.targets[i]);
            if run.states[i] is Waiting {
                if run.targets[i].account == target.account {
                    assert(run.targets[at].account == target.account);
                    assert forall|j: int|
                        0 <= j < run.targets.len() && (#[trigger] run.targets[j]).account
                            == target.account implies !(one.states[j] is Sending) by {
                        if j != at {
                            assert(run.targets[at].account == run.targets[j].account);
                        }
                    }
                    if spec_next_of(run, target.account, i) {
                        assert forall|j: int|
                            0 <= j < i && (#[trigger] one.targets[j]).account
                                == target.account implies !(one.states[j] is Waiting) by {
                            assert(run.targets[j].account == target.account);
                        }
                        assert(spec_begins(one, i));
                    } else {
                        let j = choose|j: int|
                            0 <= j < i && (#[trigger] run.targets[j]).account == target.account
                                && run.states[j] is Waiting;
                        assert(one.targets[j].account == target.account
                            && one.states[j] is Waiting);
                        assert(!spec_begins(one, i));
                    }
                } else {
                    let j = choose|j: int|
                        0 <= j < run.targets.len() && (#[trigger] run.targets[j]).account
                            == run.targets[i].account && run.states[j] is Sending;
                    assert(one.targets[j].account == one.targets[i].account
                        && one.states[j] is Sending);
                }
            }
        }
        assert(spec_went_on(one).states =~= whole.states);
    } else {
        assert(!spec_sending(held, target));
        assert(one.states =~= run.states);
        assert(whole.states =~= run.states);
        assert(one == held);
    }
}

/// BR-17. A run that has just been held has nothing to begin: each account with
/// a target that waits has a send under way.
proof fn lemma_begins_none(run: RunModel, i: int)
    requires
        spec_run_holds(run),
        !run.stopped,
        !run.held,
        0 <= i < run.targets.len(),
    ensures
        !spec_begins(RunModel { held: true, ..run }, i),
{
    if run.states[i] is Waiting {
        let j = choose|j: int|
            0 <= j < run.targets.len() && (#[trigger] run.targets[j]).account
                == run.targets[i].account && run.states[j] is Sending;
    }
}

/// BR-17. Nothing is asked for where nothing begins.
proof fn lemma_asked_none(run: RunModel, n: int)
    requires
        0 <= n <= run.targets.len(),
        forall|i: int| 0 <= i < run.targets.len() ==> !#[trigger] spec_begins(run, i),
    ensures
        spec_asked_for(run, n).len() == 0,
    decreases n,
{
    if n > 0 {
        lemma_asked_none(run, n - 1);
    }
}

/// BR-13, in values, with the words as they are typed. In turn: `hi`;
/// `--group hi`; `--open  --shown`, with two spaces, before a line feed and
/// `hi`; `--shown --shown`; `-- --open` and `hi --open`, where the flag's word is
/// text; `--group   hi`, whose text keeps two of the spaces; `--openhi`, which
/// only starts like a flag; `--group --hi hi`; and `---`. Then line ends after a
/// word: a CR LF counts as one, after `--group` before `hi` and after `--` before
/// `--open`; of two CR LFs the second stays with the text; and a CR alone, or an
/// LF before a CR, is one byte.
pub proof fn lemma_br13_flags_in_values()
    ensures
        ({
            let none = Relations { group: false, shown: false, open: false };
            let group = Relations { group: true, shown: false, open: false };
            let shown = Relations { group: false, shown: true, open: false };
            let two = Relations { group: false, shown: true, open: true };
            let hi = seq![b'h', b'i'];
            let space = seq![b' '];
            let line = seq![0x0au8];
            let cr = seq![0x0du8];
            let group_word = seq![b'-', b'-', b'g', b'r', b'o', b'u', b'p'];
            let shown_word = seq![b'-', b'-', b's', b'h', b'o', b'w', b'n'];
            let open_word = seq![b'-', b'-', b'o', b'p', b'e', b'n'];
            let dashes = seq![b'-', b'-'];
            &&& spec_flags_from(hi, 0, none) == FlagsModel::Pick(0)
            &&& spec_flags_from(group_word + space + hi, 0, none) == FlagsModel::Relations(group, 8)
            &&& spec_flags_from(open_word + space + space + shown_word + line + hi, 0, none)
                == FlagsModel::Relations(two, 16)
            &&& spec_flags_from(shown_word + space + shown_word, 0, none) == FlagsModel::Relations(
                shown,
                15,
            )
            &&& spec_flags_from(dashes + space + open_word, 0, none) == FlagsModel::Pick(3)
            &&& spec_flags_from(hi + space + open_word, 0, none) == FlagsModel::Pick(0)
            &&& spec_flags_from(group_word + space + space + space + hi, 0, none)
                == FlagsModel::Relations(group, 8)
            &&& spec_flags_from(open_word + hi, 0, none) == FlagsModel::Bad(0, 8)
            &&& spec_flags_from(group_word + space + dashes + hi + space + hi, 0, none)
                == FlagsModel::Bad(8, 12)
            &&& spec_flags_from(seq![b'-', b'-', b'-'], 0, none) == FlagsModel::Bad(0, 3)
            &&& spec_flags_from(group_word + cr + line + hi, 0, none) == FlagsModel::Relations(
                group,
                9,
            )
            &&& spec_flags_from(dashes + cr + line + open_word, 0, none) == FlagsModel::Pick(4)
            &&& spec_flags_from(group_word + cr + line + cr + line + hi, 0, none)
                == FlagsModel::Relations(group, 9)
            &&& spec_flags_from(group_word + cr + hi, 0, none) == FlagsModel::Relations(group, 8)
            &&& spec_flags_from(group_word + line + cr + hi, 0, none) == FlagsModel::Relations(
                group,
                8,
            )
        }),
{
    let hi = seq![b'h', b'i'];
    let space = seq![b' '];
    let line = seq![0x0au8];
    let cr = seq![0x0du8];
    let group_word = seq![b'-', b'-', b'g', b'r', b'o', b'u', b'p'];
    let shown_word = seq![b'-', b'-', b's', b'h', b'o', b'w', b'n'];
    let open_word = seq![b'-', b'-', b'o', b'p', b'e', b'n'];
    let dashes = seq![b'-', b'-'];
    assert(spec_flags_from(
        seq![b'h', b'i'],
        0,
        Relations { group: false, shown: false, open: false },
    ) == FlagsModel::Pick(0)) by (compute_only);
    assert(spec_flags_from(
        seq![b'-', b'-', b'g', b'r', b'o', b'u', b'p', 0x20u8, b'h', b'i'],
        0,
        Relations { group: false, shown: false, open: false },
    ) == FlagsModel::Relations(Relations { group: true, shown: false, open: false }, 8))
        by (compute_only);
    assert(group_word + space + hi =~= seq![
        b'-',
        b'-',
        b'g',
        b'r',
        b'o',
        b'u',
        b'p',
        0x20u8,
        b'h',
        b'i',
    ]);
    assert(spec_flags_from(
        seq![
            b'-',
            b'-',
            b'o',
            b'p',
            b'e',
            b'n',
            0x20u8,
            0x20u8,
            b'-',
            b'-',
            b's',
            b'h',
            b'o',
            b'w',
            b'n',
            0x0au8,
            b'h',
            b'i',
        ],
        0,
        Relations { group: false, shown: false, open: false },
    ) == FlagsModel::Relations(Relations { group: false, shown: true, open: true }, 16))
        by (compute_only);
    assert(open_word + space + space + shown_word + line + hi =~= seq![
        b'-',
        b'-',
        b'o',
        b'p',
        b'e',
        b'n',
        0x20u8,
        0x20u8,
        b'-',
        b'-',
        b's',
        b'h',
        b'o',
        b'w',
        b'n',
        0x0au8,
        b'h',
        b'i',
    ]);
    assert(spec_flags_from(
        seq![
            b'-',
            b'-',
            b's',
            b'h',
            b'o',
            b'w',
            b'n',
            0x20u8,
            b'-',
            b'-',
            b's',
            b'h',
            b'o',
            b'w',
            b'n',
        ],
        0,
        Relations { group: false, shown: false, open: false },
    ) == FlagsModel::Relations(Relations { group: false, shown: true, open: false }, 15))
        by (compute_only);
    assert(shown_word + space + shown_word =~= seq![
        b'-',
        b'-',
        b's',
        b'h',
        b'o',
        b'w',
        b'n',
        0x20u8,
        b'-',
        b'-',
        b's',
        b'h',
        b'o',
        b'w',
        b'n',
    ]);
    assert(spec_flags_from(
        seq![b'-', b'-', 0x20u8, b'-', b'-', b'o', b'p', b'e', b'n'],
        0,
        Relations { group: false, shown: false, open: false },
    ) == FlagsModel::Pick(3)) by (compute_only);
    assert(dashes + space + open_word =~= seq![
        b'-',
        b'-',
        0x20u8,
        b'-',
        b'-',
        b'o',
        b'p',
        b'e',
        b'n',
    ]);
    assert(spec_flags_from(
        seq![b'h', b'i', 0x20u8, b'-', b'-', b'o', b'p', b'e', b'n'],
        0,
        Relations { group: false, shown: false, open: false },
    ) == FlagsModel::Pick(0)) by (compute_only);
    assert(hi + space + open_word =~= seq![b'h', b'i', 0x20u8, b'-', b'-', b'o', b'p', b'e', b'n']);
    assert(spec_flags_from(
        seq![b'-', b'-', b'g', b'r', b'o', b'u', b'p', 0x20u8, 0x20u8, 0x20u8, b'h', b'i'],
        0,
        Relations { group: false, shown: false, open: false },
    ) == FlagsModel::Relations(Relations { group: true, shown: false, open: false }, 8))
        by (compute_only);
    assert(group_word + space + space + space + hi =~= seq![
        b'-',
        b'-',
        b'g',
        b'r',
        b'o',
        b'u',
        b'p',
        0x20u8,
        0x20u8,
        0x20u8,
        b'h',
        b'i',
    ]);
    assert(spec_flags_from(
        seq![b'-', b'-', b'o', b'p', b'e', b'n', b'h', b'i'],
        0,
        Relations { group: false, shown: false, open: false },
    ) == FlagsModel::Bad(0, 8)) by (compute_only);
    assert(open_word + hi =~= seq![b'-', b'-', b'o', b'p', b'e', b'n', b'h', b'i']);
    assert(spec_flags_from(
        seq![
            b'-',
            b'-',
            b'g',
            b'r',
            b'o',
            b'u',
            b'p',
            0x20u8,
            b'-',
            b'-',
            b'h',
            b'i',
            0x20u8,
            b'h',
            b'i',
        ],
        0,
        Relations { group: false, shown: false, open: false },
    ) == FlagsModel::Bad(8, 12)) by (compute_only);
    assert(group_word + space + dashes + hi + space + hi =~= seq![
        b'-',
        b'-',
        b'g',
        b'r',
        b'o',
        b'u',
        b'p',
        0x20u8,
        b'-',
        b'-',
        b'h',
        b'i',
        0x20u8,
        b'h',
        b'i',
    ]);
    assert(spec_flags_from(
        seq![b'-', b'-', b'-'],
        0,
        Relations { group: false, shown: false, open: false },
    ) == FlagsModel::Bad(0, 3)) by (compute_only);
    assert(spec_flags_from(
        seq![b'-', b'-', b'g', b'r', b'o', b'u', b'p', 0x0du8, 0x0au8, b'h', b'i'],
        0,
        Relations { group: false, shown: false, open: false },
    ) == FlagsModel::Relations(Relations { group: true, shown: false, open: false }, 9))
        by (compute_only);
    assert(group_word + cr + line + hi =~= seq![
        b'-',
        b'-',
        b'g',
        b'r',
        b'o',
        b'u',
        b'p',
        0x0du8,
        0x0au8,
        b'h',
        b'i',
    ]);
    assert(spec_flags_from(
        seq![b'-', b'-', 0x0du8, 0x0au8, b'-', b'-', b'o', b'p', b'e', b'n'],
        0,
        Relations { group: false, shown: false, open: false },
    ) == FlagsModel::Pick(4)) by (compute_only);
    assert(dashes + cr + line + open_word =~= seq![
        b'-',
        b'-',
        0x0du8,
        0x0au8,
        b'-',
        b'-',
        b'o',
        b'p',
        b'e',
        b'n',
    ]);
    assert(spec_flags_from(
        seq![b'-', b'-', b'g', b'r', b'o', b'u', b'p', 0x0du8, 0x0au8, 0x0du8, 0x0au8, b'h', b'i'],
        0,
        Relations { group: false, shown: false, open: false },
    ) == FlagsModel::Relations(Relations { group: true, shown: false, open: false }, 9))
        by (compute_only);
    assert(group_word + cr + line + cr + line + hi =~= seq![
        b'-',
        b'-',
        b'g',
        b'r',
        b'o',
        b'u',
        b'p',
        0x0du8,
        0x0au8,
        0x0du8,
        0x0au8,
        b'h',
        b'i',
    ]);
    assert(spec_flags_from(
        seq![b'-', b'-', b'g', b'r', b'o', b'u', b'p', 0x0du8, b'h', b'i'],
        0,
        Relations { group: false, shown: false, open: false },
    ) == FlagsModel::Relations(Relations { group: true, shown: false, open: false }, 8))
        by (compute_only);
    assert(group_word + cr + hi =~= seq![
        b'-',
        b'-',
        b'g',
        b'r',
        b'o',
        b'u',
        b'p',
        0x0du8,
        b'h',
        b'i',
    ]);
    assert(spec_flags_from(
        seq![b'-', b'-', b'g', b'r', b'o', b'u', b'p', 0x0au8, 0x0du8, b'h', b'i'],
        0,
        Relations { group: false, shown: false, open: false },
    ) == FlagsModel::Relations(Relations { group: true, shown: false, open: false }, 8))
        by (compute_only);
    assert(group_word + line + cr + hi =~= seq![
        b'-',
        b'-',
        b'g',
        b'r',
        b'o',
        b'u',
        b'p',
        0x0au8,
        0x0du8,
        b'h',
        b'i',
    ]);
}

/// BR-15, in values: every case. After a flag or at a second try nothing was
/// shown, and whoever the message notifies is unseen. When a room was said to
/// stay quiet and its level changed since, `@room` is unseen. What was shown is
/// not, and neither is less than that. A person is not among what `@room` was
/// said to notify, nor the other way round.
pub proof fn lemma_br15_whom_a_message_notifies_in_values()
    ensures
        ({
            let nobody = Calls { people: false, everyone: false };
            let person = Calls { people: true, everyone: false };
            let room = Calls { people: false, everyone: true };
            let both = Calls { people: true, everyone: true };
            // Nothing was shown for the target.
            &&& !spec_calls_unseen(nobody, None)
            &&& spec_calls_unseen(person, None)
            &&& spec_calls_unseen(room, None)
            &&& spec_calls_unseen(
                both,
                None,
            )
            // It was said to stay quiet.
            &&& !spec_calls_unseen(nobody, Some(nobody))
            &&& spec_calls_unseen(person, Some(nobody))
            &&& spec_calls_unseen(room, Some(nobody))
            &&& spec_calls_unseen(
                both,
                Some(nobody),
            )
            // A person was shown.
            &&& !spec_calls_unseen(nobody, Some(person))
            &&& !spec_calls_unseen(person, Some(person))
            &&& spec_calls_unseen(room, Some(person))
            &&& spec_calls_unseen(
                both,
                Some(person),
            )
            // Everyone was shown.
            &&& !spec_calls_unseen(nobody, Some(room))
            &&& spec_calls_unseen(person, Some(room))
            &&& !spec_calls_unseen(room, Some(room))
            &&& spec_calls_unseen(both, Some(room))
            // Both were.
            &&& !spec_calls_unseen(nobody, Some(both))
            &&& !spec_calls_unseen(person, Some(both))
            &&& !spec_calls_unseen(room, Some(both))
            &&& !spec_calls_unseen(both, Some(both))
        }),
{
}

/// What one entry more makes of the answer that the ones before it gave.
spec fn spec_told_next(before: Option<KeepsOut>, next: Told, room: u64) -> Option<KeepsOut> {
    if next.room != room || before == Some(KeepsOut::Set) {
        before
    } else {
        match spec_keeps_out(next.read) {
            Some(why) => Some(why),
            None => before,
        }
    }
}

/// An entry after a list changes its answer as [`spec_told_next`] says.
proof fn lemma_told_next(told: Seq<Told>, next: Told, room: u64)
    ensures
        spec_room_kept_out(told.push(next), room) == spec_told_next(
            spec_room_kept_out(told, room),
            next,
            room,
        ),
{
    let all = told.push(next);
    assert(all.len() > 0);
    assert(all.last() == next);
    assert(all.drop_last() =~= told);
}

/// The answer for a list of two entries.
proof fn lemma_told_two(first: Told, second: Told, room: u64)
    ensures
        spec_room_kept_out(seq![first, second], room) == spec_told_next(
            spec_told_next(None, first, room),
            second,
            room,
        ),
{
    let none = Seq::<Told>::empty();
    let one = none.push(first);
    assert(spec_room_kept_out(none, room) is None);
    lemma_told_next(none, first, room);
    lemma_told_next(one, second, room);
    assert(seq![first, second] =~= one.push(second));
}

/// BR-20. What one entry for the room does wherever it stands: a `true` makes
/// the answer `Set`, and a failed read gives some reason.
proof fn lemma_told_counts(told: Seq<Told>, room: u64, i: int)
    requires
        0 <= i < told.len(),
        told[i].room == room,
    ensures
        told[i].read == PrivacyRead::Value(true) ==> spec_room_kept_out(told, room) == Some(
            KeepsOut::Set,
        ),
        told[i].read is Failed ==> spec_room_kept_out(told, room) is Some,
    decreases told.len(),
{
    let front = told.drop_last();
    let before = spec_room_kept_out(front, room);
    assert(spec_room_kept_out(told, room) == spec_told_next(before, told.last(), room));
    if i < front.len() {
        assert(front[i] == told[i]);
        lemma_told_counts(front, room, i);
    } else {
        assert(told.last() == told[i]);
    }
}

/// BR-20. The entry an answer rests on: for the room, and one that read `true`
/// where the answer is `Set`, one whose read failed where it is `Unread`.
proof fn lemma_told_reason(told: Seq<Told>, room: u64) -> (i: int)
    ensures
        spec_room_kept_out(told, room) is Some ==> 0 <= i < told.len() && told[i].room == room,
        spec_room_kept_out(told, room) == Some(KeepsOut::Set) ==> told[i].read
            == PrivacyRead::Value(true),
        spec_room_kept_out(told, room) == Some(KeepsOut::Unread) ==> told[i].read is Failed,
    decreases told.len(),
{
    if told.len() == 0 {
        0
    } else {
        let front = told.drop_last();
        let last = told.last();
        let before = spec_room_kept_out(front, room);
        let i = lemma_told_reason(front, room);
        assert(spec_room_kept_out(told, room) == spec_told_next(before, last, room));
        if last.room != room || before == Some(KeepsOut::Set) || spec_keeps_out(last.read) is None {
            assert(spec_room_kept_out(told, room) == before);
            if before is Some {
                assert(front[i] == told[i]);
            }
            i
        } else {
            assert(spec_room_kept_out(told, room) == spec_keeps_out(last.read));
            assert(told[told.len() - 1] == last);
            told.len() - 1
        }
    }
}

/// BR-20. Each answer for a room, exactly when, by the entries' own reads.
proof fn lemma_room_kept_out(told: Seq<Told>, room: u64)
    ensures
        spec_room_kept_out(told, room) == Some(KeepsOut::Set) <==> exists|i: int|
            0 <= i < told.len() && (#[trigger] told[i]).room == room && told[i].read
                == PrivacyRead::Value(true),
        spec_room_kept_out(told, room) == Some(KeepsOut::Unread) <==> {
            &&& exists|i: int|
                0 <= i < told.len() && (#[trigger] told[i]).room == room && told[i].read is Failed
            &&& forall|i: int|
                0 <= i < told.len() && (#[trigger] told[i]).room == room ==> told[i].read
                    != PrivacyRead::Value(true)
        },
        spec_room_kept_out(told, room) is None <==> forall|i: int|
            0 <= i < told.len() && (#[trigger] told[i]).room == room ==> told[i].read
                == PrivacyRead::Value(false) || told[i].read is Absent,
{
    let why = spec_room_kept_out(told, room);
    assert forall|i: int| 0 <= i < told.len() && (#[trigger] told[i]).room == room implies {
        &&& told[i].read == PrivacyRead::Value(true) ==> why == Some(KeepsOut::Set)
        &&& told[i].read is Failed ==> why is Some
    } by {
        lemma_told_counts(told, room, i);
    }
    let from = lemma_told_reason(told, room);
    match why {
        Some(KeepsOut::Set) => {
            assert(told[from].room == room && told[from].read == PrivacyRead::Value(true));
        },
        Some(KeepsOut::Unread) => {
            assert(told[from].room == room && told[from].read is Failed);
        },
        None => {
            assert forall|i: int|
                0 <= i < told.len() && (#[trigger] told[i]).room == room implies told[i].read
                == PrivacyRead::Value(false) || told[i].read is Absent by {
                match told[i].read {
                    PrivacyRead::Value(on) => {
                        assert(!on);
                    },
                    PrivacyRead::Failed => {},
                    PrivacyRead::Absent => {},
                }
            }
        },
    }
}

/// BR-20, in values, for room 1. One account's `true` keeps it out before and
/// after another's `false`, and before and after a read that failed, which it
/// outweighs. A failed read keeps it out beside a `false` and beside an account
/// without settings, in either order. What was read for room 2 says nothing of
/// room 1, and neither does an empty list.
pub proof fn lemma_br20_room_kept_out_in_values()
    ensures
        ({
            let on = Told { room: 1, read: PrivacyRead::Value(true) };
            let off = Told { room: 1, read: PrivacyRead::Value(false) };
            let failed = Told { room: 1, read: PrivacyRead::Failed };
            let absent = Told { room: 1, read: PrivacyRead::Absent };
            let other_on = Told { room: 2, read: PrivacyRead::Value(true) };
            let other_failed = Told { room: 2, read: PrivacyRead::Failed };
            &&& spec_room_kept_out(seq![], 1) is None
            &&& spec_room_kept_out(seq![off, absent], 1) is None
            &&& spec_room_kept_out(seq![other_on, off, other_failed], 1) is None
            &&& spec_room_kept_out(seq![on, off], 1) == Some(KeepsOut::Set)
            &&& spec_room_kept_out(seq![off, on], 1) == Some(KeepsOut::Set)
            &&& spec_room_kept_out(seq![on, failed], 1) == Some(KeepsOut::Set)
            &&& spec_room_kept_out(seq![failed, on], 1) == Some(KeepsOut::Set)
            &&& spec_room_kept_out(seq![failed, off], 1) == Some(KeepsOut::Unread)
            &&& spec_room_kept_out(seq![off, failed], 1) == Some(KeepsOut::Unread)
            &&& spec_room_kept_out(seq![failed, absent], 1) == Some(KeepsOut::Unread)
            &&& spec_room_kept_out(seq![other_on, failed], 1) == Some(KeepsOut::Unread)
            &&& spec_room_kept_out(seq![failed, other_on], 1) == Some(KeepsOut::Unread)
        }),
{
    let on = Told { room: 1, read: PrivacyRead::Value(true) };
    let off = Told { room: 1, read: PrivacyRead::Value(false) };
    let failed = Told { room: 1, read: PrivacyRead::Failed };
    let absent = Told { room: 1, read: PrivacyRead::Absent };
    let other_on = Told { room: 2, read: PrivacyRead::Value(true) };
    let other_failed = Told { room: 2, read: PrivacyRead::Failed };
    lemma_told_two(off, absent, 1);
    lemma_told_two(other_on, off, 1);
    lemma_told_next(seq![other_on, off], other_failed, 1);
    assert(seq![other_on, off, other_failed] =~= seq![other_on, off].push(other_failed));
    lemma_told_two(on, off, 1);
    lemma_told_two(off, on, 1);
    lemma_told_two(on, failed, 1);
    lemma_told_two(failed, on, 1);
    lemma_told_two(failed, off, 1);
    lemma_told_two(off, failed, 1);
    lemma_told_two(failed, absent, 1);
    lemma_told_two(other_on, failed, 1);
    lemma_told_two(failed, other_on, 1);
}

/// BR-3 and BR-20 together, from an account's read to the picker's row. When one
/// account read that a room is kept out, or failed to read whether it is, no
/// target of the room can receive: through whichever account, the main timeline
/// or a thread, and whatever else holds. One that could receive but for that says
/// so, and says `Set` wherever that account read that the setting is on.
pub proof fn lemma_br20_one_read_bars_the_room_for_all(
    told: Seq<Told>,
    i: int,
    target: Target,
    facts: TargetFacts,
)
    requires
        0 <= i < told.len(),
        told[i].room == target.room,
        told[i].read == PrivacyRead::Value(true) || told[i].read is Failed,
        facts.kept_out == spec_room_kept_out(told, target.room),
    ensures
        spec_barred(target, facts) is Some,
        spec_barred(target, TargetFacts { kept_out: None, ..facts }) is None ==> {
            ||| spec_barred(target, facts) == Some(Barred::KeptOut(KeepsOut::Set))
            ||| spec_barred(target, facts) == Some(Barred::KeptOut(KeepsOut::Unread))
                && told[i].read is Failed
        },
{
    lemma_told_counts(told, target.room, i);
    assert(facts.kept_out is Some);
    let free = TargetFacts { kept_out: None, ..facts };
    assert(spec_may_send(free) == spec_may_send(facts));
    if spec_barred(target, free) is None {
        assert(spec_barred(target, facts) == Some(Barred::KeptOut(facts.kept_out->0)));
        match facts.kept_out->0 {
            KeepsOut::Set => {},
            KeepsOut::Unread => {
                assert(told[i].read != PrivacyRead::Value(true));
            },
        }
    }
}

} // verus!
