// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A minimal feature module, compiled into this test binary only, that
//! proves the module path end to end: it registers through `inventory`,
//! its flag is a registered setting, the core's gate decides where it is
//! active, its action reaches the palette only there and runs its handler,
//! its services start and stop with its account-level resolution, and
//! turning its flag off in a settings file deactivates it. Its renderer is
//! chosen through the core for its event type where it is active, and the
//! generic fallback draws the same row where it is not; its timeline is
//! opened again when the gate changes which modules are active.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use gpui::{
    BorrowAppContext as _, Context, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, TestAppContext, Window, div,
};
use kyubi_core::egress::{NetworkPolicy, Transport};
use kyubi_core::gate::{GateReason, ServerTier};
use kyubi_core::renderer::{FallbackRow, UnsupportedEvents};
use kyubi_core::timeline::{EventFacts, admits};
use kyubi_feature_api::actions::{ActionRegistry, PaletteEntry};
use kyubi_feature_api::dispatch::{Choice, PARSE_NOTE, parse_failed};
use kyubi_feature_api::events::{EventKind, EventRole, EventTypeSpec};
use kyubi_feature_api::gate::{
    DestinationClass, EgressNeed, Gate, Maturity, RoomPredicate, ServerRequirement, SpecVersion,
    TransportNeeds,
};
use kyubi_feature_api::hooks::{AccountHooks, ServiceCtx, ServiceFuture, ServiceSpec};
use kyubi_feature_api::keys::{KeyBindingSpec, KeyGroupSpec, Layer};
use kyubi_feature_api::render::{RenderCx, Rendered, RendererKey, RendererRegistry};
use kyubi_feature_api::{FeatureModule, ItemName, ModuleId, ModuleInfo, feature_flag};
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, AccountState, ActorGone, Command};
use kyubi_matrix::account::changes::{Change, What};
use kyubi_matrix::account::facts::{RoomFactsData, SendType, ServerFactsData};
use kyubi_matrix::account::rows::{
    FallbackText, RoomKey, RowContent, RowKey, RowSource, SendState, SentAs, Shield, TimelineRow,
};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::SettingGroup;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{AccountInfo, Options, Settings};

use super::*;

gpui::actions!(
    kyubi_test,
    [
        /// Count a ping.
        Ping,
    ]
);

const SEND_TYPE: &str = "org.example.kyubi_test.note";
const BOARD_TYPE: &str = "org.example.kyubi_test.board";
const VOTE_TYPE: &str = "org.example.kyubi_test.vote";

/// How many times the handler ran.
static PINGS: AtomicUsize = AtomicUsize::new(0);

/// How many rows the renderer drew.
static DRAWN: AtomicUsize = AtomicUsize::new(0);

/// The rooms whose resolutions the module's `on_room_dropped` heard were
/// dropped, in order, each with the account whose handle it was given.
static DROPPED: Mutex<Vec<(AcctId, RoomKey)>> = Mutex::new(Vec::new());

/// What the module's `on_gate_changed` heard of rooms, in order: the
/// account whose handle it was given, the room, and the reason's code.
static CHANGED: Mutex<Vec<(AcctId, RoomKey, &'static str)>> = Mutex::new(Vec::new());

/// The module's account hook, which notes each change of a room's
/// resolution and each dropped room.
struct TestHooks;

impl AccountHooks for TestHooks {
    fn on_gate_changed(
        &self,
        acct: &dyn AccountHandle,
        room: Option<RoomKey>,
        now: Resolution,
        _cx: &mut App,
    ) {
        let Some(room) = room else {
            return;
        };
        CHANGED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push((acct.acct(), room, diagnostics::reason_code(Some(now))));
    }

    fn on_room_dropped(&self, acct: &dyn AccountHandle, room: RoomKey, _cx: &mut App) {
        DROPPED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push((acct.acct(), room));
    }
}

static TEST_HOOKS: TestHooks = TestHooks;

static EVENT_TYPES: [EventTypeSpec; 3] = [
    EventTypeSpec {
        kind: EventKind::MessageLike,
        stable: SEND_TYPE,
        unstable: &[],
        role: EventRole::Item,
    },
    EventTypeSpec {
        kind: EventKind::State,
        stable: BOARD_TYPE,
        unstable: &[],
        role: EventRole::Item,
    },
    EventTypeSpec {
        kind: EventKind::MessageLike,
        stable: VOTE_TYPE,
        unstable: &[],
        role: EventRole::Aggregation,
    },
];

/// Draws a note with the kit, or reports that it could not parse it: a
/// note's content needs a string `text`.
fn render_note(cx: &RenderCx<'_>, _: &mut Window, _: &mut App) -> Rendered {
    let text = cx
        .json
        .and_then(|j| serde_json::from_str::<serde_json::Value>(j).ok())
        .and_then(|v| v["content"]["text"].as_str().map(str::to_owned));
    let Some(text) = text else {
        return Rendered::Fallback { note: None };
    };
    DRAWN.fetch_add(1, Ordering::SeqCst);
    Rendered::Element(
        cx.widgets
            .message_bubble(div().child(text).into_any_element()),
    )
}

feature_flag! {
    static TEST_FLAG: kyubi_test {
        title: "Test module",
        description: "A module the tests register.",
        default: true,
        merge: Replace,
        restricted: false,
        tags: [],
    }
}

static SETTINGS_GROUPS: [&SettingGroup; 1] = [&TEST_FLAG];

fn idle(mut cx: ServiceCtx) -> ServiceFuture {
    Box::pin(async move { cx.stopped().await })
}

static SERVICES: [ServiceSpec; 1] = [ServiceSpec {
    name: "idle",
    run: idle,
}];

static BINDINGS: [KeyBindingSpec; 1] = [KeyBindingSpec {
    layer: Layer::Every,
    context: "TestPanel",
    keystrokes: "ctrl-alt-shift-k",
    action: "kyubi_test::Ping",
    args: None,
}];

static KEY_GROUPS: [KeyGroupSpec; 1] = [KeyGroupSpec {
    keystrokes: "ctrl-alt-shift-g",
    name: "Test group",
}];

static INFO: ModuleInfo = ModuleInfo {
    title: "Test module",
    description: "A module the tests register.",
    mscs: &[],
    docs: "adding-a-module",
};

static GATE: Gate = Gate {
    maturity: Maturity::Accepted,
    server: ServerRequirement::Tiered {
        spec: Some(SpecVersion::new(1, 4)),
        stable_flag: Some("org.example.kyubi_test.stable"),
        unstable_flag: Some("org.example.kyubi_test"),
    },
    capability: None,
    transport: TransportNeeds::HttpOnly,
    egress: &[EgressNeed {
        destination: DestinationClass::Homeserver,
        transport: Transport::Tcp,
        switch: None,
    }],
    room: Some(RoomPredicate::CanSend(SEND_TYPE)),
};

struct TestModule;

impl FeatureModule for TestModule {
    fn id(&self) -> ModuleId {
        ModuleId::new("kyubi_test")
    }

    fn info(&self) -> &ModuleInfo {
        &INFO
    }

    fn gate(&self) -> &Gate {
        &GATE
    }

    fn event_types(&self) -> &'static [EventTypeSpec] {
        &EVENT_TYPES
    }

    fn renderers(&self, reg: &mut RendererRegistry) {
        reg.register(RendererKey::EventType(SEND_TYPE), render_note);
    }

    fn item_name(&self) -> Option<ItemName> {
        Some(ItemName {
            one: "a note",
            many: "Notes",
        })
    }

    fn actions(&self, reg: &mut ActionRegistry) {
        reg.register::<Ping>(
            PaletteEntry {
                title: "Ping",
                description: "Count a ping",
                category: "Test",
                when: "TestPanel",
            },
            |_: &Ping, _, _, _| {
                PINGS.fetch_add(1, Ordering::SeqCst);
            },
        );
    }

    fn keybindings(&self) -> &'static [KeyBindingSpec] {
        &BINDINGS
    }

    fn key_groups(&self) -> &'static [KeyGroupSpec] {
        &KEY_GROUPS
    }

    fn key_contexts(&self) -> &'static [&'static str] {
        &["TestPanel"]
    }

    fn settings(&self) -> &'static [&'static SettingGroup] {
        &SETTINGS_GROUPS
    }

    fn services(&self) -> &'static [ServiceSpec] {
        &SERVICES
    }

    fn account_hooks(&self) -> Option<&dyn AccountHooks> {
        Some(&TEST_HOOKS)
    }
}

kyubi_feature_api::register_module!(TestModule);

/// A module with no background service, which no test links into the
/// binary: the tests that want it freeze it beside [`TestModule`].
struct QuietModule;

static QUIET_INFO: ModuleInfo = ModuleInfo {
    title: "Quiet module",
    description: "A module without services.",
    mscs: &[],
    docs: "adding-a-module",
};

impl FeatureModule for QuietModule {
    fn id(&self) -> ModuleId {
        ModuleId::new("kyubi_quiet")
    }

    fn info(&self) -> &ModuleInfo {
        &QUIET_INFO
    }

    fn gate(&self) -> &Gate {
        &GATE
    }
}

/// An account that records the commands it is sent, by variant.
struct FakeAccount {
    sent: Mutex<Vec<&'static str>>,
}

impl FakeAccount {
    fn take(&self) -> Vec<&'static str> {
        std::mem::take(&mut *self.sent.lock().unwrap())
    }
}

impl AccountHandle for FakeAccount {
    fn acct(&self) -> AcctId {
        AcctId::new_random()
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let name = match command {
            Command::RefreshServerFacts { .. } => "refresh_server_facts",
            Command::OpenTimeline { .. } => "open_timeline",
            Command::CloseTimeline { .. } => "close_timeline",
            Command::WatchRoomFacts { .. } => "watch_room_facts",
            Command::UnwatchRoomFacts { .. } => "unwatch_room_facts",
            Command::RefreshRoomSettings => "refresh_room_settings",
            Command::StartServices {
                module: "kyubi_test",
                ..
            } => "start_services",
            Command::StopServices {
                module: "kyubi_test",
            } => "stop_services",
            _ => "other",
        };
        if let Ok(mut sent) = self.sent.lock() {
            sent.push(name);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

const ACCT: &str = "acct-00000000-0000-4000-8000-0000000000f1";

fn config(name: &str, text: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kyubi-features-{name}-{}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("settings.jsonc"), text).unwrap();
    dir
}

fn load(dir: &std::path::Path) -> Settings {
    let mut settings = Settings::load(Options {
        config: dir.to_path_buf(),
        machine_policy: None,
        env: kyubi_core::network::EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Jsonc,
    })
    .unwrap()
    .with_memory_accounts();
    settings.set_account(
        ACCT,
        AccountInfo {
            profile: "default".to_owned(),
            network: NetworkPolicy::Direct,
        },
    );
    settings
}

/// A room's resolved settings as its actor reports them: the test
/// module's flag, and nothing else resolved.
fn room_settings(room: RoomKey, flag: bool) -> AccountEvent {
    AccountEvent::RoomSettings {
        room,
        values: RoomSettingValues(vec![(
            "labs.kyubi_test".to_owned(),
            Some(serde_json::Value::Bool(flag)),
        )]),
        in_thread: RoomSettingValues(Vec::new()),
    }
}

fn server(versions: &[(u64, u64)], flags: &[&str], policy: NetworkPolicy) -> ServerFactsData {
    ServerFactsData {
        versions: versions.to_vec(),
        flags: flags.iter().map(|f| ((*f).to_owned(), true)).collect(),
        capabilities: Vec::new(),
        policy,
    }
}

fn room(power: i64) -> RoomFactsData {
    RoomFactsData {
        power,
        levels: vec![(
            SendType {
                event_type: SEND_TYPE.to_owned(),
                state: false,
            },
            50,
        )],
        ..RoomFactsData::default()
    }
}

fn test_entry(resolutions: &[(ModuleId, Resolution)]) -> Option<Resolution> {
    resolutions
        .iter()
        .find(|(id, _)| id.as_str() == "kyubi_test")
        .map(|(_, r)| *r)
}

/// The module and its flag are collected from `inventory`, and the frozen
/// registry carries its action, binding, gate and send types.
#[test]
fn the_test_module_registers() {
    let modules = Modules::collect();
    let entry = modules.get("kyubi_test").expect("the test module");
    assert_eq!(entry.flag_key.as_deref(), Some("labs.kyubi_test"));
    assert_eq!(
        entry.send_types,
        vec![SendType {
            event_type: SEND_TYPE.to_owned(),
            state: false
        }]
    );
    assert!(modules.action("kyubi_test::Ping").is_some());
    let claims = modules.claims();
    assert!(claims.ids.contains(&"kyubi_test"));
    assert!(claims.actions.contains(&("kyubi_test", "kyubi_test::Ping")));
    let registry = kyubi_settings::Registry::collect().unwrap();
    let flag = registry.get("labs.kyubi_test").expect("the flag");
    assert_eq!(flag.max_scope, kyubi_settings::Scope::Room);
    assert_eq!(
        (flag.default_value)().unwrap(),
        serde_json::Value::Bool(true)
    );
    assert!(
        registry
            .groups()
            .any(|g| g.prefix == "labs" && g.feature == Some("kyubi_test"))
    );
}

/// Installing the modules spells their key-group prefixes for the
/// which-key overlay, which shows them after the core's; the module's key
/// contexts are in the registry beside them.
#[gpui::test]
fn module_key_groups_are_spelled_at_install(cx: &mut TestAppContext) {
    cx.update(|cx| {
        install(Modules::collect(), cx);
        let installed = cx.global::<ModuleKeyGroups>();
        assert!(
            installed
                .groups
                .contains(&(vec!["ctrl-alt-shift-g".to_owned()], "Test group")),
            "{:?}",
            installed.groups
        );
        assert!(installed.failures.is_empty(), "{:?}", installed.failures);
    });
    let modules = Modules::collect();
    assert!(
        modules
            .key_contexts()
            .contains(&(ModuleId::new("kyubi_test"), "TestPanel"))
    );
}

/// The gate's answer follows the tiers, the network policy and the room
/// predicate, as the core decides them.
#[test]
fn the_gate_follows_server_and_room() {
    let modules = Modules::collect();
    let resolve = |s: &ServerFactsData, r: Option<&RoomFactsData>, flag: bool| {
        test_entry(&modules.resolve(&mut |_| flag, s, r)).unwrap()
    };
    let spec = server(&[(1, 5)], &[], NetworkPolicy::Tor);
    let r = resolve(&spec, None, true);
    assert!(r.active);
    assert!(matches!(r.tier, ServerTier::Spec));
    let unstable = server(
        &[(1, 3)],
        &["org.example.kyubi_test"],
        NetworkPolicy::Direct,
    );
    assert!(matches!(
        resolve(&unstable, None, true).tier,
        ServerTier::Unstable
    ));
    let none = server(&[(1, 3)], &[], NetworkPolicy::Direct);
    assert!(matches!(
        resolve(&none, None, true).reason,
        GateReason::Server
    ));
    assert!(matches!(
        resolve(&spec, None, false).reason,
        GateReason::Flag
    ));
    assert!(matches!(
        resolve(&spec, Some(&room(0)), true).reason,
        GateReason::Room
    ));
    assert!(resolve(&spec, Some(&room(50)), true).active);
}

/// What the test panel puts on its element.
type Installer = Box<dyn Fn(Stateful<Div>) -> Stateful<Div>>;

struct TestPanel {
    focus: FocusHandle,
    element: Option<Installer>,
}

impl Render for TestPanel {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<'_, Self>) -> impl IntoElement {
        let body = div()
            .id("test-panel")
            .key_context("TestPanel")
            .track_focus(&self.focus);
        let body = match &self.element {
            Some(install) => install(body),
            None => body,
        };
        body.child("panel")
    }
}

/// The whole path in a window: the account's facts arrive, the core makes
/// the module active, its service starts, its action is offered by the
/// palette on the panel and runs its handler; turning its flag off in the
/// settings file stops the service and drops the action.
#[gpui::test]
fn flag_gate_palette_and_services(cx: &mut TestAppContext) {
    let dir = config("path", "{}");
    let account = Arc::new(FakeAccount {
        sent: Mutex::new(Vec::new()),
    });
    let handle: Arc<dyn AccountHandle> = Arc::clone(&account) as Arc<dyn AccountHandle>;
    let state = Rc::new(std::cell::RefCell::new(FeatureState::default()));
    cx.update(|cx| {
        cx.set_global(SettingsGlobal(load(&dir)));
        install(Modules::collect(), cx);
        let mut s = state.borrow_mut();
        s.account_added(0, &handle, NetworkPolicy::Direct, cx);
        s.before_event(
            0,
            ACCT,
            &handle,
            AccountState::Syncing,
            &AccountEvent::ServerFacts(server(&[(1, 4)], &[], NetworkPolicy::Direct)),
            cx,
        );
        s.open_timeline(0, &handle, RoomKey(1), cx);
        s.before_event(
            0,
            ACCT,
            &handle,
            AccountState::Syncing,
            &AccountEvent::RoomFacts {
                room: RoomKey(1),
                facts: room(100),
            },
            cx,
        );
        s.before_event(
            0,
            ACCT,
            &handle,
            AccountState::Syncing,
            &room_settings(RoomKey(1), true),
            cx,
        );
    });
    // The room's facts and settings make the module active there, so its
    // timeline is opened again with the module's claims.
    assert_eq!(
        account.take(),
        vec![
            "refresh_server_facts",
            "start_services",
            "open_timeline",
            "watch_room_facts",
            "open_timeline"
        ]
    );
    assert!(test_entry(state.borrow().resolutions(0, Some(RoomKey(1)))).is_some_and(|r| r.active));

    let install_state = Rc::clone(&state);
    let install_handle = Arc::clone(&handle);
    let (_view, cx) = cx.add_window_view(move |window, cx| {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        TestPanel {
            focus,
            element: Some(Box::new(move |body| {
                let modules = Modules::collect();
                modules.install_actions(
                    body,
                    install_state.borrow().resolutions(0, Some(RoomKey(1))),
                    &install_handle,
                    Some(RoomKey(1)),
                    7,
                )
            })),
        }
    });
    cx.run_until_parked();
    let offer = cx.update(|window, cx| palette_offer("kyubi_test::Ping", window, cx));
    assert_eq!(
        offer,
        PaletteOffer::Module {
            title: "Ping",
            description: "Count a ping",
            category: "Test",
        }
    );
    let before = PINGS.load(Ordering::SeqCst);
    cx.dispatch_action(Ping);
    assert_eq!(PINGS.load(Ordering::SeqCst), before + 1);

    // The flag goes off in the application file: the gate closes.
    std::fs::write(dir.join("settings.jsonc"), "{ \"labs.kyubi_test\": false }").unwrap();
    cx.update(|window, cx| {
        cx.update_global::<SettingsGlobal, _>(|g, _| g.0.reload().unwrap());
        state.borrow_mut().settings_changed(
            &[(ACCT.to_owned(), Arc::clone(&handle), AccountState::Syncing)],
            cx,
        );
        window.refresh();
    });
    // The account closes at once; the room asks its actor again and
    // keeps its resolutions until the answer comes.
    assert_eq!(
        account.take(),
        vec!["stop_services", "refresh_room_settings"]
    );
    assert!(test_entry(state.borrow().resolutions(0, Some(RoomKey(1)))).is_some_and(|r| r.active));
    cx.update(|window, cx| {
        state.borrow_mut().before_event(
            0,
            ACCT,
            &handle,
            AccountState::Syncing,
            &room_settings(RoomKey(1), false),
            cx,
        );
        window.refresh();
    });
    assert_eq!(account.take(), vec!["open_timeline"]);
    let r = test_entry(state.borrow().resolutions(0, Some(RoomKey(1)))).unwrap();
    assert!(matches!(r.reason, GateReason::Flag));
    cx.run_until_parked();
    let offer = cx.update(|window, cx| palette_offer("kyubi_test::Ping", window, cx));
    assert_eq!(offer, PaletteOffer::Unavailable);
}

/// The Labs view's lines: nothing is resolved before the account's
/// server facts arrive; then the module is active at the spec tier, a
/// service's status word is kept, and turning the flag off stops the
/// services, drops their statuses and gives the flag as the reason.
#[gpui::test]
fn feature_lines_follow_the_resolution_and_service_statuses(cx: &mut TestAppContext) {
    let dir = config("lines", "{}");
    let account = Arc::new(FakeAccount {
        sent: Mutex::new(Vec::new()),
    });
    let handle: Arc<dyn AccountHandle> = Arc::clone(&account) as Arc<dyn AccountHandle>;
    let mut state = FeatureState::default();
    let line = |state: &FeatureState, cx: &App| {
        state
            .lines(0, cx)
            .into_iter()
            .find(|l| l.module == "kyubi_test")
            .expect("the test module's line")
    };
    cx.update(|cx| {
        cx.set_global(SettingsGlobal(load(&dir)));
        install(Modules::collect(), cx);
        state.account_added(0, &handle, NetworkPolicy::Direct, cx);
        let before = line(&state, cx);
        assert_eq!(before.title, "Test module");
        assert_eq!(before.resolution, None);
        assert_eq!(diagnostics::reason_code(before.resolution), "unresolved");

        state.before_event(
            0,
            ACCT,
            &handle,
            AccountState::Syncing,
            &AccountEvent::ServerFacts(server(&[(1, 4)], &[], NetworkPolicy::Direct)),
            cx,
        );
        state.before_event(
            0,
            ACCT,
            &handle,
            AccountState::Syncing,
            &AccountEvent::ServiceStatus {
                module: "kyubi_test",
                service: "idle",
                status: "waiting",
            },
            cx,
        );
        let active = line(&state, cx);
        assert!(active.resolution.is_some_and(|r| r.active));
        assert_eq!(diagnostics::reason_code(active.resolution), "spec");
        assert_eq!(active.services, vec![("idle", "waiting")]);
        assert_eq!(
            diagnostics::reason_text("kyubi_test", active.resolution),
            ("On", "Part of the Matrix version the server has".to_owned())
        );
    });
    assert_eq!(
        account.take(),
        vec!["refresh_server_facts", "start_services"]
    );

    std::fs::write(dir.join("settings.jsonc"), "{ \"labs.kyubi_test\": false }").unwrap();
    cx.update(|cx| {
        cx.update_global::<SettingsGlobal, _>(|g, _| g.0.reload().unwrap());
        state.settings_changed(
            &[(ACCT.to_owned(), Arc::clone(&handle), AccountState::Syncing)],
            cx,
        );
        let off = line(&state, cx);
        assert!(off.resolution.is_some_and(|r| !r.active));
        assert_eq!(diagnostics::reason_code(off.resolution), "flag");
        assert_eq!(off.services, Vec::new(), "a stopped service says nothing");
        assert_eq!(
            diagnostics::reason_text("kyubi_test", off.resolution),
            (
                "Off",
                "Turned off in the settings (labs.kyubi_test)".to_owned()
            )
        );
    });
    assert_eq!(
        account.take(),
        vec!["stop_services", "refresh_room_settings"]
    );
}

/// What a module's services do under an account-level resolution, from the
/// design alone (D77): "Services are per account, so they follow the
/// *account-level* resolution", started "when a module's account-level
/// resolution becomes active" and stopped "when it becomes inactive"
/// (features-and-mscs.md, Background services). `None` is an account with
/// no resolution for the module yet, where nothing has started.
fn services_run(reason: Option<GateReason>) -> bool {
    match reason {
        None
        | Some(
            GateReason::Flag
            | GateReason::NetworkPolicy
            | GateReason::Server
            | GateReason::Capability
            | GateReason::Room,
        ) => false,
        Some(GateReason::Active(
            ServerTier::Spec
            | ServerTier::StableFlag
            | ServerTier::Unstable
            | ServerTier::Unsupported,
        )) => true,
    }
}

/// Every account-level answer a module can have when a word arrives: none,
/// each check that can fail at every server tier (the tier is given
/// whatever the other checks say), and active at every tier.
fn account_answers() -> Vec<Option<Resolution>> {
    let tiers = [
        ServerTier::Spec,
        ServerTier::StableFlag,
        ServerTier::Unstable,
        ServerTier::Unsupported,
    ];
    let failed = [
        GateReason::Flag,
        GateReason::NetworkPolicy,
        GateReason::Server,
        GateReason::Capability,
        GateReason::Room,
    ];
    let mut answers = vec![None];
    for tier in tiers {
        answers.extend(failed.map(|reason| {
            Some(Resolution {
                active: false,
                tier,
                reason,
            })
        }));
        answers.push(Some(Resolution {
            active: true,
            tier,
            reason: GateReason::Active(tier),
        }));
    }
    answers
}

/// A status word as its account's actor sends it.
fn word(module: &'static str, service: &'static str, status: &'static str) -> AccountEvent {
    AccountEvent::ServiceStatus {
        module,
        service,
        status,
    }
}

/// Which status words the Labs view is given (GT-15), checked apart
/// from the core's specification (D77). The expected values come from two
/// sentences: `report` sends a status word "which the Labs view shows
/// until the services stop" (features-and-mscs.md, Background services),
/// and "a module's are dropped when its services stop" (ui-and-keyboard.md,
/// Labs view); when the services run is [`services_run`]. So for every
/// account-level answer of a module, a word is kept exactly when the module
/// has a service and its services run. The module without services, the
/// other account and, for each word, the other module hold the opposite
/// answer, so that a word judged by any other answer than its own module's
/// in its own account is seen. A module this build does not hold has no
/// answer and no service.
#[gpui::test]
fn a_status_word_is_kept_while_its_services_run(cx: &mut TestAppContext) {
    let handle: Arc<dyn AccountHandle> = Arc::new(FakeAccount {
        sent: Mutex::new(Vec::new()),
    });
    let on = Resolution {
        active: true,
        tier: ServerTier::Spec,
        reason: GateReason::Active(ServerTier::Spec),
    };
    let off = Resolution {
        active: false,
        tier: ServerTier::Spec,
        reason: GateReason::Flag,
    };
    let (with, without) = (ModuleId::new("kyubi_test"), ModuleId::new("kyubi_quiet"));
    cx.update(|cx| {
        install(
            Modules::freeze([
                &TestModule as &'static dyn FeatureModule,
                &QuietModule as &'static dyn FeatureModule,
            ]),
            cx,
        );
        for answer in account_answers() {
            let runs = services_run(answer.map(|r| r.reason));
            let opposite = if runs { off } else { on };
            for (module, other, has_services) in [(with, without, true), (without, with, false)] {
                let facts = || server(&[(1, 4)], &[], NetworkPolicy::Direct);
                let mut state = FeatureState::default();
                let mut own = vec![(other, opposite)];
                own.extend(answer.map(|r| (module, r)));
                state.set_account_resolutions(0, facts(), own);
                state.set_account_resolutions(1, facts(), vec![(module, opposite)]);
                let syncing = AccountState::Syncing;
                for status in ["first", "last"] {
                    let event = word(module.as_str(), "idle", status);
                    state.before_event(0, ACCT, &handle, syncing, &event, cx);
                }
                let want = if has_services && runs {
                    vec![("idle", "last")]
                } else {
                    Vec::new()
                };
                let lines = state.lines(0, cx);
                let line = lines
                    .iter()
                    .find(|l| l.module == module.as_str())
                    .expect("the module's line");
                assert_eq!(
                    line.services,
                    want,
                    "{} under {}, tier {:?}",
                    module.as_str(),
                    diagnostics::reason_code(answer),
                    answer.map(|r| r.tier)
                );
                assert_eq!(
                    state.accounts[0].services.len(),
                    want.len(),
                    "a word that is not shown is not kept either"
                );
                assert!(state.accounts[1].services.is_empty());
            }
        }

        // A word of a module this build does not hold.
        let mut state = FeatureState::default();
        let facts = server(&[(1, 4)], &[], NetworkPolicy::Direct);
        state.set_account_resolutions(0, facts, vec![(with, on), (without, on)]);
        let event = word("kyubi_unknown", "idle", "waiting");
        state.before_event(0, ACCT, &handle, AccountState::Syncing, &event, cx);
        assert!(state.accounts[0].services.is_empty());
    });
}

/// A run of the gate with words that arrive at every point of it: before
/// the account's server facts, while the services run, after the module's
/// flag went off (the word a service sent before it heard of the stop),
/// after the flag came on again and before the new run reports, and after
/// the server stopped offering the feature. "The Labs view shows [a
/// word] until the services stop": a late one is not shown again, and a
/// new run starts with no word (GT-15, D77).
#[gpui::test]
fn a_status_word_after_its_services_stopped_is_dropped(cx: &mut TestAppContext) {
    let dir = config("late-words", "{}");
    let account = Arc::new(FakeAccount {
        sent: Mutex::new(Vec::new()),
    });
    let handle: Arc<dyn AccountHandle> = Arc::clone(&account) as Arc<dyn AccountHandle>;
    let mut state = FeatureState::default();
    let syncing = AccountState::Syncing;
    let shown = |state: &FeatureState, cx: &App| {
        state
            .lines(0, cx)
            .into_iter()
            .find(|l| l.module == "kyubi_test")
            .expect("the test module's line")
            .services
    };
    let flag = |state: &mut FeatureState, on: bool, cx: &mut App| {
        std::fs::write(
            dir.join("settings.jsonc"),
            format!("{{ \"labs.kyubi_test\": {on} }}"),
        )
        .unwrap();
        cx.update_global::<SettingsGlobal, _>(|g, _| g.0.reload().unwrap());
        state.settings_changed(&[(ACCT.to_owned(), Arc::clone(&handle), syncing)], cx);
    };
    cx.update(|cx| {
        cx.set_global(SettingsGlobal(load(&dir)));
        install(Modules::collect(), cx);
        state.account_added(0, &handle, NetworkPolicy::Direct, cx);
        account.take();
        let report = |state: &mut FeatureState, status: &'static str, cx: &mut App| {
            let event = word("kyubi_test", "idle", status);
            state.before_event(0, ACCT, &handle, syncing, &event, cx);
        };
        report(&mut state, "early", cx);
        assert_eq!(shown(&state, cx), Vec::new(), "nothing has started");

        let offered = AccountEvent::ServerFacts(server(&[(1, 4)], &[], NetworkPolicy::Direct));
        state.before_event(0, ACCT, &handle, syncing, &offered, cx);
        assert_eq!(account.take(), vec!["start_services"]);
        assert_eq!(shown(&state, cx), Vec::new());
        report(&mut state, "waiting", cx);
        assert_eq!(shown(&state, cx), vec![("idle", "waiting")]);

        flag(&mut state, false, cx);
        assert_eq!(
            account.take(),
            vec!["stop_services", "refresh_room_settings"]
        );
        report(&mut state, "late", cx);
        assert_eq!(shown(&state, cx), Vec::new(), "the services stopped");

        flag(&mut state, true, cx);
        assert_eq!(
            account.take(),
            vec!["start_services", "refresh_room_settings"]
        );
        assert_eq!(shown(&state, cx), Vec::new(), "the new run said nothing");
        report(&mut state, "running", cx);
        assert_eq!(shown(&state, cx), vec![("idle", "running")]);

        let withdrawn = AccountEvent::ServerFacts(server(&[(1, 3)], &[], NetworkPolicy::Direct));
        state.before_event(0, ACCT, &handle, syncing, &withdrawn, cx);
        assert_eq!(account.take(), vec!["stop_services"]);
        report(&mut state, "late", cx);
        assert_eq!(shown(&state, cx), Vec::new(), "the server withdrew it");
    });
}

/// New server facts re-evaluate the watched rooms as well as the account:
/// when the server stops advertising the module's version, a room's
/// handlers go with the account's services.
#[gpui::test]
fn new_server_facts_reach_watched_rooms(cx: &mut TestAppContext) {
    let dir = config("server-change", "{}");
    let account = Arc::new(FakeAccount {
        sent: Mutex::new(Vec::new()),
    });
    let handle: Arc<dyn AccountHandle> = Arc::clone(&account) as Arc<dyn AccountHandle>;
    let mut state = FeatureState::default();
    cx.update(|cx| {
        cx.set_global(SettingsGlobal(load(&dir)));
        install(Modules::collect(), cx);
        state.account_added(0, &handle, NetworkPolicy::Direct, cx);
        let syncing = AccountState::Syncing;
        let supported = AccountEvent::ServerFacts(server(&[(1, 4)], &[], NetworkPolicy::Direct));
        state.before_event(0, ACCT, &handle, syncing, &supported, cx);
        state.open_timeline(0, &handle, RoomKey(2), cx);
        let room_facts = AccountEvent::RoomFacts {
            room: RoomKey(2),
            facts: room(100),
        };
        state.before_event(0, ACCT, &handle, syncing, &room_facts, cx);
        let settings = room_settings(RoomKey(2), true);
        state.before_event(0, ACCT, &handle, syncing, &settings, cx);
        assert!(test_entry(state.resolutions(0, Some(RoomKey(2)))).is_some_and(|r| r.active));
        let unsupported = AccountEvent::ServerFacts(server(&[(1, 3)], &[], NetworkPolicy::Direct));
        state.before_event(0, ACCT, &handle, syncing, &unsupported, cx);
    });
    let r = test_entry(state.resolutions(0, Some(RoomKey(2)))).unwrap();
    assert!(matches!(r.reason, GateReason::Server));
    // The room's timeline is opened with no module active, opened again
    // when the room's answers make the module active, and once more when
    // the server stops offering it.
    assert_eq!(
        account.take(),
        vec![
            "refresh_server_facts",
            "start_services",
            "open_timeline",
            "watch_room_facts",
            "open_timeline",
            "stop_services",
            "open_timeline"
        ]
    );
}

/// A row of the test module's note type, as the actor converts it, with
/// `content` as its JSON's content.
fn note_row(content: &serde_json::Value) -> TimelineRow {
    let json = serde_json::json!({ "type": SEND_TYPE, "content": content }).to_string();
    TimelineRow {
        time: None,
        key: RowKey(9),
        sender: None,
        sender_name: "Alice".to_owned(),
        sender_id: None,
        own: false,
        send_state: SendState::Remote,
        content: RowContent::OtherMessageLike {
            event_type: SEND_TYPE.to_owned(),
        },
        pool: None,
        pooled_html: None,
        fallback: Some(Arc::new(FallbackText::from_json(&json))),
        poll: None,
        thread: None,
        pinned: false,
        source: Some(Arc::new(RowSource {
            original: Some(Arc::from(json.as_str())),
            latest_edit: None,
            encrypted: false,
            shield: Shield::None,
            shared: None,
            html: None,
            caption_html: None,
            addressed: None,
            image: None,
            file: None,
            utd: None,
            replaces: kyubi_matrix::account::edits::Replaces::Nothing,
            unsent: None,
            emoji: Arc::default(),
        })),
        face: kyubi_matrix::account::avatars::Face::default(),
        mention: false,
        everyone: false,
        edited: false,
        reply: None,
        reactions: Vec::new(),
        readers: Vec::new(),
    }
}

fn resolutions(modules: &Modules, flag: bool) -> Vec<(ModuleId, Resolution)> {
    modules.resolve(
        &mut |_| flag,
        &server(&[(1, 4)], &[], NetworkPolicy::Direct),
        Some(&room(100)),
    )
}

/// The claim set of a room follows the module's gate: its state item is
/// claimed only where it is active, and its aggregation is never admitted
/// (EF-2, EF-3, EF-6).
#[test]
fn the_claim_set_follows_the_gate() {
    let modules = Modules::collect();
    let facts = |kind, name: &str| EventFacts {
        kind,
        event_type: name.to_owned(),
    };
    let state = kyubi_core::registry::EventKind::State;
    let message = kyubi_core::registry::EventKind::MessageLike;
    let on = modules.claim_set(&resolutions(&modules, true));
    let off = modules.claim_set(&resolutions(&modules, false));
    assert!(admits(&facts(state, BOARD_TYPE), &on));
    assert!(!admits(&facts(state, BOARD_TYPE), &off));
    assert!(!admits(&facts(message, VOTE_TYPE), &on));
    assert!(!admits(&facts(message, VOTE_TYPE), &off));
    // The note is admitted either way: by the claim, or for the fallback.
    assert!(admits(&facts(message, SEND_TYPE), &on));
    assert!(admits(&facts(message, SEND_TYPE), &off));
}

/// The core chooses the module's renderer for its event type where the
/// module is active, and the generic fallback for the same row where its
/// flag is off; a failed parse goes to the fallback with its note.
#[test]
fn the_renderer_is_chosen_through_the_core() {
    let modules = Modules::collect();
    let row = note_row(&serde_json::json!({ "text": "hi", "body": "hi (fallback)" }));
    let show = UnsupportedEvents::Show;
    match modules.choose(&row, &resolutions(&modules, true), show) {
        Some(Choice::Renderer { entry, resolution }) => {
            assert_eq!(entry.module.as_str(), "kyubi_test");
            assert!(resolution.active);
        }
        other => panic!("the module's renderer draws the row, not {other:?}"),
    }
    match modules.choose(&row, &resolutions(&modules, false), show) {
        Some(Choice::Fallback(fallback)) => {
            assert!(matches!(fallback.row, FallbackRow::Body));
            assert_eq!(fallback.note, None);
        }
        other => panic!("the fallback draws the row, not {other:?}"),
    }
    match modules.choose(&row, &resolutions(&modules, false), UnsupportedEvents::Hide) {
        Some(Choice::Fallback(fallback)) => {
            assert!(matches!(fallback.row, FallbackRow::MessageStub));
        }
        other => panic!("the fallback leaves a trace of the row, not {other:?}"),
    }
    // What a panel's snapshot says of the row (`RowSnap::text`): the
    // renderer's label, here the event type as the module gives none; the
    // fallback's text; nothing for a hidden row.
    let text = |flag, setting| {
        let resolutions = resolutions(&modules, flag);
        modules.choose(&row, &resolutions, setting).and_then(|c| {
            crate::module_rows::row_text(&row, c, &|_| unreachable!("no formatted text"))
        })
    };
    assert_eq!(text(true, show), Some(SEND_TYPE.to_owned()));
    assert_eq!(text(false, show), Some("hi (fallback)".to_owned()));
    // `hide` is for events Kyubi does not know: this one says what it is
    // (SW-4, D650).
    let hidden = text(false, UnsupportedEvents::Hide);
    assert_eq!(hidden, Some("Alice sent a note".to_owned()));
    let active = test_entry(&resolutions(&modules, true)).unwrap();
    let failed = parse_failed(&row, active, show);
    assert!(matches!(failed.row, FallbackRow::Body));
    assert_eq!(failed.note, Some(PARSE_NOTE));
    // A row the core timeline draws is not dispatched.
    let mut message = row.clone();
    message.content = RowContent::Message {
        body: "hi".to_owned(),
        sent_as: SentAs::Text,
    };
    assert!(modules.choose(&message, &[], show).is_none());
    // An unknown type with no renderer is the fallback's whatever the gate.
    let mut unknown = row;
    unknown.content = RowContent::OtherMessageLike {
        event_type: "org.example.unknown".to_owned(),
    };
    assert!(matches!(
        modules.choose(&unknown, &resolutions(&modules, true), show),
        Some(Choice::Fallback(_))
    ));
}

/// D55: a timeline panel's selection rests on the rows a module's renderer
/// or the generic fallback draws, and on none that nothing draws: a row
/// the fallback hides, or a dispatched row in a view that draws none (the
/// core's `selectable` and `fallback_kind`, KS-35 and RN-10).
#[test]
fn the_selection_reaches_module_and_fallback_rows() {
    use crate::workspace::row_actions::{Dispatched, is_listed};
    let modules = Modules::collect();
    let row = note_row(&serde_json::json!({ "text": "hi", "body": "hi (fallback)" }));
    let on = resolutions(&modules, true);
    let off = resolutions(&modules, false);
    let chosen = |resolutions, setting| Dispatched::Chosen {
        modules: &modules,
        resolutions,
        setting,
    };
    // The module's renderer draws the row, whatever the fallback's setting.
    assert!(is_listed(&row, chosen(&on, UnsupportedEvents::Show)));
    assert!(is_listed(&row, chosen(&on, UnsupportedEvents::Hide)));
    // The fallback draws it: its body under `show`, its stub under `stub`.
    assert!(is_listed(&row, chosen(&off, UnsupportedEvents::Show)));
    assert!(is_listed(&row, chosen(&off, UnsupportedEvents::Stub)));
    assert!(is_listed(&row, chosen(&off, UnsupportedEvents::Hide)));
    // The fallback hides an event nothing here knows, so nothing is there
    // to select.
    let mut unknown = row.clone();
    unknown.content = RowContent::OtherMessageLike {
        event_type: "org.example.unknown".to_owned(),
    };
    assert!(!is_listed(&unknown, chosen(&off, UnsupportedEvents::Hide)));
    // The thread panel draws no dispatched row.
    assert!(!is_listed(&row, Dispatched::NotDrawn));
    // Where a change of the room stands is asked for the whole list
    // (`workspace/changes.rs`): no view draws one by itself.
    let mut state = row.clone();
    state.content = RowContent::Change(Arc::new(Change {
        event_type: "org.example.unknown".into(),
        known: false,
        what: What::Other,
        guarded: false,
    }));
    assert!(!is_listed(&state, chosen(&off, UnsupportedEvents::Show)));
    // The rows the core timeline draws are as before.
    let mut message = row.clone();
    message.content = RowContent::Message {
        body: "hi".to_owned(),
        sent_as: SentAs::Text,
    };
    assert!(is_listed(&message, Dispatched::NotDrawn));
    let mut undecryptable = row.clone();
    undecryptable.content = RowContent::Undecryptable;
    assert!(is_listed(&undecryptable, Dispatched::NotDrawn));
    let mut other = row.clone();
    other.content = RowContent::Other;
    assert!(!is_listed(&other, chosen(&on, UnsupportedEvents::Show)));
    let mut divider = row;
    divider.content = RowContent::Virtual(kyubi_matrix::account::rows::Divider::ReadMarker);
    assert!(!is_listed(&divider, chosen(&on, UnsupportedEvents::Show)));
}

/// What the fallback's rows say.
#[test]
fn fallback_rows_say_what_the_table_says() {
    use kyubi_feature_api::dispatch::Fallback;
    let row = note_row(&serde_json::json!({ "body": "hello" }));
    let body = crate::module_rows::fallback_text(
        &row,
        Fallback {
            row: FallbackRow::Body,
            note: None,
            known: None,
        },
        &|_| unreachable!("the row has no formatted text"),
    );
    assert_eq!(
        body,
        Some(("hello".to_owned(), format!("unsupported: {SEND_TYPE}")))
    );
    let stub = crate::module_rows::fallback_text(
        &row,
        Fallback {
            row: FallbackRow::MessageStub,
            note: None,
            known: None,
        },
        &|_| unreachable!("a stub shows no text"),
    );
    assert_eq!(
        stub.map(|s| s.0),
        Some(format!("Alice sent an unsupported {SEND_TYPE} event"))
    );
    let hidden = crate::module_rows::fallback_text(
        &row,
        Fallback {
            row: FallbackRow::Hidden,
            note: None,
            known: None,
        },
        &|_| unreachable!("a hidden row shows nothing"),
    );
    assert_eq!(hidden, None);
    // A representation that is not `text/plain` is what the panel's parse
    // cache makes of it, never its markup; a plain one is drawn as it is.
    let formatted = note_row(&serde_json::json!({ "m.text": [
        { "mimetype": "text/html", "body": "<b>hi</b>" },
        { "mimetype": "text/markdown", "body": "**hi**" },
    ] }));
    let shown = |at| {
        crate::module_rows::fallback_text(
            &formatted,
            Fallback {
                row: FallbackRow::Text(at),
                note: None,
                known: None,
            },
            &|html| format!("sanitized {}", html.len()),
        )
        .map(|s| s.0)
    };
    assert_eq!(shown(0), Some("sanitized 9".to_owned()));
    assert_eq!(shown(1), Some("sanitized 6".to_owned()));
    let plain = note_row(&serde_json::json!({ "m.text": "<b>hi</b>" }));
    let plain = crate::module_rows::fallback_text(
        &plain,
        Fallback {
            row: FallbackRow::Text(0),
            note: None,
            known: None,
        },
        &|_| unreachable!("a plain representation is not sanitized"),
    );
    assert_eq!(plain.map(|s| s.0), Some("<b>hi</b>".to_owned()));
}

/// A row whose module is not active says what it is and why, and never that
/// Kyubi does not support it (D650).
#[test]
fn a_row_of_an_inactive_module_says_what_it_is() {
    let modules = Modules::collect();
    let row = note_row(&serde_json::json!({ "text": "hi", "body": "hi (fallback)" }));
    let lines = |resolutions: &[(ModuleId, Resolution)], setting| {
        let Some(Choice::Fallback(fallback)) = modules.choose(&row, resolutions, setting) else {
            panic!("the fallback draws the row");
        };
        crate::module_rows::fallback_text(&row, fallback, &|_| unreachable!("plain text"))
    };
    let off = resolutions(&modules, false);
    let said = |text: &str, tag: &str| Some((text.to_owned(), tag.to_owned()));
    assert_eq!(
        lines(&off, UnsupportedEvents::Show),
        said("hi (fallback)", "Notes are off here")
    );
    for setting in [UnsupportedEvents::Stub, UnsupportedEvents::Hide] {
        assert_eq!(
            lines(&off, setting),
            said("Alice sent a note", "Notes are off here")
        );
    }
    let mut server = off;
    for (_, resolution) in &mut server {
        resolution.reason = GateReason::Server;
    }
    assert_eq!(
        lines(&server, UnsupportedEvents::Show),
        said("hi (fallback)", "Notes do not work here")
    );
    assert_eq!(
        lines(&[], UnsupportedEvents::Show),
        said("hi (fallback)", "Notes are not ready here yet")
    );
}

/// What draws the rows in a window.
struct RowsPanel {
    rows: Vec<TimelineRow>,
    flag: bool,
}

impl Render for RowsPanel {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<'_, Self>) -> impl IntoElement {
        let modules = Modules::collect();
        let resolutions = resolutions(&modules, self.flag);
        let tokens = crate::theme::Tokens::for_look(kyubi_core::appearance::ThemeMode::Light);
        div().children(self.rows.iter().filter_map(|row| {
            let choice = modules.choose(row, &resolutions, UnsupportedEvents::Show)?;
            let formatted = |_: &Arc<str>| String::new();
            crate::module_rows::prepare(
                row,
                choice,
                UnsupportedEvents::Show,
                (&tokens, &formatted),
                3,
            )
            .map(|drawn| drawn.body)
        }))
    }
}

/// In a window, the renderer the core chose draws its row with the widget
/// kit; a row it cannot parse, and every row once the flag is off, is the
/// fallback's.
#[gpui::test]
fn rows_draw_through_the_chosen_renderer(cx: &mut TestAppContext) {
    let good = note_row(&serde_json::json!({ "text": "hi" }));
    let mut bad = note_row(&serde_json::json!({ "body": "no text" }));
    bad.key = RowKey(10);
    let before = DRAWN.load(Ordering::SeqCst);
    let (view, cx) = cx.add_window_view(|_, _| RowsPanel {
        rows: vec![good, bad],
        flag: true,
    });
    cx.run_until_parked();
    let after_on = DRAWN.load(Ordering::SeqCst);
    assert!(after_on > before, "the module's renderer drew its row");
    view.update(cx, |panel, cx| {
        panel.flag = false;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(
        DRAWN.load(Ordering::SeqCst),
        after_on,
        "with the flag off the fallback draws every row"
    );
}

/// A note of the test module's type as a homeserver sends it in a sync.
/// Every identifier is synthetic.
fn synced_note() -> matrix_sdk::ruma::serde::Raw<matrix_sdk::ruma::events::AnySyncTimelineEvent> {
    serde_json::from_value(serde_json::json!({
        "type": SEND_TYPE,
        "event_id": "$note:hs.test",
        "sender": "@other:hs.test",
        "origin_server_ts": 1_700_000_000_000_u64,
        "content": { "text": "hi", "body": "hi (fallback)" },
    }))
    .expect("raw event")
}

/// The rows the actor makes of a room whose sync holds [`synced_note`],
/// with a live timeline built under the filter `claims` composes, as the
/// actor builds one for `Command::OpenTimeline`: the SDK's items through
/// `kyubi_matrix::account::rows::row`. The mock server runs on a runtime of
/// its own, before any GPUI dispatcher is involved.
fn synced_rows(claims: kyubi_core::timeline::ClaimSet) -> Vec<TimelineRow> {
    use kyubi_matrix::account::filter::{TimelineClaims, compose};
    use kyubi_matrix::account::rows::{Keys, row};
    use matrix_sdk::test_utils::mocks::MatrixMockServer;
    use matrix_sdk_test::JoinedRoomBuilder;
    use matrix_sdk_ui::timeline::TimelineBuilder;

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    runtime.block_on(async move {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        let room_id = matrix_sdk::ruma::room_id!("!room:hs.test");
        let sdk_room = server
            .sync_room(
                &client,
                JoinedRoomBuilder::new(room_id).add_timeline_event(synced_note()),
            )
            .await;
        let timeline = TimelineBuilder::new(&sdk_room)
            .event_filter(compose(TimelineClaims::new(claims)))
            .build()
            .await
            .expect("a timeline");
        let keys = Keys::default();
        let room = keys.room(room_id);
        for _ in 0..200 {
            let rows: Vec<TimelineRow> = timeline
                .items()
                .await
                .iter()
                .map(|item| row(&keys, room, 0, item, None))
                .filter(|r| r.content.is_dispatched())
                .collect();
            if !rows.is_empty() {
                return rows;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        panic!("timed out waiting for the note's row");
    })
}

/// T0, a custom event end to end (TODO.md, "A custom event end to end"):
/// an event of the test module's type arrives through `MatrixMockServer`'s
/// sync; the actor's timeline filter, composed from the claim set of the
/// modules the gate resolves, admits it with the module's flag on and off;
/// the actor's conversion makes it a row the core dispatches, with its
/// JSON; and in a window the module's renderer draws it with the flag on,
/// and the generic fallback, from its `body`, with the flag off.
#[gpui::test]
fn a_custom_event_reaches_its_renderer_and_then_the_fallback(cx: &mut TestAppContext) {
    let modules = Modules::collect();
    let on = synced_rows(modules.claim_set(&resolutions(&modules, true)));
    let off = synced_rows(modules.claim_set(&resolutions(&modules, false)));
    for rows in [&on, &off] {
        assert_eq!(rows.len(), 1, "the filter admits the note once");
        assert!(
            matches!(&rows[0].content, RowContent::OtherMessageLike { event_type } if event_type == SEND_TYPE),
            "the note is a message-like row of its own type"
        );
        assert!(rows[0].json().is_some(), "the row carries the event's JSON");
    }
    let show = UnsupportedEvents::Show;
    assert!(matches!(
        modules.choose(&on[0], &resolutions(&modules, true), show),
        Some(Choice::Renderer { .. })
    ));
    let fallback = modules.choose(&off[0], &resolutions(&modules, false), show);
    let Some(Choice::Fallback(fallback)) = fallback else {
        panic!("the fallback draws the note with the flag off, not {fallback:?}");
    };
    assert_eq!(
        crate::module_rows::fallback_text(&off[0], fallback, &|_| String::new()).map(|t| t.0),
        Some("hi (fallback)".to_owned())
    );
    let before = DRAWN.load(Ordering::SeqCst);
    let (view, cx) = cx.add_window_view(|_, _| RowsPanel {
        rows: on,
        flag: true,
    });
    cx.run_until_parked();
    let after_on = DRAWN.load(Ordering::SeqCst);
    assert!(after_on > before, "the module's renderer drew the note");
    view.update(cx, |panel, cx| {
        panel.rows = off;
        panel.flag = false;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(
        DRAWN.load(Ordering::SeqCst),
        after_on,
        "with the flag off the fallback draws the note"
    );
}

/// Opening a room's timeline asks for it with the claim set of the
/// modules active there and watches its facts; the facts that make the
/// module active open it again with a new claim set; facts that change
/// nothing do not; and closing its last panel stops the watch, closes the
/// room's live timeline in the actor and tells the module's hook that the
/// room's resolutions are gone, once.
#[gpui::test]
fn the_timeline_is_opened_again_when_the_gate_changes(cx: &mut TestAppContext) {
    let dir = config("reopen", "{}");
    let account = Arc::new(FakeAccount {
        sent: Mutex::new(Vec::new()),
    });
    let handle: Arc<dyn AccountHandle> = Arc::clone(&account) as Arc<dyn AccountHandle>;
    let mut state = FeatureState::default();
    cx.update(|cx| {
        cx.set_global(SettingsGlobal(load(&dir)));
        install(Modules::collect(), cx);
        state.account_added(0, &handle, NetworkPolicy::Direct, cx);
        let syncing = AccountState::Syncing;
        let facts = AccountEvent::ServerFacts(server(&[(1, 4)], &[], NetworkPolicy::Direct));
        state.before_event(0, ACCT, &handle, syncing, &facts, cx);
        account.take();
        state.open_timeline(0, &handle, RoomKey(4), cx);
        assert_eq!(account.take(), vec!["open_timeline", "watch_room_facts"]);
        let room_facts = AccountEvent::RoomFacts {
            room: RoomKey(4),
            facts: room(100),
        };
        state.before_event(0, ACCT, &handle, syncing, &room_facts, cx);
        // Facts alone resolve nothing: the room's settings are not in yet.
        assert_eq!(account.take(), Vec::<&str>::new());
        assert_eq!(state.resolutions(0, Some(RoomKey(4))).len(), 0);
        let settings = room_settings(RoomKey(4), true);
        state.before_event(0, ACCT, &handle, syncing, &settings, cx);
        assert_eq!(account.take(), vec!["open_timeline"]);
        state.before_event(0, ACCT, &handle, syncing, &room_facts, cx);
        state.before_event(0, ACCT, &handle, syncing, &settings, cx);
        assert_eq!(account.take(), Vec::<&str>::new());
        // The panel opens again: the same claim set, no second watch.
        state.open_timeline(0, &handle, RoomKey(4), cx);
        assert_eq!(account.take(), vec!["open_timeline"]);
        let dropped = || {
            DROPPED
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .iter()
                .filter(|(_, room)| *room == RoomKey(4))
                .count()
        };
        let before = dropped();
        // While a panel shows the room, its timeline stays open.
        state.keep_rooms(&[(0, RoomKey(4))], &|_| Some(Arc::clone(&handle)), cx);
        assert_eq!(account.take(), Vec::<&str>::new());
        // Once none does, the room is no longer watched and the actor
        // closes its live timeline, once.
        state.keep_rooms(&[], &|_| Some(Arc::clone(&handle)), cx);
        assert_eq!(account.take(), vec!["unwatch_room_facts", "close_timeline"]);
        assert_eq!(state.resolutions(0, Some(RoomKey(4))).len(), 0);
        assert_eq!(dropped(), before + 1, "the hook heard the room dropped");
        state.keep_rooms(&[], &|_| Some(Arc::clone(&handle)), cx);
        assert_eq!(dropped(), before + 1, "and hears it once");
        assert_eq!(account.take(), Vec::<&str>::new(), "closed once");
    });
}

/// The rooms of [`the_rooms_no_panel_shows_are_dropped`], apart from every
/// other test's rooms, since the hooks' record is shared.
const GT_ROOMS: [RoomKey; 3] = [RoomKey(201), RoomKey(202), RoomKey(203)];

/// An account that notes the room commands it is sent, with their rooms,
/// and gives the hooks a fixed `acct-id`, so that what each account heard
/// can be told apart.
struct RoomAccount {
    acct: AcctId,
    sent: Mutex<Vec<(&'static str, RoomKey)>>,
}

impl RoomAccount {
    fn new() -> Self {
        Self {
            acct: AcctId::new_random(),
            sent: Mutex::new(Vec::new()),
        }
    }

    /// The commands sent since the last call, sorted.
    fn take(&self) -> Vec<(&'static str, RoomKey)> {
        let mut sent = std::mem::take(
            &mut *self
                .sent
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        sent.sort_unstable();
        sent
    }

    /// The rooms this account's hooks heard dropped since `mark`, an
    /// earlier length of the shared record, sorted.
    fn heard_since(&self, mark: usize) -> Vec<RoomKey> {
        let mut heard: Vec<RoomKey> = DROPPED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .skip(mark)
            .filter(|(acct, _)| *acct == self.acct)
            .map(|(_, room)| *room)
            .collect();
        heard.sort_unstable();
        heard
    }
}

impl AccountHandle for RoomAccount {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let noted = match command {
            Command::UnwatchRoomFacts { room } => ("unwatch_room_facts", room),
            Command::CloseTimeline { room } => ("close_timeline", room),
            // It names no room: the account's spaces are read again too.
            Command::RefreshRoomSettings => return Ok(()),
            _ => ("other", RoomKey(u64::MAX)),
        };
        self.sent
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(noted);
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// The length of the hooks' shared record now.
fn dropped_mark() -> usize {
    DROPPED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .len()
}

/// What an account's feature state holds of [`GT_ROOMS`], as sets: the
/// rooms whose facts its actor watches, the rooms whose live timeline it
/// opened, and the rooms that have resolutions. Bit `r` of `bits` is room
/// `r` watched, bit `3 + r` opened and bit `6 + r` resolved.
struct Held {
    watched: BTreeSet<RoomKey>,
    opened: BTreeSet<RoomKey>,
    resolved: BTreeSet<RoomKey>,
}

impl Held {
    fn of(bits: u32) -> Self {
        let pick = |shift: u32| -> BTreeSet<RoomKey> {
            GT_ROOMS
                .iter()
                .zip(0u32..)
                .filter(|(_, r)| (bits >> (shift + r)) & 1 == 1)
                .map(|(room, _)| *room)
                .collect()
        };
        Self {
            watched: pick(0),
            opened: pick(3),
            resolved: pick(6),
        }
    }

    /// Every room held at all.
    fn any(&self) -> BTreeSet<RoomKey> {
        let mut any = self.watched.clone();
        any.extend(&self.opened);
        any.extend(&self.resolved);
        any
    }

    /// Puts what is held into account `index`'s gate, with facts and
    /// room-scope settings for every room held.
    fn put(&self, state: &mut FeatureState, index: usize) {
        let gate = state.gate(index);
        gate.watched.extend(&self.watched);
        for room in &self.opened {
            gate.claims
                .insert(*room, (Vec::new(), TimelineClaims::none()));
        }
        for room in &self.resolved {
            gate.room.insert(*room, Vec::new());
        }
        for room in self.any() {
            gate.rooms.insert(room, RoomFactsData::default());
            gate.room_settings
                .insert(room, RoomSettingValues(Vec::new()));
        }
    }
}

/// The rooms a gate still holds anything for, by kind: watched, opened,
/// resolved, with facts, with settings.
fn kept(gate: &AccountGate) -> [BTreeSet<RoomKey>; 5] {
    [
        gate.watched.clone(),
        gate.claims.keys().copied().collect(),
        gate.room.keys().copied().collect(),
        gate.rooms.keys().copied().collect(),
        gate.room_settings.keys().copied().collect(),
    ]
}

/// Which rooms `keep_rooms` drops and what each drop does (GT-14), checked
/// apart from the core's specification (D77): the expected values come
/// from features-and-mscs.md ("`on_room_dropped` runs for every registered
/// module when the gate drops a room's resolutions because no panel shows
/// the room any more"; "When no timeline, thread or thread-list panel
/// shows the room any more, the UI has the actor close its live timeline")
/// and TODO.md's item, as a rule over sets. For every choice of shown
/// (account, room) pairs over two accounts and three rooms, given out of
/// order and with a pair twice, against every choice of the three things
/// the first account holds for those rooms (the second holding another
/// choice each time): a room of an account that no panel of that account
/// shows, and that the account holds anything for, is dropped, and no
/// other; its watch ends exactly where it was watched, the hooks hear
/// exactly where it had resolutions (a room with resolutions alone
/// included) and its live timeline closes exactly where it was opened;
/// everything held for it is forgotten, and a room the other account
/// alone shows keeps nothing. The answer carried out, the same panels
/// drop nothing more. The shell's own lists are sets, so a room twice in
/// them cannot be given; a shown pair twice can.
#[gpui::test]
fn the_rooms_no_panel_shows_are_dropped(cx: &mut TestAppContext) {
    let accounts = [Arc::new(RoomAccount::new()), Arc::new(RoomAccount::new())];
    let handles: Vec<Arc<dyn AccountHandle>> = accounts
        .iter()
        .map(|a| Arc::clone(a) as Arc<dyn AccountHandle>)
        .collect();
    let handle = |index: usize| handles.get(index).cloned();
    let pairs: Vec<(usize, RoomKey)> = (0..2)
        .flat_map(|a| GT_ROOMS.iter().map(move |room| (a, *room)))
        .collect();
    cx.update(|cx| {
        install(Modules::collect(), cx);
        for shown_bits in 0u32..64 {
            let shown: Vec<(usize, RoomKey)> = pairs
                .iter()
                .zip(0u32..)
                .filter(|(_, i)| (shown_bits >> i) & 1 == 1)
                .map(|(pair, _)| *pair)
                .collect();
            let mut given: Vec<(usize, RoomKey)> = shown.iter().rev().copied().collect();
            given.extend(shown.first().copied());
            for bits in 0u32..512 {
                // The second account's choice runs through all 512 as the
                // first's does, in another order.
                let held = [Held::of(bits), Held::of((bits * 37 + 101) % 512)];
                let mut state = FeatureState::default();
                for (index, h) in held.iter().enumerate() {
                    h.put(&mut state, index);
                }
                let mark = dropped_mark();
                state.keep_rooms(&given, &handle, cx);
                for (index, (account, h)) in accounts.iter().zip(&held).enumerate() {
                    let here: BTreeSet<RoomKey> = shown
                        .iter()
                        .filter(|(a, _)| *a == index)
                        .map(|(_, room)| *room)
                        .collect();
                    let mut want: Vec<(&'static str, RoomKey)> = h
                        .watched
                        .difference(&here)
                        .map(|room| ("unwatch_room_facts", *room))
                        .chain(
                            h.opened
                                .difference(&here)
                                .map(|room| ("close_timeline", *room)),
                        )
                        .collect();
                    want.sort_unstable();
                    assert_eq!(
                        account.take(),
                        want,
                        "the commands of account {index}, shown {shown_bits:06b}, held {bits:09b}"
                    );
                    let heard: Vec<RoomKey> = h.resolved.difference(&here).copied().collect();
                    assert_eq!(
                        account.heard_since(mark),
                        heard,
                        "the hooks of account {index}, shown {shown_bits:06b}, held {bits:09b}"
                    );
                    let any = h.any();
                    let left = [&h.watched, &h.opened, &h.resolved, &any, &any]
                        .map(|set| set.intersection(&here).copied().collect::<BTreeSet<_>>());
                    assert_eq!(
                        kept(&state.accounts[index]),
                        left,
                        "what account {index} keeps, shown {shown_bits:06b}, held {bits:09b}"
                    );
                }
                let mark = dropped_mark();
                state.keep_rooms(&given, &handle, cx);
                for account in &accounts {
                    assert_eq!(
                        account.take(),
                        Vec::new(),
                        "asked again, shown {shown_bits:06b}, held {bits:09b}"
                    );
                    assert_eq!(account.heard_since(mark), Vec::new());
                }
            }
        }

        // An account whose handle is gone has every room forgotten all the
        // same; nothing is sent and no hook hears.
        let mut state = FeatureState::default();
        Held::of(511).put(&mut state, 0);
        let mark = dropped_mark();
        state.keep_rooms(&[], &|_| None, cx);
        assert_eq!(
            kept(&state.accounts[0]),
            std::array::from_fn(|_| BTreeSet::new())
        );
        assert_eq!(accounts[0].take(), Vec::new());
        assert_eq!(accounts[0].heard_since(mark), Vec::new());
    });
}

/// The room whose answers [`answers_are_kept_while_the_room_is_watched`]
/// and [`a_late_answer_of_a_dropped_room_is_dropped`] send, and one that
/// stays shown beside it, apart from every other test's rooms.
const ANSWER_ROOM: RoomKey = RoomKey(211);
const NEIGHBOUR: RoomKey = RoomKey(212);

/// What `on_gate_changed` heard of `account`'s rooms since `mark`, an
/// earlier length of the shared record.
fn changes_since(account: &RoomAccount, mark: usize) -> Vec<(RoomKey, &'static str)> {
    CHANGED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .skip(mark)
        .filter(|(acct, _, _)| *acct == account.acct)
        .map(|(_, room, reason)| (*room, *reason))
        .collect()
}

/// The length of the record of changes now.
fn changed_mark() -> usize {
    CHANGED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .len()
}

/// One thing that happens to a room of an account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RoomStep {
    /// A panel shows the room, and its timeline is opened.
    Show,
    /// The room's last panel closes.
    Hide,
    /// The actor's facts arrive: the user's power in the room.
    Facts(i64),
    /// The actor's resolved settings arrive: the module's flag.
    Settings(bool),
}

/// What the feature state should hold for one room, kept as the design
/// says it and not as the shell or the core computes it (D77).
#[derive(Default)]
struct RoomModel {
    shown: bool,
    power: Option<i64>,
    flag: Option<bool>,
    reason: Option<&'static str>,
}

impl RoomModel {
    /// Takes one step, and gives what the hooks should hear of it: a new
    /// resolution's reason, or that the room was dropped.
    ///
    /// The actor is asked to watch a room when a panel shows it and to stop
    /// when none does, and then everything held for the room is forgotten
    /// (features-and-mscs.md, Account lifecycle hooks). "Nothing is kept
    /// for an unwatched room" (TODO.md, the item on GT-14's wiring). A room
    /// is evaluated "only once both its facts and its settings arrived"
    /// (features-and-mscs.md, When the gate is re-evaluated), flag first,
    /// then the room's check, which here wants power 50.
    fn step(&mut self, step: RoomStep) -> (Option<&'static str>, bool) {
        match step {
            RoomStep::Show => {
                self.shown = true;
                return (None, false);
            }
            RoomStep::Hide => {
                let had = self.reason.is_some();
                *self = Self::default();
                return (None, had);
            }
            RoomStep::Facts(_) | RoomStep::Settings(_) if !self.shown => return (None, false),
            RoomStep::Facts(power) => self.power = Some(power),
            RoomStep::Settings(flag) => self.flag = Some(flag),
        }
        let (Some(power), Some(flag)) = (self.power, self.flag) else {
            return (None, false);
        };
        let now = match (flag, power >= 50) {
            (false, _) => "flag",
            (true, false) => "room",
            (true, true) => "spec",
        };
        if self.reason == Some(now) {
            return (None, false);
        }
        self.reason = Some(now);
        (Some(now), false)
    }
}

/// Carries `step` out for `room` of account 0: an answer arrives as its
/// actor's event, and a panel opens or closes as the workspace does it,
/// with `others` the panels that stay.
fn carry_out(
    state: &mut FeatureState,
    handles: &[Arc<dyn AccountHandle>],
    others: &[(usize, RoomKey)],
    step: RoomStep,
    cx: &mut App,
) {
    let room = ANSWER_ROOM;
    let event = match step {
        RoomStep::Show => return state.open_timeline(0, &handles[0], room, cx),
        RoomStep::Hide => {
            state.keep_rooms(others, &|index| handles.get(index).cloned(), cx);
            return;
        }
        RoomStep::Facts(power) => AccountEvent::RoomFacts {
            room,
            facts: self::room(power),
        },
        RoomStep::Settings(flag) => room_settings(room, flag),
    };
    state.before_event(0, ACCT, &handles[0], AccountState::Syncing, &event, cx);
}

/// Which of an actor's answers for a room the feature state keeps (GT-17),
/// checked apart from the core's specification (D77) against
/// [`RoomModel`], written from the design and TODO.md's item. Every run of
/// up to seven steps of a room's life: a panel shows it, its last panel
/// closes, its facts arrive, its settings arrive, the two answers changing
/// from one to the next so that a kept late answer differs from a fresh
/// one. So a run holds answers for a room never watched, for a watched
/// one, for a dropped one and for one shown again, alone and in both
/// orders. After each step: the facts and settings held, the resolution,
/// and what the module's hooks heard, changes and drops, are the model's.
/// All the while another room of the account stays shown and the same room
/// is shown by a second account, so an answer judged by another room's or
/// another account's watch is seen, and neither of the two changes.
#[gpui::test]
fn answers_are_kept_while_the_room_is_watched(cx: &mut TestAppContext) {
    const STEPS: u32 = 7;
    let accounts = [Arc::new(RoomAccount::new()), Arc::new(RoomAccount::new())];
    let handles: Vec<Arc<dyn AccountHandle>> = accounts
        .iter()
        .map(|a| Arc::clone(a) as Arc<dyn AccountHandle>)
        .collect();
    let others = [(0, NEIGHBOUR), (1, ANSWER_ROOM)];
    cx.update(|cx| {
        install(
            Modules::freeze([&TestModule as &'static dyn FeatureModule]),
            cx,
        );
        for code in 0..4_u32.pow(STEPS) {
            let mut state = FeatureState::default();
            let offered = AccountEvent::ServerFacts(server(&[(1, 4)], &[], NetworkPolicy::Direct));
            for (index, handle) in handles.iter().enumerate() {
                let syncing = AccountState::Syncing;
                state.before_event(index, ACCT, handle, syncing, &offered, cx);
            }
            for (index, room) in others {
                let handle = &handles[index];
                let facts = AccountEvent::RoomFacts {
                    room,
                    facts: self::room(100),
                };
                state.open_timeline(index, handle, room, cx);
                for event in [facts, room_settings(room, true)] {
                    let syncing = AccountState::Syncing;
                    state.before_event(index, ACCT, handle, syncing, &event, cx);
                }
            }
            let mut model = RoomModel::default();
            let (mut power, mut flag) = (0, false);
            let mut run = Vec::new();
            for at in 0..STEPS {
                let step = match (code >> (2 * at)) & 3 {
                    0 => RoomStep::Show,
                    1 => RoomStep::Hide,
                    2 => {
                        power = 100 - power;
                        RoomStep::Facts(power)
                    }
                    _ => {
                        flag = !flag;
                        RoomStep::Settings(flag)
                    }
                };
                run.push(step);
                let (changed, dropped) = (changed_mark(), dropped_mark());
                carry_out(&mut state, &handles, &others, step, cx);
                let (heard, gone) = model.step(step);
                let heard: Vec<_> = heard
                    .map(|reason| (ANSWER_ROOM, reason))
                    .into_iter()
                    .collect();
                assert_eq!(changes_since(&accounts[0], changed), heard, "after {run:?}");
                let gone = if gone { vec![ANSWER_ROOM] } else { Vec::new() };
                assert_eq!(accounts[0].heard_since(dropped), gone, "after {run:?}");
                assert_eq!(changes_since(&accounts[1], changed), Vec::new());
                assert_eq!(accounts[1].heard_since(dropped), Vec::new());

                let gate = &state.accounts[0];
                let facts = model.power.map(room);
                assert_eq!(
                    gate.rooms.get(&ANSWER_ROOM),
                    facts.as_ref(),
                    "after {run:?}"
                );
                let settings = gate
                    .room_settings
                    .get(&ANSWER_ROOM)
                    .map(|values| values.get("labs.kyubi_test").cloned());
                let want = model.flag.map(|on| Some(serde_json::Value::Bool(on)));
                assert_eq!(settings, want, "after {run:?}");
                let reason = |index: usize, room: RoomKey| {
                    test_entry(state.resolutions(index, Some(room)))
                        .map(|r| diagnostics::reason_code(Some(r)))
                };
                assert_eq!(reason(0, ANSWER_ROOM), model.reason, "after {run:?}");
                for (index, room) in others {
                    assert_eq!(reason(index, room), Some("spec"), "after {run:?}");
                }
            }
        }
    });
}

/// The run the rule is for, read step by step (GT-17): a room's answers
/// arrive while it is watched, again after its last panel closed (the
/// actor sent them before it heard of the drop), and once more after a
/// panel shows it again. The late ones leave nothing behind, also when the
/// account's server facts or a settings write make the gate evaluate
/// everything again; no hook hears of them and no command follows; and the
/// room shown again starts from its own answers.
#[gpui::test]
fn a_late_answer_of_a_dropped_room_is_dropped(cx: &mut TestAppContext) {
    let account = Arc::new(RoomAccount::new());
    let handle: Arc<dyn AccountHandle> = Arc::clone(&account) as Arc<dyn AccountHandle>;
    let handles = [Arc::clone(&handle)];
    let mut state = FeatureState::default();
    cx.update(|cx| {
        install(
            Modules::freeze([&TestModule as &'static dyn FeatureModule]),
            cx,
        );
        let syncing = AccountState::Syncing;
        let offered = AccountEvent::ServerFacts(server(&[(1, 4)], &[], NetworkPolicy::Direct));
        state.before_event(0, ACCT, &handle, syncing, &offered, cx);
        let (changed, dropped) = (changed_mark(), dropped_mark());
        let answers = [RoomStep::Facts(100), RoomStep::Settings(true)];
        carry_out(&mut state, &handles, &[], RoomStep::Show, cx);
        for step in answers {
            carry_out(&mut state, &handles, &[], step, cx);
        }
        assert!(test_entry(state.resolutions(0, Some(ANSWER_ROOM))).is_some_and(|r| r.active));
        assert_eq!(changes_since(&account, changed), [(ANSWER_ROOM, "spec")]);

        account.take();
        carry_out(&mut state, &handles, &[], RoomStep::Hide, cx);
        assert_eq!(
            account.take(),
            [
                ("close_timeline", ANSWER_ROOM),
                ("unwatch_room_facts", ANSWER_ROOM)
            ]
        );
        assert_eq!(account.heard_since(dropped), [ANSWER_ROOM]);

        let (changed, dropped) = (changed_mark(), dropped_mark());
        for step in answers {
            carry_out(&mut state, &handles, &[], step, cx);
        }
        assert_eq!(
            kept(&state.accounts[0]),
            std::array::from_fn(|_| BTreeSet::new())
        );
        state.before_event(0, ACCT, &handle, syncing, &offered, cx);
        state.settings_changed(&[(ACCT.to_owned(), Arc::clone(&handle), syncing)], cx);
        // The next frame's call finds nothing to drop.
        carry_out(&mut state, &handles, &[], RoomStep::Hide, cx);
        assert_eq!(
            kept(&state.accounts[0]),
            std::array::from_fn(|_| BTreeSet::new())
        );
        assert_eq!(changes_since(&account, changed), []);
        assert_eq!(account.heard_since(dropped), []);
        assert_eq!(account.take(), [], "no command follows a late answer");

        carry_out(&mut state, &handles, &[], RoomStep::Show, cx);
        assert_eq!(state.resolutions(0, Some(ANSWER_ROOM)).len(), 0);
        for step in [RoomStep::Facts(0), RoomStep::Settings(true)] {
            carry_out(&mut state, &handles, &[], step, cx);
        }
        assert_eq!(changes_since(&account, changed), [(ANSWER_ROOM, "room")]);
    });
}

/// A room's own value of a module's flag decides for that room (D54): the
/// actor reports each room's values by `RoomKey`, and the same account has
/// the module active in one room and not in the other. A room whose values
/// have not arrived has no resolutions, whatever the account's value.
#[gpui::test]
fn a_rooms_own_flag_value_takes_effect(cx: &mut TestAppContext) {
    let dir = config("room-scope", "{}");
    let account = Arc::new(FakeAccount {
        sent: Mutex::new(Vec::new()),
    });
    let handle: Arc<dyn AccountHandle> = Arc::clone(&account) as Arc<dyn AccountHandle>;
    let mut state = FeatureState::default();
    cx.update(|cx| {
        cx.set_global(SettingsGlobal(load(&dir)));
        install(Modules::collect(), cx);
        state.account_added(0, &handle, NetworkPolicy::Direct, cx);
        let syncing = AccountState::Syncing;
        let facts = AccountEvent::ServerFacts(server(&[(1, 4)], &[], NetworkPolicy::Direct));
        state.before_event(0, ACCT, &handle, syncing, &facts, cx);
        for key in [RoomKey(5), RoomKey(6), RoomKey(7)] {
            state.open_timeline(0, &handle, key, cx);
            let room_facts = AccountEvent::RoomFacts {
                room: key,
                facts: room(100),
            };
            state.before_event(0, ACCT, &handle, syncing, &room_facts, cx);
        }
        // Room 5's own table turns the flag off; room 6 keeps it on; room
        // 7's answer has not arrived.
        state.before_event(
            0,
            ACCT,
            &handle,
            syncing,
            &room_settings(RoomKey(5), false),
            cx,
        );
        state.before_event(
            0,
            ACCT,
            &handle,
            syncing,
            &room_settings(RoomKey(6), true),
            cx,
        );
    });
    assert!(state.account_active(0, "kyubi_test").unwrap_or(false));
    let off = test_entry(state.resolutions(0, Some(RoomKey(5)))).unwrap();
    assert!(!off.active);
    assert!(matches!(off.reason, GateReason::Flag));
    assert!(test_entry(state.resolutions(0, Some(RoomKey(6)))).is_some_and(|r| r.active));
    assert_eq!(state.resolutions(0, Some(RoomKey(7))).len(), 0);
    // The watch asked for every module flag and the room settings the
    // workspace reads itself.
    let keys = cx.update(|cx| {
        cx.try_global::<ModulesGlobal>()
            .map_or_else(Vec::new, |m| room_setting_keys(&m.0))
    });
    assert!(keys.contains(&"labs.kyubi_test".to_owned()));
    assert!(keys.contains(&"messages.timeline.unsupported_events".to_owned()));
    for looks in [
        "messages.timeline.show_membership_events",
        "messages.timeline.event_visibility",
        "messages.timeline.show_deleted_messages",
    ] {
        assert!(keys.contains(&looks.to_owned()), "{looks}");
    }
    assert!(keys.contains(&"writing.composer.markdown".to_owned()));
    assert!(keys.contains(&"writing.composer.read_only".to_owned()));
    assert!(keys.contains(&"writing.composer.paste_check".to_owned()));
}

/// A module that registers no flag has no switch (D651): it is on for the
/// account and in a room, a value left under its key in a settings file
/// changes nothing, and no room is asked for one.
#[gpui::test]
fn a_module_without_a_switch_is_on_whatever_a_file_says(cx: &mut TestAppContext) {
    let dir = config("no-switch", "{ \"labs.kyubi_quiet\": false }");
    let account = Arc::new(FakeAccount {
        sent: Mutex::new(Vec::new()),
    });
    let handle: Arc<dyn AccountHandle> = Arc::clone(&account) as Arc<dyn AccountHandle>;
    let mut state = FeatureState::default();
    cx.update(|cx| {
        cx.set_global(SettingsGlobal(load(&dir)));
        let modules = Modules::freeze([&TestModule as &dyn FeatureModule, &QuietModule]);
        assert_eq!(modules.get("kyubi_quiet").expect("it").flag_key, None);
        let keys = room_setting_keys(&modules);
        assert!(!keys.iter().any(|key| key.contains("kyubi_quiet")));
        install(modules, cx);
        state.account_added(0, &handle, NetworkPolicy::Direct, cx);
        let syncing = AccountState::Syncing;
        let facts = AccountEvent::ServerFacts(server(&[(1, 4)], &[], NetworkPolicy::Direct));
        state.before_event(0, ACCT, &handle, syncing, &facts, cx);
        state.open_timeline(0, &handle, RoomKey(5), cx);
        let room_facts = AccountEvent::RoomFacts {
            room: RoomKey(5),
            facts: room(100),
        };
        state.before_event(0, ACCT, &handle, syncing, &room_facts, cx);
        let settings = room_settings(RoomKey(5), false);
        state.before_event(0, ACCT, &handle, syncing, &settings, cx);
    });
    assert_eq!(state.account_active(0, "kyubi_quiet"), Some(true));
    let there = state.resolutions(0, Some(RoomKey(5)));
    let active: Vec<_> = there
        .iter()
        .map(|(id, r)| (id.as_str(), r.active))
        .collect();
    assert_eq!(active, [("kyubi_quiet", true), ("kyubi_test", false)]);
}

/// Whether what an experiment shows in a room is offered there: by the
/// room's answer where there is one, else by the account's (SW-2). The two
/// answers differ in each case, so exchanging them would show.
#[test]
fn an_experiment_is_offered_by_the_rooms_own_switch() {
    let modules = Modules::collect();
    let (on, off) = (resolutions(&modules, true), resolutions(&modules, false));
    let room = RoomKey(5);
    for (whole, there, offered) in [
        (&on, Some(&off), false),
        (&off, Some(&on), true),
        (&on, None, true),
        (&off, None, false),
    ] {
        let mut state = FeatureState::default();
        let facts = server(&[(1, 4)], &[], NetworkPolicy::Direct);
        state.set_account_resolutions(0, facts, whole.clone());
        if let Some(there) = there {
            state.set_room_resolutions(0, room, there.clone());
        }
        assert_eq!(state.offered(0, room, "kyubi_test"), offered);
    }
}

/// `messages.timeline.unsupported_events` for a room is the room's own value once
/// its actor resolved it, and the account's before. A value for a room the
/// account does not watch is not kept, so the account's goes on standing.
#[gpui::test]
fn unsupported_events_follow_the_rooms_value(cx: &mut TestAppContext) {
    let dir = config(
        "room-unsupported",
        "{ \"messages.timeline.unsupported_events\": \"stub\" }",
    );
    let account = Arc::new(FakeAccount {
        sent: Mutex::new(Vec::new()),
    });
    let handle: Arc<dyn AccountHandle> = Arc::clone(&account) as Arc<dyn AccountHandle>;
    let mut state = FeatureState::default();
    cx.update(|cx| {
        cx.set_global(SettingsGlobal(load(&dir)));
        install(Modules::collect(), cx);
        state.account_added(0, &handle, NetworkPolicy::Direct, cx);
        assert!(matches!(
            state.unsupported_events(0, RoomKey(8), LookupFor::Room, ACCT, cx),
            UnsupportedEvents::Stub
        ));
        let hide = AccountEvent::RoomSettings {
            room: RoomKey(8),
            values: RoomSettingValues(vec![(
                "messages.timeline.unsupported_events".to_owned(),
                Some(serde_json::json!("hide")),
            )]),
            in_thread: RoomSettingValues(vec![(
                "messages.timeline.unsupported_events".to_owned(),
                Some(serde_json::json!("show")),
            )]),
        };
        state.before_event(0, ACCT, &handle, AccountState::Syncing, &hide, cx);
        assert!(matches!(
            state.unsupported_events(0, RoomKey(8), LookupFor::Room, ACCT, cx),
            UnsupportedEvents::Stub
        ));
        state.open_timeline(0, &handle, RoomKey(8), cx);
        state.before_event(0, ACCT, &handle, AccountState::Syncing, &hide, cx);
        assert!(matches!(
            state.unsupported_events(0, RoomKey(8), LookupFor::Room, ACCT, cx),
            UnsupportedEvents::Hide
        ));
        // Its threads follow their own value, as a `[thread]` block gives.
        assert!(matches!(
            state.unsupported_events(0, RoomKey(8), LookupFor::Thread, ACCT, cx),
            UnsupportedEvents::Show
        ));
        // A room whose lookup resolved nothing for the setting falls back
        // to the account's value; a text that is no value of the setting
        // is the default, `show`, and does not (the core's RN-11).
        let unresolved = AccountEvent::RoomSettings {
            room: RoomKey(8),
            values: RoomSettingValues(vec![(
                "messages.timeline.unsupported_events".to_owned(),
                None,
            )]),
            in_thread: RoomSettingValues(Vec::new()),
        };
        state.before_event(0, ACCT, &handle, AccountState::Syncing, &unresolved, cx);
        assert!(matches!(
            state.unsupported_events(0, RoomKey(8), LookupFor::Room, ACCT, cx),
            UnsupportedEvents::Stub
        ));
        let unknown = AccountEvent::RoomSettings {
            room: RoomKey(8),
            values: RoomSettingValues(vec![(
                "messages.timeline.unsupported_events".to_owned(),
                Some(serde_json::json!("sideways")),
            )]),
            in_thread: RoomSettingValues(Vec::new()),
        };
        state.before_event(0, ACCT, &handle, AccountState::Syncing, &unknown, cx);
        assert!(matches!(
            state.unsupported_events(0, RoomKey(8), LookupFor::Room, ACCT, cx),
            UnsupportedEvents::Show
        ));
    });
}

/// The shell's conversions for the core's flag rule (GT-8): only a value
/// read as the boolean `true` turns a module's flag on in a room.
#[test]
fn only_a_flag_read_as_true_is_on() {
    let modules = Modules::collect();
    let flag = |value: Option<serde_json::Value>| {
        let values = RoomSettingValues(vec![("labs.kyubi_test".to_owned(), value)]);
        let flags = room_flags(&values, &modules);
        let entry = modules.get("kyubi_test").expect("the test module");
        flag_of(&flags, entry)
    };
    assert!(flag(Some(serde_json::json!(true))));
    assert!(!flag(Some(serde_json::json!(false))));
    assert!(!flag(Some(serde_json::json!("true"))));
    assert!(!flag(Some(serde_json::json!(1))));
    assert!(!flag(None));
    // A module the list lacks was not read.
    let entry = modules.get("kyubi_test").expect("the test module");
    assert!(!flag_of(&HashMap::new(), entry));
}
