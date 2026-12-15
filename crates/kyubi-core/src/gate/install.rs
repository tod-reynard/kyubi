// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Module actions on a space browser: which of the feature modules' actions
//! a space browser installs.
//!
//! Component 8 of [verification.md](../../../../docs/verification.md),
//! property GT-16. `kyubi-ui` installs a module's action handlers on a
//! panel's element only where the core's resolution for the panel's context
//! says the module is active
//! ([features-and-mscs.md](../../../../docs/features-and-mscs.md#actions-and-palette-entries)).
//! A space browser has an account and no room, so the module's account-level
//! resolution answers for it. For each registered action the browser asks
//! here (D15):
//!
//! - [`browser_installs`]: whether the browser installs the action's
//!   handler, from whether the action is the browser's own module's, whether
//!   its `when` predicate matches the browser's key context, and its
//!   module's account-level resolution.
//!
//! Matching a predicate against a key context is GPUI's and stays in the
//! shell. Nothing here holds a Matrix identifier or an action's name.
use super::Resolution;
#[cfg(verus_only)]
use super::{GateReason, ServerTier};
use vstd::prelude::*;

verus! {

/// GT-16. Whether a space browser installs an action of a module: the
/// module's account-level resolution is there and active, and the action is
/// the browser's own module's or its `when` predicate matches the browser's
/// key context.
pub closed spec fn spec_browser_installs(
    own_module: bool,
    meant_for: bool,
    account_level: Option<Resolution>,
) -> bool {
    (own_module || meant_for) && (account_level matches Some(r) && r.active)
}

/// Decides whether a space browser installs the handler of one registered
/// action. `own_module` says whether the action is registered by the
/// browser's own module (`spaces`), `meant_for` whether the action's `when`
/// predicate matches the browser's key context, and `account_level` is the
/// action's module's resolution in the account-level list of the browser's
/// account (`None` when it has none).
///
/// GT-16: the handler is installed exactly when the module's account-level
/// resolution is active and the action is the browser's own module's or is
/// meant for the browser. Two readings the owner has not confirmed are built
/// in, as `kyubi-ui` had them on 2026-12-13: an action of the browser's own
/// module is installed whatever its `when`; and the account-level resolution
/// decides for every action, so one whose handler wants a room is installed
/// too, with no room to give it. No precondition and no panic.
pub fn browser_installs(
    own_module: bool,
    meant_for: bool,
    account_level: Option<Resolution>,
) -> (installs: bool)
    ensures
        installs == spec_browser_installs(own_module, meant_for, account_level),
        installs <==> (own_module || meant_for) && (account_level matches Some(r) && r.active),
        // A module that is not active at account level installs nothing.
        account_level is None ==> !installs,
        (account_level matches Some(r) && !r.active) ==> !installs,
        // Reading: the browser's own module's actions, whatever their `when`.
        own_module && (account_level matches Some(r) && r.active) ==> installs,
        // Another module's action, exactly when it is meant for the browser.
        !own_module ==> (installs <==> meant_for && (account_level matches Some(r) && r.active)),
{
    let active = match account_level {
        Some(r) => r.active,
        None => false,
    };
    (own_module || meant_for) && active
}

/// GT-16, in values, for an active and an inactive account-level resolution
/// and for none: each of the four kinds of action under each.
pub proof fn lemma_gt16_cases()
    ensures
        ({
            let active = Some(
                Resolution {
                    active: true,
                    tier: ServerTier::Spec,
                    reason: GateReason::Active(ServerTier::Spec),
                },
            );
            let off = Some(
                Resolution { active: false, tier: ServerTier::Spec, reason: GateReason::Flag },
            );
            // The browser's own module's action that is meant for it.
            &&& spec_browser_installs(
                true,
                true,
                active,
            )
            // Its own module's action that is not: installed (a reading).
            &&& spec_browser_installs(
                true,
                false,
                active,
            )
            // Another module's action that is meant for it.
            &&& spec_browser_installs(
                false,
                true,
                active,
            )
            // Another module's action that is not.
            &&& !spec_browser_installs(
                false,
                false,
                active,
            )
            // Nothing of a module that is inactive, or not resolved yet.
            &&& !spec_browser_installs(true, true, off)
            &&& !spec_browser_installs(true, false, off)
            &&& !spec_browser_installs(false, true, off)
            &&& !spec_browser_installs(false, false, off)
            &&& !spec_browser_installs(true, true, None)
            &&& !spec_browser_installs(true, false, None)
            &&& !spec_browser_installs(false, true, None)
            &&& !spec_browser_installs(false, false, None)
        }),
{
}

/// GT-16. The account-level resolution decides: no action of a module whose
/// account-level resolution is missing or inactive is installed, whatever
/// the action; under an active one an action is left out only when it is
/// another module's and not meant for the browser; and the `when` predicate
/// plays no part for the browser's own module (a reading).
pub proof fn lemma_gt16_the_account_level_resolution_decides(
    own_module: bool,
    meant_for: bool,
    other_meant_for: bool,
    account_level: Option<Resolution>,
)
    ensures
        !(account_level matches Some(r) && r.active) ==> !spec_browser_installs(
            own_module,
            meant_for,
            account_level,
        ),
        (account_level matches Some(r) && r.active) ==> (!spec_browser_installs(
            own_module,
            meant_for,
            account_level,
        ) <==> !own_module && !meant_for),
        spec_browser_installs(true, meant_for, account_level) == spec_browser_installs(
            true,
            other_meant_for,
            account_level,
        ),
{
}

} // verus!
