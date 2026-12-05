// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The startup check of module declarations (RG-9, RG-10): the conversion
//! of a module's gate and flag into the core's `ModuleDeclaration`, and
//! `Modules::check_declarations` on test modules that, between them, break
//! every rule, beside one that breaks none.

use kyubi_core::egress::Transport;
use kyubi_core::registry::{DeclaredClass, DeclaredSwitch, FlagMerge, Maturity, check_declaration};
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
