// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of when several accounts' homeservers are asked for the
//! timelines that one action opens or closes (`page_turns.rs`; D11, D332,
//! bug B472): a saved layout, the previous one, a reset, a press, and a
//! restored room whose account is slow to say which it is. The expected
//! times come from D332's words and the bounds of one and five seconds.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::gate::{GateReason, Resolution, ServerTier};
use kyubi_feature_api::FeatureModule;
use kyubi_feature_api::registry::Modules;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::facts::ServerFactsData;
use kyubi_matrix::storage::{AcctId, StoreError};

use super::Workspace;
use super::saved_layouts_tests::{
    Rooms, beside, centre, focused, open, open_named, room, run, save, started,
};
use super::view_tests::features::listener::Listener;
use crate::actions;

/// Longer than three accounts' turns can take.
const QUIET: u64 = 16_000;

/// How many times each account was told to ask its homeserver since the last
/// look.
fn fetched(handles: &[Arc<Rooms>]) -> Vec<usize> {
    let fetch = |c: &Command| matches!(c, Command::FetchTimelines);
    let count = |h: &Arc<Rooms>| std::iter::from_fn(|| h.take(fetch)).count();
    handles.iter().map(count).collect()
}

/// How many timelines each account opened since the last look.
fn opened(handles: &[Arc<Rooms>]) -> Vec<usize> {
    let open = |c: &Command| matches!(c, Command::OpenTimeline { .. });
    let count = |h: &Arc<Rooms>| std::iter::from_fn(|| h.take(open)).count();
    handles.iter().map(count).collect()
}

/// Lets `ms` milliseconds pass, and gives when each account was told to ask
/// its homeserver, from 0 for what was asked before the first.
fn pass(cx: &mut VisualTestContext, handles: &[Arc<Rooms>], ms: u64) -> Vec<(u64, usize)> {
    let mut sent = Vec::new();
    for now in 0..=ms {
        if now > 0 {
            cx.executor().advance_clock(Duration::from_millis(1));
            cx.run_until_parked();
        }
        for (account, count) in fetched(handles).into_iter().enumerate() {
            sent.extend((0..count).map(|_| (now, account)));
        }
    }
    sent
}

/// Whether each request but the first comes one to five seconds after the
/// one before.
fn spaced(sent: &[(u64, usize)]) -> bool {
    sent.windows(2)
        .all(|pair| (1_000..=5_000).contains(&(pair[1].0 - pair[0].0)))
}

/// The accounts of `sent`, in order.
fn order(sent: &[(u64, usize)]) -> Vec<usize> {
    sent.iter().map(|(_, account)| *account).collect()
}

/// Three accounts, each with a room beside the others', the middle account's
/// focused, kept as the layout "three"; nothing waits to be asked.
fn three(cx: &mut TestAppContext) -> (Vec<Arc<Rooms>>, Entity<Workspace>, &mut VisualTestContext) {
    let handles: Vec<_> = (0..3).map(|_| Rooms::new(AcctId::new_random())).collect();
    let (workspace, cx) = started(cx, handles.clone());
    open(&workspace, 0, 1, cx);
    beside(&workspace, 2, 3, cx);
    beside(&workspace, 1, 2, cx);
    let panel = focused(&workspace, cx);
    let kind = cx.update(|_, cx| workspace.read(cx).panel_kind(panel));
    assert_eq!(kind, room(1, 2));
    save(cx, "three");
    let _settled = pass(cx, &handles, QUIET);
    opened(&handles);
    (handles, workspace, cx)
}

/// B472, as TODO.md states it: a saved layout of several accounts shows what
/// each has stored at once, and their homeservers are asked a gap apart, the
/// one the user looks at first.
#[gpui::test]
fn a_layouts_accounts_ask_in_turn(cx: &mut TestAppContext) {
    let (handles, _workspace, cx) = three(cx);
    run(cx, actions::ResetLayout);
    let _closed = pass(cx, &handles, QUIET);
    open_named(cx, "three");
    assert_eq!(opened(&handles), [1, 1, 1], "stored rows wait for nobody");
    let sent = pass(cx, &handles, QUIET);
    assert_eq!(sent.first(), Some(&(0, 1)), "the focused room at once");
    let mut accounts = order(&sent);
    accounts.sort_unstable();
    assert_eq!(accounts, [0, 1, 2], "each account once");
    assert!(spaced(&sent), "{sent:?}");
}

/// Closing the rooms of several accounts changes what each account's sync
/// asks for, which starts its request anew, so closing takes turns too; and
/// so does the previous layout, opened again. A reset keeps the room that is
/// read, so it closes two of the three.
#[gpui::test]
fn closing_and_going_back_take_turns(cx: &mut TestAppContext) {
    let (handles, _workspace, cx) = three(cx);
    run(cx, actions::ResetLayout);
    let sent = pass(cx, &handles, QUIET);
    let mut accounts = order(&sent);
    accounts.sort_unstable();
    assert_eq!(accounts, [0, 2], "each whose room closed: {sent:?}");
    assert!(spaced(&sent), "{sent:?}");
    open_named(cx, "previous");
    assert_eq!(opened(&handles), [1, 1, 1]);
    let sent = pass(cx, &handles, QUIET);
    assert_eq!(sent.first(), Some(&(0, 1)), "the focused room at once");
    assert_eq!(order(&sent).len(), 3, "each account once: {sent:?}");
    assert!(spaced(&sent), "{sent:?}");
}

/// A room opened by a press is asked for at once, however recently another
/// account asked, and the accounts that wait keep their distance from it.
#[gpui::test]
fn a_press_asks_at_once(cx: &mut TestAppContext) {
    let (handles, workspace, cx) = three(cx);
    open(&workspace, 0, 11, cx);
    assert_eq!(fetched(&handles), [1, 0, 0]);
    open(&workspace, 2, 13, cx);
    assert_eq!(fetched(&handles), [0, 0, 1]);
    let _closed = pass(cx, &handles, QUIET);

    // The reset closes rooms of accounts 0 and 1; one goes, one waits.
    run(cx, actions::ResetLayout);
    let first = order(&pass(cx, &handles, 0));
    assert_eq!(first.len(), 1);
    open(&workspace, 1, 12, cx);
    let sent = pass(cx, &handles, QUIET);
    assert!(sent.contains(&(0, 1)), "the press at once: {sent:?}");
    let others: Vec<u64> = sent
        .iter()
        .filter(|(_, account)| *account != 1)
        .map(|(at, _)| *at)
        .collect();
    assert!(others.iter().all(|at| *at >= 1_000), "{sent:?}");
}

/// The room looked at goes first also where its account answers last which
/// room the layout names.
#[gpui::test]
fn the_others_wait_for_the_room_looked_at(cx: &mut TestAppContext) {
    let (handles, _workspace, cx) = three(cx);
    run(cx, actions::ResetLayout);
    let _closed = pass(cx, &handles, QUIET);
    handles[1].seeks.store(true, Ordering::Relaxed);
    open_named(cx, "three");
    assert_eq!(opened(&handles), [1, 0, 1], "stored rows wait for nobody");
    assert_eq!(pass(cx, &handles, 300), [], "the room looked at goes first");
    assert!(handles[1].answer_find());
    cx.run_until_parked();
    let sent = pass(cx, &handles, QUIET);
    assert_eq!(sent.first(), Some(&(0, 1)));
    assert_eq!(order(&sent).len(), 3, "each account once: {sent:?}");
    assert!(spaced(&sent), "{sent:?}");
}

/// An account that never says which room it is holds the others back for
/// half a second and no longer. It takes a turn itself, for its room that
/// the layout replaced.
#[gpui::test]
fn a_silent_account_holds_nobody_back(cx: &mut TestAppContext) {
    let (handles, _workspace, cx) = three(cx);
    run(cx, actions::ResetLayout);
    let _closed = pass(cx, &handles, QUIET);
    handles[1].seeks.store(true, Ordering::Relaxed);
    open_named(cx, "three");
    let sent = pass(cx, &handles, QUIET);
    assert_eq!(sent.first().map(|(at, _)| *at), Some(500), "{sent:?}");
    let mut accounts = order(&sent);
    accounts.sort_unstable();
    assert_eq!(accounts, [0, 1, 2], "{sent:?}");
    let silent = handles[1].take(|c| matches!(c, Command::CloseTimeline { .. }));
    assert!(silent.is_some(), "it closed the room it showed");
    assert!(spaced(&sent), "{sent:?}");
}

/// An account whose room is behind another tab waits for those whose room is
/// on screen, whatever its place among the accounts.
#[gpui::test]
fn an_account_on_screen_goes_before_a_hidden_one(cx: &mut TestAppContext) {
    let handles: Vec<_> = (0..3).map(|_| Rooms::new(AcctId::new_random())).collect();
    let (workspace, cx) = started(cx, handles.clone());
    // Account 0's room ends up behind account 1's, which is focused;
    // account 2's is beside them.
    open(&workspace, 0, 1, cx);
    beside(&workspace, 2, 3, cx);
    open(&workspace, 1, 2, cx);
    let groups: Vec<usize> = centre(&workspace, cx).iter().map(Vec::len).collect();
    assert_eq!(groups, [2, 1]);
    save(cx, "tabs");
    run(cx, actions::ResetLayout);
    let _closed = pass(cx, &handles, QUIET);
    open_named(cx, "tabs");
    let sent = pass(cx, &handles, QUIET);
    assert_eq!(order(&sent), [1, 2, 0], "{sent:?}");
}

/// Where no gap can be drawn, nothing is sent; what the timelines need is
/// asked for once one can, when the next one opens or closes.
#[gpui::test]
fn what_could_not_be_asked_is_asked_later(cx: &mut TestAppContext) {
    let (handles, workspace, cx) = three(cx);
    let refuse = || Err(StoreError::Random);
    workspace.update(cx, |ws, _| ws.page_turns.draw_by(refuse));
    run(cx, actions::ResetLayout);
    assert_eq!(pass(cx, &handles, QUIET), [], "no turn without a gap");
    workspace.update(cx, |ws, _| ws.page_turns.draw_by(|| Ok(7)));
    workspace.update(cx, |ws, cx| ws.timelines_changed(1, cx));
    let sent = pass(cx, &handles, QUIET);
    let mut accounts = order(&sent);
    accounts.sort_unstable();
    assert_eq!(accounts, [0, 1, 2], "{sent:?}");
}

/// A setting that turns a module off for every account has each actor build
/// its open timelines again, whose first screens are asked for in turn
/// (B685). An account without a timeline asks for nothing.
#[gpui::test]
fn a_module_that_goes_has_the_accounts_take_turns(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let listener: &'static dyn FeatureModule = &Listener;
        crate::features::install(Modules::freeze([listener]), cx);
    });
    let handles: Vec<_> = (0..3).map(|_| Rooms::new(AcctId::new_random())).collect();
    let (workspace, cx) = started(cx, handles.clone());
    open(&workspace, 0, 1, cx);
    beside(&workspace, 2, 3, cx);
    let _settled = pass(cx, &handles, QUIET);
    workspace.update(cx, |ws, cx| {
        for account in 0..3 {
            let on = Resolution {
                active: true,
                tier: ServerTier::Spec,
                reason: GateReason::Active(ServerTier::Spec),
            };
            ws.features.set_account_resolutions(
                account,
                ServerFactsData::none(NetworkPolicy::Direct),
                vec![(Listener.id(), on)],
            );
        }
        // This window has no settings, so the module's switch reads as off.
        ws.refresh_features(cx);
    });
    cx.run_until_parked();
    let sent = pass(cx, &handles, QUIET);
    assert_eq!(sent.first(), Some(&(0, 2)), "the focused room at once");
    assert_eq!(order(&sent), [2, 0], "{sent:?}");
    assert!(spaced(&sent), "{sent:?}");

    // Nothing changes, so nobody asks.
    workspace.update(cx, Workspace::refresh_features);
    assert_eq!(pass(cx, &handles, QUIET), []);
}

/// What a task does once an answer has come names the workspace `this`, and
/// is no press: it opens rooms with `open_room_later` and `show_room_later`.
/// The click on a notification is one, and names it so as well.
#[test]
fn no_answer_opens_a_room_at_once() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/src/workspace");
    let mut seen = 0;
    for entry in std::fs::read_dir(folder).expect("the sources") {
        let path = entry.expect("a source").path();
        let name = path.file_name().expect("a name").to_string_lossy();
        if path.is_dir() || name.ends_with("_tests.rs") || name == "notifier.rs" {
            continue;
        }
        let source = std::fs::read_to_string(&path).expect("it can be read");
        seen += source.matches("this.show_room_later(").count();
        for at_once in ["this.show_room(", "this.open_room("] {
            assert!(!source.contains(at_once), "{name}: {at_once}");
        }
    }
    assert!(seen > 5, "the sources are read");
}
