// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the window's profiles (D240, `crate::stage`): what a switch
//! shows and leaves running, what a disconnect stops, what a new or renamed
//! profile is called, what the profile behind may not touch, and the
//! switcher with keys and with the mouse. Every name is synthetic.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use eyeball_im::VectorDiff;
use gpui::{BorrowAppContext as _, Entity, TestAppContext, VisualTestContext};
use gpui_component::Root;
use kyubi_core::action_answer::DoAnswer;
use kyubi_core::capture::{CaptureCall, CaptureRead};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command};
use kyubi_matrix::account::drafts::DraftCommand;
use kyubi_matrix::account::manager::{Listing, WindowsRead};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::{AcctId, StoreError};
use kyubi_settings::accounts::{AccountVault as _, Held, MemoryVault};
use kyubi_settings::groups::KeymapPreset;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{AccountInfo, Context, Options, Place, Settings};

use super::context_menu_tests::{click, drawn, right_click};
use super::session::Restored;
use super::session_plan::Saving;
use super::staged::InPlace as _;
use super::view_tests::model;
use super::{PanelKind, Workspace};
use crate::actions::profile;
use crate::capture::NOTICE;
use crate::settings::SettingsGlobal;
use crate::stage::{ProfileState, Stage};

/// Profiles that never run together (`stage_tests/apart.rs`, D596).
mod apart;
/// Links from outside Kyubi (`stage/outside.rs`, D711).
mod outside;

/// A configuration directory of a test's own, removed when it is dropped,
/// and where the accounts' settings are kept.
pub(crate) struct Config(PathBuf, Arc<MemoryVault>);

impl Config {
    /// One with a settings file of each of `profiles`, by name and text.
    pub(crate) fn new(profiles: &[(&str, &str)]) -> Self {
        let name = format!("kyubi-stage-{}", AcctId::new_random());
        let this = Self(std::env::temp_dir().join(name), Arc::default());
        for (profile, text) in profiles {
            this.write(&format!("profiles/{profile}/settings.jsonc"), text);
        }
        this
    }

    pub(crate) fn write(&self, file: &str, text: &str) {
        let path = self.0.join(file);
        std::fs::create_dir_all(path.parent().expect("a directory")).expect("the directory");
        std::fs::write(path, text).expect("the settings file");
    }

    /// The configuration directory.
    pub(super) fn path(&self) -> &std::path::Path {
        &self.0
    }

    /// The whole path of `file`.
    pub(super) fn file(&self, file: &str) -> PathBuf {
        self.0.join(file)
    }

    /// Writes `bytes` to `file` and gives its whole path.
    pub(super) fn put(&self, file: &str, bytes: &[u8]) -> PathBuf {
        let path = self.file(file);
        std::fs::create_dir_all(path.parent().expect("a directory")).expect("the directory");
        std::fs::write(&path, bytes).expect("the file");
        path
    }

    /// What `file` holds, or nothing.
    pub(super) fn read(&self, file: &str) -> String {
        std::fs::read_to_string(self.0.join(file)).unwrap_or_default()
    }

    /// What is kept sealed of `account`'s settings, or nothing.
    pub(super) fn sealed(&self, account: &str) -> String {
        match self.1.read(account) {
            Held::Missing => String::new(),
            Held::Text(held) => held.document(),
            Held::Unread => panic!("the settings of an account do not open"),
        }
    }

    pub(super) fn load(&self) -> Settings {
        let mut settings = Settings::load(Options {
            config: self.0.clone(),
            machine_policy: Some(self.0.join("machine")),
            env: kyubi_core::network::EnvFindings {
                whonix_workstation_file: false,
                whonix_marker_file: false,
                tails_version_file: false,
                tor_socks_vars: false,
            },
            new_file_format: FileFormat::Jsonc,
        })
        .expect("the settings load");
        settings
            .open_accounts(Arc::<MemoryVault>::clone(&self.1))
            .expect("the accounts' settings open");
        settings
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.0);
    }
}

/// A window's stage under gpui-component's `Root`, as in the app, with
/// `config`'s settings, the default keys and no profile connected yet.
/// `read` is the windows' file as a launch reads it.
pub(crate) fn staged<'a>(
    cx: &'a mut TestAppContext,
    config: &Config,
    read: Option<WindowsRead>,
) -> (Entity<Stage>, &'a mut VisualTestContext) {
    let settings = config.load();
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::keymap::bind_preset(cx, KeymapPreset::Kyubi);
        cx.set_global(SettingsGlobal(settings));
    });
    let mut made = None;
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let stage = gpui::AppContext::new(cx, |cx| Stage::new(read, true, window, cx));
        made = Some(stage.clone());
        Root::new(stage, window, cx)
    });
    let stage = made.expect("the window made its stage");
    super::contract_tests::hold(&stage, cx);
    cx.run_until_parked();
    (stage, cx)
}

/// Shows profile `name` and gives the workspace the window shows then.
pub(super) fn show(
    stage: &Entity<Stage>,
    cx: &mut VisualTestContext,
    name: &str,
) -> Entity<Workspace> {
    stage.update_in(cx, |stage, window, cx| stage.show(name, window, cx));
    cx.run_until_parked();
    let workspace = stage.read_with(cx, |stage, _| stage.workspace().clone());
    super::contract_tests::hold(&workspace, cx);
    workspace
}

/// Connects profile `name` for the first time, as [`show`] does, with an
/// account of each handle and its saved layout, which the account manager
/// would list and hand over; there is none here.
pub(super) fn connect(
    stage: &Entity<Stage>,
    cx: &mut VisualTestContext,
    name: &str,
    handles: Vec<Arc<dyn AccountHandle>>,
) -> (Entity<Workspace>, Option<Restored>) {
    let workspace = show(stage, cx, name);
    let restored = stage.update_in(cx, |stage, window, cx| {
        let read = stage.layouts();
        workspace.update(cx, |ws, cx| {
            for (order, handle) in (0..).zip(handles) {
                ws.accounts.push(model(handle, order));
            }
            ws.layout_read(Some(read), window, cx)
        })
    });
    cx.run_until_parked();
    (workspace, restored)
}

/// An actor that counts the `Stop`s it was sent and ends when the test says
/// so, or at once.
#[derive(Default)]
struct Actor {
    acct: Option<AcctId>,
    stops: AtomicUsize,
    /// How many operations it has in flight.
    sending: AtomicUsize,
    /// Kept until the test ends it, when `slow`.
    waiting: Mutex<Vec<tokio::sync::oneshot::Sender<()>>>,
    slow: bool,
    /// The drafts it was given to store before a `Stop`.
    drafts: Mutex<Vec<String>>,
}

impl Actor {
    fn new(slow: bool) -> Arc<Self> {
        Arc::new(Self {
            acct: Some(AcctId::new_random()),
            slow,
            ..Self::default()
        })
    }

    fn stops(&self) -> usize {
        self.stops.load(Ordering::Relaxed)
    }

    fn keep(&self, done: tokio::sync::oneshot::Sender<()>) {
        self.waiting.lock().expect("one thread").push(done);
    }

    fn take(&self, draft: String) {
        self.drafts.lock().expect("one thread").push(draft);
    }

    fn end(&self) {
        for done in self.waiting.lock().expect("one thread").drain(..) {
            let _gone = done.send(());
        }
    }
}

impl AccountHandle for Actor {
    fn acct(&self) -> AcctId {
        self.acct.expect("made by new")
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::Stop { done } = command {
            self.stops.fetch_add(1, Ordering::Relaxed);
            if self.slow {
                self.keep(done);
            } else {
                let _gone = done.send(());
            }
        } else if let Command::Drafts(DraftCommand::Store {
            draft: Some(draft),
            done,
            ..
        }) = command
            && self.stops() == 0
        {
            self.take(draft.text.text);
            let _gone = done.send(true);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        self.sending.load(Ordering::Relaxed)
    }
}

/// Connects profile `name` as [`connect`] does, with an account of each
/// actor.
fn connected(
    stage: &Entity<Stage>,
    cx: &mut VisualTestContext,
    name: &str,
    actors: &[&Arc<Actor>],
) -> (Entity<Workspace>, Option<Restored>) {
    let handles = actors.iter().map(|actor| {
        let actor: Arc<dyn AccountHandle> = Arc::<Actor>::clone(actor);
        actor
    });
    connect(stage, cx, name, handles.collect())
}

fn dispatch(cx: &mut VisualTestContext, action: impl gpui::Action) {
    cx.dispatch_action(action);
    cx.run_until_parked();
}

/// Each profile in the switcher's order: its name, what it is called and
/// what it does.
fn profiles(
    stage: &Entity<Stage>,
    cx: &mut VisualTestContext,
) -> Vec<(String, String, ProfileState)> {
    stage.read_with(cx, |stage, cx| {
        let rows = stage.rows(cx).into_iter();
        rows.map(|row| (row.name, row.title, row.state)).collect()
    })
}

fn state(stage: &Entity<Stage>, cx: &mut VisualTestContext, name: &str) -> ProfileState {
    let mut all = profiles(stage, cx).into_iter();
    all.find(|(n, ..)| n == name).expect("a profile").2
}

/// The name of the profile in the window; none while none is connected.
fn in_window(stage: &Entity<Stage>, cx: &mut VisualTestContext) -> Option<String> {
    let mut all = profiles(stage, cx).into_iter();
    all.find(|(_, _, state)| *state == ProfileState::Shown)
        .map(|(name, ..)| name)
}

/// What the switcher asks for; none while it is closed.
fn asks(stage: &Entity<Stage>, cx: &mut VisualTestContext) -> Option<&'static str> {
    stage.read_with(cx, |stage, cx| stage.switcher(cx).map(|(asking, _)| asking))
}

fn status(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    workspace.read_with(cx, |ws, _| {
        let status = ws.status.as_ref();
        status.map_or_else(String::new, |s| s.text().to_string())
    })
}

fn no_saves(workspaces: &[&Entity<Workspace>], cx: &mut VisualTestContext) {
    for ws in workspaces {
        ws.update(cx, |ws, _| ws.session.saving = Saving::Off);
    }
}

/// A launch that activates nothing shows the list and nothing else: no
/// profile is connected, `escape` leaves it there, and choosing one
/// connects that one alone.
#[gpui::test]
fn with_no_profile_connected_the_window_lists_them(cx: &mut TestAppContext) {
    let config = Config::new(&[
        ("work", r#"{ "profile.label": "Day job" }"#),
        ("home", "{}"),
    ]);
    let (stage, cx) = staged(cx, &config, None);
    assert_eq!(
        profiles(&stage, cx),
        [
            ("default", "Default"),
            ("work", "Day job"),
            ("home", "Home")
        ]
        .map(|(name, title)| (name.to_owned(), title.to_owned(), ProfileState::Inactive))
    );
    assert_eq!(asks(&stage, cx), Some("profile"));
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes("secondary-shift-s");
    assert_eq!(asks(&stage, cx), Some("profile"), "it stays");
    // Nothing of the workspace behind the list answers.
    cx.simulate_keystrokes("secondary-,");
    assert_eq!(in_window(&stage, cx), None);

    cx.simulate_input("job");
    cx.simulate_keystrokes("enter");
    assert_eq!(in_window(&stage, cx).as_deref(), Some("work"));
    assert_eq!(asks(&stage, cx), None);
    assert_eq!(state(&stage, cx, "default"), ProfileState::Inactive);
    assert_eq!(state(&stage, cx, "home"), ProfileState::Inactive);
}

/// The switcher with keys alone: it opens over the workspace, `escape`
/// gives the focus back to what had it, and `enter` shows the profile
/// chosen; the one left stays connected behind it.
#[gpui::test]
fn the_switcher_with_keys(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let (default, _) = connected(&stage, cx, "default", &[&Actor::new(false)]);
    let had = cx.update(|window, cx| window.focused(cx));
    assert!(had.is_some());
    cx.simulate_keystrokes("secondary-shift-s");
    assert_eq!(asks(&stage, cx), Some("profile"));
    assert_ne!(cx.update(|window, cx| window.focused(cx)), had);
    cx.simulate_keystrokes("escape");
    assert_eq!(asks(&stage, cx), None);
    assert_eq!(cx.update(|window, cx| window.focused(cx)), had);

    // The profile shown is not the one a bare `enter` chooses.
    cx.simulate_keystrokes("secondary-shift-s enter");
    cx.run_until_parked();
    assert_eq!(in_window(&stage, cx).as_deref(), Some("work"));
    assert_eq!(state(&stage, cx, "default"), ProfileState::Background);
    let work = stage.read_with(cx, |stage, _| stage.workspace().clone());

    // The connected ones in turn; no other is connected for it.
    cx.simulate_keystrokes("secondary-shift-pagedown");
    assert_eq!(in_window(&stage, cx).as_deref(), Some("default"));
    cx.simulate_keystrokes("secondary-shift-pageup");
    assert_eq!(in_window(&stage, cx).as_deref(), Some("work"));
    no_saves(&[&default, &work], cx);
}

/// The switcher with the mouse alone: the chip in the window's bar opens it
/// and closes it, a row shows its profile, and the row's cross disconnects
/// one.
#[gpui::test]
fn the_switcher_with_the_mouse(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let actor = Actor::new(false);
    let (default, _) = connected(&stage, cx, "default", &[&actor]);
    let chip = drawn(cx, "kyubi.bar.profile", "");
    click(cx, chip);
    assert_eq!(asks(&stage, cx), Some("profile"));
    click(cx, chip);
    assert_eq!(asks(&stage, cx), None, "a second click closes it");
    click(cx, chip);
    assert_eq!(asks(&stage, cx), Some("profile"));

    let row = drawn(cx, "kyubi.switcher.profile.1", "");
    click(cx, row);
    assert_eq!(in_window(&stage, cx).as_deref(), Some("work"));
    let chip = drawn(cx, "kyubi.bar.profile", "");
    click(cx, chip);
    let cross = drawn(cx, "kyubi.switcher.unload.0", "");
    click(cx, cross);
    assert_eq!(actor.stops(), 1);
    assert_eq!(state(&stage, cx, "default"), ProfileState::Inactive);
    assert_eq!(in_window(&stage, cx).as_deref(), Some("work"));

    // The chip's own menu.
    cx.simulate_keystrokes("escape");
    right_click(cx, chip);
    let work = stage.read_with(cx, |stage, _| stage.workspace().clone());
    assert!(work.read_with(cx, |ws, _| ws.menu.is_some()));
    super::context_menu_tests::pick(cx, "rename");
    assert_eq!(asks(&stage, cx), Some("label"));
    no_saves(&[&default, &work], cx);
}

/// A disconnect stops every account of the profile and of no other, shows
/// the profile that was in the window before it, and leaves the profile
/// "disconnecting" until the last account has ended; it can be connected
/// again only then.
#[gpui::test]
fn a_disconnect_stops_one_profile(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let kept = Actor::new(false);
    let ends = [Actor::new(true), Actor::new(true)];
    let (default, _) = connected(&stage, cx, "default", &[&kept]);
    let (work, _) = connected(&stage, cx, "work", &[&ends[0], &ends[1]]);

    dispatch(cx, profile::Unload { name: None });
    assert_eq!(in_window(&stage, cx).as_deref(), Some("default"));
    assert_eq!([ends[0].stops(), ends[1].stops()], [1, 1]);
    assert_eq!(kept.stops(), 0);
    ends[0].end();
    cx.run_until_parked();
    assert_eq!(state(&stage, cx, "work"), ProfileState::Stopping);
    assert_eq!(show(&stage, cx, "work"), default, "not before it has ended");
    assert!(status(&default, cx).contains("still disconnecting"));
    ends[1].end();
    cx.run_until_parked();
    assert_eq!(state(&stage, cx, "work"), ProfileState::Inactive);

    // The last one leaves the list.
    dispatch(cx, profile::Unload { name: None });
    assert_eq!(kept.stops(), 1);
    assert_eq!(in_window(&stage, cx), None);
    assert_eq!(asks(&stage, cx), Some("profile"));
    let again = show(&stage, cx, "work");
    assert_ne!(again, work, "a workspace of its own again");
    assert_eq!(in_window(&stage, cx).as_deref(), Some("work"));
    no_saves(&[&default, &work, &again], cx);
}

/// What is typed is given to its account before the account is stopped,
/// however soon that is: when its profile is disconnected, when it moves to
/// another profile, and when kyubi quits with several profiles connected
/// (D412).
#[gpui::test]
fn drafts_are_given_before_an_account_stops(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}"), ("club", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let [stays, moves, work, club] = std::array::from_fn(|_| Actor::new(false));
    let write = |ws: &Entity<Workspace>, cx: &mut VisualTestContext, account, text: &str| {
        ws.update_in(cx, |ws, window, cx| {
            ws.open_room(account, RoomKey(1), OpenKind::Target, window, cx);
        });
        cx.run_until_parked();
        ws.update_in(cx, |ws, window, cx| {
            let panel = ws.layout.focused_panel().raw();
            let composer = ws.composers[&panel].clone();
            composer.update(cx, |state, cx| state.set_value(text, window, cx));
        });
    };
    let drafts = |actor: &Actor| actor.drafts.lock().expect("one thread").clone();

    let (ws, _) = connected(&stage, cx, "work", &[&work]);
    write(&ws, cx, 0, "at work");
    dispatch(cx, profile::Unload { name: None });
    assert_eq!((drafts(&work), work.stops()), (vec!["at work".into()], 1));

    let (ws, _) = connected(&stage, cx, "default", &[&stays, &moves]);
    write(&ws, cx, 1, "on its way");
    let to_work = profile::MoveAccount {
        account: Some(2),
        to: Some("work".into()),
        ..profile::MoveAccount::default()
    };
    dispatch(cx, to_work);
    assert_eq!(drafts(&moves), ["on its way"]);
    assert_eq!(moves.stops(), 1);

    write(&ws, cx, 0, "at home");
    let (ws, _) = connected(&stage, cx, "club", &[&club]);
    write(&ws, cx, 0, "at the club");
    cx.simulate_keystrokes("ctrl-q");
    assert_eq!(drafts(&stays), ["at home"]);
    assert_eq!(drafts(&club), ["at the club"]);
}

/// While something is still being sent, the first disconnect asks and the
/// second does it; one of another profile in between starts over.
#[gpui::test]
fn a_disconnect_asks_while_something_is_sent(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let actor = Actor::new(false);
    let (default, _) = connected(&stage, cx, "default", &[&actor]);
    actor.sending.store(1, Ordering::Relaxed);
    let unload = || profile::Unload {
        name: Some("default".to_owned()),
    };
    dispatch(cx, unload());
    assert_eq!(actor.stops(), 0);
    assert!(
        status(&default, cx).contains("still sending"),
        "{}",
        status(&default, cx)
    );
    // Showing another profile takes the question back.
    let work = show(&stage, cx, "work");
    dispatch(cx, unload());
    assert_eq!(actor.stops(), 0);
    dispatch(cx, unload());
    assert_eq!(actor.stops(), 1);
    no_saves(&[&default, &work], cx);
}

/// A new profile gets a name on disk from what it is called, its own
/// settings file with the label, and the window; a second one of the same
/// name is refused, and a name from another script still gets one.
#[gpui::test]
fn a_new_profile_is_named_and_shown(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (stage, cx) = staged(cx, &config, None);
    let (default, _) = connected(&stage, cx, "default", &[]);
    dispatch(cx, profile::Create { label: None });
    assert_eq!(asks(&stage, cx), Some("new_label"));
    cx.simulate_input("Night shift");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(in_window(&stage, cx).as_deref(), Some("night-shift"));
    let written = config.read("profiles/night-shift/settings.jsonc");
    assert!(written.contains("Night shift"), "{written}");

    dispatch(
        cx,
        profile::Create {
            label: Some("night shift".to_owned()),
        },
    );
    let made = stage.read_with(cx, |stage, _| stage.workspace().clone());
    assert!(status(&made, cx).contains("there is a profile of that name"));
    dispatch(
        cx,
        profile::Create {
            label: Some("夜".to_owned()),
        },
    );
    let (name, title, _) = profiles(&stage, cx)
        .into_iter()
        .find(|(_, _, state)| *state == ProfileState::Shown)
        .expect("one is shown");
    assert_eq!(title, "夜");
    assert!(name.is_ascii(), "{name}");
    let last = stage.read_with(cx, |stage, _| stage.workspace().clone());
    no_saves(&[&default, &made, &last], cx);
}

/// A rename changes what the profile is called and not where it lives; an
/// empty name brings its own back.
#[gpui::test]
fn a_rename_moves_nothing(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let (default, _) = connected(&stage, cx, "default", &[]);
    let called = |cx: &mut VisualTestContext| {
        let mut all = profiles(&stage, cx).into_iter();
        all.find(|(name, ..)| name == "work")
            .expect("it is there")
            .1
    };
    for (label, now) in [("Day job", "Day job"), ("", "Work")] {
        dispatch(
            cx,
            profile::Rename {
                name: Some("work".to_owned()),
                label: Some(label.to_owned()),
            },
        );
        assert_eq!(called(cx), now);
    }
    // From the row, with the key and back in the list after.
    cx.simulate_keystrokes("secondary-shift-s f2");
    assert_eq!(asks(&stage, cx), Some("label"));
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("Studio");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(called(cx), "Studio");
    assert_eq!(asks(&stage, cx), Some("profile"));
    no_saves(&[&default], cx);
}

/// What finishes in a profile behind the one shown leaves the window alone:
/// the focus, the title and the switcher stay as they are, though its own
/// layout changes.
#[gpui::test]
fn the_profile_behind_leaves_the_window_alone(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let (default, _) = connected(&stage, cx, "default", &[&Actor::new(false)]);
    let (work, _) = connected(&stage, cx, "work", &[&Actor::new(false)]);
    let focused = |cx: &mut VisualTestContext| cx.update(|window, cx| window.focused(cx));
    let had = focused(cx);
    let title = cx.window_title();
    let open = |cx: &mut VisualTestContext, room: u64| {
        let behind = default.downgrade();
        cx.update(|window, cx| {
            window
                .spawn(cx, async move |cx| {
                    let _gone = behind.in_place(cx, |ws, window, cx| {
                        ws.open_room(0, RoomKey(room), OpenKind::Target, window, cx);
                    });
                })
                .detach();
        });
        cx.run_until_parked();
    };
    open(cx, 1);
    assert_eq!(focused(cx), had);
    assert_eq!(cx.window_title(), title);
    assert!(default.read_with(cx, |ws, _| ws.focused_timeline().is_some()));

    cx.simulate_keystrokes("secondary-shift-s");
    let field = focused(cx);
    open(cx, 2);
    assert_eq!(focused(cx), field, "the switcher keeps the keys");
    cx.simulate_keystrokes("escape");
    assert_eq!(focused(cx), had);

    // Shown again, it takes the focus it could not take before.
    assert_eq!(show(&stage, cx, "default"), default);
    assert_ne!(focused(cx), had);
    no_saves(&[&default, &work], cx);
}

/// The palette offers each other profile by what it is called, and those of
/// the profile shown that make sense now.
#[gpui::test]
fn the_palette_switches_profiles(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", r#"{ "profile.label": "Day job" }"#)]);
    let (stage, cx) = staged(cx, &config, None);
    let (default, _) = connected(&stage, cx, "default", &[]);
    cx.simulate_keystrokes("secondary-shift-p");
    cx.simulate_input("day job");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(in_window(&stage, cx).as_deref(), Some("work"));
    let work = stage.read_with(cx, |stage, _| stage.workspace().clone());
    no_saves(&[&default, &work], cx);
}

/// Quitting with several profiles connected closes the window at once and
/// stops each profile's accounts together, each profile at the moment the
/// core makes of its own draw (PF-10); a second quit changes nothing.
#[gpui::test]
fn a_quit_stops_each_profile_at_its_own_moment(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let one = [Actor::new(false), Actor::new(false)];
    let other = Actor::new(false);
    let (default, _) = connected(&stage, cx, "default", &[&one[0], &one[1]]);
    let (work, _) = connected(&stage, cx, "work", &[&other]);
    no_saves(&[&default, &work], cx);
    // Two draws of the OS can give the same delay, once in 10,001 quits, so
    // the quit gets its draws from here; that the stage's own differ is
    // asked of the whole numbers.
    let mut draws = [5_000, 2_000].into_iter();
    let mut own = stage.update(cx, |stage, _| {
        let draws = move || draws.next().ok_or(StoreError::Random);
        std::mem::replace(&mut stage.seeds, Box::new(draws))
    });
    let (Ok(first), Ok(second)) = (own(), own()) else {
        panic!("the OS gives randomness");
    };
    assert_ne!(first, second, "each profile gets a draw of its own");
    cx.simulate_keystrokes("ctrl-q");
    let mut at = [None, None, None];
    let step = 5;
    let bound = u64::from(kyubi_core::profiles::QUIT_TOTAL_MS);
    for ms in (0..=bound + step).step_by(5) {
        cx.run_until_parked();
        for (at, actor) in at.iter_mut().zip([&one[0], &one[1], &other]) {
            if at.is_none() && actor.stops() > 0 {
                *at = Some(ms);
            }
        }
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(step));
    }
    let [Some(a), Some(b), Some(c)] = at else {
        panic!("every account stops within the bound: {at:?}");
    };
    assert_eq!(a, b, "one profile's together");
    assert_eq!((a, c), (3_000, 0), "the profiles as far apart as drawn");
    assert_eq!(
        [one[0].stops(), one[1].stops(), other.stops()],
        [1, 1, 1],
        "once each"
    );
}

/// The accounts of each profile are counted from the registry, whether it
/// is connected or not.
#[gpui::test]
fn the_list_counts_each_profiles_accounts(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    cx.update(|_, cx| {
        gpui::BorrowAppContext::update_global::<SettingsGlobal, _>(cx, |settings, _| {
            for profile in ["work", "work", "side"] {
                settings.0.set_account(
                    &AcctId::new_random().to_string(),
                    AccountInfo {
                        profile: profile.to_owned(),
                        network: NetworkPolicy::Direct,
                    },
                );
            }
        });
    });
    // `side` has no directory: an account that is in it makes it one.
    let shown = show(&stage, cx, "side");
    let counts = stage.read_with(cx, |stage, cx| {
        let rows = stage.rows(cx).into_iter();
        rows.map(|row| (row.name, row.accounts)).collect::<Vec<_>>()
    });
    assert_eq!(
        counts,
        [("default", 0), ("side", 1), ("work", 2)].map(|(n, c)| (n.to_owned(), c))
    );
    no_saves(&[&shown], cx);
}

/// Moving an account (D242) with keys: `m` in the account manager asks for
/// the profile, one that is not the one it is in; the account's panels
/// close, no profile starts or stops until it has ended, and only then does
/// it count as the other profile's.
#[gpui::test]
fn an_account_moves_to_another_profile_with_keys(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let (stays, moves) = (Actor::new(false), Actor::new(true));
    let (ws, _) = connected(&stage, cx, "default", &[&stays, &moves]);
    ws.update_in(cx, |ws, window, cx| {
        let beside = OpenKind::Beside(
            kyubi_core::layout::Axis::Horizontal,
            kyubi_core::layout::Side::After,
        );
        for (account, kind) in [(0, OpenKind::Target), (1, beside)] {
            ws.open_room(account, RoomKey(1), kind, window, cx);
        }
    });
    dispatch(cx, crate::actions::OpenAccountManager);
    cx.simulate_keystrokes("j j m");
    assert_eq!(asks(&stage, cx), Some("move_to"));
    // Neither renames nor disconnects anything here.
    cx.simulate_keystrokes("ctrl-d f2");
    assert_eq!(asks(&stage, cx), Some("move_to"));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(asks(&stage, cx), None);
    assert_eq!((stays.stops(), moves.stops()), (0, 1));
    assert_eq!(in_window(&stage, cx).as_deref(), Some("default"));
    ws.read_with(cx, |ws, _| {
        assert_eq!(ws.live_accounts(), [0]);
        let of = |account| {
            let panels = ws.layout.panels().into_iter();
            panels
                .filter(|p| matches!(ws.panel_kind(*p), PanelKind::Timeline(a, _) if a == account))
                .count()
        };
        assert_eq!((of(0), of(1)), (1, 0), "its panels closed, the other's not");
    });

    let refused = "Refused: an account is still being moved";
    dispatch(
        cx,
        profile::Switch {
            name: "work".into(),
            disconnect: Vec::new(),
        },
    );
    assert_eq!(status(&ws, cx), refused);
    dispatch(cx, profile::Unload::default());
    assert_eq!(status(&ws, cx), refused);
    assert_eq!(stays.stops(), 0);

    moves.end();
    cx.run_until_parked();
    assert_eq!(
        status(&ws, cx),
        "Moved to Work. It connects when that profile does"
    );
    let counts = stage.read_with(cx, |stage, cx| {
        let rows = stage.rows(cx).into_iter();
        rows.map(|row| (row.name, row.accounts)).collect::<Vec<_>>()
    });
    assert_eq!(counts.last(), Some(&("work".to_owned(), 1)));
    no_saves(&[&ws], cx);
}

/// Moving an account with the mouse, to a profile made for it: the menu of
/// the account on the rail, then "New profile" and its name. The window
/// stays where it is.
#[gpui::test]
fn an_account_moves_to_a_new_profile_with_the_mouse(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (stage, cx) = staged(cx, &config, None);
    let actor = Actor::new(false);
    let (ws, _) = connected(&stage, cx, "default", &[&Actor::new(false), &actor]);
    ws.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let account = drawn(cx, "kyubi.panel.navigator.", ".account.2");
    right_click(cx, account);
    let entry = drawn(cx, "kyubi.menu.item.", ".move");
    click(cx, entry);
    assert_eq!(asks(&stage, cx), Some("move_to"));
    let new = drawn(cx, "kyubi.switcher.new", "");
    click(cx, new);
    assert_eq!(asks(&stage, cx), Some("new_for"));
    cx.simulate_keystrokes("escape");
    assert_eq!(asks(&stage, cx), Some("move_to"), "back to the list");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("Side");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(asks(&stage, cx), None);
    assert_eq!(actor.stops(), 1);
    assert_eq!(in_window(&stage, cx).as_deref(), Some("default"));
    assert_eq!(state(&stage, cx, "side"), ProfileState::Inactive);
    assert!(config.read("profiles/side/settings.jsonc").contains("Side"));

    // There is no second such account, and none that moves to where it is.
    dispatch(
        cx,
        profile::MoveAccount {
            account: Some(2),
            to: Some("side".into()),
            new: None,
        },
    );
    assert_eq!(status(&ws, cx), "Refused: there is no such account");
    dispatch(
        cx,
        profile::MoveAccount {
            account: Some(1),
            to: Some("default".into()),
            new: None,
        },
    );
    assert!(status(&ws, cx).starts_with("Refused: the account is in that profile"));
    assert_eq!(actor.stops(), 1);
    no_saves(&[&ws], cx);
}

/// A profile whose last account left browses the one that comes to it next,
/// and not the empty slot of the one that is gone (B191).
#[gpui::test]
fn the_navigator_leaves_an_account_that_is_gone(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let (ws, _) = connected(&stage, cx, "default", &[&Actor::new(false)]);
    dispatch(
        cx,
        profile::MoveAccount {
            account: Some(1),
            to: Some("work".into()),
            new: None,
        },
    );
    ws.update(cx, |ws, cx| {
        assert_eq!(ws.live_accounts(), [] as [usize; 0]);
        ws.accounts.push(model(Actor::new(false), 1));
        let ((rows_tx, rows), (read_tx, read)) = (
            tokio::sync::oneshot::channel(),
            tokio::sync::oneshot::channel(),
        );
        let _sent = rows_tx.send(Vec::new());
        let _sent = read_tx.send(Vec::new());
        ws.take_listing(Listing { rows, read }, None, cx);
    });
    cx.run_until_parked();
    ws.read_with(cx, |ws, _| assert_eq!(ws.nav.account, 1));
    no_saves(&[&ws], cx);
}

/// An account that moves keeps its own settings, in the profile it moves to
/// and before any restart (B192); and what its actor still says while it
/// ends touches neither the slot it left nor the window (B194).
#[gpui::test]
fn a_moving_account_keeps_its_settings_and_leaves_nothing(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let actor = Actor::new(true);
    let acct = actor.acct().to_string();
    config.write(
        &format!("accounts/{acct}/settings.jsonc"),
        r#"{ "network.direct.ipv4_only": true }"#,
    );
    let (stage, cx) = staged(cx, &config, None);
    let (ws, _) = connected(&stage, cx, "default", &[&actor]);
    let ipv4_only = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let settings = &cx.global::<SettingsGlobal>().0;
            let stack = settings
                .stack(&Context::Account {
                    account: &acct,
                    place: Place::Account,
                })
                .expect("the account is known");
            let direct = stack
                .group::<kyubi_settings::groups::NetworkDirect>()
                .expect("the setting resolves");
            direct.ipv4_only
        })
    };
    cx.update(|_, cx| {
        cx.update_global::<SettingsGlobal, _>(|settings, _| {
            settings.0.set_account(
                &acct,
                AccountInfo {
                    profile: "default".into(),
                    network: NetworkPolicy::Direct,
                },
            );
        });
    });
    assert!(ipv4_only(cx));
    dispatch(
        cx,
        profile::MoveAccount {
            account: Some(1),
            to: Some("work".into()),
            new: None,
        },
    );
    ws.update(cx, |ws, cx| {
        ws.account_event(
            0,
            AccountEvent::Rooms(vec![VectorDiff::Remove { index: 3 }]),
            cx,
        );
    });
    assert!(ipv4_only(cx), "on its way");
    actor.end();
    cx.run_until_parked();
    assert!(ipv4_only(cx), "in its new profile");
    no_saves(&[&ws], cx);
}

/// `network.require_tor` turned on in a profile's file stops that profile's
/// accounts at once, though another profile has the window, and no account
/// of the other. The profile shown says nothing of it (D322).
#[gpui::test]
fn requiring_tor_in_a_profile_behind_stops_its_accounts_alone(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let (behind, shown) = (Actor::new(false), Actor::new(false));
    let (work, _) = connected(&stage, cx, "work", &[&behind]);
    let (home, _) = connected(&stage, cx, "default", &[&shown]);
    let before = status(&home, cx);
    let turn = |on: bool, cx: &mut VisualTestContext| {
        config.write(
            "profiles/work/settings.jsonc",
            &format!(r#"{{ "network.require_tor": {on} }}"#),
        );
        let mut settings = config.load();
        for (actor, profile) in [(&behind, "work"), (&shown, "default")] {
            settings.set_account(
                &actor.acct().to_string(),
                AccountInfo {
                    profile: profile.into(),
                    network: NetworkPolicy::Direct,
                },
            );
        }
        cx.update(|_, cx| cx.set_global(SettingsGlobal(settings)));
        cx.run_until_parked();
        (behind.stops(), shown.stops())
    };
    assert_eq!(turn(false, cx), (0, 0));
    assert_eq!(turn(true, cx), (1, 0));
    assert_eq!(status(&home, cx), before);
    assert_eq!(status(&work, cx), super::require_tor::TOR_DISCONNECTED);
    assert_eq!(in_window(&stage, cx).as_deref(), Some("default"));
}

/// So does the setting saved in a file by hand, in the same turn as the look
/// that finds it, and what else the file changed is told beside it. A file
/// that cannot be read stops nobody (D533).
#[gpui::test]
fn requiring_tor_in_a_saved_file_stops_its_accounts_alone(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let (behind, shown) = (Actor::new(false), Actor::new(false));
    let (work, _) = connected(&stage, cx, "work", &[&behind]);
    let (_home, _) = connected(&stage, cx, "default", &[&shown]);
    cx.update(|_, cx| {
        let mut settings = config.load();
        for (actor, profile) in [(&behind, "work"), (&shown, "default")] {
            settings.set_account(
                &actor.acct().to_string(),
                AccountInfo {
                    profile: profile.into(),
                    network: NetworkPolicy::Direct,
                },
            );
        }
        cx.set_global(SettingsGlobal(settings));
    });
    cx.run_until_parked();
    let saved = |text: &str, cx: &mut VisualTestContext| {
        config.write("profiles/work/settings.jsonc", text);
        cx.update(|_, cx| crate::live_files::look_again(cx));
        (behind.stops(), shown.stops())
    };
    assert_eq!(saved(r#"{ "network.require_tor": "#, cx), (0, 0));
    let on = r#"{ "network.require_tor": true, "log.filter": 5 }"#;
    assert_eq!(saved(on, cx), (1, 0));
    cx.run_until_parked();
    let said = status(&work, cx);
    assert!(
        said.starts_with(super::require_tor::TOR_DISCONNECTED),
        "{said}"
    );
    assert!(said.contains("has a mistake in log.filter"), "{said}");
}

/// The layouts of the profile an account leaves keep its panels until it has
/// moved, since a move that fails brings it back (D480).
#[gpui::test]
fn a_kept_layout_loses_an_account_once_it_has_moved(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (stage, cx) = staged(cx, &config, None);
    let actor = Actor::new(true);
    let (ws, _) = connected(&stage, cx, "default", &[&actor]);
    let acct = actor.acct().to_string();
    let layouts = serde_json::json!([{ "name": "a", "owners": [acct] }]);
    ws.update(cx, |ws, _| {
        ws.session.layouts = serde_json::from_value(layouts.clone()).expect("a list");
    });
    let kept = |cx: &mut VisualTestContext| {
        ws.read_with(cx, |ws, _| {
            serde_json::to_value(&ws.session.layouts).expect("written")
        })
    };
    dispatch(
        cx,
        profile::MoveAccount {
            account: Some(1),
            to: None,
            new: Some("Side".into()),
        },
    );
    assert_eq!(kept(cx), layouts, "on its way");
    stage.update(cx, |stage, cx| {
        stage.end_move(actor.acct(), "default", false, cx);
    });
    assert_eq!(kept(cx), layouts, "it did not move");
    actor.end();
    cx.run_until_parked();
    assert_eq!(kept(cx), serde_json::json!([{ "name": "a" }]));
}

/// A move that failed says so as a failure, which stands until it is
/// dismissed and which the automation endpoint reports; one that went well
/// is neither a failure nor a refusal.
#[gpui::test]
fn a_failed_move_is_told_as_a_failure(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (stage, cx) = staged(cx, &config, None);
    let actor = Actor::new(false);
    let (ws, _) = connected(&stage, cx, "default", &[&actor]);
    let mut told = |ok: bool| {
        stage.update(cx, |stage, cx| {
            stage.end_move(actor.acct(), "default", ok, cx);
        });
        ws.read_with(cx, |ws, _| ws.action_answer().answer)
    };
    assert_eq!(told(false), DoAnswer::Failed);
    assert_eq!(told(true), DoAnswer::Dispatched);
}

/// Moving an account to a new profile while something is being sent asks
/// first, makes no profile for the first ask, and does not answer for a
/// disconnect; an answer that comes much later is no answer.
#[gpui::test]
fn a_move_asks_while_something_is_sent(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (stage, cx) = staged(cx, &config, None);
    let actor = Actor::new(false);
    let (ws, _) = connected(&stage, cx, "default", &[&actor]);
    actor.sending.store(1, Ordering::Relaxed);
    let to_new = || profile::MoveAccount {
        account: Some(1),
        to: None,
        new: Some("Side".into()),
    };
    dispatch(cx, to_new());
    assert!(status(&ws, cx).contains("still sending"));
    assert_eq!(profiles(&stage, cx).len(), 1, "none is made yet");
    dispatch(cx, profile::Unload::default());
    assert_eq!(in_window(&stage, cx).as_deref(), Some("default"));
    dispatch(cx, to_new());
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(60));
    dispatch(cx, to_new());
    assert_eq!(actor.stops(), 0, "too late to be the answer");
    dispatch(cx, to_new());
    assert_eq!(actor.stops(), 1);
    assert_eq!(state(&stage, cx, "side"), ProfileState::Inactive);
    no_saves(&[&ws], cx);
}

/// Switching on before a frame was drawn keeps the window hidden from
/// capture: what is on screen is still the excluded profile's (B196).
#[gpui::test]
fn a_quick_second_switch_keeps_the_window_hidden(cx: &mut TestAppContext) {
    let config = Config::new(&[
        ("secret", r#"{ "privacy.screen_capture.exclude": true }"#),
        ("work", r#"{ "privacy.screen_capture.exclude": false }"#),
        ("home", r#"{ "privacy.screen_capture.exclude": false }"#),
    ]);
    let (stage, cx) = staged(cx, &config, None);
    let mut seen = Vec::new();
    for name in ["work", "home", "secret"] {
        seen.push(show(&stage, cx, name));
    }
    stage.update_in(cx, |stage, window, cx| {
        stage.show("work", window, cx);
        assert!(stage.hides());
        stage.show("home", window, cx);
        assert!(stage.hides(), "no frame has been drawn since");
    });
    // A settings file saved meanwhile lets nothing go.
    let open = r#"{ "privacy.screen_capture.exclude": false, "log.filter": "debug" }"#;
    config.write("profiles/home/settings.jsonc", open);
    cx.update(|_, cx| crate::live_files::look_again(cx));
    cx.run_until_parked();
    assert!(stage.read_with(cx, |stage, _| stage.hides()));
    assert_eq!(crate::capture::last_asked(), Some(true));
    no_saves(&seen.iter().collect::<Vec<_>>(), cx);
}

/// Says in `workspace`'s line what a call that did `call` after `read` leads
/// to, as on a platform that hides windows, and gives the notice.
fn captured(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    read: CaptureRead,
    call: CaptureCall,
) -> Option<String> {
    workspace.update(cx, |ws, cx| {
        ws.say_capture(read, call, cx);
        ws.notice.as_deref().map(str::to_owned)
    })
}

/// B60: a failed read or a failed call says what happened and gives no advice
/// to change the setting; what the call before said is gone, and any other
/// notice stays. The first-hidden notice comes with the first good read.
#[gpui::test]
fn the_status_line_says_what_the_capture_call_did(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let ws = show(&stage, cx, "work");
    ws.update(cx, |ws, _| ws.notice = Some("Joined".into()));
    let hidden = "The screen-capture setting could not be read; the window stays hidden from \
                  capture. Joined";
    let mut said = |read, call| captured(&ws, cx, read, call).unwrap_or_default();
    let good = CaptureRead::Value(true);
    for _again in 0..2 {
        assert_eq!(said(CaptureRead::Failed, CaptureCall::Excluded), hidden);
    }
    assert_eq!(
        said(CaptureRead::Failed, CaptureCall::Unsupported),
        "The screen-capture setting could not be read. Joined"
    );
    assert_eq!(
        said(CaptureRead::Failed, CaptureCall::Failed { hide: true }),
        "The screen-capture setting could not be read. The window could not be hidden from \
         screen capture and may be open to it. Joined"
    );
    assert_eq!(
        said(
            CaptureRead::Value(false),
            CaptureCall::Failed { hide: false }
        ),
        "The window could not be opened to screen capture and may still be hidden from it. Joined"
    );
    for _again in 0..2 {
        let first = format!("Joined {NOTICE}");
        assert_eq!(said(good, CaptureCall::Excluded), first);
    }
    assert_eq!(
        said(CaptureRead::Value(false), CaptureCall::Shown),
        "Joined"
    );
    assert_eq!(said(good, CaptureCall::Excluded), "Joined", "once");
    no_saves(&[&ws], cx);
}

/// B471: a first-hidden notice that still stands when its profile leaves the
/// window goes to the next one that is hidden; one that was dismissed does
/// not come back.
#[gpui::test]
fn the_first_hidden_notice_goes_with_the_window(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}"), ("home", "{}")]);
    let (stage, cx) = staged(cx, &config, None);
    let first = Some(NOTICE.to_owned());
    let hide = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| {
        captured(ws, cx, CaptureRead::Value(true), CaptureCall::Excluded)
    };
    let resting = stage.read_with(cx, |stage, _| stage.workspace().clone());
    assert_eq!(hide(&resting, cx), first);
    let work = show(&stage, cx, "work");
    assert_eq!(resting.read_with(cx, |ws, _| ws.notice.clone()), None);
    assert_eq!(hide(&work, cx), first, "nobody could read the other");
    work.update(cx, Workspace::dismiss_message);
    let home = show(&stage, cx, "home");
    assert_eq!(hide(&home, cx), None, "it was read");
    no_saves(&[&work, &home], cx);
}

/// D147, B60: a value that stands in for one that could not be read is a
/// failed read, and one from a file that was read is not, whatever else could
/// not be read.
#[gpui::test]
fn a_damaged_file_is_a_failed_read_of_the_capture_setting(cx: &mut TestAppContext) {
    let config = Config::new(&[
        ("damaged", "{"),
        ("open", r#"{ "privacy.screen_capture.exclude": false }"#),
    ]);
    let (stage, cx) = staged(cx, &config, None);
    let read = |cx: &mut VisualTestContext, name: &str| {
        let ws = show(&stage, cx, name);
        ws.read_with(cx, Workspace::capture_read)
    };
    assert_eq!(read(cx, "damaged"), CaptureRead::Failed);
    assert_eq!(read(cx, "open"), CaptureRead::Value(false));
}
