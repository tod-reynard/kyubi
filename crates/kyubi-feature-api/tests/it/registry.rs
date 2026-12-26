// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Freezing modules into the registries: every contribution is kept, in
//! module-ID order, whatever order the modules arrive in, and the claims
//! the core's duplicate check will read list each entry with its module.
//! The flag macro registers a setting with a flag's metadata.

use kyubi_core::egress::Transport;
use kyubi_feature_api::actions::{ActionRegistry, PaletteEntry};
use kyubi_feature_api::command_line::Parsed;
use kyubi_feature_api::composer::{ArgError, CommandSpec, SlashCommand};
use kyubi_feature_api::events::{EventKind, EventRole, EventTypeSpec};
use kyubi_feature_api::gate::{
    DestinationClass, EgressNeed, Gate, Maturity, RoomPredicate, ServerRequirement, TransportNeeds,
};
use kyubi_feature_api::keys::{KeyBindingSpec, KeyGroupSpec, Layer};
use kyubi_feature_api::registry::{CoreDefaults, Modules};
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

mod beta_too {
    gpui::actions!(
        beta_too,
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

feature_flag! {
    static WIDE_FLAG: wide {
        title: "Wide",
        description: "A flag for whole accounts.",
        default: true,
        merge: Replace,
        restricted: false,
        tags: [],
        max_scope: Account,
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
    layer: Layer::Every,
    context: "Timeline",
    keystrokes: "g a",
    action: "alpha::Go",
    args: None,
}];

static GROUPS: [KeyGroupSpec; 2] = [
    KeyGroupSpec {
        keystrokes: "g",
        name: "Alpha",
    },
    KeyGroupSpec {
        keystrokes: "secondary-k a",
        name: "Alpha keys",
    },
];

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
    fn key_groups(&self) -> &'static [KeyGroupSpec] {
        &GROUPS
    }
    fn key_contexts(&self) -> &'static [&'static str] {
        &["AlphaDialog"]
    }
    fn settings(&self) -> &'static [&'static SettingGroup] {
        &ALPHA_SETTINGS
    }
    fn start_settings(&self) -> &'static [&'static str] {
        &["features.alpha"]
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

struct Settled;

static SETTLED_GATE: Gate = Gate {
    maturity: Maturity::Spec,
    capability: None,
    room: None,
    ..GATE
};

impl FeatureModule for Settled {
    fn id(&self) -> ModuleId {
        ModuleId::new("settled")
    }
    fn info(&self) -> &ModuleInfo {
        &INFO
    }
    fn gate(&self) -> &Gate {
        &SETTLED_GATE
    }
}

static ALPHA: Alpha = Alpha;
static BETA: Beta = Beta;
static SETTLED: Settled = Settled;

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
            modules.get("alpha").and_then(|m| m.flag_key.as_deref()),
            Some("features.alpha")
        );
        // Beta registers no flag, so it has no switch (D650).
        assert_eq!(modules.get("beta").map(|m| &m.flag_key), Some(&None));
    }
    assert_eq!(forward.claims(), backward.claims());
}

/// A module's key groups, key contexts and next-start settings are kept
/// with their module, and its maturity says whether it is experimental.
#[test]
fn groups_contexts_and_start_settings_are_kept_with_their_module() {
    let modules = Modules::freeze([&BETA as &dyn FeatureModule, &ALPHA]);
    let alpha = ModuleId::new("alpha");
    assert_eq!(
        modules.key_groups(),
        [(alpha, GROUPS[0]), (alpha, GROUPS[1])]
    );
    assert_eq!(modules.key_contexts(), [(alpha, "AlphaDialog")]);
    assert_eq!(modules.start_settings(), [(alpha, "features.alpha")]);
    // Both test gates are `Experimental`.
    assert_eq!(modules.experimental(), ["alpha", "beta"]);
    let stable = Modules::freeze([&SETTLED as &dyn FeatureModule]);
    assert_eq!(stable.experimental(), Vec::<&str>::new());
}

/// A group's prefix is spelled as the which-key overlay spells pending
/// keystrokes, with `secondary-` resolved for the OS.
#[test]
fn a_group_prefix_is_spelled_for_the_os() {
    use gpui::OperatingSystem;
    assert_eq!(
        GROUPS[1].prefix(OperatingSystem::Windows).ok(),
        Some(vec!["ctrl-k".to_owned(), "a".to_owned()])
    );
    assert_eq!(
        GROUPS[1].prefix(OperatingSystem::Mac).ok(),
        Some(vec!["cmd-k".to_owned(), "a".to_owned()])
    );
    let broken = KeyGroupSpec {
        keystrokes: "nosuchmodifier-x",
        name: "Broken",
    };
    let _err = broken.prefix(OperatingSystem::Linux).unwrap_err();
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

/// A flag whose off cannot be kept in one room alone names a wider scope.
#[test]
fn a_flag_may_name_a_wider_scope() {
    let meta = WIDE_FLAG.metas.first().expect("one setting");
    assert_eq!(meta.key, "features.wide");
    assert_eq!(meta.max_scope, Scope::Account);
}

/// A module that declares one of alpha's aggregation types again, and has
/// no renderer.
struct Gamma;

static GAMMA_TYPES: [EventTypeSpec; 2] = [
    EventTypeSpec {
        kind: EventKind::MessageLike,
        stable: "m.alpha.response",
        unstable: &[],
        role: EventRole::Aggregation,
    },
    EventTypeSpec {
        kind: EventKind::State,
        stable: "m.alpha",
        unstable: &[],
        role: EventRole::Hidden,
    },
];

impl FeatureModule for Gamma {
    fn id(&self) -> ModuleId {
        ModuleId::new("gamma")
    }
    fn info(&self) -> &ModuleInfo {
        &INFO
    }
    fn gate(&self) -> &Gate {
        &BETA_GATE
    }
    fn event_types(&self) -> &'static [EventTypeSpec] {
        &GAMMA_TYPES
    }
}

static GAMMA: Gamma = Gamma;

/// Registries with no key twice are kept as they are, in every build.
#[test]
fn clean_registries_pass_the_check() {
    for debug in [true, false] {
        let Ok(checked) = Modules::freeze([&ALPHA as &dyn FeatureModule, &BETA])
            .check(&CoreDefaults::default(), debug)
        else {
            panic!("clean registries are not refused");
        };
        assert_eq!(checked.duplicates, []);
        assert_eq!(checked.modules.modules().len(), 2);
    }
}

/// A key registered twice refuses a debug build and keeps the first
/// registration in a release build, with a diagnostic (RG-6).
#[test]
fn a_duplicate_refuses_debug_and_keeps_the_first_in_release() {
    let refused = Modules::freeze([&ALPHA as &dyn FeatureModule, &GAMMA])
        .check(&CoreDefaults::default(), true);
    let Err(refused) = refused else {
        panic!("a debug build refuses a duplicate");
    };
    assert_eq!(refused.0.len(), 1);
    assert_eq!(
        refused.0[0].to_string(),
        "event type `m.alpha.response` of `gamma` is already registered as event type \
         `m.alpha.response` of `alpha`"
    );

    let Ok(checked) = Modules::freeze([&GAMMA as &dyn FeatureModule, &ALPHA])
        .check(&CoreDefaults::default(), false)
    else {
        panic!("a release build keeps the first registration");
    };
    assert_eq!(checked.duplicates.len(), 1);
    let names: Vec<(&str, &str)> = checked
        .modules
        .event_names()
        .iter()
        .map(|e| (e.module.as_str(), e.name))
        .collect();
    assert_eq!(
        names,
        [
            ("alpha", "m.alpha"),
            ("alpha", "org.example.alpha"),
            ("alpha", "m.alpha.response"),
            ("gamma", "m.alpha")
        ]
    );
}

/// A second module under beta's ID, with an action and an event type of
/// its own that no other module registers.
struct BetaToo;

static BETA_TOO_TYPES: [EventTypeSpec; 1] = [EventTypeSpec {
    kind: EventKind::MessageLike,
    stable: "org.example.beta",
    unstable: &[],
    role: EventRole::Item,
}];

impl FeatureModule for BetaToo {
    fn id(&self) -> ModuleId {
        ModuleId::new("beta")
    }
    fn info(&self) -> &ModuleInfo {
        &INFO
    }
    fn gate(&self) -> &Gate {
        &BETA_GATE
    }
    fn event_types(&self) -> &'static [EventTypeSpec] {
        &BETA_TOO_TYPES
    }
    fn actions(&self, reg: &mut ActionRegistry) {
        reg.register::<beta_too::Go>(
            PaletteEntry {
                title: "Go",
                description: "Go beta, too",
                category: "Beta",
                when: "Timeline",
            },
            |_, _, _, _| {},
        );
    }
}

static BETA_TOO: BetaToo = BetaToo;

/// A module registered twice keeps its first registration in a release
/// build; the second's action is the second of its key and is dropped too.
#[test]
fn a_module_registered_twice_keeps_the_first() {
    let Ok(checked) = Modules::freeze([&BETA as &dyn FeatureModule, &BETA, &GAMMA])
        .check(&CoreDefaults::default(), false)
    else {
        panic!("no renderer clashes");
    };
    // The module ID and its action, each once.
    assert_eq!(checked.duplicates.len(), 2);
    let ids: Vec<&str> = checked
        .modules
        .modules()
        .iter()
        .map(|m| m.id.as_str())
        .collect();
    assert_eq!(ids, ["beta", "gamma"]);
    let actions: Vec<&str> = checked.modules.actions().iter().map(|a| a.name).collect();
    assert_eq!(actions, ["beta::Go"]);
}

/// Startup drops exactly what the core does not keep (RG-2, RG-6): a
/// module whose ID was registered before loses that registration only, and
/// its action and event type, each the first of its key, stay.
#[test]
fn a_release_build_keeps_exactly_the_cores_kept_list() {
    let Ok(checked) = Modules::freeze([&BETA as &dyn FeatureModule, &BETA_TOO, &GAMMA])
        .check(&CoreDefaults::default(), false)
    else {
        panic!("no renderer clashes");
    };
    let dropped: Vec<String> = checked.duplicates.iter().map(ToString::to_string).collect();
    assert_eq!(
        dropped,
        ["module `beta` is already registered as module `beta`"]
    );
    let ids: Vec<&str> = checked
        .modules
        .modules()
        .iter()
        .map(|m| m.id.as_str())
        .collect();
    assert_eq!(ids, ["beta", "gamma"]);
    let actions: Vec<&str> = checked.modules.actions().iter().map(|a| a.name).collect();
    assert_eq!(actions, ["beta::Go", "beta_too::Go"]);
    let names: Vec<(&str, &str)> = checked
        .modules
        .event_names()
        .iter()
        .map(|e| (e.module.as_str(), e.name))
        .collect();
    assert_eq!(
        names,
        [
            ("beta", "org.example.beta"),
            ("gamma", "m.alpha.response"),
            ("gamma", "m.alpha")
        ]
    );
    // The kept type belongs to the module that kept the ID.
    let table = checked.modules.event_table();
    assert_eq!(table.first().map(|e| e.module), Some(0));
    // A debug build refuses the same registries.
    let refused = Modules::freeze([&BETA as &dyn FeatureModule, &BETA_TOO, &GAMMA])
        .check(&CoreDefaults::default(), true)
        .expect_err("a debug build refuses a duplicate");
    assert_eq!(refused.0.len(), 1);
}

/// Two renderers for one key refuse every build (RG-7).
#[test]
fn a_renderer_clash_refuses_every_build() {
    for debug in [true, false] {
        let refused = Modules::freeze([&ALPHA as &dyn FeatureModule, &ALPHA])
            .check(&CoreDefaults::default(), debug);
        let Err(refused) = refused else {
            panic!("a renderer clash is refused");
        };
        assert!(refused.0.iter().any(|d| matches!(
            d.dropped.what,
            kyubi_feature_api::registry::Registered::Renderer(_)
        )));
    }
}

fn no_action(_: &Parsed) -> Result<Box<dyn gpui::Action>, ArgError> {
    Err(ArgError("a test command dispatches nothing"))
}

static POLL_COMMAND: [SlashCommand; 1] = [SlashCommand {
    spec: CommandSpec {
        name: "poll",
        summary: "A test command.",
        ..CommandSpec::PLAIN
    },
    keeps_draft: false,
    parse: no_action,
}];

static DELTA_BINDINGS: [KeyBindingSpec; 2] = [
    KeyBindingSpec {
        layer: Layer::Every,
        context: "Timeline",
        keystrokes: "g d",
        action: "delta::Go",
        args: None,
    },
    // Alpha binds the same keystrokes, in another context.
    KeyBindingSpec {
        layer: Layer::Every,
        context: "Composer",
        keystrokes: "g a",
        action: "delta::Go",
        args: None,
    },
];

static EPSILON_BINDINGS: [KeyBindingSpec; 1] = [KeyBindingSpec {
    layer: Layer::Every,
    context: "Timeline",
    keystrokes: "g d",
    action: "epsilon::Go",
    args: None,
}];

/// A module with a slash command and two bindings.
struct Delta;

impl FeatureModule for Delta {
    fn id(&self) -> ModuleId {
        ModuleId::new("delta")
    }
    fn info(&self) -> &ModuleInfo {
        &INFO
    }
    fn gate(&self) -> &Gate {
        &BETA_GATE
    }
    fn keybindings(&self) -> &'static [KeyBindingSpec] {
        &DELTA_BINDINGS
    }
    fn composer_commands(&self) -> &'static [SlashCommand] {
        &POLL_COMMAND
    }
}

/// A module that registers delta's command and one of its bindings again.
struct Epsilon;

impl FeatureModule for Epsilon {
    fn id(&self) -> ModuleId {
        ModuleId::new("epsilon")
    }
    fn info(&self) -> &ModuleInfo {
        &INFO
    }
    fn gate(&self) -> &Gate {
        &BETA_GATE
    }
    fn keybindings(&self) -> &'static [KeyBindingSpec] {
        &EPSILON_BINDINGS
    }
    fn composer_commands(&self) -> &'static [SlashCommand] {
        &POLL_COMMAND
    }
}

static DELTA: Delta = Delta;
static EPSILON: Epsilon = Epsilon;

/// A slash command or a default binding registered twice is reported like
/// an action (RG-6, RG-11): a debug build refuses, and a release build
/// keeps the first registration of each and drops the other.
#[test]
fn a_command_or_binding_registered_twice_is_reported_like_an_action() {
    let refused = Modules::freeze([&DELTA as &dyn FeatureModule, &EPSILON])
        .check(&CoreDefaults::default(), true)
        .expect_err("a debug build refuses a duplicate");
    let said: Vec<String> = refused.0.iter().map(ToString::to_string).collect();
    assert_eq!(
        said,
        [
            "slash command `/poll` of `epsilon` is already registered as slash command `/poll` \
             of `delta`",
            "binding `g d` in `Timeline` of `epsilon` is already registered as binding `g d` in \
             `Timeline` of `delta`"
        ]
    );

    let Ok(checked) = Modules::freeze([&EPSILON as &dyn FeatureModule, &DELTA])
        .check(&CoreDefaults::default(), false)
    else {
        panic!("a release build keeps the first registration");
    };
    assert_eq!(checked.duplicates.len(), 2);
    let commands: Vec<(&str, &str)> = checked
        .modules
        .commands()
        .iter()
        .map(|(module, command)| (module.as_str(), command.spec.name))
        .collect();
    assert_eq!(commands, [("delta", "poll")]);
    let bindings: Vec<(&str, &str, &str)> = checked
        .modules
        .bindings()
        .iter()
        .map(|(module, b)| (module.as_str(), b.context, b.keystrokes))
        .collect();
    assert_eq!(
        bindings,
        [("delta", "Timeline", "g d"), ("delta", "Composer", "g a")]
    );
}

/// The same keystrokes in two contexts are two keys (RG-11), and a slash
/// command clashes with nothing of another kind.
#[test]
fn one_keystroke_in_two_contexts_is_no_clash() {
    let Ok(checked) = Modules::freeze([&ALPHA as &dyn FeatureModule, &DELTA])
        .check(&CoreDefaults::default(), true)
    else {
        panic!("`g a` in `Timeline` and in `Composer` do not clash");
    };
    assert_eq!(checked.duplicates, []);
    assert_eq!(checked.modules.bindings().len(), 3);
}

/// The core's own slash commands and default bindings go to the check
/// first, so a module that registers one of them again is the one
/// reported: a debug build refuses, and a release build drops the
/// module's and keeps the core's, whatever order the modules link in.
#[test]
fn a_module_that_registers_a_core_default_again_is_reported() {
    let core = CoreDefaults {
        commands: vec!["poll"],
        bindings: vec![("Workspace", "ctrl-q"), ("Timeline", "g d")],
    };
    let refused = Modules::freeze([&DELTA as &dyn FeatureModule])
        .check(&core, true)
        .expect_err("a debug build refuses a clash with the core");
    let said: Vec<String> = refused.0.iter().map(ToString::to_string).collect();
    assert_eq!(
        said,
        [
            "slash command `/poll` of `delta` is already registered as slash command `/poll` \
             of the core",
            "binding `g d` in `Timeline` of `delta` is already registered as binding `g d` in \
             `Timeline` of the core"
        ]
    );

    for modules in [
        Modules::freeze([&DELTA as &dyn FeatureModule, &ALPHA]),
        Modules::freeze([&ALPHA as &dyn FeatureModule, &DELTA]),
    ] {
        let Ok(checked) = modules.check(&core, false) else {
            panic!("a release build keeps the core's registration");
        };
        let kept: Vec<String> = checked
            .duplicates
            .iter()
            .map(|d| d.kept.to_string())
            .collect();
        assert_eq!(
            kept,
            [
                "slash command `/poll` of the core",
                "binding `g d` in `Timeline` of the core"
            ]
        );
        assert_eq!(
            checked.modules.commands().len(),
            0,
            "the module's is dropped"
        );
        let bindings: Vec<(&str, &str, &str)> = checked
            .modules
            .bindings()
            .iter()
            .map(|(module, b)| (module.as_str(), b.context, b.keystrokes))
            .collect();
        assert_eq!(
            bindings,
            [("alpha", "Timeline", "g a"), ("delta", "Composer", "g a")],
            "only the binding the core holds is dropped"
        );
    }
}

/// A key the core's own defaults hold twice is reported, and drops none
/// of the modules' registrations, whose positions are in other lists.
#[test]
fn a_core_duplicate_drops_nothing_of_the_modules() {
    let core = CoreDefaults {
        commands: Vec::new(),
        bindings: vec![("Timeline", "x"), ("Timeline", "x")],
    };
    let refused = Modules::freeze([&DELTA as &dyn FeatureModule])
        .check(&core, true)
        .expect_err("a debug build refuses any duplicate");
    assert_eq!(
        refused
            .0
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        [
            "binding `x` in `Timeline` of the core is already registered as binding `x` in \
          `Timeline` of the core"
        ]
    );
    let Ok(checked) = Modules::freeze([&DELTA as &dyn FeatureModule]).check(&core, false) else {
        panic!("a release build goes on");
    };
    assert_eq!(checked.duplicates.len(), 1);
    assert_eq!(checked.modules.commands().len(), 1);
    assert_eq!(checked.modules.bindings().len(), 2);
}

/// A module whose one item type is a state event, which only its claim
/// admits to a timeline.
struct Zeta;

static ZETA_TYPES: [EventTypeSpec; 1] = [EventTypeSpec {
    kind: EventKind::State,
    stable: "org.example.board",
    unstable: &[],
    role: EventRole::Item,
}];

impl FeatureModule for Zeta {
    fn id(&self) -> ModuleId {
        ModuleId::new("zeta")
    }
    fn info(&self) -> &ModuleInfo {
        &INFO
    }
    fn gate(&self) -> &Gate {
        &BETA_GATE
    }
    fn event_types(&self) -> &'static [EventTypeSpec] {
        &ZETA_TYPES
    }
}

static ZETA: Zeta = Zeta;

/// An open timeline is built again only when terms 2 and 3 of its filter
/// would answer differently under the new gates (EF-11).
#[test]
fn a_timeline_is_rebuilt_only_when_its_filter_would_answer_differently() {
    // Alpha's item is message-like and not on the deny table: the fallback
    // admits it while alpha is inactive, so alpha's gate changes no answer.
    let modules = Modules::freeze([&ALPHA as &dyn FeatureModule, &ZETA]);
    assert!(!modules.rebuild_due(&[false, false], &[true, false]));
    assert!(!modules.rebuild_due(&[], &[true]));
    assert!(!modules.rebuild_due(&[false, true], &[true, true]));
    // Zeta's state type is admitted by its claim alone.
    assert!(modules.rebuild_due(&[false, false], &[false, true]));
    assert!(modules.rebuild_due(&[true, true], &[true, false]));
    assert!(modules.rebuild_due(&[true], &[true, true]));
    // The same gates never ask for a rebuild.
    assert!(!modules.rebuild_due(&[true, true], &[true, true]));
}

/// Which keymap has a binding is its layer's to say (D564): Vim's keys only
/// where they reach outside the composer, and a bare key of `kyubi` not
/// under them.
#[test]
fn a_binding_belongs_to_the_keymaps_of_its_layer() {
    use kyubi_settings::groups::{Keymap, KeymapPreset, ModalScope};
    let kyubi = Keymap::plain(KeymapPreset::Kyubi);
    let standard = Keymap::plain(KeymapPreset::Standard);
    let composer_only = |mut keys: Keymap| {
        keys.modal_scope = ModalScope::ComposerOnly;
        keys
    };
    for (keys, has) in [
        (kyubi, [true, true, false, false]),
        (standard, [true, false, true, false]),
        (Keymap::vim(KeymapPreset::Kyubi), [true, false, false, true]),
        (
            Keymap::vim(KeymapPreset::Standard),
            [true, false, true, true],
        ),
        (
            composer_only(Keymap::vim(KeymapPreset::Kyubi)),
            [true, true, false, false],
        ),
    ] {
        let layers = [Layer::Every, Layer::Kyubi, Layer::Standard, Layer::Vim];
        assert_eq!(layers.map(|layer| layer.is_in(keys)), has, "{keys:?}");
    }
}
