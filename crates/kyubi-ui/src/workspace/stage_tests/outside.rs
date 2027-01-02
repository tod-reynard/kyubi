// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the question about a link from outside Kyubi
//! (`stage/outside.rs`, D711): nothing is asked of an account before the
//! answer, only the chosen account is asked, a key or a click within a second
//! does nothing, the keys stay where somebody writes, a link waits behind the
//! passphrase, and the card says nothing of the link but on itself.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::px;
use kyubi_core::choose_profile::Brought;
use kyubi_core::outside_link::{OutsideLink, from_outside};
use kyubi_core::storage::SecretStore;
use kyubi_matrix::account::links::{LinkCommand, LinkTarget};
use kyubi_matrix::account::rows::UserKey;
use tokio::sync::mpsc;

use super::*;
use crate::actions::link_question;
use crate::at_rest::KeysGlobal;
use crate::at_rest::actions::UseKeyring;
use crate::take_brought;
use crate::workspace::link_actions::FromOutside;

const ROOM: &str = "matrix:r/tea:example.org";
const PERSON: &str = "matrix:u/mika:example.org";
const SETTING: &str = "kyubi://settings/appearance.colours.contrast";

/// What a [`Follower`] was asked: each link, and whether it was confirmed.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Did {
    Open(String, bool),
    Person(String),
}

/// An account that is in no room a link names until a join is confirmed.
struct Follower {
    acct: AcctId,
    joined: bool,
    did: Mutex<Vec<Did>>,
}

impl Follower {
    fn new(joined: bool) -> Arc<Self> {
        Arc::new(Self {
            acct: AcctId::new_random(),
            joined,
            did: Mutex::default(),
        })
    }

    fn did(&self) -> Vec<Did> {
        self.did.lock().expect("one thread").clone()
    }

    fn does(&self, did: Did) {
        self.did.lock().expect("one thread").push(did);
    }
}

impl AccountHandle for Follower {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        match command {
            Command::Links(LinkCommand::Open {
                href,
                confirmed,
                done,
                ..
            }) => {
                self.does(Did::Open(href, confirmed));
                let _gone = done.send(Ok(if self.joined || confirmed {
                    LinkTarget::Room {
                        room: RoomKey(2),
                        event: None,
                    }
                } else {
                    LinkTarget::AskJoin
                }));
            }
            Command::Links(LinkCommand::Person { href, done }) => {
                self.does(Did::Person(href));
                let _gone = done.send(Ok(UserKey(7)));
            }
            Command::Stop { done } => {
                let _gone = done.send(());
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

fn link(text: &str) -> OutsideLink {
    from_outside(text.as_bytes()).expect("a link")
}

/// The default profile with an account of each handle, its first room open.
fn window_of<'a>(
    cx: &'a mut TestAppContext,
    config: &Config,
    accounts: &[&Arc<Follower>],
) -> (Entity<Stage>, Entity<Workspace>, &'a mut VisualTestContext) {
    let (stage, cx) = staged(cx, config, None);
    let ws = follow(&stage, cx, "default", accounts);
    (stage, ws, cx)
}

fn follow(
    stage: &Entity<Stage>,
    cx: &mut VisualTestContext,
    name: &str,
    accounts: &[&Arc<Follower>],
) -> Entity<Workspace> {
    let handles = accounts.iter().map(|account| {
        let account: Arc<dyn AccountHandle> = Arc::<Follower>::clone(account);
        account
    });
    let (ws, _) = connect(stage, cx, name, handles.collect());
    ws.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    ws
}

fn give(cx: &mut VisualTestContext, uri: &str) {
    dispatch(cx, FromOutside { uri: uri.into() });
}

/// What the card asks, how many answers it has and which is chosen.
fn card(
    stage: &Entity<Stage>,
    cx: &mut VisualTestContext,
) -> Option<(&'static str, usize, Option<usize>)> {
    stage.read_with(cx, Stage::link_question)
}

fn wait(cx: &mut VisualTestContext, ms: u64) {
    cx.executor().advance_clock(Duration::from_millis(ms));
    cx.run_until_parked();
}

/// Presses the button at `at`, counted from 1.
fn press(cx: &mut VisualTestContext, at: usize) {
    let button = drawn(cx, &format!("kyubi.link_question.answer.{at}"), "");
    click(cx, button);
    cx.run_until_parked();
}

/// With the mouse, in the active window: no account hears of the link before
/// the answer, the keys stay where they are, a click that comes too early
/// starts the second again, and the chosen account alone is asked.
#[gpui::test]
fn only_the_chosen_account_hears_of_a_link(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (first, second) = (Follower::new(true), Follower::new(true));
    let (stage, ws, cx) = window_of(cx, &config, &[&first, &second]);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let had = cx.update(|window, cx| window.focused(cx));
    give(cx, ROOM);
    assert_eq!(card(&stage, cx), Some(("matrix", 3, None)));
    assert_eq!(cx.update(|window, cx| window.focused(cx)), had);

    wait(cx, 900);
    press(cx, 2);
    wait(cx, 900);
    press(cx, 2);
    assert_eq!(card(&stage, cx), Some(("matrix", 3, None)), "too early");
    assert!(cx.debug_bounds("link-question-note").is_some());
    assert_eq!((first.did(), second.did()), (vec![], vec![]));

    wait(cx, 1000);
    press(cx, 2);
    assert_eq!(card(&stage, cx), None);
    assert_eq!(first.did(), [], "it learns nothing");
    assert_eq!(second.did(), [Did::Open(ROOM.into(), false)]);
    let shows = ws.read_with(cx, |ws, _| ws.panel_kind(ws.layout.focused_panel()));
    assert_eq!(shows, PanelKind::Timeline(1, RoomKey(2)));
}

/// With keys, in a window that was behind another program's: the card has
/// the keys, `enter` alone opens nothing, and a room that is not joined asks
/// again before anything is sent for it.
#[gpui::test]
fn the_keys_open_a_link_and_join_its_room(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let account = Follower::new(false);
    let (stage, ws, cx) = window_of(cx, &config, &[&account]);
    let had = cx.update(|window, cx| window.focused(cx));
    cx.deactivate_window();
    give(cx, ROOM);
    assert_ne!(cx.update(|window, cx| window.focused(cx)), had);
    wait(cx, 1000);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(card(&stage, cx), Some(("matrix", 2, None)));
    assert_eq!(account.did(), []);
    assert!(status(&ws, cx).contains("choose an answer"));

    cx.simulate_keystrokes("tab");
    assert_eq!(card(&stage, cx), Some(("matrix", 2, Some(0))));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(account.did(), [Did::Open(ROOM.into(), false)]);
    assert_eq!(card(&stage, cx), Some(("join", 2, None)));

    cx.simulate_keystrokes("tab enter");
    cx.run_until_parked();
    assert_eq!(account.did().len(), 1, "too early");
    wait(cx, 1000);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(account.did()[1], Did::Open(ROOM.into(), true));
    assert_eq!(card(&stage, cx), None);
    let shows = ws.read_with(cx, |ws, _| ws.panel_kind(ws.layout.focused_panel()));
    assert_eq!(shows, PanelKind::Timeline(0, RoomKey(2)));
    let panel = ws.update_in(cx, |ws, window, _| ws.read_list_keys(window).is_some());
    let composer = cx.update(|window, cx| window.focused(cx)).is_some();
    assert!(panel || composer, "the room has the keys");
}

/// `escape` opens nothing, and the keys go back to where they were.
#[gpui::test]
fn escape_opens_nothing_and_gives_the_keys_back(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let account = Follower::new(true);
    let (stage, _ws, cx) = window_of(cx, &config, &[&account]);
    let had = cx.update(|window, cx| window.focused(cx));
    give(cx, ROOM);
    dispatch(cx, link_question::GoTo);
    assert_ne!(cx.update(|window, cx| window.focused(cx)), had);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(card(&stage, cx).is_some(), "too early");
    wait(cx, 1000);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(card(&stage, cx), None);
    assert_eq!(cx.update(|window, cx| window.focused(cx)), had);
    assert_eq!(account.did(), []);
}

/// A link to a person shows them, in the chosen account's view.
#[gpui::test]
fn a_link_to_a_person_shows_them(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let account = Follower::new(true);
    let (_stage, ws, cx) = window_of(cx, &config, &[&account]);
    give(cx, PERSON);
    wait(cx, 1000);
    press(cx, 1);
    assert_eq!(account.did(), [Did::Person(PERSON.into())]);
    let shows = ws.read_with(cx, |ws, _| ws.panel_kind(ws.layout.focused_panel()));
    assert!(
        matches!(shows, PanelKind::Person(0, who) if who.user == UserKey(7) && who.room == RoomKey(1)),
        "{shows:?}"
    );
}

/// A link to a setting names it by its title and shows it, and no account is
/// asked. One to a setting there is not has nothing to press but no.
#[gpui::test]
fn a_link_to_a_setting_shows_it(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let account = Follower::new(true);
    let (stage, ws, cx) = window_of(cx, &config, &[&account]);
    give(cx, "kyubi://settings/no.such.setting");
    assert_eq!(card(&stage, cx), Some(("setting", 1, None)));
    give(cx, SETTING);
    assert_eq!(card(&stage, cx), Some(("setting", 2, None)));
    let settings = |ws: &Workspace| {
        matches!(
            ws.panel_kind(ws.layout.focused_panel()),
            PanelKind::Settings(_)
        )
    };
    assert!(!ws.read_with(cx, |ws, _| settings(ws)));
    wait(cx, 1000);
    press(cx, 1);
    assert!(ws.read_with(cx, |ws, _| settings(ws)));
    assert_eq!(account.did(), []);
}

/// What is no link from outside asks nothing, and a link that this version
/// does not know leaves the question that waits.
#[gpui::test]
fn what_kyubi_does_not_take_asks_nothing(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let account = Follower::new(true);
    let (stage, ws, cx) = window_of(cx, &config, &[&account]);
    for uri in [
        "https://matrix.to/#/#tea:example.org",
        "file:///etc/hosts",
        "matrix:r/tea:example.org\n",
        "",
    ] {
        give(cx, uri);
        assert_eq!(card(&stage, cx), None, "{uri}");
        assert!(status(&ws, cx).starts_with("Refused"));
    }
    give(cx, ROOM);
    give(cx, "kyubi://later/something");
    assert_eq!(card(&stage, cx), Some(("matrix", 2, None)));
}

/// The question about a join is as careful as the first: a link that comes
/// while it waits starts its second again, whatever becomes of that link, and
/// an account that is not in the window is not asked about.
#[gpui::test]
fn a_join_waits_for_a_second_of_its_own(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let account = Follower::new(false);
    let (stage, _ws, cx) = window_of(cx, &config, &[&account]);
    give(cx, ROOM);
    wait(cx, 1000);
    press(cx, 1);
    assert_eq!(card(&stage, cx), Some(("join", 2, None)));
    wait(cx, 1000);
    give(cx, "kyubi://later/something");
    press(cx, 1);
    assert_eq!(account.did().len(), 1, "too early");
    wait(cx, 1000);
    press(cx, 2);
    assert_eq!(card(&stage, cx), None);

    let ask = |acct, cx: &mut VisualTestContext| {
        stage.update_in(cx, |stage, window, cx| {
            stage.ask_join_from_outside(acct, ROOM.into(), true, window, cx);
        });
        card(&stage, cx)
    };
    assert_eq!(ask(AcctId::new_random(), cx), None);
    assert_eq!(ask(account.acct, cx), Some(("join", 2, None)));
}

/// With many accounts in a low window the link can still be read, "Don't
/// open" is seen, and the keys bring every account's button into view.
#[gpui::test]
fn a_low_window_shows_the_link_and_the_way_out(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let accounts: Vec<_> = (0..12).map(|_| Follower::new(true)).collect();
    let all: Vec<&Arc<Follower>> = accounts.iter().collect();
    let (stage, _ws, cx) = window_of(cx, &config, &all);
    let (width, height) = (px(480.), px(420.));
    cx.simulate_resize(gpui::size(width, height));
    give(cx, &format!("{ROOM}?x={}", "x".repeat(3000)));
    cx.run_until_parked();
    assert_eq!(card(&stage, cx), Some(("matrix", 13, None)));
    let bounds = |cx: &mut VisualTestContext, what: &'static str| {
        cx.debug_bounds(what)
            .unwrap_or_else(|| panic!("{what} is drawn"))
    };
    let whole = bounds(cx, "link-question");
    assert!(
        whole.top() >= px(0.) && whole.bottom() <= height,
        "{whole:?}"
    );
    let link = bounds(cx, "link-question-link");
    let list = bounds(cx, "link-question-answers");
    let no = bounds(cx, "link-question-12");
    assert!(link.size.height >= px(60.), "{link:?}");
    assert!(link.bottom() <= list.top() && list.bottom() <= no.top());
    assert!(no.bottom() <= whole.bottom(), "{no:?} in {whole:?}");

    dispatch(cx, link_question::GoTo);
    for _ in 0..12 {
        cx.simulate_keystrokes("tab");
    }
    cx.run_until_parked();
    assert_eq!(card(&stage, cx), Some(("matrix", 13, Some(11))));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let last = bounds(cx, "link-question-11");
    let list = bounds(cx, "link-question-answers");
    assert!(
        last.top() >= list.top() && last.bottom() <= list.bottom() + px(1.),
        "{last:?} in {list:?}"
    );
}

/// The buttons are the accounts of the profile in the window. Another profile
/// starts the second again, and its accounts alone can open the link.
#[gpui::test]
fn another_profile_has_other_buttons(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (home, work) = (Follower::new(true), Follower::new(true));
    let (stage, _ws, cx) = window_of(cx, &config, &[&home]);
    give(cx, ROOM);
    wait(cx, 1000);
    let (_work, _) = connect(
        &stage,
        cx,
        "work",
        vec![
            Arc::<Follower>::clone(&work) as _,
            Arc::<Follower>::clone(&home) as _,
        ],
    );
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    // The test hands the accounts over without saying so.
    stage.update_in(cx, |stage, window, cx| {
        stage.workspace().update(cx, |_, cx| cx.notify());
        window.refresh();
    });
    cx.run_until_parked();
    assert_eq!(card(&stage, cx), Some(("matrix", 3, None)));
    press(cx, 1);
    assert_eq!(work.did(), [], "too early");
    wait(cx, 1000);
    press(cx, 1);
    assert_eq!(work.did(), [Did::Open(ROOM.into(), false)]);
    assert_eq!(home.did(), []);
}

/// Links that arrive before the window does wait, the newest alone, and the
/// way in closes as Kyubi quits.
#[gpui::test]
fn a_link_waits_until_kyubi_is_unlocked(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let (given, more) = mpsc::channel(4);
    cx.update(|cx| take_brought(Some(Brought::Link(link(SETTING))), more, cx));
    given
        .try_send(Brought::Link(link(ROOM)))
        .expect("it is taken");
    cx.run_until_parked();

    let account = Follower::new(true);
    let (stage, _ws, cx) = window_of(cx, &config, &[&account]);
    assert_eq!(card(&stage, cx), Some(("matrix", 2, None)));
    given
        .try_send(Brought::Link(link(SETTING)))
        .expect("it is taken");
    cx.run_until_parked();
    assert_eq!(card(&stage, cx), Some(("setting", 2, None)));

    stage.update_in(cx, Stage::quit);
    cx.run_until_parked();
    assert!(
        given.try_send(Brought::Link(link(ROOM))).is_err(),
        "nobody takes it"
    );
}

/// The wish to choose a profile, from the menu of the taskbar's icon (D1340):
/// the list comes up over the profile that is shown, and nothing is connected
/// or disconnected. A list that is open stays, with what was typed, and so
/// does a question of the switcher's.
#[gpui::test]
fn the_list_of_profiles_comes_up_when_asked_for(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (given, more) = mpsc::channel(4);
    cx.update(|cx| take_brought(None, more, cx));
    let account = Follower::new(true);
    let (stage, _ws, cx) = window_of(cx, &config, &[&account]);
    let wish = |cx: &mut VisualTestContext| {
        given.try_send(Brought::Profiles).expect("it is taken");
        cx.run_until_parked();
    };
    assert_eq!(asks(&stage, cx), None);

    wish(cx);
    assert_eq!(asks(&stage, cx), Some("profile"));
    assert_eq!(in_window(&stage, cx).as_deref(), Some("default"));
    assert_eq!(state(&stage, cx, "work"), ProfileState::Inactive);

    // A key that toggles the list would close it now.
    cx.simulate_input("wor");
    wish(cx);
    assert_eq!(asks(&stage, cx), Some("profile"));
    cx.simulate_keystrokes("f2");
    assert_eq!(
        asks(&stage, cx),
        Some("label"),
        "the row that was typed for"
    );
    wish(cx);
    assert_eq!(asks(&stage, cx), Some("label"));

    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes("escape");
    dispatch(cx, profile::Choose);
    assert_eq!(asks(&stage, cx), Some("profile"), "the action is the same");

    stage.update_in(cx, Stage::quit);
    cx.run_until_parked();
    assert!(
        given.try_send(Brought::Profiles).is_err(),
        "nobody takes it"
    );
}

/// D1340: a wish that comes before the profiles' window does has the launch
/// ask, whatever the command line and the setting say, and is over then.
#[gpui::test]
fn a_wish_before_the_window_connects_nothing(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    cx.update(|cx| cx.set_global(SettingsGlobal(config.load())));
    let (given, more) = mpsc::channel(4);
    cx.update(|cx| {
        take_brought(Some(Brought::Profiles), more, cx);
        assert_eq!(crate::stage::launch(Some("work"), None, cx), None);
        let next = crate::stage::launch(Some("work"), None, cx);
        assert_eq!(next.as_deref(), Some("work"), "once");
    });
    given.try_send(Brought::Profiles).expect("it is taken");
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(crate::stage::launch(None, None, cx), None);
        let next = crate::stage::launch(None, None, cx);
        assert_eq!(next.as_deref(), Some("default"));
    });
}

/// D1340: where Kyubi starts again before anybody has chosen a profile from
/// the list it was asked for, as a lock does, the next one begins at the list
/// too. It would connect the profile shown last otherwise.
#[gpui::test]
fn a_lock_before_the_choice_leads_back_to_the_list(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let at_list: Rc<RefCell<Vec<bool>>> = Rc::default();
    let note = Rc::clone(&at_list);
    let (_given, more) = mpsc::channel(4);
    cx.update(|cx| {
        cx.set_global(KeysGlobal {
            store: SecretStore::Passphrase,
            // No process starts, so this Kyubi stays.
            restart: Rc::new(move |_, choose| {
                note.borrow_mut().push(choose);
                Err(std::io::Error::other("no process"))
            }),
        });
        cx.set_global(SettingsGlobal(config.load()));
        take_brought(Some(Brought::Profiles), more, cx);
        assert_eq!(crate::stage::launch(None, None, cx), None);
    });
    let (stage, cx) = staged(cx, &config, None);
    dispatch(cx, UseKeyring);
    cx.simulate_input("work");
    cx.simulate_keystrokes("enter");
    assert_eq!(in_window(&stage, cx).as_deref(), Some("work"));
    dispatch(cx, UseKeyring);
    assert_eq!(*at_list.borrow(), [true, false]);
}

/// D1340: a wish that Kyubi took while it was still starting, and that nobody
/// has looked at yet, is in time. The start holds the thread from the launch
/// on, and the one who wished was told that Kyubi has it. Whether it comes
/// before the launch or after, no profile connects.
#[gpui::test]
fn a_wish_during_the_start_connects_nothing(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::keymap::bind_preset(cx, KeymapPreset::Kyubi);
        cx.set_global(SettingsGlobal(config.load()));
    });
    for wished in [None, Some("before"), Some("after")] {
        let (given, more) = mpsc::channel(4);
        let opening = cx.update(|cx| {
            take_brought(None, more, cx);
            let wish = || given.try_send(Brought::Profiles).expect("it is taken");
            if wished == Some("before") {
                wish();
            }
            let opening = crate::open_main_window(cx, crate::WindowPresence::Shown, None);
            if wished == Some("after") {
                wish();
            }
            opening
        });
        let (window, stage) = cx
            .foreground_executor()
            .block_test(opening)
            .expect("a window");
        cx.run_until_parked();
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        let (shows, asked) = match wished {
            None => (Some("default"), None),
            Some(_) => (None, Some("profile")),
        };
        assert_eq!(in_window(&stage, &mut cx).as_deref(), shows, "{wished:?}");
        assert_eq!(asks(&stage, &mut cx), asked, "{wished:?}");
        let waits = stage.read_with(&cx, Stage::awaits_choice);
        assert_eq!(waits, wished.is_some());
    }
}

/// D1340: asked for the list while no profile is connected, a Kyubi that runs
/// comes back to the list after a lock; while one is, to that one.
#[gpui::test]
fn a_wish_with_no_profile_connected_outlives_a_lock(cx: &mut TestAppContext) {
    let config = Config::new(&[("work", "{}")]);
    let (given, more) = mpsc::channel(4);
    cx.update(|cx| take_brought(None, more, cx));
    let (stage, cx) = staged(cx, &config, None);
    let waits = |cx: &mut VisualTestContext| stage.read_with(cx, Stage::awaits_choice);
    assert!(!waits(cx));
    given.try_send(Brought::Profiles).expect("it is taken");
    cx.run_until_parked();
    assert!(waits(cx));
    show(&stage, cx, "work");
    given.try_send(Brought::Profiles).expect("it is taken");
    cx.run_until_parked();
    assert_eq!(asks(&stage, cx), Some("profile"));
    assert!(!waits(cx));
}
