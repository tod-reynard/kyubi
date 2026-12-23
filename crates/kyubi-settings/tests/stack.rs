// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where a layer may stand (`kyubi_core::settings::LayerStack::new`, SR-25
//! and SR-26 of
//! [verification.md](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! The expected answers come from
//! [configuration.md](../../../docs/configuration.md): only profiles and
//! spaces form a chain, so only their layers have a place in one; and a
//! `policy` value comes from the user's lock file, from the machine's policy
//! file, or is derived by kyubi, and from nowhere else.

use kyubi_core::settings::{
    Layer, LayerKey, LayerStack, Scope, Source, SpaceChain, SpaceGraph, StackError, StartKind,
    space_chain,
};

const SCOPES: [Scope; 8] = [
    Scope::Default,
    Scope::Application,
    Scope::Profile,
    Scope::Account,
    Scope::Space,
    Scope::Room,
    Scope::Session,
    Scope::Policy,
];

const SOURCES: [Source; 7] = [
    Source::BuiltIn,
    Source::File,
    Source::Sync,
    Source::CommandLine,
    Source::Session,
    Source::MachinePolicy,
    Source::Derived,
];

/// The room or space of the contexts below.
const PLACE: &[u8] = b"!place:hs.test";

/// The answer to a stack of one empty layer, in a context whose chain holds
/// the layer's table where its scope has one.
fn stack_of(scope: Scope, depth: u8, source: Source) -> Result<(), StackError> {
    let graph = SpaceGraph { rooms: Vec::new() };
    let (chain, table) = match scope {
        Scope::Room => (space_chain(&graph, PLACE, StartKind::Room), true),
        Scope::Space => (space_chain(&graph, PLACE, StartKind::Space), true),
        _ => (SpaceChain::none(), false),
    };
    let layer = Layer {
        key: LayerKey {
            scope,
            depth,
            condition: None,
            source,
        },
        table: table.then(|| PLACE.to_vec()),
        settings_parent: None,
        entries: Vec::new(),
    };
    LayerStack::new(vec![layer], &chain).map(|_| ())
}

/// SR-25: a depth other than 0 is refused in the six scopes without a
/// chain. A profile may stand at any depth: the design cuts a chain longer
/// than eight and leaves it open who refuses a deeper layer. The space's
/// chain here has one entry, so a deeper space layer is not the context's.
#[test]
fn only_profiles_and_spaces_have_a_place_in_a_chain() {
    for (at, scope) in SCOPES.into_iter().enumerate() {
        for depth in [0, 1, 255] {
            let got = stack_of(scope, depth, Source::File);
            let fits = match (scope, depth) {
                (_, 0) | (Scope::Profile, _) => got.is_ok(),
                (Scope::Space, _) => matches!(got, Err(StackError::ChainMismatch)),
                _ => matches!(got, Err(StackError::StrayDepth)),
            };
            assert!(fits, "scope {at} at depth {depth}");
        }
    }
}

/// SR-26: a policy layer from any but the three sources is refused, and no
/// other scope is refused for its source, which the design does not ask for.
#[test]
fn a_policy_layer_has_one_of_three_sources() {
    for (at, scope) in SCOPES.into_iter().enumerate() {
        for (n, source) in SOURCES.into_iter().enumerate() {
            let got = stack_of(scope, 0, source);
            let stray = scope == Scope::Policy
                && !matches!(
                    source,
                    Source::File | Source::MachinePolicy | Source::Derived
                );
            let fits = if stray {
                matches!(got, Err(StackError::StrayPolicy))
            } else {
                got.is_ok()
            };
            assert!(fits, "scope {at} from source {n}");
        }
    }
}
