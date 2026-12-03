// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Freezing modules into the registries: every contribution is kept, in
//! module-ID order, whatever order the modules arrive in, and the claims
//! the core's duplicate check will read list each entry with its module.
//! The flag macro registers a setting with a flag's metadata.

use kyubi_core::egress::Transport;
use kyubi_feature_api::actions::{ActionRegistry, PaletteEntry};
use kyubi_feature_api::events::{EventKind, EventRole, EventTypeSpec};
use kyubi_feature_api::gate::{
    DestinationClass, EgressNeed, Gate, Maturity, RoomPredicate, ServerRequirement, TransportNeeds,
};
use kyubi_feature_api::keys::KeyBindingSpec;
use kyubi_feature_api::registry::Modules;
use kyubi_feature_api::render::{Rendered, RendererKey, RendererRegistry};
use kyubi_feature_api::{FeatureModule, ModuleId, ModuleInfo, feature_flag};
use kyubi_settings::{MergeKind, Scope, SettingGroup};

mod alpha {
    gpui::actions!(
        alpha,
        [
            /// Go.
            Go
        ]
    );
}

mod beta {
    gpui::actions!(
        beta,
        [
            /// Go.
            Go
        ]
    );
}

feature_flag! {
    static ALPHA_FLAG: alpha {
        title: "Alpha",
        description: "A test module.",
        default: false,
        merge: TightenOnly,
        restricted: true,
        tags: [ThirdParty, Experimental],
    }
}

static ALPHA_SETTINGS: [&SettingGroup; 1] = [&ALPHA_FLAG];

static INFO: ModuleInfo = ModuleInfo {
    title: "Test",
    description: "A test module.",
    mscs: &[],
    docs: "adding-a-module",
};

static GATE: Gate = Gate {
    maturity: Maturity::Experimental,
    server: ServerRequirement::ClientOnly { stable_since: None },
    capability: Some("org.example.cap"),
    transport: TransportNeeds::HttpOnly,
    egress: &[EgressNeed {
        destination: DestinationClass::ThirdParty,
        transport: Transport::Tcp,
        switch: Some("features.alpha"),
    }],
    room: Some(RoomPredicate::CanSend("org.example.alpha")),
};

static ALPHA_TYPES: [EventTypeSpec; 2] = [
    EventTypeSpec {
        kind: EventKind::MessageLike,
        stable: "m.alpha",
        unstable: &["org.example.alpha"],
        role: EventRole::Item,
    },
    EventTypeSpec {
        kind: EventKind::MessageLike,
        stable: "m.alpha.response",
        unstable: &[],
        role: EventRole::Aggregation,
    },
];

static BINDINGS: [KeyBindingSpec; 1] = [KeyBindingSpec {
    context: "Timeline",
    keystrokes: "g a",
    action: "alpha::Go",
    args: None,
}];

fn render(
    _: &kyubi_feature_api::render::RenderCx<'_>,
    _: &mut gpui::Window,
    _: &mut gpui::App,
) -> Rendered {
    Rendered::Hidden
}

struct Alpha;

impl FeatureModule for Alpha {
    fn id(&self) -> ModuleId {
        ModuleId::new("alpha")
    }
    fn info(&self) -> &ModuleInfo {
        &INFO
    }
    fn gate(&self) -> &Gate {
        &GATE
    }
    fn event_types(&self) -> &'static [EventTypeSpec] {
        &ALPHA_TYPES
    }
    fn renderers(&self, reg: &mut RendererRegistry) {
        reg.register(RendererKey::EventType("m.alpha"), render);
        reg.register(RendererKey::EventType("org.example.alpha"), render);
    }
    fn actions(&self, reg: &mut ActionRegistry) {
        reg.register::<alpha::Go>(
            PaletteEntry {
                title: "Go",
                description: "Go alpha",
                category: "Alpha",
                when: "Timeline",
            },
            |_, _, _, _| {},
        );
    }
    fn keybindings(&self) -> &'static [KeyBindingSpec] {
        &BINDINGS
    }
    fn settings(&self) -> &'static [&'static SettingGroup] {
        &ALPHA_SETTINGS
    }
}

struct Beta;

static BETA_GATE: Gate = Gate {
    capability: Some("org.example.cap"),
    room: None,
    ..GATE
};

impl FeatureModule for Beta {
    fn id(&self) -> ModuleId {
        ModuleId::new("beta")
    }
    fn info(&self) -> &ModuleInfo {
        &INFO
    }
    fn gate(&self) -> &Gate {
        &BETA_GATE
    }
    fn actions(&self, reg: &mut ActionRegistry) {
        reg.register::<beta::Go>(
            PaletteEntry {
                title: "Go",
                description: "Go beta",
                category: "Beta",
                when: "Timeline",
            },
            |_, _, _, _| {},
        );
    }
}

static ALPHA: Alpha = Alpha;
static BETA: Beta = Beta;

#[test]
fn freezing_keeps_every_entry_in_module_order() {
    let forward = Modules::freeze([&ALPHA as &dyn FeatureModule, &BETA]);
    let backward = Modules::freeze([&BETA as &dyn FeatureModule, &ALPHA]);
    for modules in [&forward, &backward] {
        let ids: Vec<&str> = modules.modules().iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["alpha", "beta"]);
        let actions: Vec<&str> = modules.actions().iter().map(|a| a.name).collect();
        assert_eq!(actions, ["alpha::Go", "beta::Go"]);
        assert_eq!(modules.renderers().len(), 2);
        assert_eq!(modules.bindings().len(), 1);
        assert_eq!(modules.settings().len(), 1);
        assert_eq!(modules.capability_keys(), ["org.example.cap"]);
        assert_eq!(modules.send_types().len(), 1);
        assert_eq!(
            modules.get("beta").map(|m| m.flag_key.as_str()),
            Some("features.beta")
        );
    }
    assert_eq!(forward.claims(), backward.claims());
}

#[test]
fn claims_list_every_name_with_its_module() {
    let modules = Modules::freeze([&ALPHA as &dyn FeatureModule, &BETA]);
    let claims = modules.claims();
    assert_eq!(claims.ids, ["alpha", "beta"]);
    assert_eq!(
        claims.item_types,
        [("alpha", "m.alpha"), ("alpha", "org.example.alpha")]
    );
    assert_eq!(claims.aggregation_types, [("alpha", "m.alpha.response")]);
    assert_eq!(
        claims.renderer_keys,
        [
            ("alpha", RendererKey::EventType("m.alpha")),
            ("alpha", RendererKey::EventType("org.example.alpha"))
        ]
    );
    assert_eq!(claims.bindings, [("alpha", ("Timeline", "g a"))]);
    // A duplicate is kept, for the core's check to find.
    let twice = Modules::freeze([&ALPHA as &dyn FeatureModule, &ALPHA]);
    assert_eq!(twice.claims().ids, ["alpha", "alpha"]);
}

#[test]
fn the_flag_macro_registers_a_flag() {
    let registry = kyubi_settings::Registry::collect().unwrap();
    let flag = registry
        .get("features.alpha")
        .expect("the flag is registered");
    assert_eq!(flag.max_scope, Scope::Room);
    assert_eq!(flag.merge, MergeKind::TightenOnly);
    assert!(flag.is_security_ordered());
    assert!(flag.restricted);
    assert!(flag.has_tag(kyubi_settings::Tag::ThirdParty));
    assert_eq!(
        (flag.default_value)().unwrap(),
        serde_json::Value::Bool(false)
    );
    (flag.check)(serde_json::Value::Bool(true)).unwrap();
    assert!((flag.check)(serde_json::json!("on")).is_err());
    assert_eq!(ALPHA_FLAG.feature, Some("alpha"));
    assert_eq!(ALPHA_FLAG.prefix, "features");
}
