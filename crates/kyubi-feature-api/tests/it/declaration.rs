// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The startup check of module declarations (RG-9, RG-10): the conversion
//! of a module's gate and flag into the core's `ModuleDeclaration`, and
//! `Modules::check_declarations` on test modules that, between them, break
//! every rule, beside one that breaks none. How a flag is read (RG-12) is
//! checked over every reading, and on a module that registers no flag.

use kyubi_core::egress::Transport;
use kyubi_core::registry::{
    DeclaredClass, DeclaredSwitch, FlagDefault, FlagFields, FlagMerge, FlagRead, Maturity,
    ModuleDeclaration, RegisteredMerge, check_declaration, flag_as_read,
};
use kyubi_feature_api::declaration::{Faulty, broken_rules, declaration_of};
use kyubi_feature_api::gate::{
    DestinationClass, EgressNeed, Gate, Maturity as GateMaturity, ServerRequirement, TransportNeeds,
};
use kyubi_feature_api::registry::Modules;
use kyubi_feature_api::{FeatureModule, ModuleId, ModuleInfo, feature_flag};
use kyubi_settings::SettingGroup;

static INFO: ModuleInfo = ModuleInfo {
    title: "Test",
    description: "A test module.",
    mscs: &[],
    docs: "adding-a-module",
};

/// A module made of a gate and its settings.
struct Declared {
    id: &'static str,
    gate: &'static Gate,
    settings: &'static [&'static SettingGroup],
}

impl FeatureModule for Declared {
    fn id(&self) -> ModuleId {
        ModuleId::new(self.id)
    }
    fn info(&self) -> &ModuleInfo {
        &INFO
    }
    fn gate(&self) -> &Gate {
        self.gate
    }
    fn settings(&self) -> &'static [&'static SettingGroup] {
        self.settings
    }
}

const fn egress(
    destination: DestinationClass,
    transport: Transport,
    switch: Option<&'static str>,
) -> EgressNeed {
    EgressNeed {
        destination,
        transport,
        switch,
    }
}

const fn gate(
    maturity: GateMaturity,
    transport: TransportNeeds,
    egress: &'static [EgressNeed],
) -> Gate {
    Gate {
        maturity,
        server: ServerRequirement::ClientOnly { stable_since: None },
        capability: None,
        transport,
        egress,
        room: None,
    }
}

// Sound: in the spec, HTTP only, its own homeserver, on by default.
feature_flag! {
    static DECL_SOUND_FLAG: decl_sound {
        title: "Sound",
        description: "A test module that breaks no rule.",
        default: true,
        merge: Replace,
        restricted: false,
        tags: [],
    }
}
static SOUND_SETTINGS: [&SettingGroup; 1] = [&DECL_SOUND_FLAG];
static SOUND_GATE: Gate = gate(
    GateMaturity::Spec,
    TransportNeeds::HttpOnly,
    &[egress(DestinationClass::Homeserver, Transport::Tcp, None)],
);
static SOUND: Declared = Declared {
    id: "decl_sound",
    gate: &SOUND_GATE,
    settings: &SOUND_SETTINGS,
};

// Leaky: a third party without a switch, a switch on its homeserver entry,
// UDP over HTTP only, and a flag on by default merged by `replace`.
feature_flag! {
    static DECL_LEAKY_FLAG: decl_leaky {
        title: "Leaky",
        description: "A test module whose egress breaks the rules.",
        default: true,
        merge: Replace,
        restricted: false,
        tags: [],
    }
}
static LEAKY_SETTINGS: [&SettingGroup; 1] = [&DECL_LEAKY_FLAG];
static LEAKY_GATE: Gate = gate(
    GateMaturity::Accepted,
    TransportNeeds::HttpOnly,
    &[
        egress(DestinationClass::ThirdParty, Transport::Tcp, None),
        egress(
            DestinationClass::Homeserver,
            Transport::Tcp,
            Some("features.decl_leaky"),
        ),
        egress(
            DestinationClass::ThirdParty,
            Transport::Udp,
            Some("features.decl_leaky"),
        ),
    ],
);
static LEAKY: Declared = Declared {
    id: "decl_leaky",
    gate: &LEAKY_GATE,
    settings: &LEAKY_SETTINGS,
};

// Webby: an experimental webview with no egress entries, its flag on by
// default though `tighten-only`.
feature_flag! {
    static DECL_WEBBY_FLAG: decl_webby {
        title: "Webby",
        description: "A test module whose webview is undeclared.",
        default: true,
        merge: TightenOnly,
        restricted: false,
        tags: [],
    }
}
static WEBBY_SETTINGS: [&SettingGroup; 1] = [&DECL_WEBBY_FLAG];
static WEBBY_GATE: Gate = gate(GateMaturity::Experimental, TransportNeeds::Webview, &[]);
static WEBBY: Declared = Declared {
    id: "decl_webby",
    gate: &WEBBY_GATE,
    settings: &WEBBY_SETTINGS,
};

// Bare: an experimental module that registers no flag at all.
static BARE_GATE: Gate = gate(GateMaturity::Experimental, TransportNeeds::HttpOnly, &[]);
static BARE: Declared = Declared {
    id: "decl_bare",
    gate: &BARE_GATE,
    settings: &[],
};

#[test]
fn the_conversion_copies_every_field() {
    let declared = declaration_of(&LEAKY);
    assert!(matches!(declared.maturity, Maturity::Accepted));
    assert!(matches!(
        declared.transport,
        kyubi_core::gate::TransportNeeds::HttpOnly
    ));
    assert!(declared.flag_default_on);
    assert!(matches!(declared.flag_merge, FlagMerge::Replace));
    let entries: Vec<_> = declared
        .egress
        .iter()
        .map(|e| {
            (
                matches!(e.class, DeclaredClass::ThirdParty),
                matches!(e.transport, Transport::Udp),
                match e.switch {
                    DeclaredSwitch::None => "none",
                    DeclaredSwitch::ModuleFlag => "flag",
                    DeclaredSwitch::OtherSetting => "other",
                },
            )
        })
        .collect();
    assert_eq!(
        entries,
        [
            (true, false, "none"),
            (false, false, "flag"),
            (true, true, "flag")
        ]
    );
    let webby = declaration_of(&WEBBY);
    assert!(matches!(webby.flag_merge, FlagMerge::TightenOnly));
}

#[test]
fn every_rule_is_reported_for_the_module_that_breaks_it() {
    let sound = check_declaration(&declaration_of(&SOUND));
    assert_eq!(broken_rules(sound).len(), 0);
    let leaky = broken_rules(check_declaration(&declaration_of(&LEAKY)));
    assert_eq!(
        leaky,
        [
            "a third-party egress entry has no switch",
            "an egress entry that is not third-party has a switch",
            "a UDP egress entry with HTTP-only transport",
            "a flag that is on by default on a module that reaches a third party or needs more than HTTP",
            "a flag that is not tighten-only on a module that reaches a third party or needs more than HTTP",
        ]
    );
    let webby = broken_rules(check_declaration(&declaration_of(&WEBBY)));
    assert_eq!(
        webby,
        [
            "a webview without its flagged third-party TCP and UDP entries",
            "a flag that is on by default on a module that reaches a third party or needs more than HTTP",
            "an experimental module's flag is on by default",
        ]
    );
}

/// RG-12: only a default of `false` is off and only `tighten-only` is
/// tighten-only; no flag reads as on by default and `replace`, and under
/// that reading every test module has each fault it has under any flag
/// it could register.
#[test]
fn rg12_a_flag_as_read_only_adds_faults() {
    let missing = flag_as_read(FlagRead::Missing);
    assert!(missing.default_on);
    assert!(matches!(missing.merge, FlagMerge::Replace));
    let with = |module: &Declared, flag: FlagFields| {
        let declared = declaration_of(module);
        broken_rules(check_declaration(&ModuleDeclaration {
            flag_default_on: flag.default_on,
            flag_merge: flag.merge,
            ..declared
        }))
    };
    for default in [FlagDefault::On, FlagDefault::Off, FlagDefault::Unread] {
        for merge in [
            RegisteredMerge::Replace,
            RegisteredMerge::DeepMerge,
            RegisteredMerge::Union,
            RegisteredMerge::TightenOnly,
        ] {
            let read = flag_as_read(FlagRead::Registered { default, merge });
            assert_eq!(
                read.default_on,
                !matches!(default, FlagDefault::Off),
                "{default:?}"
            );
            assert_eq!(
                matches!(read.merge, FlagMerge::TightenOnly),
                matches!(merge, RegisteredMerge::TightenOnly),
                "{merge:?}"
            );
            for module in [&SOUND, &LEAKY, &WEBBY, &BARE] {
                let without = with(module, missing);
                for rule in with(module, read) {
                    assert!(without.contains(&rule), "{default:?} {merge:?}: {rule}");
                }
            }
        }
    }
}

/// RG-12: a module that registers no flag is read as on by default and
/// `replace`, so an experimental one does not start.
#[test]
fn rg12_a_module_without_a_flag_is_read_as_on_by_default() {
    let bare = declaration_of(&BARE);
    assert!(bare.flag_default_on);
    assert!(matches!(bare.flag_merge, FlagMerge::Replace));
    assert_eq!(
        broken_rules(check_declaration(&bare)),
        ["an experimental module's flag is on by default"]
    );
    let refused = Modules::freeze([&BARE as &dyn FeatureModule])
        .check_declarations()
        .expect_err("an experimental module without a flag");
    assert_eq!(refused.0.len(), 1);
}

#[test]
fn startup_refuses_a_faulty_declaration_and_names_it() {
    let sound = Modules::freeze([&SOUND as &dyn FeatureModule]);
    sound
        .check_declarations()
        .expect("a sound declaration starts");
    let mixed = Modules::freeze([
        &SOUND as &dyn FeatureModule,
        &LEAKY as &dyn FeatureModule,
        &WEBBY as &dyn FeatureModule,
    ]);
    let refused = mixed
        .check_declarations()
        .expect_err("two declarations break rules");
    let modules: Vec<&str> = refused.0.iter().map(|f| f.module.as_str()).collect();
    assert_eq!(modules, ["decl_leaky", "decl_webby"]);
    assert!(refused.to_string().contains("decl_webby: a webview"));
    let first: &Faulty = refused.0.first().expect("a faulty module");
    assert_eq!(first.rules.len(), 5);
}
