// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What the switch of an experiment turns off: whether a module's
//! `labs.<id>` setting lets it run, whether what it shows in a room is
//! offered there, and how an event is drawn whose module is not active
//! (D651).
//!
//! Component 133 of [verification.md](../../../docs/verification.md),
//! properties SW-1 to SW-6. A feature module has a switch while it is an
//! experiment, and none afterwards.
//!
//! - [`switch_value`]: the `flag` that [`resolve`](crate::gate::resolve)
//!   takes for a module, from whether it has a switch and what reading that
//!   gave;
//! - [`offered_in_room`]: whether what a module shows in a room, such as the
//!   commands of its bots, is offered there. The power to act in the room
//!   does not matter to it, and every other check of the gate does;
//! - [`fallback_setting`]: the `messages.timeline.unsupported_events` that
//!   [`fallback_row`](crate::renderer::fallback_row) takes, so that `hide`
//!   leaves a trace of an event whose module is not active.
#[cfg(verus_only)]
use crate::gate::{
    CoreGate, RoomFacts, ServerFacts, ServerTier, spec_capability_blocks, spec_resolve, spec_tier,
    spec_transport_allowed,
};
use crate::gate::{FlagRead, GateReason, Resolution};
#[cfg(verus_only)]
use crate::renderer::{FallbackFacts, FallbackRow, spec_fallback_row};
use crate::renderer::{FallbackReason, UnsupportedEvents};
use vstd::prelude::*;

verus! {

/// SW-1. Whether a module's switch lets it run: it has none, or its setting
/// was read as the boolean `true`.
pub closed spec fn spec_switch_value(has_switch: bool, read: FlagRead) -> bool {
    has_switch ==> read == FlagRead::Value(true)
}

/// SW-2. Whether what a module shows in a room is offered there. The room's
/// resolution decides when there is one, and it stands in the way unless the
/// module is active or only the room predicate failed. Otherwise the
/// account's resolution decides, and without either nothing is offered.
pub closed spec fn spec_offered_in_room(
    account_level: Option<Resolution>,
    room: Option<Resolution>,
) -> bool {
    match (room, account_level) {
        (Some(there), _) => there.active || there.reason is Room,
        (None, Some(whole)) => whole.active,
        (None, None) => false,
    }
}

/// SW-4. The setting a fallback row is drawn by: `stub` in the place of
/// `hide` for an event whose module is not active, and the setting itself
/// for everything else.
pub closed spec fn spec_fallback_setting(
    reason: FallbackReason,
    setting: UnsupportedEvents,
) -> UnsupportedEvents {
    if reason is Inactive && setting is Hide {
        UnsupportedEvents::Stub
    } else {
        setting
    }
}

/// The resolution of a module that a check stopped, for the examples below.
pub open spec fn spec_stopped_by(reason: GateReason, tier: ServerTier) -> Resolution {
    Resolution { active: false, tier, reason }
}

/// Decides whether a module's switch lets it run, from whether the module
/// declares a switch and what reading `labs.<id>` for the context gave.
/// The answer is the `flag` that [`resolve`](crate::gate::resolve) takes.
///
/// SW-1: a module without a switch is on, whatever a read gave: its key is
/// no setting, so a value left in a file has no effect. A module with one is
/// on exactly when the setting was read as the boolean `true`; one that was
/// not read, or is not a boolean, is off (GT-8). SW-6: no precondition and
/// no panic.
pub fn switch_value(has_switch: bool, read: FlagRead) -> (on: bool)
    ensures
        on == spec_switch_value(has_switch, read),
        // SW-1. Without a switch, always on.
        !has_switch ==> on,
        // SW-1. With one, by its value, and off when it has none.
        has_switch ==> (on <==> read == FlagRead::Value(true)),
        has_switch && (read is NotBoolean || read is Unresolved) ==> !on,
{
    !has_switch || matches!(read, FlagRead::Value(true))
}

/// Decides whether what a module shows in a room, beyond acting there, is
/// offered in that room, from the module's account-level resolution and its
/// resolution in the room, each if there is one. A room has none until its
/// facts and settings arrive, and none while nothing watches it.
///
/// SW-2: with a room resolution, exactly when the module is active there or
/// the first check that failed is the room predicate, which is the last
/// check (GT-4). Without one, exactly when the account-level resolution is
/// there and active. SW-3 says the same of the gate's checks. SW-6: no
/// precondition and no panic.
pub fn offered_in_room(account_level: Option<Resolution>, room: Option<Resolution>) -> (offered:
    bool)
    ensures
        offered == spec_offered_in_room(account_level, room),
        // SW-2. The room's resolution decides when there is one.
        room matches Some(there) ==> (offered <==> there.active || there.reason is Room),
        // SW-2. Otherwise the account's does.
        room is None ==> (offered <==> (account_level matches Some(whole) && whole.active)),
        // SW-2. Neither: not offered.
        room is None && account_level is None ==> !offered,
{
    match (room, account_level) {
        (Some(there), _) => there.active || matches!(there.reason, GateReason::Room),
        (None, Some(whole)) => whole.active,
        (None, None) => false,
    }
}

/// Decides which `messages.timeline.unsupported_events` a fallback row is drawn by,
/// from why the row went to the fallback and the resolved setting. The
/// answer is the `setting` that
/// [`fallback_row`](crate::renderer::fallback_row) takes.
///
/// SW-4: `hide` is for events Kyubi does not know. For an event whose module
/// is not active it counts as `stub`; `show` and `stub` stay, and for every
/// other reason the setting is unchanged. SW-5 says what that does to the
/// row. SW-6: no precondition and no panic.
pub fn fallback_setting(reason: FallbackReason, setting: UnsupportedEvents) -> (r:
    UnsupportedEvents)
    ensures
        r == spec_fallback_setting(reason, setting),
        // SW-4. Each answer, exactly when.
        r is Show <==> setting is Show,
        r is Hide <==> setting is Hide && (reason is NoRenderer || reason is ParseFailed),
        r is Stub <==> setting is Stub || (setting is Hide && reason is Inactive),
{
    match (reason, setting) {
        (FallbackReason::Inactive, UnsupportedEvents::Hide) => UnsupportedEvents::Stub,
        _ => setting,
    }
}

/// SW-1 at the gate: a module is off because of its flag exactly when it has
/// a switch that was not read as `true`. So a module without a switch is
/// never off for that reason, whatever stands in a settings file.
pub proof fn lemma_sw1_only_a_switch_turns_a_module_off(
    has_switch: bool,
    read: FlagRead,
    gate: CoreGate,
    server: ServerFacts,
    room: Option<&RoomFacts>,
)
    ensures
        spec_resolve(gate, spec_switch_value(has_switch, read), server, room).reason is Flag
            <==> has_switch && (read == FlagRead::Value(false) || read is NotBoolean
            || read is Unresolved),
{
    let on = spec_switch_value(has_switch, read);
    crate::gate::lemma_gt4_reason_is_first_failed_check(gate, on, server, room);
}

/// SW-2 in values, with a list that everybody may read and not everybody may
/// add to, as pinned messages are, as the example. `whole`
/// is the module active for the account, `off` its switch set off, and
/// `no_power` a room where the account may not pin.
pub proof fn lemma_sw2_pinned_messages_by_example(tier: ServerTier)
    ensures
        ({
            let whole = Resolution { active: true, tier, reason: GateReason::Active(tier) };
            let off = spec_stopped_by(GateReason::Flag, tier);
            let no_power = spec_stopped_by(GateReason::Room, tier);
            // Everybody reads the list, with the power to pin or without.
            &&& spec_offered_in_room(Some(whole), Some(whole))
            &&& spec_offered_in_room(
                Some(whole),
                Some(no_power),
            )
            // The switch set off for this one room takes it away, and set on
            // for it brings it back.
            &&& !spec_offered_in_room(Some(whole), Some(off))
            &&& spec_offered_in_room(Some(off), Some(whole))
            &&& spec_offered_in_room(
                Some(off),
                Some(no_power),
            )
            // Nothing is known of the room yet: the account's answer stands.
            &&& spec_offered_in_room(Some(whole), None)
            &&& !spec_offered_in_room(Some(off), None)
            &&& !spec_offered_in_room(
                None,
                None,
            )
            // Any other check that fails takes it away.
            &&& !spec_offered_in_room(
                Some(whole),
                Some(spec_stopped_by(GateReason::NetworkPolicy, tier)),
            )
            &&& !spec_offered_in_room(Some(whole), Some(spec_stopped_by(GateReason::Server, tier)))
            &&& !spec_offered_in_room(
                Some(whole),
                Some(spec_stopped_by(GateReason::Capability, tier)),
            )
        }),
{
}

/// SW-3. The offer against the gate. For a resolution that
/// [`resolve`](crate::gate::resolve) gave a room, whatever the account's is:
/// offered exactly when every check but the room predicate passes. So a room
/// whose switch is off never offers it, and where the room's switch is the
/// account's, the answer before the room's facts arrive is the one after.
pub proof fn lemma_sw3_every_check_but_the_room_predicate(
    account_level: Option<Resolution>,
    gate: CoreGate,
    flag: bool,
    server: ServerFacts,
    facts: &RoomFacts,
)
    ensures
        ({
            let there = spec_resolve(gate, flag, server, Some(facts));
            let whole = spec_resolve(gate, flag, server, None);
            let checks = flag && spec_transport_allowed(gate.transport, server.policy) && !(
            spec_tier(gate.server, server) is Unsupported) && !spec_capability_blocks(gate, server);
            &&& spec_offered_in_room(account_level, Some(there)) <==> checks
            &&& !flag ==> !spec_offered_in_room(account_level, Some(there))
            &&& spec_offered_in_room(Some(whole), None) <==> checks
        }),
{
    crate::gate::lemma_gt4_the_room_check_is_last(gate, flag, server, facts);
}

/// SW-5. What the fallback's table then draws, for `row`, the row it gives
/// an event whose module is not active: never the hidden row, but for an
/// edit, which is hidden under every setting (RN-5); a one-line stub under
/// `hide` as under `stub`; and what it draws under `show` otherwise.
pub proof fn lemma_sw5_an_inactive_modules_event_leaves_a_trace(
    facts: FallbackFacts,
    setting: UnsupportedEvents,
    row: FallbackRow,
)
    requires
        spec_fallback_row(facts, spec_fallback_setting(FallbackReason::Inactive, setting), row),
    ensures
        !facts.state && !facts.replaces ==> !(row is Hidden),
        row is Hidden <==> !facts.state && facts.replaces,
        !facts.state && !facts.replaces && !(setting is Show) ==> row is MessageStub,
        setting is Show ==> spec_fallback_row(facts, UnsupportedEvents::Show, row),
{
    let drawn_by = spec_fallback_setting(FallbackReason::Inactive, setting);
    crate::renderer::lemma_rn4_rows_and_the_setting(facts, drawn_by, row);
}

/// SW-4, SW-5. An event Kyubi does not know, and one its renderer could not
/// parse, are drawn by the setting as it is: under `hide`, a message-like
/// one is hidden.
pub proof fn lemma_sw5_hide_still_hides_the_unknown(
    facts: FallbackFacts,
    reason: FallbackReason,
    row: FallbackRow,
)
    requires
        !(reason is Inactive),
        spec_fallback_row(facts, spec_fallback_setting(reason, UnsupportedEvents::Hide), row),
    ensures
        row is Hidden <==> !facts.state,
{
    let drawn_by = spec_fallback_setting(reason, UnsupportedEvents::Hide);
    crate::renderer::lemma_rn4_rows_and_the_setting(facts, drawn_by, row);
}

} // verus!
