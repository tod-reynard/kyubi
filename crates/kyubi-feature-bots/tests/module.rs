// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The bots module's declaration: active wherever its flag is on, on every
//! route, and off until the user turns it on.

use kyubi_core::egress::NetworkPolicy;
use kyubi_feature_api::FeatureModule as _;
use kyubi_feature_api::registry::{CoreDefaults, ModuleEntry, Modules};
use kyubi_feature_bots::{BOTS_FLAG, Bots, ID};
use kyubi_matrix::account::facts::ServerFactsData;

fn modules() -> Modules {
    Modules::freeze([&Bots as &'static dyn kyubi_feature_api::FeatureModule])
}

#[test]
fn the_module_is_active_exactly_where_its_flag_is_on() {
    let modules = modules();
    for policy in [
        NetworkPolicy::Tor,
        NetworkPolicy::TorExternal,
        NetworkPolicy::Proxy,
        NetworkPolicy::Direct,
    ] {
        for flag in [false, true] {
            let facts = ServerFactsData {
                versions: vec![(1, 1)],
                flags: Vec::new(),
                capabilities: Vec::new(),
                policy,
            };
            let answers = modules.resolve(&mut |_: &ModuleEntry| flag, &facts, None);
            let (id, resolution) = answers.first().expect("one module");
            assert_eq!(*id, ID);
            assert_eq!(resolution.active, flag);
        }
    }
    assert_eq!(BOTS_FLAG.metas[0].key, "features.bots");
}

/// A proposal in review is off until somebody turns it on (RG-10), and is
/// listed as an experiment.
#[test]
fn the_declaration_passes_the_startup_checks() {
    let modules = modules();
    modules.check_declarations().expect("the gate and the flag");
    assert_eq!(modules.experimental(), [ID.as_str()]);
    modules
        .check(&CoreDefaults::default(), true)
        .expect("no clash with itself");
    assert!(Bots.composer_commands().is_empty());
}
