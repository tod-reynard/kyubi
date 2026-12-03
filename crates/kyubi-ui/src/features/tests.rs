// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A minimal feature module, compiled into this test binary only, that
//! proves the module path end to end: it registers through `inventory`,
//! its flag is a registered setting, the core's gate decides where it is
//! active, its action reaches the palette only there and runs its handler,
//! its services start and stop with its account-level resolution, and
//! turning its flag off in a settings file deactivates it.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use gpui::{
    BorrowAppContext as _, Context, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, TestAppContext, Window, div,
};
use kyubi_core::egress::{NetworkPolicy, Transport};
use kyubi_core::gate::{GateReason, ServerTier};
use kyubi_feature_api::actions::{ActionRegistry, PaletteEntry};
use kyubi_feature_api::gate::{
    DestinationClass, EgressNeed, Gate, Maturity, RoomPredicate, ServerRequirement, SpecVersion,
    TransportNeeds,
};
use kyubi_feature_api::hooks::{ServiceCtx, ServiceFuture, ServiceSpec};
use kyubi_feature_api::keys::KeyBindingSpec;
use kyubi_feature_api::{FeatureModule, ModuleId, ModuleInfo, feature_flag};
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, AccountState, ActorGone, Command};
use kyubi_matrix::account::facts::{RoomFactsData, SendType, ServerFactsData};
use kyubi_matrix::account::rows::RoomKey;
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

/// How many times the handler ran.
static PINGS: AtomicUsize = AtomicUsize::new(0);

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
    context: "TestPanel",
    keystrokes: "ctrl-alt-shift-k",
    action: "kyubi_test::Ping",
    args: None,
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

    fn settings(&self) -> &'static [&'static SettingGroup] {
        &SETTINGS_GROUPS
    }

    fn services(&self) -> &'static [ServiceSpec] {
        &SERVICES
    }
}

kyubi_feature_api::register_module!(TestModule);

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
            Command::WatchRoomFacts { .. } => "watch_room_facts",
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
    .unwrap();
    settings.set_account(
        ACCT,
        AccountInfo {
            profile: "default".to_owned(),
            network: NetworkPolicy::Direct,
        },
    );
    settings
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
    assert_eq!(entry.flag_key, "features.kyubi_test");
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
    let flag = registry.get("features.kyubi_test").expect("the flag");
    assert_eq!(flag.max_scope, kyubi_settings::Scope::Room);
    assert_eq!(
        (flag.default_value)().unwrap(),
        serde_json::Value::Bool(true)
    );
    assert!(
        registry
            .groups()
            .any(|g| g.prefix == "features" && g.feature == Some("kyubi_test"))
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
        FeatureState::room_opened(&handle, RoomKey(1), cx);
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
    });
    assert_eq!(
        account.take(),
        vec!["refresh_server_facts", "start_services", "watch_room_facts"]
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
            description: "Count a ping"
        }
    );
    let before = PINGS.load(Ordering::SeqCst);
    cx.dispatch_action(Ping);
    assert_eq!(PINGS.load(Ordering::SeqCst), before + 1);

    // The flag goes off in the application file: the gate closes.
    std::fs::write(
        dir.join("settings.jsonc"),
        "{ \"features.kyubi_test\": false }",
    )
    .unwrap();
    cx.update(|window, cx| {
        cx.update_global::<SettingsGlobal, _>(|g, _| g.0.reload().unwrap());
        state.borrow_mut().settings_changed(
            &[(ACCT.to_owned(), Arc::clone(&handle), AccountState::Syncing)],
            cx,
        );
        window.refresh();
    });
    assert_eq!(account.take(), vec!["stop_services"]);
    let r = test_entry(state.borrow().resolutions(0, Some(RoomKey(1)))).unwrap();
    assert!(matches!(r.reason, GateReason::Flag));
    cx.run_until_parked();
    let offer = cx.update(|window, cx| palette_offer("kyubi_test::Ping", window, cx));
    assert_eq!(offer, PaletteOffer::Unavailable);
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
        let room_facts = AccountEvent::RoomFacts {
            room: RoomKey(2),
            facts: room(100),
        };
        state.before_event(0, ACCT, &handle, syncing, &room_facts, cx);
        assert!(test_entry(state.resolutions(0, Some(RoomKey(2)))).is_some_and(|r| r.active));
        let unsupported = AccountEvent::ServerFacts(server(&[(1, 3)], &[], NetworkPolicy::Direct));
        state.before_event(0, ACCT, &handle, syncing, &unsupported, cx);
    });
    let r = test_entry(state.resolutions(0, Some(RoomKey(2)))).unwrap();
    assert!(matches!(r.reason, GateReason::Server));
    assert_eq!(
        account.take(),
        vec!["refresh_server_facts", "start_services", "stop_services"]
    );
}
