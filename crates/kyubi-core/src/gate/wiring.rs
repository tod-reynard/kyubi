// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Gate wiring: the decisions around an evaluation of the gate, which the
//! shell made itself while it carried the gate out.
//!
//! Component 8 of [verification.md](../../../../docs/verification.md),
//! properties GT-8 to GT-13 and GT-15. `kyubi-ui`'s feature state and the
//! account actor gather a context's facts and ask [`resolve`](super::resolve).
//! Around that call they ask here (D15, D18):
//!
//! - [`flag_value`]: whether a module's flag is on, from what reading
//!   `features.<id>` gave. Only a value read as `true` is on (GT-8);
//! - [`room_ready`]: whether a watched room is evaluated yet, which is once
//!   its account's server facts, its room facts and its room-scope settings
//!   have all arrived (GT-9);
//! - [`SettingsMemo`]: whether a room watch asks the settings store again,
//!   which is after every change of the room's inputs or of the settings
//!   generation and never twice for the same ones (GT-10);
//! - [`gate_change`]: what a new resolution of a module does: its services
//!   start or stop, and its hook is told (GT-11);
//! - [`status_counts`]: whether a status word that one of a module's services
//!   reported counts when it arrives, which is while those services run
//!   (GT-15);
//! - [`ready_step`]: when a module's `on_ready` hooks run, which is once
//!   (GT-12);
//! - [`refresh_due`]: whether a change of sync state asks for the server
//!   facts again, which is on a return to syncing after an error or after
//!   going offline (GT-13).
//!
//! Nothing here holds a Matrix identifier: the inputs are flags, counters
//! and the names of states.
#[cfg(verus_only)]
use super::{CoreGate, RoomFacts, ServerFacts, spec_resolve};
use super::{GateReason, Resolution, ServerTier};
use vstd::prelude::*;

verus! {

/// GT-8. Whether a module's flag is on: its resolved value was read, and is
/// exactly `true`.
pub closed spec fn spec_flag_value(read: FlagRead) -> bool {
    read == FlagRead::Value(true)
}

/// GT-9. Whether a watched room is evaluated: its account's server facts,
/// its room facts and its room-scope settings have all arrived.
pub closed spec fn spec_room_ready(arrived: Arrivals) -> bool {
    arrived.server && arrived.room && arrived.settings
}

/// GT-10. Whether a room watch asks the settings store again: no lookup has
/// answered yet, or the room's inputs or the settings generation differ from
/// those of the last lookup that answered.
pub closed spec fn spec_lookup_due(
    answered: Option<u64>,
    same_inputs: bool,
    generation: u64,
) -> bool {
    !(answered == Some(generation) && same_inputs)
}

/// GT-10. What a room watch remembers after a lookup: the lookup's
/// generation when it answered, and what it remembered before when it did
/// not.
pub closed spec fn spec_after_lookup(
    answered: Option<u64>,
    lookup_answered: bool,
    generation: u64,
) -> Option<u64> {
    if lookup_answered {
        Some(generation)
    } else {
        answered
    }
}

/// GT-11. Whether an earlier resolution was active. No earlier resolution is
/// not active.
pub closed spec fn spec_was_active(before: Option<Resolution>) -> bool {
    before matches Some(b) && b.active
}

/// GT-11. What a new resolution of a module does. Its hook is told exactly
/// when the resolution differs from the earlier one. At account scope, a
/// module that has services has them started when it becomes active and
/// stopped when it stops being active. A room's resolution starts and stops
/// nothing.
pub closed spec fn spec_gate_change(
    scope: GateScope,
    before: Option<Resolution>,
    now: Resolution,
    has_services: bool,
) -> GateChange {
    let runs = scope is Account && has_services;
    GateChange {
        start_services: runs && now.active && !spec_was_active(before),
        stop_services: runs && !now.active && spec_was_active(before),
        notify: before != Some(now),
    }
}

/// GT-11. Whether a module's services run after a change is carried out.
pub closed spec fn spec_services_after(running: bool, change: GateChange) -> bool {
    if change.start_services {
        true
    } else if change.stop_services {
        false
    } else {
        running
    }
}

/// GT-15. Whether a status word that arrives for a module counts: the module
/// has services, and its account-level resolution is there and active. A
/// module that has no account-level resolution yet has no service running.
pub closed spec fn spec_status_counts(
    account_level: Option<Resolution>,
    has_services: bool,
) -> bool {
    has_services && (account_level matches Some(r) && r.active)
}

/// GT-12. One step of an account's readiness: the `on_ready` hooks run when
/// they have not run, the account has its first account-level resolution and
/// its sync is running; from then on the account is ready.
pub closed spec fn spec_ready_step(ready: bool, resolved: bool, syncing: bool) -> ReadyStep {
    let run = !ready && resolved && syncing;
    ReadyStep { ready: ready || run, run_hooks: run }
}

/// GT-13. Whether a change of sync state asks for the server facts again:
/// sync runs again after it stopped on an error or went offline.
pub closed spec fn spec_refresh_due(last: SyncPhase, now: SyncPhase) -> bool {
    now is Syncing && (last is Offline || last is Error)
}

/// What reading a module's `features.<id>` flag for a context gave.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FlagRead {
    /// The setting resolved to this boolean.
    Value(bool),
    /// The setting resolved to a value that is not a boolean.
    NotBoolean,
    /// Nothing resolved: the settings could not be read, the lookup failed
    /// or its answer holds no value for the flag.
    Unresolved,
}

/// Which of a watched room's gate inputs have arrived.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Arrivals {
    /// The account's server facts.
    pub server: bool,
    /// The room's facts.
    pub room: bool,
    /// The room's resolved room-scope settings (D54).
    pub settings: bool,
}

/// Whether a resolution is an account's or a room's.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GateScope {
    /// The account-level resolution, which services follow.
    Account,
    /// A room's resolution.
    Room,
}

/// What a new resolution of a module does (GT-11).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct GateChange {
    /// Start the module's services.
    pub start_services: bool,
    /// Stop the module's services.
    pub stop_services: bool,
    /// Call the module's `on_gate_changed` hook.
    pub notify: bool,
}

/// One step of an account's readiness (GT-12).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ReadyStep {
    /// Whether the account is ready after the step.
    pub ready: bool,
    /// Whether the modules' `on_ready` hooks run now.
    pub run_hooks: bool,
}

/// The state of an account's sync, by the names the account actor reports.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SyncPhase {
    /// Building services; not syncing yet.
    Starting,
    /// Sync is running.
    Syncing,
    /// Sync stopped on a network error.
    Offline,
    /// Sync stopped on another error.
    Error,
    /// The server rejected the access token.
    TokenRejected,
    /// The actor was shut down.
    Stopped,
}

/// What a room watch remembers of its settings lookups: the settings
/// generation of the last lookup that answered, if one did (GT-10). Its
/// field is private: a watch starts from [`SettingsMemo::unasked`] and records
/// each lookup with [`SettingsMemo::after_lookup`].
pub struct SettingsMemo {
    /// The generation of the last lookup that answered.
    answered: Option<u64>,
}

impl View for SettingsMemo {
    type V = Option<u64>;

    closed spec fn view(&self) -> Option<u64> {
        self.answered
    }
}

impl SettingsMemo {
    /// The memo of a watch that no lookup has answered.
    pub fn unasked() -> (memo: Self)
        ensures
            memo@ is None,
    {
        SettingsMemo { answered: None }
    }

    /// Decides whether the watch asks the settings store now. `same_inputs`
    /// says whether the room's inputs equal those of the last lookup that
    /// answered; `generation` is the settings generation now.
    ///
    /// GT-10: a lookup is due exactly when no lookup has answered, or the
    /// inputs or the generation changed since the last one that did. So a
    /// lookup follows every change, and none is repeated with equal inputs
    /// and generation. No precondition and no panic.
    pub fn lookup_due(&self, same_inputs: bool, generation: u64) -> (due: bool)
        ensures
            due == spec_lookup_due(self@, same_inputs, generation),
            due <==> !(self@ == Some(generation) && same_inputs),
            self@ is None ==> due,
            !same_inputs ==> due,
    {
        match self.answered {
            Some(last) => !(last == generation && same_inputs),
            None => true,
        }
    }

    /// Records a lookup made at `generation`: `answered` says whether the
    /// store answered it.
    ///
    /// GT-10: an answered lookup is remembered by its generation. One that
    /// was not answered changes nothing, so the next call finds the lookup
    /// still due and it is made again. No precondition and no panic.
    pub fn after_lookup(&mut self, answered: bool, generation: u64)
        ensures
            final(self)@ == spec_after_lookup(old(self)@, answered, generation),
            answered ==> final(self)@ == Some(generation),
            !answered ==> final(self)@ == old(self)@,
    {
        if answered {
            self.answered = Some(generation);
        }
    }
}

/// Decides whether a module's flag is on, from what reading `features.<id>`
/// for the context gave. The answer is the `flag` that
/// [`resolve`](super::resolve) takes.
///
/// GT-8: the flag is on exactly when the setting resolved to the boolean
/// `true`. A value that is not a boolean, and a read that resolved nothing,
/// are off: no default and no other scope's value stands in for a failed
/// read. No precondition and no panic.
pub fn flag_value(read: FlagRead) -> (on: bool)
    ensures
        on == spec_flag_value(read),
        on <==> read == FlagRead::Value(true),
        read is NotBoolean ==> !on,
        read is Unresolved ==> !on,
{
    match read {
        FlagRead::Value(value) => value,
        FlagRead::NotBoolean | FlagRead::Unresolved => false,
    }
}

/// Decides whether a watched room is evaluated yet.
///
/// GT-9: exactly when its account's server facts, its room facts and its
/// room-scope settings have all arrived. Until then the room keeps the
/// resolutions it had, which for a new room is none, so no module is active
/// there on the strength of another scope's value. No precondition and no
/// panic.
pub fn room_ready(arrived: Arrivals) -> (ready: bool)
    ensures
        ready == spec_room_ready(arrived),
        ready <==> arrived.server && arrived.room && arrived.settings,
{
    arrived.server && arrived.room && arrived.settings
}

/// Whether two server tiers are the same.
fn same_tier(a: ServerTier, b: ServerTier) -> (r: bool)
    ensures
        r == (a == b),
{
    matches!(
        (a, b),
        (ServerTier::Spec, ServerTier::Spec)
            | (ServerTier::StableFlag, ServerTier::StableFlag)
            | (ServerTier::Unstable, ServerTier::Unstable)
            | (ServerTier::Unsupported, ServerTier::Unsupported)
    )
}

/// Whether two gate reasons are the same.
fn same_reason(a: GateReason, b: GateReason) -> (r: bool)
    ensures
        r == (a == b),
{
    match (a, b) {
        (GateReason::Active(x), GateReason::Active(y)) => same_tier(x, y),
        _ => matches!(
            (a, b),
            (GateReason::Flag, GateReason::Flag)
                | (GateReason::NetworkPolicy, GateReason::NetworkPolicy)
                | (GateReason::Server, GateReason::Server)
                | (GateReason::Capability, GateReason::Capability)
                | (GateReason::Room, GateReason::Room)
        ),
    }
}

/// Whether two resolutions are the same.
fn same_resolution(a: Resolution, b: Resolution) -> (r: bool)
    ensures
        r == (a == b),
{
    a.active == b.active && same_tier(a.tier, b.tier) && same_reason(a.reason, b.reason)
}

/// Decides what a new resolution of a module does, from the resolution the
/// module had before for the same context (`None` when it had none), the
/// new one, and whether the module has services.
///
/// GT-11: the module's `on_gate_changed` hook is called exactly when the
/// resolution changed. At account scope a module with services has them
/// started exactly when it becomes active and stopped exactly when it stops
/// being active, so they run exactly while its account-level resolution is
/// active. A room's resolution, and a module without services, start and
/// stop nothing. No precondition and no panic.
pub fn gate_change(
    scope: GateScope,
    before: Option<Resolution>,
    now: Resolution,
    has_services: bool,
) -> (change: GateChange)
    ensures
        change == spec_gate_change(scope, before, now, has_services),
        change.notify <==> before != Some(now),
        change.start_services <==> scope is Account && has_services && now.active && !(
        before matches Some(b) && b.active),
        change.stop_services <==> scope is Account && has_services && !now.active && (
        before matches Some(b) && b.active),
        !(change.start_services && change.stop_services),
        change.start_services || change.stop_services ==> change.notify,
        scope is Room ==> !change.start_services && !change.stop_services,
{
    let (same, was_active) = match before {
        Some(b) => (same_resolution(b, now), b.active),
        None => (false, false),
    };
    let runs = matches!(scope, GateScope::Account) && has_services;
    GateChange {
        start_services: runs && now.active && !was_active,
        stop_services: runs && !now.active && was_active,
        notify: !same,
    }
}

/// Decides whether a status word that one of a module's services reported
/// counts when it arrives, from the module's resolution in the account-level
/// list as the feature state holds it then (`None` when it has none) and
/// whether the module has services.
///
/// GT-15: the word counts exactly when the module has services and its
/// account-level resolution is active, which by GT-11 is exactly while its
/// services run. A word that does not count is neither kept nor shown. No
/// precondition and no panic.
pub fn status_counts(account_level: Option<Resolution>, has_services: bool) -> (counts: bool)
    ensures
        counts == spec_status_counts(account_level, has_services),
        counts <==> has_services && (account_level matches Some(r) && r.active),
        account_level is None ==> !counts,
        !has_services ==> !counts,
{
    let active = match account_level {
        Some(r) => r.active,
        None => false,
    };
    has_services && active
}

/// Decides one step of an account's readiness: `ready` says whether the
/// modules' `on_ready` hooks have run, `resolved` whether the account has
/// its first account-level resolution, and `syncing` whether its sync is
/// running.
///
/// GT-12: the hooks run exactly when they have not run and both hold, and
/// the account is ready from then on. So they run once, at the first step
/// where the account is resolved and syncing. No precondition and no panic.
pub fn ready_step(ready: bool, resolved: bool, syncing: bool) -> (step: ReadyStep)
    ensures
        step == spec_ready_step(ready, resolved, syncing),
        step.run_hooks <==> !ready && resolved && syncing,
        step.ready <==> ready || step.run_hooks,
        ready ==> step.ready && !step.run_hooks,
{
    let run = !ready && resolved && syncing;
    ReadyStep { ready: ready || run, run_hooks: run }
}

/// Decides whether a change of an account's sync state, from `last` to
/// `now`, asks for the server facts again.
///
/// GT-13: exactly when sync runs again after it stopped on an error or went
/// offline: the server may have changed meanwhile. A first start, a
/// rejected token and a shutdown ask for nothing. No precondition and no
/// panic.
pub fn refresh_due(last: SyncPhase, now: SyncPhase) -> (due: bool)
    ensures
        due == spec_refresh_due(last, now),
        due <==> now is Syncing && (last is Offline || last is Error),
{
    matches!(now, SyncPhase::Syncing) && matches!(last, SyncPhase::Offline | SyncPhase::Error)
}

/// GT-8. An unread flag is off: only a value read as `true` is on, and with
/// the flag off no module is active, whatever the server and the room say.
pub proof fn lemma_gt8_only_a_flag_read_as_true_is_on(
    read: FlagRead,
    gate: CoreGate,
    server: ServerFacts,
    room: Option<&RoomFacts>,
)
    ensures
        spec_flag_value(read) <==> read == FlagRead::Value(true),
        read matches FlagRead::Value(value) ==> spec_flag_value(read) == value,
        !spec_flag_value(FlagRead::NotBoolean),
        !spec_flag_value(FlagRead::Unresolved),
        !spec_flag_value(read) ==> !spec_resolve(gate, spec_flag_value(read), server, room).active,
{
    super::lemma_gt1_conjunction(gate, spec_flag_value(read), server, room, Seq::empty());
}

/// GT-9. A room waits for all three: it is evaluated exactly when its
/// account's server facts, its room facts and its room-scope settings have
/// arrived, so a missing one of them keeps it unevaluated.
pub proof fn lemma_gt9_a_room_waits_for_all_three(arrived: Arrivals)
    ensures
        spec_room_ready(arrived) <==> arrived.server && arrived.room && arrived.settings,
        !arrived.server || !arrived.room || !arrived.settings ==> !spec_room_ready(arrived),
{
}

/// GT-10. A lookup after every change, and none repeated. After a lookup
/// that answered, the same inputs and generation ask nothing, and a change
/// of either asks again. A lookup that did not answer is remembered as
/// nothing, so it stays due.
pub proof fn lemma_gt10_a_lookup_after_every_change_and_none_repeated(
    answered: Option<u64>,
    same_inputs: bool,
    generation: u64,
    later: u64,
)
    ensures
        spec_lookup_due(answered, same_inputs, generation) <==> !(answered == Some(generation)
            && same_inputs),
        spec_lookup_due(None, same_inputs, generation),
        // After an answer: nothing for the same inputs and generation.
        !spec_lookup_due(spec_after_lookup(answered, true, generation), true, generation),
        // A change of the inputs or of the generation asks again.
        spec_lookup_due(spec_after_lookup(answered, true, generation), false, later),
        later != generation ==> spec_lookup_due(
            spec_after_lookup(answered, true, generation),
            same_inputs,
            later,
        ),
        // An unanswered lookup stays due.
        spec_after_lookup(answered, false, generation) == answered,
        spec_lookup_due(answered, same_inputs, generation) ==> spec_lookup_due(
            spec_after_lookup(answered, false, generation),
            same_inputs,
            generation,
        ),
{
}

/// GT-11. Services follow the account-level resolution: if a module's
/// services ran exactly while its earlier account-level resolution was
/// active, then after the change they run exactly while the new one is. A
/// room's resolution changes nothing about them, and the hook is told
/// exactly when the resolution changed.
pub proof fn lemma_gt11_services_run_exactly_while_active(
    scope: GateScope,
    before: Option<Resolution>,
    now: Resolution,
    has_services: bool,
    running: bool,
)
    ensures
        ({
            let change = spec_gate_change(scope, before, now, has_services);
            &&& change.notify <==> before != Some(now)
            &&& !(change.start_services && change.stop_services)
            &&& change.start_services || change.stop_services ==> change.notify
            &&& scope is Room ==> spec_services_after(running, change) == running
            &&& !has_services ==> spec_services_after(running, change) == running
            &&& scope is Account && running == (has_services && spec_was_active(before))
                ==> spec_services_after(running, change) == (has_services && now.active)
        }),
        spec_was_active(before) <==> (before matches Some(b) && b.active),
        !spec_was_active(None),
{
}

/// GT-15, in values: a word counts under an active resolution at any tier,
/// and under no inactive one, whichever check failed; it counts for no
/// module without a resolution, and for none without services.
pub proof fn lemma_gt15_cases()
    ensures
        spec_status_counts(
            Some(
                Resolution {
                    active: true,
                    tier: ServerTier::Spec,
                    reason: GateReason::Active(ServerTier::Spec),
                },
            ),
            true,
        ),
        spec_status_counts(
            Some(
                Resolution {
                    active: true,
                    tier: ServerTier::Unstable,
                    reason: GateReason::Active(ServerTier::Unstable),
                },
            ),
            true,
        ),
        !spec_status_counts(
            Some(Resolution { active: false, tier: ServerTier::Spec, reason: GateReason::Flag }),
            true,
        ),
        !spec_status_counts(
            Some(
                Resolution {
                    active: false,
                    tier: ServerTier::Unsupported,
                    reason: GateReason::Server,
                },
            ),
            true,
        ),
        !spec_status_counts(
            Some(
                Resolution {
                    active: false,
                    tier: ServerTier::StableFlag,
                    reason: GateReason::NetworkPolicy,
                },
            ),
            true,
        ),
        !spec_status_counts(None, true),
        !spec_status_counts(None, false),
        !spec_status_counts(
            Some(
                Resolution {
                    active: true,
                    tier: ServerTier::Spec,
                    reason: GateReason::Active(ServerTier::Spec),
                },
            ),
            false,
        ),
{
}

/// GT-15 beside GT-11. A word counts exactly while the module's services
/// run. `running` says whether they ran before a change of the module's
/// account-level resolution from `before` to `now`, and `held` whether the
/// feature state held a word of the module then. If the services ran exactly
/// while the earlier resolution was active, and a word was held only while
/// they ran, then: a word that arrived before the change counted exactly
/// while they ran; one that arrives after it counts exactly while they run;
/// with the module's words dropped when `gate_change` answers
/// `stop_services`, a word is still held only while they run; and a word
/// that arrives after a stop does not count.
pub proof fn lemma_gt15_a_word_counts_exactly_while_the_services_run(
    before: Option<Resolution>,
    now: Resolution,
    has_services: bool,
    running: bool,
    held: bool,
)
    requires
        running == (has_services && (before matches Some(b) && b.active)),
        held ==> running,
    ensures
        ({
            let change = spec_gate_change(GateScope::Account, before, now, has_services);
            let running_after = spec_services_after(running, change);
            let held_after = held && !change.stop_services;
            &&& spec_status_counts(before, has_services) == running
            &&& spec_status_counts(Some(now), has_services) == running_after
            &&& held_after ==> running_after
            &&& change.stop_services ==> !spec_status_counts(Some(now), has_services)
        }),
{
}

/// GT-12. The hooks run once: a step runs them exactly when the account was
/// not ready and is now resolved and syncing; a ready account stays ready,
/// and no later step runs them again.
pub proof fn lemma_gt12_ready_hooks_run_once(
    ready: bool,
    resolved: bool,
    syncing: bool,
    resolved_later: bool,
    syncing_later: bool,
)
    ensures
        ({
            let step = spec_ready_step(ready, resolved, syncing);
            let next = spec_ready_step(step.ready, resolved_later, syncing_later);
            &&& step.run_hooks <==> !ready && resolved && syncing
            &&& step.ready <==> ready || step.run_hooks
            &&& ready ==> !step.run_hooks && step.ready
            &&& step.run_hooks ==> !next.run_hooks
            &&& step.ready ==> next.ready && !next.run_hooks
        }),
{
}

/// GT-13. Facts are read again on a recovery: exactly when sync runs again
/// after an error or after going offline. A first start, and any change to a
/// state other than syncing, asks for nothing.
pub proof fn lemma_gt13_facts_are_read_again_on_recovery(last: SyncPhase, now: SyncPhase)
    ensures
        spec_refresh_due(last, now) <==> now is Syncing && (last is Offline || last is Error),
        spec_refresh_due(SyncPhase::Offline, SyncPhase::Syncing),
        spec_refresh_due(SyncPhase::Error, SyncPhase::Syncing),
        !spec_refresh_due(SyncPhase::Starting, SyncPhase::Syncing),
        !spec_refresh_due(SyncPhase::Syncing, SyncPhase::Syncing),
        !(now is Syncing) ==> !spec_refresh_due(last, now),
{
}

} // verus!
