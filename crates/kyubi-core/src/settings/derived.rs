// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The derived policy values: the policy layer no file holds
//! ([configuration.md](../../../../docs/configuration.md), *Derived policy
//! values*; SR-15).
//!
//! The shell passes what it found of the Tails and Whonix markers, the
//! resolved `network.tor.detect_environment`, and the network policy of the
//! context's account. [`derived_policy`] returns the layer. Which findings
//! count as Tails or Whonix is NP-6, in [`crate::network`].
#[cfg(verus_only)]
use super::fold::{
    Placed, contribution, defines, lemma_steps_push, lemma_vfold_push, spec_resolve, steps,
    value_at,
};
#[cfg(verus_only)]
use super::layer::{Facts, LayerModel, MetaModel};
use super::layer::{Layer, LayerKey, Scope, Source};
#[cfg(verus_only)]
use super::order::{
    SafeOrder, at_least_as_safe, lemma_safe_end_is_least, lemma_safe_reflexive, safe_end,
};
use super::value::Value;
#[cfg(verus_only)]
use super::value::{ValueModel, entries_model, has_key, index_of, lemma_index_of, lookup};
use crate::egress::NetworkPolicy;
use crate::network::{EnvFindings, Environment, classify_environment};
#[cfg(verus_only)]
use crate::network::{spec_classify, spec_env_in_force};
use vstd::prelude::*;

verus! {

/// The key of the setting that requires Tor.
pub const REQUIRE_TOR: &str = "network.tor.required";

/// The key of the setting that turns calls on.
pub const CALLS: &str = "privacy.third_parties.calls";

/// The key of the derived policy layer: a plain policy layer whose source is
/// `Derived`, the highest of the three policy sources (SR-4).
pub open spec fn derived_key() -> LayerKey {
    LayerKey { scope: Scope::Policy, depth: 0, condition: None, source: Source::Derived }
}

/// SR-15. Whether Tor is required: the environment facts classify as Tails
/// or Whonix, and `network.tor.detect_environment` is on.
pub open spec fn tor_is_required(env: EnvFindings, detect_environment: bool) -> bool {
    detect_environment && !(spec_classify(env) is Plain)
}

/// SR-15. Whether calls are off: the account's network policy is `tor`,
/// `tor-external` or `proxy` (D48). Only a `direct` account is offered
/// calls.
pub open spec fn calls_are_off(account: Option<NetworkPolicy>) -> bool {
    account == Some(NetworkPolicy::Tor) || account == Some(NetworkPolicy::TorExternal) || account
        == Some(NetworkPolicy::Proxy)
}

/// SR-15. The values of the derived policy layer.
pub open spec fn spec_derived_entries(
    env: EnvFindings,
    detect_environment: bool,
    account: Option<NetworkPolicy>,
) -> Seq<(Seq<char>, ValueModel)> {
    let tor = if tor_is_required(env, detect_environment) {
        seq![(REQUIRE_TOR@, ValueModel::Bool(true))]
    } else {
        Seq::empty()
    };
    let calls = if calls_are_off(account) {
        seq![(CALLS@, ValueModel::Bool(false))]
    } else {
        Seq::empty()
    };
    tor + calls
}

/// SR-15. The derived policy layer.
pub open spec fn spec_derived_policy(
    env: EnvFindings,
    detect_environment: bool,
    account: Option<NetworkPolicy>,
) -> LayerModel {
    LayerModel {
        key: derived_key(),
        table: None,
        settings_parent: None,
        entries: spec_derived_entries(env, detect_environment, account),
    }
}

/// SR-15. Computes the derived policy values for a context: the policy
/// layer kyubi forces from the environment and the account registry.
///
/// It holds `network.tor.required = true` exactly when the environment facts
/// classify as Tails or Whonix and `detect_environment` is true, and
/// `privacy.third_parties.calls = false` exactly when `account` is `tor`, `tor-external`
/// or `proxy` (D48). Each value is the safe end of its key's safety order, so
/// adding the layer can only make a result safer. The result depends on the
/// three inputs alone: `account` is `None` for a context without an account.
pub fn derived_policy(
    env: EnvFindings,
    detect_environment: bool,
    account: Option<NetworkPolicy>,
) -> (layer: Layer)
    ensures
        layer@ == spec_derived_policy(env, detect_environment, account),
{
    let mut entries: Vec<(String, Value)> = Vec::new();
    if detect_environment && !matches!(classify_environment(env), Environment::Plain) {
        entries.push((REQUIRE_TOR.to_owned(), Value::Bool(true)));
    }
    if matches!(
        account,
        Some(NetworkPolicy::Tor | NetworkPolicy::TorExternal | NetworkPolicy::Proxy)
    ) {
        entries.push((CALLS.to_owned(), Value::Bool(false)));
    }
    proof {
        assert(entries_model(entries@) =~= spec_derived_entries(env, detect_environment, account));
    }
    Layer {
        key: LayerKey { scope: Scope::Policy, depth: 0, condition: None, source: Source::Derived },
        table: None,
        settings_parent: None,
        entries,
    }
}

/// SR-15, NP-9. The derived policy and the account policy read one system.
/// Tor is required exactly when the system in force is Tails or Whonix: the
/// one the markers classify as while `network.tor.detect_environment` is on,
/// and a plain system while it is off, which is the system `policy_check`
/// reads (NP-9). So with detection off neither treats the system as Tails
/// or Whonix, and with it on both do.
pub proof fn lemma_sr15_tor_is_required_on_the_system_in_force(
    env: EnvFindings,
    detect_environment: bool,
)
    ensures
        tor_is_required(env, detect_environment) <==> !(spec_env_in_force(
            spec_classify(env),
            detect_environment,
        ) is Plain),
        !detect_environment ==> !tor_is_required(env, detect_environment),
{
}

/// SR-15. What the derived policy layer holds: `network.tor.required = true`
/// exactly when Tor is required, `privacy.third_parties.calls = false` exactly when calls
/// are off, and no other key.
pub proof fn lemma_sr15_derived_policy_holds_exactly_its_rules(
    env: EnvFindings,
    detect_environment: bool,
    account: Option<NetworkPolicy>,
    key: Seq<char>,
)
    ensures
        lookup(spec_derived_entries(env, detect_environment, account), key) == if key
            == REQUIRE_TOR@ && tor_is_required(env, detect_environment) {
            Some(ValueModel::Bool(true))
        } else if key == CALLS@ && calls_are_off(account) {
            Some(ValueModel::Bool(false))
        } else {
            None
        },
{
    let e = spec_derived_entries(env, detect_environment, account);
    lemma_index_of(e, key);
    let at = index_of(e, key);
    assert(REQUIRE_TOR@ != CALLS@);
    if tor_is_required(env, detect_environment) && calls_are_off(account) {
        assert(e[0] == (REQUIRE_TOR@, ValueModel::Bool(true)));
        assert(e[1] == (CALLS@, ValueModel::Bool(false)));
    } else if tor_is_required(env, detect_environment) {
        assert(e[0] == (REQUIRE_TOR@, ValueModel::Bool(true)));
    } else if calls_are_off(account) {
        assert(e[0] == (CALLS@, ValueModel::Bool(false)));
    }
}

/// SR-15. Every value of the derived policy layer is the safe end of its
/// key's safety order: `network.tor.required` is ordered `true ⊑ false` and
/// `privacy.third_parties.calls` has `safe = false`.
pub proof fn lemma_sr15_derived_values_are_safe_ends(
    env: EnvFindings,
    detect_environment: bool,
    account: Option<NetworkPolicy>,
    key: Seq<char>,
)
    ensures
        ({
            let e = spec_derived_entries(env, detect_environment, account);
            &&& key == REQUIRE_TOR@ && has_key(e, key) ==> safe_end(
                SafeOrder::Bool(true),
                e[index_of(e, key)].1,
            )
            &&& key == CALLS@ && has_key(e, key) ==> safe_end(
                SafeOrder::Bool(false),
                e[index_of(e, key)].1,
            )
            &&& has_key(e, key) ==> key == REQUIRE_TOR@ || key == CALLS@
        }),
{
    lemma_sr15_derived_policy_holds_exactly_its_rules(env, detect_environment, account, key);
}

/// SR-15. A trusted policy layer whose value for a key is the safe end of
/// the key's safety order, applied after every other layer, can only make
/// the result safer: `resolve(with) ⊑ resolve(without)`.
pub proof fn lemma_sr15_safe_end_policy_only_tightens(
    s: Seq<Placed>,
    policy: Placed,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        meta.order is Some,
        policy.trusted,
        policy.layer.key.scope is Policy,
        defines(policy, key) ==> safe_end(meta.order->0, value_at(policy, key)),
    ensures
        at_least_as_safe(
            meta.order->0,
            spec_resolve(s.push(policy), key, meta, facts).value,
            spec_resolve(s, key, meta, facts).value,
        ),
{
    let order = meta.order->0;
    let before = spec_resolve(s, key, meta, facts).value;
    lemma_steps_push(s, policy, key, meta, facts);
    match contribution(policy, key, meta, facts) {
        Some(step) => {
            lemma_vfold_push(meta, steps(s, key, meta, facts), step);
            lemma_safe_end_is_least(order, step.value, before);
        },
        None => {
            lemma_safe_reflexive(order, before);
        },
    }
}

/// SR-15. Derived values only tighten. With the derived policy layer added
/// to a stack, every key resolves to a value at least as safe as without
/// it, when the metadata of the two keys it may hold gives them the orders
/// its rules name. A key the layer does not hold resolves to the same value.
pub proof fn lemma_sr15_derived_values_only_tighten(
    s: Seq<Placed>,
    env: EnvFindings,
    detect_environment: bool,
    account: Option<NetworkPolicy>,
    key: Seq<char>,
    meta: MetaModel,
    facts: Facts,
)
    requires
        key == REQUIRE_TOR@ ==> meta.order == Some(SafeOrder::Bool(true)),
        key == CALLS@ ==> meta.order == Some(SafeOrder::Bool(false)),
    ensures
        ({
            let derived = Placed {
                layer: spec_derived_policy(env, detect_environment, account),
                trusted: true,
            };
            let with = spec_resolve(s.push(derived), key, meta, facts);
            let without = spec_resolve(s, key, meta, facts);
            &&& meta.order is Some ==> at_least_as_safe(meta.order->0, with.value, without.value)
            &&& key != REQUIRE_TOR@ && key != CALLS@ ==> with == without
        }),
{
    let derived = Placed {
        layer: spec_derived_policy(env, detect_environment, account),
        trusted: true,
    };
    lemma_sr15_derived_values_are_safe_ends(env, detect_environment, account, key);
    lemma_steps_push(s, derived, key, meta, facts);
    if meta.order is Some {
        lemma_sr15_safe_end_policy_only_tightens(s, derived, key, meta, facts);
    }
}

} // verus!
