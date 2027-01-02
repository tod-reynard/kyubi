// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The workspace walk (family W of `docs/bug-ledger.md`, layer 5 of
//! `docs/testing-and-automation.md`): random walks over a workspace of two
//! fixture accounts, judged after every step by rules that hold whatever
//! the walk did, so that it finds bugs nobody has described.
//!
//! A step is an action (any of the key map's, with its arguments, or any
//! kyubi action that builds without them), a layout edit (a new tab, a
//! layout loaded, a panel reopened, closed or split, a jump), taken more
//! often than one action among all, a key binding's keystrokes, a plain
//! key, a pointer move or press at a random point, a turn of the clock, or
//! a background event: a log record, a room list reordered, a room's new
//! mention, a new message, an account's state, an account's removal, or
//! the next call of a fallible dependency failing (the log filter's
//! reload, the plain and the secret clipboard). An event that changes the
//! rows a key or press chooses among (a reorder, a mention, a removal) can
//! also race a press, both in one update with no frame between them, so
//! that the press lands on what the last frame drew, or race a key, which
//! GPUI dispatches after drawing a frame the user has not seen.
//!
//! After every step, the walk judges:
//!
//! 1. the frame drawn equals the frame a forced full redraw draws
//!    ([`paint::frame_is_current`]);
//! 2. no border is painted over a fill that overhangs its element
//!    ([`paint::crossings`]);
//! 3. the focused element was drawn, and focus that rests on a panel's
//!    own handle is where the panel's focus rule puts it;
//! 4. every state kept by `PanelId` names a live panel, of the kind that
//!    state is for;
//! 5. what is drawn agrees with the snapshot: a panel drawn is the active
//!    tab of a group that is not collapsed;
//! 6. a selection follows its entry across a background event that keeps
//!    the entry listed;
//! 7. a key that opens a new-tab panel's choice opens the entry the last
//!    frame showed selected;
//! 8. the log filter the settings claim is the one running;
//! 9. the frame keeps the accessibility contract
//!    ([`contract_tests::frame_holds`]), a screen reader being connected.
//!
//! At the end, a save of the workspace, restored and saved again, gives
//! the same file.
//!
//! `WALK_CASES` sets how many walks run (default [`CASES`]), and `SEED`
//! proptest's seed (default [`SEED`]), so that every run of the same tree
//! takes the same walks; another seed explores others.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use eyeball_im::VectorDiff;
use gpui::{
    Action, Entity, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput,
    TestAppContext, TestDispatcher, VisualTestContext, point, px,
};
use gpui_component::scroll::ScrollbarMode;
use kyubi_core::layout::{AcctRef, Drawn, PanelId, Region};
use kyubi_matrix::account::actor::{
    AccountEvent, AccountHandle, AccountState, ActorGone, Command, Tab,
};
use kyubi_matrix::account::rows::{RoomKey, TimelineRow, UserKey};
use kyubi_matrix::account::saved::{Found, Names, SavedCommand, SavedId};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::{Keymap, KeymapPreset};
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{Options, Settings};
use proptest::prelude::*;
use proptest_state_machine::{ReferenceStateMachine, StateMachineTest, prop_state_machine};

use super::drag_tests::entry;
use super::session_file::WindowsFile;
use super::session_plan::Saving;
use super::view_tests::{message_row, model};
use super::{PanelKind, Workspace, contract_tests, log_view, node_name, region_name};
use crate::clipboard::{Clipboard, ClipboardError, ClipboardGlobal, Copied};
use crate::logs::{FieldValue, FilterReload, FilterReloadGlobal, LogRing, LogRingGlobal, Record};
use crate::paint;
use crate::secret_clipboard::{SecretClipboard, SecretClipboardGlobal, SecretCopy};
use crate::settings::SettingsGlobal;
use crate::snapshot::{ModelSnap, NodeSnap};
use crate::views::ViewKind;

/// Walks per run, unless `WALK_CASES` says otherwise.
const CASES: u32 = 24;

/// Proptest's seed, unless `SEED` says otherwise.
const SEED: u64 = 1;

/// The most steps in one walk.
const STEPS: usize = 40;

/// How often `escape` is pressed to leave any place: a menu over a dialog's
/// field, the dialog, a message field's mode and the field.
const ESCAPES: usize = 5;

/// Actions the walk never takes: quitting ends the app the walk runs in,
/// and GPUI's test window has no OS character palette
/// (`show_character_palette` is `unimplemented!()` in gpui 0.3.0).
const NEVER: &[&str] = &["app::Quit", "input::ShowCharacterPalette"];

/// The namespaces of actions only kyubi-ui's own tests declare.
const TEST_ONLY: &[&str] = &["kyubi_test::", "kyubi_probe::", "polls::Create"];

/// Plain keys a walk presses, beside the key map's bindings.
const KEYS: &[&str] = &[
    "enter",
    "escape",
    "tab",
    "shift-tab",
    "up",
    "down",
    "left",
    "right",
    "backspace",
    "space",
    "a",
    "j",
    "k",
    "g",
    "1",
    "2",
];

/// Edits of the layout, which the walk takes more often than one action
/// among all: they move panels, renumber them and move focus, where the
/// new-tab panel's bugs lived (B12 to B15).
fn edit(i: u8) -> Box<dyn Action> {
    use crate::actions as a;
    let layout = |name: &str| -> Box<dyn Action> {
        Box::new(a::OpenLayout {
            name: Some(name.to_owned()),
            place: None,
        })
    };
    let save = |rooms: bool| -> Box<dyn Action> {
        Box::new(a::SaveLayout {
            name: Some("walked".to_owned()),
            rooms: Some(rooms),
            replace: true,
            place: None,
        })
    };
    match i % 19 {
        0 => Box::new(a::NewTab),
        1 => Box::new(a::ResetLayout),
        2 => layout("two chats"),
        3 => layout("classic"),
        4 => Box::new(a::ReopenClosed),
        5 => Box::new(a::JumpBack),
        6 => Box::new(a::JumpForward),
        7 => Box::new(a::Close),
        8 => Box::new(a::CloseGroup),
        9 => Box::new(a::SplitRight),
        10 => Box::new(a::SplitDown),
        11 => Box::new(a::NextTab),
        12 => Box::new(a::FocusNext),
        13 => layout("previous"),
        14 => layout("walked"),
        15 => save(true),
        16 => save(false),
        17 => Box::new(a::OpenLayout::default()),
        _ => Box::new(a::OpenNavigator),
    }
}

/// Keys a background event races: those that act on a selection.
const RACING_KEYS: &[&str] = &["enter", "up", "down"];

/// A fallible dependency whose next call the walk makes fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dependency {
    /// The log filter's reload.
    Reload,
    /// The plain clipboard.
    Clipboard,
    /// The secret clipboard.
    SecretClipboard,
}

/// Something that happens between two inputs, not caused by the user.
#[derive(Clone, Debug)]
enum Event {
    /// A log record is stored.
    Record,
    /// An account's first room moves to the end of its list, as a new
    /// message moves a room in the SDK's order.
    Reorder(usize),
    /// A room gains an unread mention.
    Mention(usize, u64),
    /// A message arrives at the end of a room's timeline.
    Message(usize, u64),
    /// An account's state changes.
    State(usize, u8),
    /// An account is removed.
    Remove(usize),
    /// The next call of a dependency fails.
    Fail(Dependency),
}

/// One step of a walk. Points are in thousandths of the window's size;
/// actions and bindings index the lists the window offers, modulo their
/// length.
#[derive(Clone, Debug)]
enum Step {
    Action(u16),
    /// One of the layout edits `edit` names.
    Edit(u8),
    Binding(u16),
    Key(&'static str),
    Move(u16, u16),
    Press(u16, u16),
    Clock(u16),
    Background(Event),
    /// An event and a press in one update, with no frame between them.
    Race(Event, u16, u16),
    /// An event and a key in one update: GPUI draws the event's frame
    /// before it dispatches the key, too soon for anyone to see it.
    KeyRace(Event, &'static str),
}

impl Step {
    /// Whether the log takes in a record in this step.
    fn records(&self) -> bool {
        matches!(
            self,
            Self::Background(Event::Record)
                | Self::Race(Event::Record, ..)
                | Self::KeyRace(Event::Record, _)
        )
    }
}

/// What the reference model tracks: the key map preset and the test
/// dispatcher's seed the walk starts with, and which accounts were
/// removed, so that an account is removed at most once and one always
/// stays.
#[derive(Clone, Debug, Default)]
struct Model {
    vim: bool,
    seed: u64,
    removed: [bool; 2],
}

struct Walk;

fn event() -> impl Strategy<Value = Event> {
    prop_oneof![
        3 => Just(Event::Record),
        2 => (0..2usize).prop_map(Event::Reorder),
        2 => (0..2usize, 1..=3u64).prop_map(|(a, r)| Event::Mention(a, r)),
        2 => (0..2usize, 1..=2u64).prop_map(|(a, r)| Event::Message(a, r)),
        1 => (0..2usize, 0..3u8).prop_map(|(a, s)| Event::State(a, s)),
        1 => (0..2usize).prop_map(Event::Remove),
        2 => prop_oneof![
            Just(Dependency::Reload),
            Just(Dependency::Clipboard),
            Just(Dependency::SecretClipboard)
        ]
        .prop_map(Event::Fail),
    ]
}

/// An event that races an input: one that changes what a key or a press
/// acts on, by moving, marking or removing the rows it chooses among.
fn racing_event() -> impl Strategy<Value = Event> {
    prop_oneof![
        3 => (0..2usize).prop_map(Event::Reorder),
        1 => (0..2usize, 1..=3u64).prop_map(|(a, r)| Event::Mention(a, r)),
        1 => (0..2usize).prop_map(Event::Remove),
    ]
}

impl ReferenceStateMachine for Walk {
    type State = Model;
    type Transition = Step;

    fn init_state() -> BoxedStrategy<Model> {
        (any::<bool>(), 0..1000u64)
            .prop_map(|(vim, seed)| Model {
                vim,
                seed,
                removed: [false; 2],
            })
            .boxed()
    }

    fn transitions(_: &Model) -> BoxedStrategy<Step> {
        let at = || (0..1000u16, 0..1000u16);
        prop_oneof![
            6 => any::<u16>().prop_map(Step::Action),
            3 => any::<u8>().prop_map(Step::Edit),
            4 => any::<u16>().prop_map(Step::Binding),
            3 => proptest::sample::select(KEYS).prop_map(Step::Key),
            3 => at().prop_map(|(x, y)| Step::Move(x, y)),
            2 => at().prop_map(|(x, y)| Step::Press(x, y)),
            1 => (0..2000u16).prop_map(Step::Clock),
            4 => event().prop_map(Step::Background),
            2 => (racing_event(), at()).prop_map(|(e, (x, y))| Step::Race(e, x, y)),
            2 => (racing_event(), proptest::sample::select(RACING_KEYS))
                .prop_map(|(e, k)| Step::KeyRace(e, k)),
        ]
        .boxed()
    }

    fn preconditions(state: &Model, step: &Step) -> bool {
        match step {
            Step::Background(Event::Remove(a))
            | Step::Race(Event::Remove(a), ..)
            | Step::KeyRace(Event::Remove(a), _) => !state.removed[*a] && !state.removed[1 - *a],
            _ => true,
        }
    }

    fn apply(mut state: Model, step: &Step) -> Model {
        if let Step::Background(Event::Remove(a))
        | Step::Race(Event::Remove(a), ..)
        | Step::KeyRace(Event::Remove(a), _) = step
        {
            state.removed[*a] = true;
        }
        state
    }
}

/// An account's actor that takes every command and answers none: what the
/// walk judges is the window, not an account.
struct Quiet {
    acct: AcctId,
}

impl AccountHandle for Quiet {
    fn acct(&self) -> AcctId {
        self.acct
    }

    /// Names each room by its key and finds it by that name, for the
    /// layouts the walk saves and opens; everything else goes unanswered.
    fn command(&self, command: Command) -> Result<(), ActorGone> {
        match command {
            Command::Saved(SavedCommand::Name {
                rooms,
                threads,
                people,
                done,
            }) => {
                let name = |room: &RoomKey| Some(SavedId::new(format!("!{}:hs.test", room.0)));
                let rooms = rooms.iter().map(name).collect();
                let threads = threads.iter().map(|_| None).collect();
                let people = people.iter().map(|_| None).collect();
                let _sent = done.send(Names {
                    rooms,
                    threads,
                    people,
                });
            }
            Command::Saved(SavedCommand::Find {
                rooms,
                threads,
                people,
                done,
            }) => {
                let key = |id: &SavedId| {
                    let number = id.as_str().strip_prefix('!')?.strip_suffix(":hs.test")?;
                    number.parse().ok().map(RoomKey)
                };
                let rooms = rooms.iter().map(key).collect();
                let threads = threads.iter().map(|_| None).collect();
                let people = people.iter().map(|_| None).collect();
                let _sent = done.send(Found {
                    rooms,
                    threads,
                    people,
                });
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// The fallible dependencies, each failing its next call when told.
#[derive(Default)]
struct Faults {
    reload: Cell<bool>,
    clipboard: Cell<bool>,
    secret: Cell<bool>,
}

/// The log filter's reload: it keeps what is running.
struct Reloader {
    faults: Rc<Faults>,
    running: RefCell<String>,
    started: String,
}

impl FilterReload for Reloader {
    fn check(&self, directives: &str) -> Result<(), String> {
        if directives.contains('!') {
            Err("not a filter".to_owned())
        } else {
            Ok(())
        }
    }

    fn reload(&self, directives: &str) -> Result<(), String> {
        if self.faults.reload.take() {
            return Err("the reload failed".to_owned());
        }
        directives.clone_into(&mut self.running.borrow_mut());
        Ok(())
    }

    fn started_with(&self) -> String {
        self.started.clone()
    }
}

/// The plain clipboard: it keeps what it is given.
struct Plain {
    faults: Rc<Faults>,
    held: RefCell<Option<String>>,
}

impl Clipboard for Plain {
    fn copy(&self, text: &str, _cx: &mut gpui::App) -> Result<Copied, ClipboardError> {
        if self.faults.clipboard.take() {
            return Err(ClipboardError::Os);
        }
        *self.held.borrow_mut() = Some(text.to_owned());
        Ok(Copied::Made)
    }
}

/// The secret clipboard: it keeps what it is given, marked.
struct Secret {
    faults: Rc<Faults>,
    held: RefCell<Option<String>>,
    copies: Cell<u64>,
}

impl SecretClipboard for Secret {
    fn copy(&self, text: &str) -> Result<SecretCopy, ClipboardError> {
        if self.faults.secret.take() {
            return Err(ClipboardError::Os);
        }
        *self.held.borrow_mut() = Some(text.to_owned());
        self.copies.set(self.copies.get() + 1);
        Ok(SecretCopy::new(self.copies.get()))
    }

    fn clear_if_current(&self, copy: SecretCopy) -> Result<bool, ClipboardError> {
        if self.faults.secret.take() {
            return Err(ClipboardError::Os);
        }
        let current = copy == SecretCopy::new(self.copies.get());
        if current {
            *self.held.borrow_mut() = None;
        }
        Ok(current)
    }
}

/// A walk in progress: the window, what it offers, the fakes, and what
/// the last frame showed.
struct Running {
    cx: VisualTestContext,
    app: TestAppContext,
    workspace: Entity<Workspace>,
    actions: Vec<Box<dyn Action>>,
    /// Each binding's keystrokes and the name of its action.
    bindings: Vec<(String, &'static str)>,
    faults: Rc<Faults>,
    reloader: Rc<Reloader>,
    ring: LogRing,
    next_row: u64,
    done: Vec<String>,
}

impl fmt::Debug for Running {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Running")
            .field("done", &self.done)
            .finish_non_exhaustive()
    }
}

/// Rooms 1 to 3 of each account, in its list and in its outside tab, with
/// messages in rooms 1 and 2.
pub(super) fn fill(account: &mut crate::accounts::AccountModel) {
    account.rooms.clear();
    account.tab_rooms.clear();
    account.tab_rooms_for = Some(Tab::Outside);
    for key in 1..=3 {
        account.rooms.push_back(entry(key, false));
        account.tab_rooms.push_back(entry(key, false));
    }
    for key in 1..=2 {
        let rows = [1, 2].map(|row| message_row(row, false));
        account
            .timelines
            .insert(RoomKey(key), rows.into_iter().collect());
    }
}

/// A settings store of its own, in a directory of its own.
pub(super) fn settings(case: u64) -> Settings {
    let dir = std::env::temp_dir().join(format!("kyubi-walk-{}-{case}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("machine")).expect("the config directory");
    std::fs::write(dir.join("settings.jsonc"), "{}").expect("the user file");
    Settings::load(Options {
        config: dir.clone(),
        machine_policy: Some(dir.join("machine")),
        env: kyubi_core::network::EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Jsonc,
    })
    .expect("the settings load")
    .with_memory_accounts()
}

/// The next run's number. The tests of one process share it, so that no
/// two running at once are given one settings directory.
static CASE: AtomicU64 = AtomicU64::new(0);

/// An empty settings store that no other test of the process shares.
pub(super) fn settings_of_its_own() -> Settings {
    settings(CASE.fetch_add(1, Ordering::Relaxed))
}

/// A record of the walk, at `level`, in no account's span.
pub(super) fn record(n: u64) -> Record {
    let level = ["info", "warn", "error", "debug"][usize::try_from(n % 4).unwrap_or(0)];
    Record {
        seq: 0,
        time_ms: 1_766_000_000_000 + n,
        level,
        target: "kyubi_walk".to_owned(),
        name: "walk.step".to_owned(),
        spans: Vec::new(),
        fields: vec![("n".to_owned(), FieldValue::Uint(n))],
    }
}

impl Running {
    fn start(preset: impl Into<Keymap>, seed: u64) -> Self {
        let case = CASE.fetch_add(1, Ordering::Relaxed);
        // A press on a window button of Kyubi's own would minimize or zoom the
        // window, which GPUI's test window cannot (gpui 0.3.0), or quit.
        crate::pretend_framed();
        let app = TestAppContext::build(TestDispatcher::new(seed), None);
        let faults = Rc::new(Faults::default());
        let ring = LogRing::default();
        let mut app_cx = app.clone();
        app_cx.update(|cx| cx.set_global(SettingsGlobal(settings(case))));
        // What the run starts with is what the settings resolve to, as in
        // a session started without a flag (D34).
        let started = app_cx
            .update(|cx| Workspace::resolved_log_filter(cx))
            .expect("the log filter resolves");
        let reloader = Rc::new(Reloader {
            faults: Rc::clone(&faults),
            running: RefCell::new(started.clone()),
            started,
        });
        let plain: Rc<dyn Clipboard> = Rc::new(Plain {
            faults: Rc::clone(&faults),
            held: RefCell::default(),
        });
        let secret: Rc<dyn SecretClipboard> = Rc::new(Secret {
            faults: Rc::clone(&faults),
            held: RefCell::default(),
            copies: Cell::new(0),
        });
        let reload: Rc<dyn FilterReload> = Rc::<Reloader>::clone(&reloader);
        app_cx.update(|cx| {
            gpui_component::init(cx);
            // Animations run on the wall clock and on animation frames, which
            // the test platform does not tick: a scrollbar fading in would
            // differ between two frames. Reduced motion settles them at once.
            crate::os_window::pretend_less_motion(true, cx);
            // A bar hides a while after the last scroll: how long ago that was
            // it reads from the wall clock, and the timer that draws it hidden
            // goes by the walk's clock. So they stay.
            gpui_component::Theme::set_scrollbar_mode(ScrollbarMode::Always, cx);
            crate::keymap::bind_preset(cx, preset);
            cx.set_global(FilterReloadGlobal(reload));
            cx.set_global(ClipboardGlobal(plain));
            cx.set_global(SecretClipboardGlobal(secret));
            cx.set_global(LogRingGlobal(ring.clone()));
        });
        let (workspace, handle) = {
            let (workspace, cx) = app_cx.add_window_view(Workspace::new);
            let handle = cx.update(|window, _| window.window_handle());
            (workspace, handle)
        };
        let mut cx = VisualTestContext::from_window(handle, &app_cx);
        cx.simulate_accessibility_activation();
        workspace.update(&mut cx, |ws, cx| {
            ws.session.saving = Saving::On;
            for order in 0..2 {
                let handle: Arc<dyn AccountHandle> = Arc::new(Quiet {
                    acct: AcctId::new_random(),
                });
                let mut account = model(handle, order);
                fill(&mut account);
                ws.accounts.push(account);
            }
            cx.notify();
        });
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("kyubi.bar.close").is_none(),
            "the walk's window has the system's buttons"
        );
        let (actions, bindings) = cx.update(|_, cx| {
            let mut actions: Vec<Box<dyn Action>> = Vec::new();
            let mut bindings = Vec::new();
            let os = cx.platform_info().os;
            for binding in cx.key_bindings().borrow().bindings() {
                actions.push(binding.action().boxed_clone());
                let keys: Vec<String> =
                    binding.keystrokes().iter().map(|k| k.unparse(os)).collect();
                bindings.push((keys.join(" "), binding.action().name()));
            }
            let mut names: Vec<&'static str> = cx.all_action_names().to_vec();
            names.sort_unstable();
            for name in names {
                if let Ok(action) = cx.build_action(name, None) {
                    actions.push(action);
                }
            }
            actions.retain(|a| {
                let name = a.name();
                !NEVER.contains(&name)
                    && !TEST_ONLY
                        .iter()
                        .any(|t| name == *t || (t.ends_with("::") && name.starts_with(t)))
            });
            bindings.sort_unstable();
            bindings.dedup();
            (actions, bindings)
        });
        let mut running = Self {
            cx,
            app,
            workspace,
            actions,
            bindings,
            faults,
            reloader,
            ring,
            next_row: 100,
            done: Vec::new(),
        };
        running.judge(&Before::default(), None);
        running
    }

    /// The window's size.
    fn size(&mut self) -> (f32, f32) {
        self.cx.update(|window, _| {
            let size = window.viewport_size();
            (f32::from(size.width), f32::from(size.height))
        })
    }

    /// The point at thousandths `(x, y)` of the window.
    fn point(&mut self, x: u16, y: u16) -> gpui::Point<gpui::Pixels> {
        let (w, h) = self.size();
        point(px(w * f32::from(x) / 1000.), px(h * f32::from(y) / 1000.))
    }

    /// Applies `event` inside an update of the workspace.
    fn happen(
        &mut self,
        event: &Event,
        ws: &mut Workspace,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<'_, Workspace>,
    ) {
        match *event {
            Event::Record => {
                self.next_row += 1;
                self.ring.push(record(self.next_row));
            }
            Event::Reorder(a) => {
                let Some(first) = ws.accounts.get(a).and_then(|m| m.rooms.front().cloned()) else {
                    return;
                };
                ws.account_event(
                    a,
                    AccountEvent::Rooms(vec![
                        VectorDiff::PopFront,
                        VectorDiff::PushBack { value: first },
                    ]),
                    cx,
                );
            }
            Event::Mention(a, room) => {
                let Some((at, mut entry)) = ws.accounts.get(a).and_then(|m| {
                    m.rooms
                        .iter()
                        .position(|r| r.room == RoomKey(room))
                        .and_then(|at| m.rooms.get(at).map(|r| (at, r.clone())))
                }) else {
                    return;
                };
                entry.highlights += 1;
                entry.notifications += 1;
                ws.account_event(
                    a,
                    AccountEvent::Rooms(vec![VectorDiff::Set {
                        index: at,
                        value: entry,
                    }]),
                    cx,
                );
            }
            Event::Message(a, room) => {
                if ws.accounts.get(a).is_none_or(|m| m.removed) {
                    return;
                }
                self.next_row += 1;
                let row: TimelineRow = message_row(self.next_row, false);
                ws.account_event(
                    a,
                    AccountEvent::Timeline {
                        room: RoomKey(room),
                        diffs: vec![VectorDiff::PushBack { value: row }],
                        carried: Vec::new(),
                    },
                    cx,
                );
            }
            Event::State(a, s) => {
                let state = match s {
                    0 => AccountState::Syncing,
                    1 => AccountState::Offline,
                    _ => AccountState::Error,
                };
                if ws.accounts.get(a).is_none_or(|m| m.removed) {
                    return;
                }
                ws.account_event(a, AccountEvent::State(state), cx);
            }
            Event::Remove(a) => {
                // As a removal's end does (`removal_ended`): the account is
                // forgotten, its panels close and focus follows.
                ws.account_removed(a, cx);
                if let Ok(raw) = u32::try_from(a + 1)
                    && ws.layout.close_account(AcctRef::new(raw)).is_ok()
                {
                    ws.layout_changed(cx);
                }
                ws.sync_focus(window, cx);
            }
            Event::Fail(Dependency::Reload) => self.faults.reload.set(true),
            Event::Fail(Dependency::Clipboard) => self.faults.clipboard.set(true),
            Event::Fail(Dependency::SecretClipboard) => self.faults.secret.set(true),
        }
    }

    /// Applies `event` alone.
    fn background(&mut self, event: &Event) {
        let workspace = self.workspace.clone();
        let mut cx = self.cx.clone();
        workspace.update_in(&mut cx, |ws, window, cx| self.happen(event, ws, window, cx));
        self.cx.run_until_parked();
    }

    /// Takes one step.
    fn step(&mut self, step: &Step) {
        match step {
            Step::Action(i) => {
                if self.actions.is_empty() {
                    return;
                }
                let action = self.actions[usize::from(*i) % self.actions.len()].boxed_clone();
                self.done.push(format!("action {}", action.name()));
                self.cx
                    .update(|window, cx| window.dispatch_action(action, cx));
            }
            Step::Edit(i) => {
                let action = edit(*i);
                match action.as_any().downcast_ref::<crate::actions::OpenLayout>() {
                    Some(open) => self.done.push(format!("edit layout {:?}", open.name)),
                    None => self.done.push(format!("edit {}", action.name())),
                }
                self.cx
                    .update(|window, cx| window.dispatch_action(action, cx));
            }
            Step::Binding(i) => {
                if self.bindings.is_empty() {
                    return;
                }
                let (keys, _) = self.bindings[usize::from(*i) % self.bindings.len()].clone();
                self.done.push(format!("keys {keys}"));
                self.cx.simulate_keystrokes(&keys);
            }
            Step::Key(key) => {
                self.done.push(format!("key {key}"));
                self.cx.simulate_keystrokes(key);
            }
            Step::Move(x, y) => {
                let at = self.point(*x, *y);
                self.done.push(format!("move {at:?}"));
                self.cx
                    .simulate_mouse_move(at, None::<MouseButton>, Modifiers::default());
            }
            Step::Press(x, y) => {
                let at = self.point(*x, *y);
                self.done.push(format!("press {at:?}"));
                self.cx.simulate_click(at, Modifiers::default());
            }
            Step::Clock(ms) => {
                self.done.push(format!("clock {ms} ms"));
                self.cx
                    .background_executor
                    .advance_clock(Duration::from_millis(u64::from(*ms)));
            }
            Step::Background(event) => {
                self.done.push(format!("event {event:?}"));
                self.background(event);
            }
            Step::Race(event, x, y) => {
                let at = self.point(*x, *y);
                self.done
                    .push(format!("event {event:?} racing a press at {at:?}"));
                let workspace = self.workspace.clone();
                let event = event.clone();
                let mut cx = self.cx.clone();
                cx.update(|window, app| {
                    workspace.update(app, |ws, cx| self.happen(&event, ws, window, cx));
                    let down = MouseDownEvent {
                        button: MouseButton::Left,
                        position: at,
                        click_count: 1,
                        ..MouseDownEvent::default()
                    };
                    let up = MouseUpEvent {
                        button: MouseButton::Left,
                        position: at,
                        click_count: 1,
                        ..MouseUpEvent::default()
                    };
                    let _down = window.dispatch_event(PlatformInput::MouseDown(down), app);
                    let _up = window.dispatch_event(PlatformInput::MouseUp(up), app);
                });
            }
            Step::KeyRace(event, key) => {
                self.done.push(format!("event {event:?} racing key {key}"));
                let workspace = self.workspace.clone();
                let event = event.clone();
                let mut cx = self.cx.clone();
                cx.update(|window, app| {
                    workspace.update(app, |ws, cx| self.happen(&event, ws, window, cx));
                    let os = app.platform_info().os;
                    let keystroke = Keystroke::parse_with_os(key, os).expect("a racing key parses");
                    let _taken = window.dispatch_keystroke(keystroke, app);
                });
            }
        }
        self.cx.run_until_parked();
        if step.records() {
            // The window draws a record at once, and the next one only when
            // this time is over (D814).
            self.cx.background_executor.advance_clock(log_view::WAKE);
            self.cx.run_until_parked();
        }
        self.log_rests();
        if !matches!(step, Step::Move(..)) {
            self.pointer_rests();
        }
    }

    /// Lets the pause between two draws for the log's news end, where the log
    /// is on screen and counted something that no frame shows yet. A flood of
    /// errors draws the window at most once in that time (D814), so until
    /// then the frame may lag behind the log. News still missing after the
    /// pause is a stale frame.
    fn log_rests(&mut self) {
        let tally = self.ring.tally();
        if tally.all != tally.seen
            && self
                .workspace
                .read_with(&self.cx, |ws, _| ws.log_on_screen())
        {
            self.cx.background_executor.advance_clock(log_view::WAKE);
            self.cx.run_until_parked();
        }
    }

    /// Reports the pointer where it is, as a move of no distance, under
    /// mouse input. gpui-pre 0.3.14 paints a hover style by where the
    /// pointer is, but repaints it only when a move changes what its moves
    /// last saw, so an element that came under a resting pointer stays
    /// drawn hovered after the pointer leaves (B69, upstream). Until that
    /// is fixed, the walk lets each move see what lies under the pointer
    /// first. An element GPUI keeps no hover state for (B3) is still found:
    /// no move repaints it.
    fn pointer_rests(&mut self) {
        let at = self.cx.update(|window, _| {
            (!window.last_input_was_keyboard()).then(|| window.mouse_position())
        });
        if let Some(at) = at {
            self.cx
                .simulate_mouse_move(at, None::<MouseButton>, Modifiers::default());
            self.cx.run_until_parked();
        }
    }

    /// Fails the walk with what it did.
    fn fail(&self, what: &str) -> ! {
        let steps: Vec<String> = self
            .done
            .iter()
            .enumerate()
            .map(|(i, s)| format!("  {}. {s}", i + 1))
            .collect();
        panic!("{what}\nafter the steps:\n{}", steps.join("\n"));
    }

    /// What a step's judgement compares with: the state before it.
    fn before(&mut self) -> Before {
        let workspace = self.workspace.clone();
        self.cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let mut selections = HashMap::new();
            let mut new_tab = None;
            let focused = ws.layout.focused_panel();
            for panel in ws.layout.panels() {
                match ws.panel_model(panel, cx) {
                    Some(ModelSnap::NewTab {
                        entries, selected, ..
                    }) => {
                        let chosen = selected.and_then(|i| entries.get(i)).cloned();
                        if let Some(chosen) = &chosen {
                            let all = entries.iter().map(offer).collect();
                            selections.insert(panel.raw(), (offer(chosen), all));
                        }
                        if panel == focused {
                            new_tab = Some((panel.raw(), chosen));
                        }
                    }
                    Some(ModelSnap::Navigator { entries, .. }) => {
                        if let Some(e) = entries.iter().find(|e| e.selected) {
                            let all = entries
                                .iter()
                                .map(|e| format!("{}:{}", e.account, e.room))
                                .collect();
                            selections
                                .insert(panel.raw(), (format!("{}:{}", e.account, e.room), all));
                        }
                    }
                    _ => {}
                }
            }
            Before {
                panels: ws.layout.panels().iter().map(PanelId::raw).collect(),
                selections,
                new_tab,
            }
        })
    }

    /// Judges the state after a step.
    fn judge(&mut self, before: &Before, step: Option<&Step>) {
        if let Err(e) = paint::frame_is_current(&mut self.cx) {
            self.fail(&format!("stale frame: {e}"));
        }
        if let Err(e) = paint::paint_order(&mut self.cx) {
            self.fail(&format!("paint order: {e}"));
        }
        if let Err(e) = self.focus() {
            self.fail(&format!("focus: {e}"));
        }
        if let Err(e) = self.panel_state() {
            self.fail(&format!("per-panel state: {e}"));
        }
        if let Err(e) = self.drawn_agrees() {
            self.fail(&format!("drawn against snapshot: {e}"));
        }
        if let Err(e) = self.arranged() {
            self.fail(&format!("arrangement: {e}"));
        }
        if let Some(Step::Background(_)) = step
            && let Err(e) = self.selections_follow(before)
        {
            self.fail(&format!("selection: {e}"));
        }
        if step.is_some_and(|s| self.confirms(s))
            && let Err(e) = self.opened_as_shown(before)
        {
            self.fail(&format!("key on a new tab: {e}"));
        }
        if let Err(e) = self.claims() {
            self.fail(&format!("claims: {e}"));
        }
        let holds =
            |window: &mut gpui::Window, _: &mut gpui::App| contract_tests::frame_holds(window);
        if let Err(e) = self.cx.update(holds) {
            self.fail(&format!("accessibility: {e}"));
        }
    }

    /// Whether `step` is a confirm: enter, or `palette::Confirm`, which a
    /// new-tab panel opens its selected entry by.
    fn confirms(&self, step: &Step) -> bool {
        const CONFIRM: &str = "palette::Confirm";
        match step {
            Step::Key(key) | Step::KeyRace(_, key) => *key == "enter",
            Step::Action(i) => {
                !self.actions.is_empty()
                    && self.actions[usize::from(*i) % self.actions.len()].name() == CONFIRM
            }
            Step::Binding(i) => {
                !self.bindings.is_empty()
                    && self.bindings[usize::from(*i) % self.bindings.len()].1 == CONFIRM
            }
            _ => false,
        }
    }

    /// The focused element was drawn; focus on a panel's own handle is
    /// where the panel's focus rule puts it.
    fn focus(&mut self) -> Result<(), String> {
        let workspace = self.workspace.clone();
        self.cx.update(|window, cx| {
            let Some(focused) = window.focused(cx) else {
                return Err("nothing has the keys".to_owned());
            };
            if !focused.is_rendered(window) {
                return Err("the focused element is not in the frame drawn".to_owned());
            }
            let resting = workspace
                .read(cx)
                .focus_handles
                .iter()
                .find(|(_, h)| **h == focused)
                .map(|(p, _)| *p);
            let Some(raw) = resting else {
                return Ok(());
            };
            let panel = workspace
                .read(cx)
                .layout
                .panels()
                .into_iter()
                .find(|p| p.raw() == raw);
            let Some(panel) = panel else {
                return Err(format!("focus rests on closed panel {raw}'s handle"));
            };
            let target = workspace.update(cx, |ws, cx| ws.focus_target(panel, cx));
            if target == focused {
                Ok(())
            } else {
                Err(format!(
                    "focus rests on panel {raw}'s own handle, and the panel's rule \
                     gives its keys to another element"
                ))
            }
        })
    }

    /// Every state kept by `PanelId` names a live panel, of its kind.
    fn panel_state(&mut self) -> Result<(), String> {
        let workspace = self.workspace.clone();
        self.cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let kinds: HashMap<u64, PanelKind> = ws
                .layout
                .panels()
                .into_iter()
                .map(|p| (p.raw(), ws.panel_kind(p)))
                .collect();
            for (what, keys) in ws.panel_state() {
                for key in keys {
                    let Some(kind) = kinds.get(&key) else {
                        return Err(format!("{what} keeps panel {key}, which is closed"));
                    };
                    if !kind_fits(what, *kind) {
                        return Err(format!("{what} keeps panel {key}, which is a {kind:?}"));
                    }
                }
            }
            Ok(())
        })
    }

    /// A panel drawn is the active tab of a group that is not collapsed.
    fn drawn_agrees(&mut self) -> Result<(), String> {
        let workspace = self.workspace.clone();
        self.cx.update(|window, cx| {
            let ws = workspace.read(cx);
            let snap = ws.snapshot(cx);
            let mut shown = HashSet::new();
            for region in &snap.regions {
                if let Some(tree) = &region.tree {
                    active_tabs(tree, &mut shown);
                }
            }
            for (raw, handle) in &ws.focus_handles {
                if handle.is_rendered(window) && !shown.contains(raw) {
                    return Err(format!(
                        "panel {raw} is drawn, and the snapshot has it behind another tab \
                         or in a collapsed group"
                    ));
                }
            }
            Ok(())
        })
    }

    /// Each dock is drawn at the size, and beside or over the centre, as the
    /// core says for this window (LT-23), each group exactly when the core
    /// draws it (LT-27), and the groups of the centre, or a zoomed one, fill
    /// what the docks beside it leave (B277).
    fn arranged(&mut self) -> Result<(), String> {
        const NEAR: f32 = 1.5;
        let workspace = self.workspace.clone();
        let (docks, groups, zoomed, rem, window) = self.cx.update(|window, cx| {
            let ws = workspace.read(cx);
            let (em, lines) = ws.window_units;
            let all = ws.layout.dock_extents(em, lines);
            let empty = |r| ws.layout.root(r).is_none();
            let docks = [
                (Region::Left, all.left),
                (Region::Right, all.right),
                (Region::Bottom, all.bottom),
            ]
            .map(|(r, d)| (r, if empty(r) { 0 } else { d.size }, d.overlay));
            let groups: Vec<_> = [Region::Centre, Region::Left, Region::Right, Region::Bottom]
                .into_iter()
                .flat_map(|r| ws.layout.reading_order(r).into_iter().map(move |g| (r, g)))
                .map(|(r, g)| {
                    let drawn = ws.layout.draw_state(g, em, lines) != Drawn::Hidden;
                    (r, node_name(g), drawn)
                })
                .collect();
            let zoomed = ws.layout.zoomed().is_some();
            let rem = f32::from(window.rem_size());
            let width = f32::from(window.viewport_size().width);
            (docks, groups, zoomed, rem, width)
        });
        let cx = &mut self.cx;
        let mut place = |selector: String| {
            let name: &'static str = Box::leak(selector.into_boxed_str());
            cx.debug_bounds(name)
        };
        // A theme can have a gap around every group, also at the edges.
        let gap = crate::theme::shape::gap().map_or(0., |gap| {
            f32::from(crate::theme::scaled(gap).to_pixels(px(rem)))
        });
        let (mut from, mut to) = (0., window);
        for (region, size, overlay) in docks {
            let now = place(format!("region-{}", region_name(region)));
            if now.is_some() != (size > 0) {
                return Err(format!("the {region} is {size} units, drawn at {now:?}"));
            }
            let Some(now) = now.filter(|_| region != Region::Bottom) else {
                continue;
            };
            let (width, units) = (f32::from(now.size.width), f64::from(size));
            #[expect(clippy::cast_possible_truncation, reason = "at most 120 text units")]
            let wanted = (units as f32 * rem).min(window);
            if (width - wanted).abs() > NEAR {
                return Err(format!("the {region} is {width} wide, not {wanted}"));
            }
            match region {
                _ if overlay => {}
                Region::Left => from = f32::from(now.right()),
                _ => to = f32::from(now.left()),
            }
        }
        let mut ends: Option<(f32, f32)> = None;
        for (region, name, drawn) in groups {
            let now = place(format!("group-{name}"));
            if now.is_some() != drawn {
                return Err(format!(
                    "a group of the {region}: {drawn}, drawn at {now:?}"
                ));
            }
            if let Some(now) = now.filter(|_| zoomed || region == Region::Centre) {
                let (left, right) = (f32::from(now.left()), f32::from(now.right()));
                let (a, b) = ends.unwrap_or((left, right));
                ends = Some((a.min(left), b.max(right)));
            }
        }
        let (from, to) = (from + gap, to - gap);
        match ends {
            Some((a, b)) if (a - from).abs() <= NEAR && (b - to).abs() <= NEAR => Ok(()),
            _ => Err(format!(
                "the centre has {from} to {to}, and its groups {ends:?}"
            )),
        }
    }

    /// A selection follows its entry across a background event, while the
    /// entry stays listed.
    fn selections_follow(&mut self, before: &Before) -> Result<(), String> {
        let after = self.before();
        for (panel, (chosen, _)) in &before.selections {
            let Some((now, listed)) = after.selections.get(panel) else {
                continue;
            };
            if now != chosen && listed.contains(chosen) {
                return Err(format!(
                    "panel {panel} had {chosen} selected, which is still listed, and now \
                     has {now}"
                ));
            }
        }
        Ok(())
    }

    /// A key that replaced a new-tab panel with a room opened the entry the
    /// last frame showed selected.
    fn opened_as_shown(&mut self, before: &Before) -> Result<(), String> {
        let Some((panel, chosen)) = &before.new_tab else {
            return Ok(());
        };
        let workspace = self.workspace.clone();
        self.cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let focused = ws.layout.focused_panel();
            let still = ws.layout.panels().into_iter().any(|p| {
                p.raw() == *panel && ws.panel_kind(p) == PanelKind::View(ViewKind::NewTab)
            });
            if still || before.panels.contains(&focused.raw()) && focused.raw() != *panel {
                return Ok(());
            }
            let PanelKind::Timeline(account, room) = ws.panel_kind(focused) else {
                return Ok(());
            };
            let opened = (Some(account + 1), Some(room.0));
            match chosen {
                Some(e) if e.view == "timeline" && (e.account, e.room) == opened => Ok(()),
                _ => Err(format!(
                    "new-tab panel {panel} opened account {} room {} where the frame showed \
                     {chosen:?} selected",
                    account + 1,
                    room.0
                )),
            }
        })
    }

    /// The log filter the settings claim is the one running.
    fn claims(&mut self) -> Result<(), String> {
        let claimed = self.cx.update(|_, cx| Workspace::resolved_log_filter(cx));
        let running = self.reloader.running.borrow().clone();
        match claimed {
            Ok(claimed) if claimed == running => Ok(()),
            Ok(claimed) => Err(format!(
                "the settings say the log filter is {claimed:?}; {running:?} is running"
            )),
            Err(e) => Err(format!("the log filter does not resolve: {e}")),
        }
    }

    /// Saves the workspace, restores the save and saves again: the two
    /// saves are the same.
    ///
    /// A message's own panel and its source name a row, which only this run
    /// knows, and a restore leaves them out (D268). With one of them open,
    /// what the restore gave is compared.
    fn round_trip(&mut self) {
        let left_out = self.workspace.clone().update(&mut self.cx, |ws, _| {
            ws.layout.panels().into_iter().any(|p| {
                matches!(
                    ws.panel_kind(p),
                    PanelKind::Event(..) | PanelKind::Source(..)
                )
            })
        });
        if left_out {
            let _without_them = self.save_and_restore();
        }
        let Some((first, second)) = self.save_and_restore() else {
            return;
        };
        if first != second {
            self.fail(&format!(
                "save, restore, save gives another file:\nfirst:  {first:?}\nsecond: {second:?}"
            ));
        }
    }

    /// What the workspace saves, and what it saves once that is restored.
    /// `None` where it saves nothing.
    fn save_and_restore(&mut self) -> Option<(WindowsFile, WindowsFile)> {
        let workspace = self.workspace.clone();
        let first = workspace.update(&mut self.cx, |ws, _| {
            for a in 0..ws.accounts.len() {
                let rooms: Vec<RoomKey> = ws.accounts[a].rooms.iter().map(|r| r.room).collect();
                let people: Vec<UserKey> = ws
                    .layout
                    .panels()
                    .into_iter()
                    .filter_map(|p| match ws.panel_kind(p) {
                        PanelKind::Person(account, person) if account == a => Some(person.user),
                        _ => None,
                    })
                    .collect();
                let names = Names {
                    rooms: rooms
                        .iter()
                        .map(|r| Some(SavedId::new(format!("!r{}a{a}:hs.test", r.0))))
                        .collect(),
                    threads: Vec::new(),
                    people: people
                        .iter()
                        .map(|u| Some(SavedId::new(format!("@u{}:hs.test", u.0))))
                        .collect(),
                };
                ws.session.named(a, &rooms, &[], &people, names);
            }
            ws.session_file()
        });
        let (first, _, _) = first?;
        let window = first.windows.first().cloned()?;
        workspace.update_in(&mut self.cx, |ws, window_, cx| {
            let _restored = ws.restore_window(&window, window_, cx);
            for ask in ws.find_asks() {
                let rooms = ask
                    .rooms
                    .iter()
                    .map(|id| {
                        let id = id.as_str();
                        let key = id
                            .strip_prefix("!r")
                            .and_then(|s| s.split_once('a'))
                            .and_then(|(k, _)| k.parse::<u64>().ok());
                        key.map(RoomKey)
                    })
                    .collect();
                let threads = ask.threads.iter().map(|_| None).collect();
                let people = ask
                    .people
                    .iter()
                    .map(|id| {
                        let key = id.as_str().strip_prefix("@u")?.split_once(':')?.0;
                        key.parse().ok().map(UserKey)
                    })
                    .collect();
                let found = Found {
                    rooms,
                    threads,
                    people,
                };
                let _counts = ws.account_found(&ask, &found, window_, cx);
            }
        });
        self.cx.run_until_parked();
        let second = workspace.update(&mut self.cx, |ws, _| ws.session_file());
        let Some((second, _, _)) = second else {
            self.fail("the restored workspace does not save");
        };
        Some((first, second))
    }
}

/// What the judgement after a step compares with.
#[derive(Default)]
struct Before {
    panels: Vec<u64>,
    /// Each list panel's selected entry, by what it is, and every entry it
    /// lists, named the same way.
    selections: HashMap<u64, (String, HashSet<String>)>,
    /// The focused panel, when it is a new-tab panel, and its selected
    /// entry.
    new_tab: Option<(u64, Option<crate::snapshot::NewTabEntrySnap>)>,
}

/// A new-tab entry by what it opens: `account:room` for a room, as the
/// navigator's entries are named, or the view's name.
fn offer(e: &crate::snapshot::NewTabEntrySnap) -> String {
    match (e.account, e.room) {
        (Some(account), Some(room)) => format!("{account}:{room}"),
        _ => format!("view:{}", e.view),
    }
}

/// The panels of `tree` that are the active tab of a group not collapsed.
fn active_tabs(tree: &NodeSnap, out: &mut HashSet<u64>) {
    match tree {
        NodeSnap::Split { children, .. } => {
            for child in children {
                active_tabs(child, out);
            }
        }
        NodeSnap::TabGroup {
            panels,
            active,
            collapsed,
            ..
        } => {
            if !collapsed && let Some(p) = panels.get(*active) {
                out.insert(p.id);
            }
        }
    }
}

impl Running {
    /// D567. In the `vim` preset a few presses of `escape` lead out of
    /// wherever the walk ended, to where Vim's window keys work.
    fn has_a_way_out(&mut self) {
        for _ in 0..ESCAPES {
            self.cx.simulate_keystrokes("escape");
            self.cx.run_until_parked();
        }
        self.done.push(format!("{ESCAPES} times key escape"));
        let leads = self.cx.update(|window, cx| {
            let ctrl_w = Keystroke::parse("ctrl-w").expect("a key");
            let _taken = window.dispatch_keystroke(ctrl_w, cx);
            window.has_pending_keystrokes()
        });
        if !leads {
            self.fail("ctrl-w leads no window keys");
        }
        self.cx.simulate_keystrokes("escape");
        self.cx.run_until_parked();
    }
}

/// Whether state named `what` may be kept for a panel of `kind`.
fn kind_fits(what: &str, kind: PanelKind) -> bool {
    match what {
        "composers" | "timeline_ui" | "TimelineLists.panels" => {
            matches!(kind, PanelKind::Timeline(..))
        }
        "editors" => matches!(kind, PanelKind::Settings(_)),
        "NewTabs.ui" => kind == PanelKind::View(ViewKind::NewTab),
        "LogUi.panels" => kind == PanelKind::View(ViewKind::Log),
        // A timeline's member sidebar keeps its list's state as a members
        // panel does.
        "MembersUi.panels" | "MembersUi.filters" => {
            matches!(kind, PanelKind::Members(..) | PanelKind::Timeline(..))
        }
        "SearchUi.panels" => matches!(kind, PanelKind::Search(..)),
        "PersonUi.views" => matches!(kind, PanelKind::Person(..)),
        "MembersUi.sidebars" => matches!(kind, PanelKind::Timeline(..)),
        "ThreadsUi.composers" | "ThreadsUi.shown" => matches!(kind, PanelKind::Thread(..)),
        _ => true,
    }
}

impl StateMachineTest for Walk {
    type SystemUnderTest = Running;
    type Reference = Self;

    fn init_test(model: &Model) -> Running {
        let preset = if model.vim {
            KeymapPreset::Vim
        } else {
            KeymapPreset::Kyubi
        };
        Running::start(preset, model.seed)
    }

    fn apply(mut running: Running, _: &Model, step: Step) -> Running {
        let before = running.before();
        running.step(&step);
        running.judge(&before, Some(&step));
        running
    }

    fn teardown(mut running: Running, model: Model) {
        if model.vim {
            running.has_a_way_out();
        }
        running.round_trip();
        paint::stop_noting();
        running.app.quit();
    }
}

fn cases() -> u32 {
    std::env::var("WALK_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(CASES)
}

fn config() -> ProptestConfig {
    let mut config = ProptestConfig {
        cases: cases(),
        max_shrink_iters: 400,
        failure_persistence: None,
        ..ProptestConfig::default()
    };
    let seed = std::env::var("SEED")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(SEED);
    config.rng_seed = proptest::test_runner::RngSeed::Fixed(seed);
    config
}

prop_state_machine! {
    #![proptest_config(config())]

    /// Random walks of the workspace, judged after every step.
    #[test]
    fn the_workspace_holds_under_a_random_walk(sequential 1..STEPS => Walk);
}

/// Dispatches `action` as a walk's step, then judges as the walk does.
fn act(running: &mut Running, action: Box<dyn Action>) {
    let before = running.before();
    running.done.push(format!("action {}", action.name()));
    running
        .cx
        .update(|window, cx| window.dispatch_action(action, cx));
    running.cx.run_until_parked();
    running.judge(&before, None);
}

/// Takes `step`, then judges as the walk does.
fn take(running: &mut Running, step: &Step) {
    let before = running.before();
    running.step(step);
    running.judge(&before, Some(step));
}

/// Ends a walk without its closing round trip.
fn end(running: Running) {
    paint::stop_noting();
    running.app.quit();
    drop(running);
}

/// Two records in a row with the log open: the second is drawn when the
/// log's wait is over, and only then is the frame judged.
#[test]
fn records_in_a_row_are_judged_when_the_log_has_drawn_them() {
    let mut running = Running::start(KeymapPreset::Kyubi, 0);
    act(&mut running, Box::new(crate::actions::OpenLog));
    take(&mut running, &Step::Background(Event::Record));
    take(&mut running, &Step::Background(Event::Record));
    end(running);
}

/// B66, as the walk first found it: the account manager opened from the
/// start panel takes focus with a handle the last frame lacked, so the
/// window bar and the status line drew without their keys until
/// something else drew.
#[test]
fn a_panel_opened_names_its_keys_in_the_frame_that_shows_it() {
    let mut running = Running::start(KeymapPreset::Kyubi, 0);
    act(&mut running, Box::new(crate::actions::OpenAccountManager));
    end(running);
}

/// B313: the keys under the switcher's list are read from the frame before,
/// which had no field, so its first frame named none of them.
#[test]
fn the_switcher_names_its_keys_in_the_frame_that_shows_it() {
    let mut running = Running::start(KeymapPreset::Kyubi, 0);
    act(&mut running, Box::new(crate::actions::switcher::Open));
    end(running);
}

/// B315, as the walk found it: the panel the palette was opened from closes
/// behind it, and the palette went on naming the keys of that panel.
#[test]
fn the_palette_drops_the_keys_of_a_panel_that_closes_behind_it() {
    let mut running = Running::start(KeymapPreset::Kyubi, 0);
    take(&mut running, &Step::Press(151, 35));
    act(&mut running, Box::new(crate::actions::SplitRight));
    take(&mut running, &Step::Key("alt-4"));
    take(&mut running, &Step::Key("ctrl-shift-p"));
    act(&mut running, Box::new(crate::actions::Close));
    end(running);
}

/// B67, as the walk found it: a press on a new-tab panel away from its
/// filter left the keys with the panel's own element, which takes no
/// typing, where they belong to the filter (D112).
#[test]
fn a_press_in_a_new_tab_panel_leaves_the_keys_with_its_filter() {
    let mut running = Running::start(KeymapPreset::Kyubi, 0);
    act(&mut running, Box::new(crate::actions::NewTab));
    take(&mut running, &Step::Press(151, 64));
    end(running);
}

/// B68, as the walk found it: hint mode started while it ran took its own
/// element as where to go back, so a key that ended it left the keys with
/// an element no frame draws. The same start ends it since (D1143), and
/// another one still starts over.
#[test]
fn hint_mode_started_twice_goes_back_where_it_began() {
    let mut running = Running::start(KeymapPreset::Vim, 0);
    act(&mut running, Box::new(super::hints::actions::Start));
    act(&mut running, Box::new(super::hints::actions::StartSplit));
    take(&mut running, &Step::Key("j"));
    end(running);
}

/// B70, as the walk found it: a press outside the palette focused a panel
/// and left the palette open, and while it was open the workspace gave
/// focus to no panel, so closing the pressed panel left the keys with an
/// element no frame draws.
#[test]
fn a_press_outside_the_palette_closes_it() {
    let mut running = Running::start(KeymapPreset::Kyubi, 0);
    take(&mut running, &Step::Key("enter"));
    take(&mut running, &Step::Press(151, 821));
    act(&mut running, Box::new(crate::actions::palette::Open));
    take(&mut running, &Step::Press(1, 35));
    let workspace = running.workspace.clone();
    let open = running
        .cx
        .update(|_, cx| workspace.read(cx).palette.is_some());
    assert!(!open, "a press outside the palette closes it");
    act(&mut running, Box::new(crate::actions::Close));
    end(running);
}

/// B470, as the walk found it: a list with rows of their own heights forgets
/// them as it is laid out at a new width, and its bar was drawn as if only
/// the rows in view were there.
#[test]
fn a_list_at_a_new_width_keeps_its_scroll_bar() {
    let mut running = Running::start(KeymapPreset::Kyubi, 0);
    take(&mut running, &Step::Press(151, 35));
    take(&mut running, &Step::Key("ctrl-,"));
    act(&mut running, Box::new(super::search::actions::InRoom));
    take(&mut running, &Step::Race(Event::Remove(0), 155, 212));
    end(running);
}

/// B626, as the walk found it: a press reached a panel in the moment its
/// account was removed, took the keys to it, and no key did anything after.
#[test]
fn a_press_on_a_panel_that_goes_leaves_the_keys_with_another() {
    let mut running = Walk::init_test(&Model {
        vim: false,
        seed: 0,
        removed: [false; 2],
    });
    take(&mut running, &Step::Key("enter"));
    take(&mut running, &Step::Race(Event::Remove(0), 151, 35));
    end(running);
}

/// B626, as the walk found it: the hints' labels went while they had the
/// keys, and the next key went nowhere. The frame that gives the keys back
/// also draws what has them.
#[test]
fn the_keys_come_back_after_hints_and_are_drawn_where_they_are() {
    let mut running = Walk::init_test(&Model {
        vim: true,
        seed: 0,
        removed: [false; 2],
    });
    take(&mut running, &Step::Key("f"));
    act(
        &mut running,
        Box::new(crate::actions::OpenLayout::default()),
    );
    act(&mut running, Box::new(crate::actions::ResetLayout));
    take(&mut running, &Step::KeyRace(Event::Reorder(0), "enter"));
    take(&mut running, &Step::Race(Event::Reorder(0), 151, 806));
    take(&mut running, &Step::Race(Event::Reorder(0), 148, 0));
    take(&mut running, &Step::Key("enter"));
    end(running);
}

/// B279, as the walk found it: the form for a new account took the keys and
/// left the switcher open, and while one is open the workspace gives focus to
/// no panel, so a new tab over the form left the keys with its hidden field.
#[test]
fn the_form_for_a_new_account_closes_the_switcher() {
    let mut running = Running::start(KeymapPreset::Vim, 0);
    act(&mut running, Box::new(crate::actions::switcher::Open));
    act(&mut running, Box::new(super::add_account::actions::Add));
    let workspace = running.workspace.clone();
    let open = running
        .cx
        .update(|_, cx| workspace.read(cx).palette.is_some());
    assert!(!open, "the form for a new account closes the switcher");
    act(&mut running, Box::new(crate::actions::NewTab));
    end(running);
}

/// B239, as the walk found it: the panel the palette was opened over
/// closed under it, and the entries went on naming the keys of that panel's
/// element, which the next frame no longer had.
#[test]
fn the_palette_names_the_keys_of_the_panel_that_has_the_focus() {
    let mut running = Running::start(KeymapPreset::Kyubi, 0);
    // The centre has the keys, which the navigator starts with.
    take(&mut running, &Step::Press(151, 35));
    act(&mut running, Box::new(crate::actions::SplitRight));
    act(&mut running, Box::new(crate::actions::palette::Open));
    act(&mut running, Box::new(crate::actions::Close));
    let workspace = running.workspace.clone();
    let drawn = running.cx.update(|window, cx| {
        let palette = workspace.read(cx).palette.clone().expect("it stays open");
        let at = palette.read(cx).runs_at().cloned();
        at.is_some_and(|at| at.is_rendered(window))
    });
    assert!(
        drawn,
        "the entries name the keys of an element that is there"
    );
    end(running);
}

/// B71, as the walk found it: in a new-tab panel moved to the right dock,
/// a room's name did not give way, so the account marker hung out of its
/// row, its border crossing the row's edge.
#[test]
fn a_new_tab_row_keeps_its_marker_in_a_narrow_dock() {
    let mut running = Running::start(KeymapPreset::Vim, 0);
    act(&mut running, Box::new(crate::actions::NewTab));
    act(
        &mut running,
        Box::new(crate::actions::MoveGroupToRegion {
            region: crate::actions::RegionArg::Right,
        }),
    );
    end(running);
}

/// The paint-order check's own false positive, as the walk found it: the
/// palette left open over a loaded layout of two panels, its border drawn
/// in strips just outside its overlay mark, across the two panels' edge.
#[test]
fn the_palette_over_two_panels_is_an_overlay() {
    let mut running = Running::start(KeymapPreset::Vim, 0);
    take(&mut running, &Step::Key(":"));
    act(
        &mut running,
        Box::new(crate::actions::OpenLayout {
            name: Some("two chats".to_owned()),
            place: None,
        }),
    );
    end(running);
}

/// The same for a tooltip, as the walk found it with another seed: the
/// name of the button at the left panel's right end reaches over the next.
#[test]
fn a_tooltip_over_two_panels_is_an_overlay() {
    let mut running = Running::start(KeymapPreset::Kyubi, 0);
    act(
        &mut running,
        Box::new(crate::actions::OpenLayout {
            place: None,
            name: Some("two chats".to_owned()),
        }),
    );
    act(
        &mut running,
        Box::new(crate::accounts::navigator::OpenNthRoom { room: 1 }),
    );
    take(&mut running, &Step::Move(527, 50));
    take(&mut running, &Step::Clock(500));
    let tip = running.cx.debug_bounds("tip").expect("a tooltip is drawn");
    let edge = running.cx.update(|window, _| window.viewport_size().width) * 0.575;
    assert!(
        tip.left() < edge && edge < tip.right(),
        "it lies over the two panels' edge: {tip:?}, {edge:?}"
    );
    end(running);
}

/// The same for the box over the composer, as the walk found it: the usage
/// of a slash command chosen from the menu lies over the messages' faces.
#[test]
fn the_help_of_a_command_is_an_overlay() {
    let mut running = Running::start(KeymapPreset::Kyubi, 0);
    take(&mut running, &Step::Key("o"));
    act(
        &mut running,
        Box::new(crate::accounts::composer::StartCommand),
    );
    take(&mut running, &Step::Press(161, 700));
    end(running);
}

/// B72, as the walk found it: `navigator::FocusFilter` from a panel other
/// than the navigator, here after the navigator closed, took the keys into
/// its filter field, which no frame drew.
#[test]
fn the_navigator_filter_takes_focus_only_from_the_navigator() {
    let mut running = Running::start(KeymapPreset::Vim, 0);
    act(&mut running, Box::new(crate::actions::Close));
    act(
        &mut running,
        Box::new(crate::accounts::navigator::FocusFilter),
    );
    end(running);
}

/// B315's case under an open context menu, which reads its keys itself.
#[test]
fn a_menu_keeps_its_keys_when_a_panel_closes_under_it() {
    let mut running = Running::start(KeymapPreset::Kyubi, 0);
    act(&mut running, Box::new(crate::actions::SplitRight));
    act(
        &mut running,
        Box::new(crate::workspace::context_menu::actions::Open::default()),
    );
    let workspace = running.workspace.clone();
    let open = running.cx.update(|_, cx| workspace.read(cx).menu.is_some());
    assert!(open, "the menu is open");
    act(&mut running, Box::new(crate::actions::Close));
    take(&mut running, &Step::Key("escape"));
    end(running);
}

/// B73, as the walk found it: a dock, the account manager and a zoom, then a
/// press in the window's corner and a copy, left the keys with an element
/// that no frame drew. It no longer happened when this was written, so the
/// test has never failed.
#[test]
fn the_keys_stay_with_what_is_drawn_after_a_zoom() {
    use crate::actions::Side::{Bottom, Left, Right};
    for side in [Left, Right, Bottom] {
        let mut running = Running::start(KeymapPreset::Kyubi, 0);
        act(&mut running, Box::new(crate::actions::FocusDock { side }));
        for keys in ["space l f", "space o a"] {
            take(&mut running, &Step::Key(keys));
        }
        act(&mut running, Box::new(crate::actions::ToggleZoom));
        take(&mut running, &Step::Press(0, 0));
        take(&mut running, &Step::Key("ctrl-c"));
        end(running);
    }
}

/// B347, as the walk found it with another seed: the space rail's tiles
/// showed that the pointer was over them only once something else drew.
#[test]
fn a_space_rail_tile_shows_the_pointer_as_it_comes() {
    let mut running = Running::start(KeymapPreset::Kyubi, 0);
    let workspace = running.workspace.clone();
    let navigator = running.cx.update(|_, cx| {
        let layout = &workspace.read(cx).layout;
        layout.find(ViewKind::Navigator.key()).map(|p| p.raw())
    });
    let navigator = navigator.expect("the navigator is open");
    let tile = running
        .cx
        .debug_bounds(format!("navtab-{navigator}-direct-tile").leak())
        .expect("the direct messages' tile is drawn");
    for at in [gpui::Point::default(), tile.center()] {
        let before = running.before();
        running.done.push(format!("move {at:?}"));
        running
            .cx
            .simulate_mouse_move(at, None::<MouseButton>, Modifiers::default());
        running.cx.run_until_parked();
        running.judge(&before, None);
    }
    end(running);
}

/// The pointer moved onto a space's tab that is not selected draws it
/// hovered at once, and moved away draws it as it was (B431).
#[test]
fn the_pointer_on_a_space_tab_draws_it() {
    let mut running = Running::start(KeymapPreset::Standard, 0);
    for y in [122, 121, 140] {
        take(&mut running, &Step::Move(5, y));
    }
    end(running);
}

/// B599, as the walk found it: hint mode ran while a dialog opened in the
/// panel it began in, and gave the keys back to the panel instead of the
/// dialog's field.
#[test]
fn hint_mode_gives_the_keys_to_a_dialog_that_opened_meanwhile() {
    let mut running = Running::start(KeymapPreset::Kyubi, 0);
    act(
        &mut running,
        Box::new(crate::workspace::hints::actions::SetTarget),
    );
    act(
        &mut running,
        Box::new(crate::workspace::create_join::actions::OpenCreateJoin),
    );
    take(&mut running, &Step::Race(Event::Reorder(0), 0, 0));
    take(&mut running, &Step::Key("enter"));
    end(running);
}

/// `reason::Leave` run by name leaves the keys where they are when they are
/// in no question's field, here a new tab's filter (B528).
#[test]
fn leaving_a_reason_that_is_not_there_moves_no_keys() {
    let mut running = Running::start(KeymapPreset::Kyubi, 0);
    act(&mut running, Box::new(crate::actions::NewTab));
    act(&mut running, Box::new(super::reason_field::actions::Leave));
    end(running);
}

/// B569, as the walk found it: a press on a room left the hints' labels up.
/// The menu opened next gave the keys back to them when it closed, and they
/// gave them to the panel that the room had replaced.
#[test]
fn a_press_ends_the_hints_and_leaves_a_way_out() {
    let mut running = Running::start(KeymapPreset::Vim, 0);
    act(&mut running, Box::new(crate::actions::NextTab));
    running.cx.simulate_keystrokes("space l f");
    running.cx.run_until_parked();
    let labelled = |running: &mut Running| {
        let workspace = running.workspace.clone();
        running
            .cx
            .update(|_, cx| workspace.read(cx).hints.running())
    };
    assert!(labelled(&mut running), "the labels are up");
    take(&mut running, &Step::Press(29, 149));
    assert!(!labelled(&mut running), "the press ended them");
    take(&mut running, &Step::Press(0, 0));
    running.has_a_way_out();
    end(running);
}

/// B1350, as the walk found it: a menu that was open while a key went to
/// the next tab gave the keys back to the field of the tab before.
#[test]
fn a_menu_gives_the_keys_to_the_tab_that_is_shown_now() {
    let mut running = Running::start(KeymapPreset::Kyubi, 0);
    act(&mut running, Box::new(crate::actions::NewTab));
    act(&mut running, Box::new(crate::actions::NewTab));
    take(&mut running, &Step::Press(972, 981));
    act(&mut running, Box::new(crate::actions::NextTab));
    take(&mut running, &Step::Race(Event::Reorder(0), 0, 976));
    end(running);
}

/// B1352, as the walk found it on Windows: something still held the handle of
/// what had the keys as GPUI said that they were lost.
#[test]
fn keys_that_a_gone_panel_still_holds_go_to_another() {
    let mut running = Running::start(KeymapPreset::Kyubi, 0);
    take(&mut running, &Step::Key("right"));
    take(&mut running, &Step::Move(939, 937));
    take(&mut running, &Step::Race(Event::Remove(0), 151, 35));
    end(running);
}

/// B1351, as the walk found it: a search opened over the list of layouts
/// left the list open behind it, and `escape` led out of its field no more.
#[test]
fn a_search_closes_the_list_it_was_opened_over() {
    let lists: [Box<dyn Action>; 2] = [
        Box::new(crate::actions::OpenLayout::default()),
        Box::new(crate::actions::palette::Open),
    ];
    for list in lists {
        let mut running = Running::start(KeymapPreset::Vim, 0);
        act(&mut running, list);
        act(
            &mut running,
            Box::new(crate::workspace::search::actions::InRoom),
        );
        running.has_a_way_out();
        end(running);
    }
}

/// B1791, as the walk found it: finding a room in the navigator while a list
/// was open left the list open, and `escape` led out of the filter no more.
#[test]
fn finding_a_room_closes_the_list_it_was_asked_over() {
    let lists: [Box<dyn Action>; 3] = [
        Box::new(crate::actions::OpenLayout::default()),
        Box::new(crate::actions::palette::Open),
        Box::new(crate::actions::switcher::Open),
    ];
    for list in lists {
        let mut running = Running::start(KeymapPreset::Vim, 0);
        act(&mut running, list);
        act(&mut running, Box::new(crate::accounts::navigator::FindRoom));
        running.has_a_way_out();
        end(running);
    }
}

/// B1835, as the walk found it: a search asked for from the menu of a search
/// left the menu open, with the keys to come back to a field that was gone.
#[test]
fn a_search_closes_the_menu_it_was_opened_over() {
    let mut running = Walk::init_test(&Model {
        vim: false,
        seed: 0,
        removed: [false; 2],
    });
    for action in [
        Box::new(crate::workspace::search_actions::InRoom) as Box<dyn Action>,
        Box::new(crate::workspace::members_actions::LeaveFilter),
        Box::new(crate::workspace::context_menu::actions::Open { on: None, at: None }),
        Box::new(crate::workspace::search_actions::InRoom),
    ] {
        act(&mut running, action);
    }
    take(&mut running, &Step::Background(Event::Remove(0)));
    end(running);
}

/// As the walk found it: the theme was chosen whose panels lie apart, and the walk took the gap around the groups for a hole
/// beside the centre.
#[test]
fn a_theme_with_gaps_is_arranged_too() {
    let mut running = Running::start(KeymapPreset::Vim, 0);
    act(
        &mut running,
        Box::new(crate::workspace::theme_editor::actions::Open),
    );
    act(
        &mut running,
        Box::new(crate::actions::appearance::SelectTheme {
            theme: "floating-cards".to_owned(),
        }),
    );
    assert_eq!(crate::theme::shape::gap(), Some(8.), "the theme has gaps");
    end(running);
}

/// The controls of the network map, as the walk found them: GPUI draws the
/// rounded track of a choice in strips, and the paint-order check took the
/// outline of the chosen one, which lies inside the track, for one that
/// crosses the strip in the middle.
#[test]
fn the_controls_of_the_network_map_are_painted_in_order() {
    let mut running = Running::start(KeymapPreset::Vim, 0);
    act(
        &mut running,
        Box::new(crate::workspace::network_map::actions::Open),
    );
    act(
        &mut running,
        Box::new(crate::workspace::network_map::actions::PrevNumber),
    );
    end(running);
}
