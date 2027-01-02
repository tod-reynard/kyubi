// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the search view (`search.rs`) and the room info view
//! (`room_info.rs`) with a fake account: which search each command starts,
//! that what is typed goes to the panel's account alone, what the keys of
//! the field and of the list do, that the selection stays on its message
//! while more are found, where opening a message goes, and that neither
//! view's snapshot or labels hold the room's address or ID.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gpui::{Entity, TestAppContext, VisualTestContext, px};
use kyubi_core::account_state::AccountState;
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::encrypted_state;
use kyubi_core::key_backup::Told;
use kyubi_core::layout::OpenKind;
use kyubi_core::message_search::Stretch;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::avatars::{AvatarKey, Face};
use kyubi_matrix::account::encrypted_state::StateMarks;
use kyubi_matrix::account::links::LinkedEvent;
use kyubi_matrix::account::members::{Power, Role};
use kyubi_matrix::account::room_info::{History, RoomDetails, RoomInfoCommand, RoomInfoEvent};
use kyubi_matrix::account::room_upgrade::Linked;
use kyubi_matrix::account::rows::{Membership, Person, RoomKey, RowKey, UserKey};
use kyubi_matrix::account::search::{
    Bounds, Found, MessageRef, Older, SearchCommand, SearchEvent, SearchResults, SearchScope,
};
use kyubi_matrix::account::spaces::JoinRule;
use kyubi_matrix::account::topic::Topic;
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::KeymapPreset;
use tokio::sync::oneshot;

use super::super::context_menu_tests::{click, drawn};
use super::super::reroute::{For, Next};
use super::super::room_info::actions as info;
use super::super::search::actions as search;
use super::super::whole_time;
use super::super::{PanelKind, SettingsOf, Workspace};
use super::{vim_workspace as workspace, vim_workspace_of as workspace_of, workspace_in};
use crate::a11y::Pressables;
use crate::snapshot::ModelSnap;

/// What the fake heard: each search and room info command, written out.
pub(super) type Heard = Arc<Mutex<Vec<String>>>;

/// An actor that records those commands, and says of every message found
/// that it is row 5 of room 1, except message 9, which is not loaded.
struct Searching {
    acct: AcctId,
    heard: Heard,
    /// Where messages found are asked for and the answers wait, when they
    /// are not to be given at once.
    late: Option<Late>,
    /// Whether the account is paused, and hears nothing.
    paused: Arc<AtomicBool>,
    /// What the last query said of where and when to look.
    bounds: Arc<Mutex<Bounds>>,
}

/// The questions where a message is that nobody answered yet.
type Late = Arc<Mutex<Vec<oneshot::Sender<Option<(RoomKey, LinkedEvent)>>>>>;

impl AccountHandle for Searching {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if self.paused.load(Ordering::Relaxed) {
            return Err(ActorGone);
        }
        let said = match command {
            Command::Search(SearchCommand::Open { scope, .. }) => match scope {
                SearchScope::Room(room) => format!("search room {}", room.0),
                SearchScope::Account => "search account".to_owned(),
            },
            Command::Search(SearchCommand::Query {
                asked,
                text,
                bounds,
                ..
            }) => {
                if let Ok(mut last) = self.bounds.lock() {
                    *last = bounds;
                }
                format!("query {asked} {text}")
            }
            Command::Search(SearchCommand::Older { .. }) => "older".to_owned(),
            Command::Search(SearchCommand::Close { .. }) => "close".to_owned(),
            Command::Search(SearchCommand::Locate { hit, done }) => {
                let place = if hit == 9 {
                    LinkedEvent::NotLoaded(3)
                } else {
                    LinkedEvent::Row(RowKey(5))
                };
                if let Some(late) = &self.late {
                    late.lock().map_err(|_poisoned| ActorGone)?.push(done);
                } else {
                    let _answered = done.send(Some((RoomKey(1), place)));
                }
                format!("locate {hit}")
            }
            Command::LoadAvatars { .. } => "avatars".to_owned(),
            Command::RefreshRoomSettings => "settings".to_owned(),
            Command::RoomInfo(RoomInfoCommand::Open { room }) => format!("info {}", room.0),
            Command::RoomInfo(RoomInfoCommand::Close { room }) => format!("info over {}", room.0),
            _ => return Ok(()),
        };
        if let Ok(mut heard) = self.heard.lock() {
            heard.push(said);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

pub(super) fn fake() -> (Arc<dyn AccountHandle>, Heard) {
    pausing(&Arc::default())
}

/// A fake that is paused while `paused` says so.
fn pausing(paused: &Arc<AtomicBool>) -> (Arc<dyn AccountHandle>, Heard) {
    let heard = Heard::default();
    let handle = Arc::new(Searching {
        acct: AcctId::new_random(),
        heard: Arc::clone(&heard),
        late: None,
        paused: Arc::clone(paused),
        bounds: Arc::default(),
    });
    (handle, heard)
}

/// What was heard since the last call.
pub(super) fn said(heard: &Heard) -> Vec<String> {
    heard
        .lock()
        .map_or_else(|_| Vec::new(), |mut h| std::mem::take(&mut *h))
}

/// Opens room 1's timeline.
pub(super) fn in_room(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
}

fn focused(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> PanelKind {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_kind(ws.layout.focused_panel())
    })
}

pub(super) fn found(hit: u64, text: &str) -> Found {
    Found {
        hit,
        message: MessageRef::of("!r:example.org", &format!("$m{hit}"), text).expect("IDs"),
        room: RoomKey(1),
        sender: Person {
            user: UserKey(1),
            name: "Hana".to_owned(),
            id: Some("@hana:example.org".to_owned()),
            face: Face::default(),
        },
        time: 1_700_000_000_000,
        has: None,
        text: text.to_owned(),
        marks: std::iter::once(0..3).collect(),
        cut: (true, true),
    }
}

/// Hands the focused search `hits` as the results of query `asked`.
fn deliver(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    asked: u64,
    older: Older,
    hits: Vec<Found>,
) {
    let found = hits.len();
    answer(workspace, cx, 0, (asked, older, found), hits);
}

/// Hands the focused search `hits` as what `account` answers to query
/// `asked`, of `found` it found.
fn answer(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    account: usize,
    (asked, older, found): (u64, Older, usize),
    hits: Vec<Found>,
) {
    workspace.update(cx, |ws, cx| {
        let search = ws
            .search
            .number_of(ws.layout.focused_panel().raw(), account);
        let results = SearchResults {
            search,
            asked,
            found,
            hits,
            looked: 40,
            oldest: Some(1_690_000_000_000),
            unreadable: 2,
            running: false,
            failed: false,
            older,
            reaches: None,
        };
        ws.search_event(account, SearchEvent::Results(Box::new(results)), cx);
    });
    cx.run_until_parked();
}

/// The focused search as its snapshot says: the room searched, the query,
/// the state, the results' numbers and the selected one.
type Shown = (Option<u64>, String, &'static str, Vec<u64>, Option<u64>);

fn shown(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<Shown> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Search {
                room,
                query,
                state,
                results,
                selected,
                ..
            }) => Some((
                room,
                query,
                state,
                results.iter().map(|r| r.result).collect(),
                selected,
            )),
            _ => None,
        }
    })
}

/// `/` in a timeline opens its room's search with the keys in the field;
/// each change of the text is sent, the newest results count, `enter` goes
/// to the newest message found, `j` and `k` move, the selection stays on
/// its message when more come, and `escape` in the field clears it.
#[gpui::test]
fn a_slash_searches_the_room_and_the_keys_walk_what_is_found(cx: &mut TestAppContext) {
    let (handle, heard) = fake();
    let (workspace, cx) = workspace(cx, handle);
    in_room(&workspace, cx);
    assert_eq!(said(&heard), ["info 1"], "the topic in the header");
    cx.simulate_keystrokes("/");
    cx.run_until_parked();
    assert_eq!(
        focused(&workspace, cx),
        PanelKind::Search(0, Some(RoomKey(1)))
    );
    assert_eq!(said(&heard), ["search room 1"]);

    cx.simulate_input("tea");
    cx.run_until_parked();
    assert_eq!(said(&heard), ["query 1 t", "query 2 te", "query 3 tea"]);
    deliver(&workspace, cx, 2, Older::Can, vec![found(7, "teak")]);
    assert_eq!(
        shown(&workspace, cx),
        Some((Some(1), "tea".to_owned(), "searching", vec![7], None)),
        "the results of an older query are not the answer"
    );
    let hits = vec![found(1, "tea now"), found(2, "tea then")];
    deliver(&workspace, cx, 3, Older::Can, hits);

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let selected = |cx: &mut VisualTestContext| shown(&workspace, cx).and_then(|s| s.4);
    assert_eq!(selected(cx), Some(1), "the newest");
    cx.simulate_keystrokes("j");
    assert_eq!(selected(cx), Some(2));
    // A screen reader takes the result selected for the focused one.
    cx.simulate_accessibility_activation();
    let tree = cx.update(|window, _| window.debug_a11y_tree_json());
    let tree: serde_json::Value =
        serde_json::from_str(&tree.expect("a screen reader is connected")).expect("JSON");
    assert!(tree["active_descendant_focus"].is_string());
    let hits = vec![found(4, "tea!"), found(1, "tea now"), found(2, "tea then")];
    deliver(&workspace, cx, 3, Older::Can, hits);
    assert_eq!(selected(cx), Some(2), "still the same message");
    cx.simulate_keystrokes("k");
    assert_eq!(selected(cx), Some(1));
    cx.simulate_keystrokes("shift-g");
    assert_eq!(selected(cx), Some(2));
    cx.simulate_keystrokes("g g");
    assert_eq!(selected(cx), Some(4));
    deliver(&workspace, cx, 3, Older::Can, vec![found(2, "tea then")]);
    assert_eq!(selected(cx), None, "its message is no longer found");

    cx.simulate_keystrokes("b");
    cx.run_until_parked();
    assert_eq!(said(&heard), ["older"]);
    deliver(&workspace, cx, 3, Older::Start, vec![found(2, "tea then")]);
    cx.simulate_keystrokes("b");
    cx.run_until_parked();
    assert_eq!(said(&heard), Vec::<String>::new(), "there is no more");

    cx.simulate_keystrokes("/");
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(said(&heard), ["query 4 "]);
    assert_eq!(shown(&workspace, cx).map(|s| s.1), Some(String::new()));
    cx.dispatch_action(crate::actions::Close);
    cx.run_until_parked();
    assert_eq!(said(&heard), ["close"], "a closed panel's search ends");
}

/// `a` widens a room's search to every room of its account, then to every
/// account, and back, with the same text; until then another account is asked
/// nothing, and none is told of the others.
#[gpui::test]
fn a_search_widens_to_every_room_and_every_account(cx: &mut TestAppContext) {
    let (first, heard) = fake();
    let (second, other) = fake();
    let (workspace, cx) = workspace_of(cx, vec![first, second]);
    in_room(&workspace, cx);
    cx.simulate_keystrokes("/");
    cx.simulate_input("tea");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    said(&heard);
    cx.simulate_keystrokes("a");
    cx.run_until_parked();
    assert_eq!(said(&heard), ["close", "search account", "query 4 tea"]);
    assert_eq!(shown(&workspace, cx).map(|s| s.0), Some(None));
    assert_eq!(said(&other), Vec::<String>::new());
    cx.simulate_keystrokes("a");
    cx.run_until_parked();
    assert_eq!(said(&heard), ["close", "search account", "query 5 tea"]);
    assert_eq!(said(&other), ["search account", "query 5 tea"]);
    cx.simulate_keystrokes("a");
    cx.run_until_parked();
    assert_eq!(said(&heard), ["close", "search room 1", "query 6 tea"]);
    assert_eq!(said(&other), ["close"]);
}

/// The focused search's rows: each message's accounts and the one it opens
/// as; then how many were found, whether exactly so many, and how many
/// accounts are left out.
type Rows = (Vec<(u64, Vec<usize>, usize)>, usize, bool, usize);

fn rows(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Rows {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Search {
                found,
                exact,
                left_out,
                results,
                ..
            }) => {
                let rows = results.into_iter();
                let rows = rows.map(|r| (r.result, r.accounts, r.opens_as)).collect();
                (rows, found, exact, left_out)
            }
            _ => panic!("the focused panel is a search"),
        }
    })
}

fn at_time(mut found: Found, time: u64) -> Found {
    found.time = time;
    found
}

/// By the keyboard alone: `space /` searches every account; a message two of
/// them hold alike stands once, with both, and one they hold differently
/// twice; `enter` opens it as the search's own account, and after `shift-a`
/// as the other.
#[gpui::test]
fn one_list_for_all_accounts_by_the_keyboard_alone(cx: &mut TestAppContext) {
    let (first, heard) = fake();
    let (second, other) = fake();
    let (workspace, cx) = workspace_of(cx, vec![first, second]);
    cx.simulate_keystrokes("space /");
    cx.run_until_parked();
    cx.simulate_input("tea");
    cx.run_until_parked();
    let asked = ["search account", "query 1 t", "query 2 te", "query 3 tea"];
    assert_eq!(said(&heard), asked);
    assert_eq!(said(&other), asked);

    let done = (3, Older::Never, 3);
    // Each account numbers what it finds by itself: only the message tells.
    let shared = |hit: u64| Found {
        hit,
        ..at_time(found(1, "tea for all"), 30)
    };
    let changed = |hit: u64, text: &str| at_time(found(hit, text), 20);
    let ours = vec![
        shared(1),
        changed(2, "tea at noon"),
        at_time(found(3, "tea"), 5),
    ];
    answer(&workspace, cx, 0, done, ours);
    let searching = shown(&workspace, cx).map(|s| s.2);
    assert_eq!(searching, Some("searching"), "the other has not answered");
    let theirs = vec![
        shared(8),
        changed(2, "tea at five"),
        at_time(found(4, "tea"), 10),
    ];
    answer(&workspace, cx, 1, done, theirs);
    assert_eq!(shown(&workspace, cx).map(|s| s.2), Some("shown"));
    let one = |number, account| (number, vec![account], account);
    assert_eq!(
        rows(&workspace, cx),
        (
            vec![
                (1, vec![1, 2], 1),
                one(2, 1),
                one(4, 2),
                one(5, 2),
                one(3, 1)
            ],
            5,
            true,
            0
        ),
        "the newest first"
    );

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    said(&heard);
    said(&other);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(said(&heard), ["locate 1", "info 1"]);
    assert_eq!(said(&other), Vec::<String>::new());
    assert_eq!(focused(&workspace, cx), PanelKind::Timeline(0, RoomKey(1)));

    workspace.update_in(cx, |ws, window, cx| {
        ws.activate_panel(panel.raw(), window, cx);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("shift-a");
    assert_eq!(rows(&workspace, cx).0.first(), Some(&(1, vec![1, 2], 2)));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(said(&heard), Vec::<String>::new());
    assert_eq!(said(&other), ["locate 8", "info 1"], "by its own number");
    assert_eq!(focused(&workspace, cx), PanelKind::Timeline(1, RoomKey(1)));
}

/// By the mouse alone, but for the text: a button over the field searches
/// all accounts, and a click on an account's badge opens the message as that
/// one.
#[gpui::test]
fn one_list_for_all_accounts_by_the_mouse_alone(cx: &mut TestAppContext) {
    let (first, heard) = fake();
    let (second, other) = fake();
    let (workspace, cx) = workspace_of(cx, vec![first, second]);
    in_room(&workspace, cx);
    let at = drawn(cx, "kyubi.panel.timeline.", ".search");
    click(cx, at);
    let at = drawn(cx, "kyubi.panel.search.", ".scope.all");
    click(cx, at);
    let at = drawn(cx, "kyubi.panel.search.", ".field");
    click(cx, at);
    cx.simulate_input("tea");
    cx.run_until_parked();
    let asked = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.search.asked_of(ws.layout.focused_panel().raw())
    });
    let hit = vec![found(1, "tea now")];
    answer(&workspace, cx, 0, (asked, Older::Never, 1), hit.clone());
    answer(&workspace, cx, 1, (asked, Older::Never, 1), hit);
    said(&heard);
    said(&other);
    let at = drawn(cx, "kyubi.panel.search.", ".result.1.as.2");
    click(cx, at);
    assert_eq!(said(&heard), Vec::<String>::new());
    assert_eq!(said(&other), ["locate 1", "info 1"]);
    assert_eq!(focused(&workspace, cx), PanelKind::Timeline(1, RoomKey(1)));
}

/// How many were found is a bound where an account lists less than it found
/// and another found some too.
#[gpui::test]
fn a_count_over_accounts_is_a_bound_where_they_may_share(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_of(cx, vec![fake().0, fake().0]);
    cx.dispatch_action(search::InAllAccounts);
    cx.run_until_parked();
    cx.simulate_input("t");
    answer(
        &workspace,
        cx,
        0,
        (1, Older::Never, 9),
        vec![found(1, "tea")],
    );
    answer(&workspace, cx, 1, (1, Older::Never, 0), vec![]);
    let counts = |cx: &mut VisualTestContext| {
        let rows = rows(&workspace, cx);
        (rows.1, rows.2)
    };
    assert_eq!(counts(cx), (9, true), "nothing is shared");
    answer(
        &workspace,
        cx,
        1,
        (1, Older::Never, 1),
        vec![found(1, "tea")],
    );
    assert_eq!(counts(cx), (9, false));
}

/// An account that is paused is left out, and said to be; it is
/// searched again once it runs, and what an account that left found goes
/// with it.
#[gpui::test]
fn an_account_that_does_not_run_is_left_out(cx: &mut TestAppContext) {
    let (first, _heard) = fake();
    let paused = Arc::new(AtomicBool::new(true));
    let (second, other) = pausing(&paused);
    let (workspace, cx) = workspace_of(cx, vec![first, second]);
    cx.dispatch_action(search::InAllAccounts);
    cx.run_until_parked();
    cx.simulate_input("t");
    let one = vec![found(1, "tea")];
    answer(&workspace, cx, 0, (1, Older::Never, 1), one.clone());
    assert_eq!(rows(&workspace, cx), (vec![(1, vec![1], 1)], 1, true, 1));
    assert_eq!(shown(&workspace, cx).map(|s| s.2), Some("shown"));

    paused.store(false, Ordering::Relaxed);
    workspace.update(cx, |ws, cx| ws.searches_again(1, cx));
    cx.run_until_parked();
    assert_eq!(said(&other), ["search account", "query 1 t"]);
    answer(&workspace, cx, 1, (1, Older::Never, 1), one.clone());
    assert_eq!(rows(&workspace, cx), (vec![(1, vec![1, 2], 1)], 1, true, 0));

    paused.store(true, Ordering::Relaxed);
    cx.simulate_input("e");
    cx.run_until_parked();
    answer(&workspace, cx, 0, (2, Older::Never, 1), one);
    assert_eq!(rows(&workspace, cx), (vec![(1, vec![1], 1)], 1, true, 1));

    // Another query asks it again, in case it runs.
    paused.store(false, Ordering::Relaxed);
    cx.simulate_input("a");
    cx.run_until_parked();
    assert_eq!(said(&other), ["search account", "query 3 tea"]);
    answer(
        &workspace,
        cx,
        1,
        (3, Older::Never, 1),
        vec![found(5, "tea")],
    );
    workspace.update(cx, |ws, _| ws.forget_search_account(1));
    assert_eq!(rows(&workspace, cx).0.len(), 1, "only the first's");
}

/// The words on where to look are for the core: the account gets what it is
/// called and the days as moments.
#[gpui::test]
fn a_query_goes_out_with_its_days(cx: &mut TestAppContext) {
    let bounds = Arc::<Mutex<Bounds>>::default();
    let handle = Arc::new(Searching {
        acct: AcctId::new_random(),
        heard: Heard::default(),
        late: None,
        paused: Arc::default(),
        bounds: Arc::clone(&bounds),
    });
    let (workspace, cx) = workspace(cx, handle);
    let name = workspace.update(cx, |ws, _| ws.accounts[0].label.clone());
    in_room(&workspace, cx);
    cx.dispatch_action(search::InRoom);
    cx.run_until_parked();
    let sent = || bounds.lock().expect("not poisoned").clone();
    let hint = |cx: &mut VisualTestContext| {
        cx.update(|window, _| window.debug_a11y_tree_json())
            .is_some_and(|tree| tree.contains("take a date such as"))
    };
    cx.simulate_accessibility_activation();
    cx.simulate_input("before:20");
    cx.run_until_parked();
    assert!(hint(cx), "20 is no date");
    let days = |stretch: Option<Stretch>| stretch.map(|s| (s.from.is_some(), s.until.is_some()));
    assert_eq!(days(sent().stretch), Some((false, false)));
    assert!(sent().names.contains(&name));
    cx.simulate_input("25");
    cx.run_until_parked();
    assert!(!hint(cx));
    assert_eq!(days(sent().stretch), Some((false, true)));
}

/// An account that pauses while it still answers leaves the search done with
/// what the others found; one that could not read its messages is said to.
#[gpui::test]
fn a_search_waits_for_no_account_that_stopped(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_of(cx, vec![fake().0, fake().0]);
    cx.dispatch_action(search::InAllAccounts);
    cx.run_until_parked();
    cx.simulate_input("t");
    answer(
        &workspace,
        cx,
        0,
        (1, Older::Never, 1),
        vec![found(1, "tea")],
    );
    let status = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            ws.search.status_of(ws.layout.focused_panel().raw())
        })
    };
    assert!(status(cx).starts_with("Searching: 1 found"));
    answer(
        &workspace,
        cx,
        1,
        (1, Older::Never, 1),
        vec![found(1, "tea")],
    );
    assert_eq!(
        status(cx),
        "1 found in the messages of 2 accounts on this device, back to 2023-07-22; some could \
         not be decrypted"
    );
    let layout = |mark: &'static str, cx: &mut VisualTestContext| {
        cx.debug_bounds(mark).expect("drawn").center().y
    };
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    let badge = format!("search-{panel}-1-as-1").leak();
    let time = format!("search-{panel}-1-time").leak();
    let apart = (layout(badge, cx) - layout(time, cx)).abs();
    assert!(apart < px(1.), "the badge is {apart} off the line");
    let next = |state| Next {
        why: For::Change,
        handle: fake().0,
        policy: NetworkPolicy::Direct,
        state,
        enabled: state == AccountState::Starting,
        held: false,
        unsaved: false,
    };
    workspace.update(cx, |ws, cx| {
        ws.take_over(1, next(AccountState::Paused), cx);
    });
    assert_eq!(
        status(cx),
        "1 found in the 40 messages on this device, back to 2023-07-22; 2 could not be \
         decrypted. 1 account is paused or stopped, so it is not searched"
    );

    workspace.update(cx, |ws, cx| {
        ws.take_over(1, next(AccountState::Starting), cx);
        ws.searches_again(1, cx);
        let panel = ws.layout.focused_panel().raw();
        let results = SearchResults {
            search: ws.search.number_of(panel, 1),
            asked: 1,
            hits: Vec::new(),
            found: 0,
            looked: 0,
            oldest: None,
            unreadable: 0,
            running: false,
            failed: true,
            older: Older::Never,
            reaches: None,
        };
        ws.search_event(1, SearchEvent::Results(Box::new(results)), cx);
    });
    let said = status(cx);
    assert!(said.starts_with("1 found in"), "{said}");
    assert!(
        said.ends_with(". The messages of 1 account could not all be read"),
        "{said}"
    );
}

/// The room's search without a room in focus is one of every room, and says
/// so.
#[gpui::test]
fn without_a_room_every_room_is_searched(cx: &mut TestAppContext) {
    let (handle, heard) = fake();
    let (workspace, cx) = workspace(cx, handle);
    cx.dispatch_action(crate::actions::OpenLog);
    cx.run_until_parked();
    cx.dispatch_action(search::InRoom);
    cx.run_until_parked();
    assert_eq!(said(&heard), ["search account"]);
    let scope = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Search { scope, .. }) => scope,
            _ => "none",
        }
    });
    assert_eq!(scope, "account");
}

/// The search of an account that leaves the window ends in the others it
/// asked, and a result that is no longer listed opens nothing else.
#[gpui::test]
fn what_is_gone_is_asked_nothing(cx: &mut TestAppContext) {
    let (first, heard) = fake();
    let (second, other) = fake();
    let (workspace, cx) = workspace_of(cx, vec![first, second]);
    cx.dispatch_action(search::InAllAccounts);
    cx.run_until_parked();
    cx.simulate_input("t");
    answer(
        &workspace,
        cx,
        0,
        (1, Older::Never, 1),
        vec![found(1, "tea")],
    );
    answer(&workspace, cx, 1, (1, Older::Never, 0), vec![]);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    said(&heard);
    said(&other);
    cx.dispatch_action(search::Open {
        result: Some(7),
        account: None,
    });
    cx.run_until_parked();
    assert_eq!(said(&heard), Vec::<String>::new());
    workspace.update(cx, |ws, _| ws.forget_search_account(0));
    assert_eq!(said(&other), ["close"]);
}

/// `secondary-f` and `secondary-shift-f` work while the composer has the
/// keys: the room's search, then, in it, every room.
#[gpui::test]
fn the_search_chords_work_from_the_composer(cx: &mut TestAppContext) {
    let (handle, heard) = fake();
    let (workspace, cx) = workspace_in(cx, vec![handle], KeymapPreset::Kyubi);
    in_room(&workspace, cx);
    cx.dispatch_action(crate::accounts::FocusComposer);
    cx.run_until_parked();
    assert_eq!(said(&heard), ["info 1"], "the topic in the header");
    cx.simulate_keystrokes("secondary-f");
    cx.run_until_parked();
    assert_eq!(
        focused(&workspace, cx),
        PanelKind::Search(0, Some(RoomKey(1)))
    );
    assert_eq!(said(&heard), ["search room 1"]);
    cx.simulate_keystrokes("secondary-shift-f");
    cx.run_until_parked();
    assert_eq!(said(&heard), ["close", "search account", "query 1 "]);
}

/// Opening a message found asks the account where it is: a loaded one is
/// selected in its room's timeline, another opens an event panel (D68).
#[gpui::test]
fn a_message_found_opens_where_it_is(cx: &mut TestAppContext) {
    let (handle, heard) = fake();
    let (workspace, cx) = workspace(cx, handle);
    in_room(&workspace, cx);
    cx.dispatch_action(search::InRoom);
    cx.run_until_parked();
    cx.simulate_input("tea");
    let hits = vec![found(1, "tea now"), found(9, "tea then")];
    deliver(&workspace, cx, 3, Older::Can, hits);
    cx.simulate_keystrokes("enter");
    said(&heard);
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(said(&heard), ["locate 1"]);
    assert_eq!(focused(&workspace, cx), PanelKind::Timeline(0, RoomKey(1)));

    workspace.update_in(cx, |ws, window, cx| {
        ws.activate_panel(panel.raw(), window, cx);
    });
    cx.run_until_parked();
    cx.dispatch_action(search::Open {
        result: Some(9),
        account: None,
    });
    cx.run_until_parked();
    assert_eq!(said(&heard), ["locate 9"]);
    assert!(
        matches!(focused(&workspace, cx), PanelKind::Event(0, RoomKey(1), _)),
        "its surroundings, in an event panel"
    );
}

/// The accessibility tree and the status line hold no user ID, and the
/// status says how far the search reached.
#[gpui::test]
fn a_search_says_how_far_it_reached(cx: &mut TestAppContext) {
    let (handle, _heard) = fake();
    let (workspace, cx) = workspace(cx, handle);
    in_room(&workspace, cx);
    cx.dispatch_action(search::InRoom);
    cx.run_until_parked();
    cx.simulate_input("tea");
    deliver(&workspace, cx, 3, Older::Can, vec![found(1, "tea now")]);
    let model = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        format!("{:?}", ws.panel_model(ws.layout.focused_panel(), cx))
    });
    assert!(model.contains("looked: 40"), "{model}");
    assert!(model.contains("unreadable: 2"), "{model}");
    assert!(!model.contains("example.org"), "{model}");
}

pub(super) fn details() -> RoomDetails {
    RoomDetails {
        name: "general".to_owned(),
        topic: Topic::plain("Tea and trains"),
        may_set_topic: false,
        face: Face::default(),
        address: Some("#general:example.org".to_owned()),
        id: "!general:example.org".to_owned(),
        direct: false,
        joined: 12,
        invited: 1,
        encrypted: Some(true),
        join_rule: JoinRule::Invite,
        history: History::Shared,
        own: Some((Role::Moderator, Power::Level(50))),
        version: Some("12".to_owned()),
        sealed: None,
        room_keys: Told::Goes,
        linked: Linked::default(),
    }
}

/// `space o i` opens the room's info, which follows the room while a panel
/// shows it; its snapshot has neither the address nor the ID; both are
/// copied; and `/` goes on to the room's search.
#[gpui::test]
fn the_room_info_follows_its_room_and_names_it_nowhere(cx: &mut TestAppContext) {
    let (handle, heard) = fake();
    let (workspace, cx) = workspace(cx, handle);
    in_room(&workspace, cx);
    cx.simulate_keystrokes("space o i");
    cx.run_until_parked();
    assert_eq!(focused(&workspace, cx), PanelKind::RoomInfo(0, RoomKey(1)));
    assert_eq!(said(&heard), ["info 1"]);
    workspace.update(cx, |ws, cx| {
        ws.room_info_event(
            0,
            RoomInfoEvent::Read {
                room: RoomKey(1),
                details: Some(Box::new(details())),
            },
            cx,
        );
    });
    cx.run_until_parked();
    let model = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        format!("{:?}", ws.panel_model(ws.layout.focused_panel(), cx))
    });
    assert!(model.contains("Tea and trains"), "{model}");
    assert!(model.contains("joined: 12"), "{model}");
    assert!(!model.contains("example.org"), "{model}");
    assert!(!format!("{:?}", details()).contains("example.org"));

    cx.dispatch_action(info::CopyAddress);
    cx.run_until_parked();
    let copied = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text()))
    };
    assert_eq!(copied(cx).as_deref(), Some("#general:example.org"));
    cx.dispatch_action(info::CopyId);
    cx.run_until_parked();
    assert_eq!(copied(cx).as_deref(), Some("!general:example.org"));

    cx.simulate_keystrokes("/");
    cx.run_until_parked();
    assert_eq!(
        focused(&workspace, cx),
        PanelKind::Search(0, Some(RoomKey(1)))
    );
    assert_eq!(said(&heard), ["search room 1"]);
}

/// The room info says what isn't simply encrypted in a room with encrypted
/// state, and nothing of the kind in another room.
#[gpui::test]
fn the_room_info_says_what_is_not_encrypted(cx: &mut TestAppContext) {
    let (handle, _heard) = fake();
    let (workspace, cx) = workspace(cx, handle);
    in_room(&workspace, cx);
    cx.simulate_keystrokes("space o i");
    cx.run_until_parked();
    let mut read = |sealed: Option<StateMarks>| {
        workspace.update(cx, |ws, cx| {
            let details = RoomDetails {
                sealed,
                ..details()
            };
            let event = RoomInfoEvent::Read {
                room: RoomKey(1),
                details: Some(Box::new(details)),
            };
            ws.room_info_event(0, event, cx);
        });
        cx.run_until_parked();
        let tree = cx.update(|window, _| window.debug_a11y_tree_json());
        tree.expect("a tree")
    };
    assert!(!read(None).contains("Name, topic and picture"));
    let marks = StateMarks {
        name: encrypted_state::Shown::Sealed,
        topic: encrypted_state::Shown::PlainMarked,
        avatar: encrypted_state::Shown::Locked,
    };
    let tree = read(Some(marks));
    assert!(tree.contains("Name, topic and picture"), "{tree}");
    assert!(tree.contains("The topic is not encrypted. The homeserver can read it."));
    assert!(tree.contains("The picture is encrypted, and nobody has sent you its key."));
    assert!(!tree.contains("The name is"));
}

/// The room info says where the room's keys go from this device, and never
/// that they are nowhere else (D1421).
#[gpui::test]
fn the_room_info_says_where_the_keys_go(cx: &mut TestAppContext) {
    let (handle, _heard) = fake();
    let (workspace, cx) = workspace(cx, handle);
    in_room(&workspace, cx);
    cx.simulate_keystrokes("space o i");
    cx.run_until_parked();
    let mut read = |room_keys: Told| {
        workspace.update(cx, |ws, cx| {
            let details = RoomDetails {
                room_keys,
                ..details()
            };
            let event = RoomInfoEvent::Read {
                room: RoomKey(1),
                details: Some(Box::new(details)),
            };
            ws.room_info_event(0, event, cx);
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            let ws = workspace.read(cx);
            let model = ws.panel_model(ws.layout.focused_panel(), cx);
            let tree = window.debug_a11y_tree_json().expect("a tree");
            (format!("{model:?}"), tree)
        })
    };
    let (model, tree) = read(Told::Goes);
    assert!(model.contains("key_backup: Some(\"goes\")"), "{model}");
    assert!(tree.contains("This device puts the room's keys there"));
    let (model, tree) = read(Told::Stays { earlier: false });
    assert!(model.contains("key_backup: Some(\"stays\")"), "{model}");
    assert!(tree.contains("There may still be some from before"));
    let (_, tree) = read(Told::Stays { earlier: true });
    assert!(tree.contains("Earlier ones are in it and stay there"));
    let (model, tree) = read(Told::Unencrypted);
    assert!(model.contains("key_backup: None"), "{model}");
    assert!(!tree.contains("Key backup"));
}

/// The room info's button opens the Manage view of the same room.
#[gpui::test]
fn the_room_info_leads_to_the_manage_view(cx: &mut TestAppContext) {
    let (handle, _heard) = fake();
    let (workspace, cx) = workspace(cx, handle);
    in_room(&workspace, cx);
    cx.simulate_keystrokes("space o i");
    cx.run_until_parked();
    workspace.update(cx, |ws, cx| {
        ws.room_info_event(
            0,
            RoomInfoEvent::Read {
                room: RoomKey(1),
                details: Some(Box::new(details())),
            },
            cx,
        );
    });
    cx.run_until_parked();
    let at = drawn(cx, "kyubi.panel.room_info.", ".manage");
    click(cx, at);
    assert_eq!(focused(&workspace, cx), PanelKind::Manage(0, RoomKey(1)));
}

/// The settings button of a room info opens the room's own settings, and
/// is not there for an invitation, which has none yet.
#[gpui::test]
fn a_room_info_leads_to_the_rooms_settings(cx: &mut TestAppContext) {
    let (handle, _heard) = fake();
    let (workspace, cx) = workspace(cx, handle);
    in_room(&workspace, cx);
    cx.simulate_keystrokes("space o i");
    cx.run_until_parked();
    workspace.update(cx, |ws, cx| {
        ws.room_info_event(
            0,
            RoomInfoEvent::Read {
                room: RoomKey(1),
                details: Some(Box::new(details())),
            },
            cx,
        );
    });
    let mut join = |to: Membership| {
        workspace.update(cx, |ws, cx| {
            let rooms = &mut ws.accounts[0].rooms;
            let at = rooms.iter().position(|r| r.room == RoomKey(1));
            rooms
                .get_mut(at.expect("listed"))
                .expect("there")
                .membership = to;
            cx.notify();
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            Pressables::drawn(window, cx)
                .iter()
                .any(|d| d.id.starts_with("kyubi.panel.room_info.") && d.id.ends_with(".settings"))
        })
    };
    assert!(!join(Membership::Invited));
    assert!(join(Membership::Joined));

    let at = drawn(cx, "kyubi.panel.room_info.", ".settings");
    cx.simulate_click(at, gpui::Modifiers::default());
    cx.run_until_parked();
    let of_room = PanelKind::Settings(SettingsOf::Room(0, RoomKey(1)));
    assert_eq!(focused(&workspace, cx), of_room);
}

/// A room info longer than its panel scrolls by key, to its end and back.
#[gpui::test]
fn a_long_room_info_scrolls_by_key(cx: &mut TestAppContext) {
    let (handle, _heard) = fake();
    let (workspace, cx) = workspace(cx, handle);
    in_room(&workspace, cx);
    // With a screen reader connected GPUI panics at two nodes of one ID.
    cx.simulate_accessibility_activation();
    cx.simulate_keystrokes("space o i");
    cx.run_until_parked();
    workspace.update(cx, |ws, cx| {
        let mut long = details();
        long.topic = Topic::plain(&"Tea and trains\n".repeat(200));
        ws.room_info_event(
            0,
            RoomInfoEvent::Read {
                room: RoomKey(1),
                details: Some(Box::new(long)),
            },
            cx,
        );
    });
    cx.run_until_parked();
    let place = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let panel = ws.layout.focused_panel().raw();
            let handle = ws.room_info.scroll_of(panel, 0, RoomKey(1));
            handle.map(|h| (h.offset().y, h.max_offset().y))
        })
        .expect("a room info view is open")
    };
    let (start, longest) = place(cx);
    assert_eq!(start, px(0.));
    assert!(longest > px(0.), "it does not scroll");
    cx.simulate_keystrokes("j");
    let (line, _) = place(cx);
    assert!(line < start && line > -longest, "{line:?}");
    cx.simulate_keystrokes("shift-g");
    assert_eq!(place(cx).0, -longest);
    cx.simulate_keystrokes("g g");
    assert_eq!(place(cx).0, start);
}

/// A result is as tall as its text, a step to a far one shows it whole, and
/// the list stays where it is while the same search finds more, but starts
/// over for other words.
#[gpui::test]
fn results_are_as_tall_as_their_text(cx: &mut TestAppContext) {
    let (handle, _heard) = fake();
    let (workspace, cx) = workspace(cx, handle);
    in_room(&workspace, cx);
    cx.simulate_keystrokes("/");
    cx.simulate_input("tea");
    let text = |hit: u64| match hit % 2 {
        0 => "tea".to_owned(),
        _ => "tea and trains ".repeat(60),
    };
    let hits = |from: u64| (from..=60).rev().map(|h| found(h, &text(h))).collect();
    deliver(&workspace, cx, 3, Older::Never, hits(20));
    let list = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel().raw();
        ws.search.list_of(panel).expect("a search is open")
    });
    let row = |at| list.bounds_for_item(at).expect("the row is drawn");
    let (short, long) = (row(0).size.height, row(1).size.height);
    assert!(short < long, "{short:?} and {long:?}");

    cx.simulate_keystrokes("enter shift-g");
    let last = row(40);
    let view = list.viewport_bounds();
    assert!(last.top() >= view.top() && last.bottom() <= view.bottom());

    let top = list.logical_scroll_top();
    assert!(top.item_ix > 0, "it does not scroll");
    deliver(&workspace, cx, 3, Older::Never, hits(1));
    let after = list.logical_scroll_top();
    assert_eq!(after.item_ix, top.item_ix);
    assert_eq!(after.offset_in_item, top.offset_in_item);
    deliver(&workspace, cx, 4, Older::Never, hits(1));
    assert_eq!(list.logical_scroll_top().item_ix, 0);
}

/// D702: the time beside a message found is short, and its tooltip gives it
/// whole, as that of a message in its room does.
#[gpui::test]
fn the_time_of_a_result_has_the_whole_one_in_its_tooltip(cx: &mut TestAppContext) {
    let (handle, _heard) = fake();
    let (workspace, cx) = workspace(cx, handle);
    in_room(&workspace, cx);
    cx.simulate_keystrokes("/");
    cx.simulate_input("tea");
    deliver(&workspace, cx, 3, Older::Never, vec![found(1, "tea")]);
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    let time: &'static str = format!("search-{panel}-1-time").leak();
    let at = cx.debug_bounds(time).expect("the time is drawn").center();
    cx.simulate_mouse_move(at, None, gpui::Modifiers::default());
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    let _before = crate::emoji::drawn::take();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let drawn = crate::emoji::drawn::take();
    let whole = whole_time::said(whole_time::SENT, 1_700_000_000_000).expect("a time");
    assert!(drawn.contains(&whole), "{whole:?} in {drawn:?}");
}

/// Results come to a panel only from its own account and for its own
/// search: another account's under the same number, and those of a search a
/// newer one took the place of, are dropped.
#[gpui::test]
fn results_of_another_search_are_not_shown(cx: &mut TestAppContext) {
    let (first, _heard) = fake();
    let (second, _other) = fake();
    let (workspace, cx) = workspace_of(cx, vec![first, second]);
    in_room(&workspace, cx);
    cx.simulate_keystrokes("/");
    cx.simulate_input("tea");
    cx.run_until_parked();
    let send = |account: usize, search: u64, cx: &mut VisualTestContext| {
        workspace.update(cx, |ws, cx| {
            let results = SearchResults {
                search,
                asked: 3,
                hits: vec![found(1, "tea now")],
                found: 1,
                looked: 1,
                oldest: None,
                unreadable: 0,
                running: false,
                failed: false,
                older: Older::Can,
                reaches: None,
            };
            ws.search_event(account, SearchEvent::Results(Box::new(results)), cx);
        });
        shown(&workspace, cx).map(|s| s.3)
    };
    let number = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            ws.search.number_of(ws.layout.focused_panel().raw(), 0)
        })
    };
    let before = number(cx);
    assert_eq!(send(1, before, cx), Some(vec![]), "another account's");
    assert_eq!(send(0, before, cx), Some(vec![1]));
    // Every room, every account, and the one room again.
    cx.dispatch_action(search::ToggleScope);
    cx.dispatch_action(search::ToggleScope);
    cx.dispatch_action(search::ToggleScope);
    cx.run_until_parked();
    let after = number(cx);
    assert_ne!(before, after);
    assert_eq!(send(0, before, cx), Some(vec![]), "the ended search's");
    assert_eq!(send(0, after, cx), Some(vec![1]));
}

/// An answer where a message is that comes after the user went elsewhere
/// moves nothing.
#[gpui::test]
fn a_late_answer_moves_no_focus(cx: &mut TestAppContext) {
    let late = Late::default();
    let handle = Arc::new(Searching {
        acct: AcctId::new_random(),
        heard: Heard::default(),
        late: Some(Arc::clone(&late)),
        paused: Arc::default(),
        bounds: Arc::default(),
    });
    let (workspace, cx) = workspace(cx, handle);
    in_room(&workspace, cx);
    let answer = |place: LinkedEvent, cx: &mut VisualTestContext| {
        let asked = late.lock().map(|mut l| std::mem::take(&mut *l));
        for done in asked.expect("not poisoned") {
            let _answered = done.send(Some((RoomKey(1), place)));
        }
        cx.run_until_parked();
    };
    cx.dispatch_action(search::InRoom);
    cx.run_until_parked();
    cx.simulate_input("tea");
    deliver(&workspace, cx, 3, Older::Can, vec![found(1, "tea now")]);
    cx.simulate_keystrokes("enter");

    // Gone to another room.
    cx.dispatch_action(search::Open {
        result: Some(1),
        account: None,
    });
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(2), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    answer(LinkedEvent::Row(RowKey(5)), cx);
    assert_eq!(focused(&workspace, cx), PanelKind::Timeline(0, RoomKey(2)));
    answer(LinkedEvent::NotLoaded(3), cx);
    assert_eq!(focused(&workspace, cx), PanelKind::Timeline(0, RoomKey(2)));
}

/// The results show an avatar only where it is here already: to fetch one
/// would tell the server whose messages the words found.
#[gpui::test]
fn a_search_asks_for_no_avatar(cx: &mut TestAppContext) {
    let (handle, heard) = fake();
    let (workspace, cx) = workspace(cx, handle);
    in_room(&workspace, cx);
    cx.dispatch_action(search::InRoom);
    cx.run_until_parked();
    cx.simulate_input("tea");
    said(&heard);
    let mut hit = found(1, "tea now");
    hit.sender.face.avatar = Some(AvatarKey(1));
    deliver(&workspace, cx, 3, Older::Can, vec![hit]);
    assert_eq!(said(&heard), Vec::<String>::new());
}
