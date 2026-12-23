// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the layout's profile check (component 1 of verification.md,
//! LT-44 to LT-46), from the shell that is to call it. A window belongs to
//! one profile and shows only that profile's accounts (D37): the tests
//! keep their own table of which account is in which profile, written
//! apart from the specification, and check `admits` and `open_within`
//! against it, then walk random edits over three windows and look for a
//! panel of another profile's account after each one. `kyubi-ui` still
//! calls plain `open`.
//!
//! Since 2026-12-12 (D79) a workspace holds its profile, so each window
//! here is made with its own and `open_within` is not handed one; and no
//! edit moves a panel between windows, so the tests of `transfer_within`
//! went with it.
//!
//! The checked edits and loaders that LT-48 to LT-51 add are tested by
//! neither Verus role ([D77](../../../../docs/architecture.md#decision-records)),
//! from the owner's answer to Q195 (D79): the workspace holds its window's
//! profile, and every edit that adds a panel, the loaders among them, is
//! checked against it, refusing a panel of an account not at home. Each
//! checked edit is compared with the plain edit on a twin window made the
//! same way, and each checked loader with the plain loader. Left out until
//! the owner answers [Q267](../../../../docs/open-questions.md#for-the-user):
//! what a loader answers for a description that holds a panel of an
//! account not at home (1), refused whole or with the panel dropped, so for
//! such a description the tests ask only that no workspace a loader gives
//! holds the panel; whether a pruned panel, a replaced region or an unused
//! fallback is asked about (2), and whether the four edits beside `open`
//! ask the profile before their own refusals, so a stale target with a
//! panel of another profile is only refused; and `replace_context_within`
//! and `open_thread_tab_within` with a context that is open already (5),
//! so their contexts here are always new. The comparisons call the plain
//! forms, which Q267 (4) asks whether to make private to the crate.

use kyubi_core::layout::{
    AccountHome, AcctRef, Axis, ContextKey, DOCK_MIN_EM, DOCK_MIN_LINES, Dropped, EditError,
    Layout, LayoutDesc, NodeDesc, NodeId, NodeRef, NodeView, OpenKind, PanelAccounts, PanelDesc,
    PanelFacts, PanelId, PanelRef, PanelRole, ProfileError, ProfileRef, Region, RegionDesc,
    SessionCase, Side, Visibility, admits,
};

const START: u64 = 1;

const P: u32 = 1;
const Q: u32 = 2;

/// Two accounts of profile `P`.
const A1: u32 = 11;
const A2: u32 = 12;
/// An account of profile `Q`.
const B1: u32 = 21;
/// An account the registry's rows list under both profiles.
const TWICE: u32 = 31;
/// An account no row lists.
const UNLISTED: u32 = 41;

/// The registry's rows, as the shell is to hand them over.
fn homes() -> Vec<AccountHome> {
    [(A1, P), (A2, P), (B1, Q), (TWICE, P), (TWICE, Q)]
        .into_iter()
        .map(|(account, profile)| AccountHome {
            account: AcctRef::new(account),
            profile: ProfileRef::new(profile),
        })
        .collect()
}

/// The test's own table: the one profile an account is in, if it is in
/// exactly one.
fn home_of(account: u32) -> Option<u32> {
    match account {
        A1 | A2 => Some(P),
        B1 => Some(Q),
        _ => None,
    }
}

/// Whether a panel that names `accounts` may be in a window of `profile`,
/// by the test's table.
fn belongs(accounts: PanelAccounts, profile: u32) -> bool {
    match accounts {
        PanelAccounts::One(account) => home_of(account.raw()) == Some(profile),
        PanelAccounts::NoAccount | PanelAccounts::All => true,
    }
}

const ACCOUNTS: [Option<u32>; 7] = [
    None,
    Some(0),
    Some(A1),
    Some(A2),
    Some(B1),
    Some(TWICE),
    Some(UNLISTED),
];

/// The accounts a panel names, from a choice of [`ACCOUNTS`]: none, all
/// (written `Some(0)`), or one.
fn accounts(choice: Option<u32>) -> PanelAccounts {
    match choice {
        None => PanelAccounts::NoAccount,
        Some(0) => PanelAccounts::All,
        Some(account) => PanelAccounts::One(AcctRef::new(account)),
    }
}

/// A timeline's facts: a view that names a room, so that focus on it is
/// recorded in the jump list.
fn timeline(context: u64, choice: Option<u32>) -> PanelFacts {
    PanelFacts {
        context: ContextKey::new(context),
        role: PanelRole::Timeline,
        accounts: accounts(choice),
        per_room: true,
    }
}

/// Every panel of a workspace with its facts, in the order of the IDs.
fn picture(layout: &Layout) -> Vec<(u64, PanelFacts)> {
    let mut all: Vec<(u64, PanelFacts)> = layout
        .panels()
        .into_iter()
        .filter_map(|p| layout.facts(p).map(|facts| (p.raw(), facts)))
        .collect();
    all.sort_by_key(|(raw, _)| *raw);
    all
}

/// The panels of a workspace that are bound to an account outside
/// `profile`, by the test's table.
fn strangers(layout: &Layout, profile: u32) -> Vec<(u64, PanelFacts)> {
    picture(layout)
        .into_iter()
        .filter(|(_, facts)| !belongs(facts.accounts, profile))
        .collect()
}

/// LT-44: `admits` answers as the test's table does, for every kind of
/// panel in a window of either profile: an account listed once is at home
/// in its profile alone, and one listed twice or not at all nowhere.
#[test]
fn lt44_admits_follows_the_registrys_rows() {
    let rows = homes();
    for profile in [P, Q, 3] {
        for choice in ACCOUNTS {
            let named = accounts(choice);
            assert_eq!(
                admits(&rows, ProfileRef::new(profile), named),
                belongs(named, profile),
                "{named:?} in a window of profile {profile}"
            );
        }
    }
    // With no rows at all only the panels that name no one account pass.
    for choice in ACCOUNTS {
        let named = accounts(choice);
        assert_eq!(
            admits(&[], ProfileRef::new(P), named),
            !matches!(named, PanelAccounts::One(_)),
            "{named:?} with an empty registry"
        );
    }
}

/// LT-44: `open_within` makes a panel of the window's own profile as
/// `open` does, and refuses a panel of another profile's account, of an
/// account listed twice and of one not listed, changing nothing.
#[test]
fn lt44_open_within_refuses_another_profiles_account() {
    let rows = homes();
    let mut layout = Layout::single(ContextKey::new(START), ProfileRef::new(P));
    let from = layout.focused_panel();
    let mine = timeline(100, Some(A1));
    let opened = layout
        .open_within(from, mine, OpenKind::Target, &rows)
        .expect("an account of the window's profile opens");
    assert_eq!(layout.facts(opened), Some(mine));

    let before = picture(&layout);
    for (context, choice) in [(101, B1), (102, TWICE), (103, UNLISTED)] {
        let from = layout.focused_panel();
        let refused = layout.open_within(
            from,
            timeline(context, Some(choice)),
            OpenKind::Beside(Axis::Horizontal, Side::After),
            &rows,
        );
        assert_eq!(refused, Err(ProfileError::OtherProfile), "account {choice}");
        assert_eq!(picture(&layout), before, "a refused open changes nothing");
    }
    // The same panels are welcome where their account is at home.
    let mut other = Layout::single(ContextKey::new(START), ProfileRef::new(Q));
    let from = other.focused_panel();
    let theirs = timeline(101, Some(B1));
    let opened = other
        .open_within(from, theirs, OpenKind::Target, &rows)
        .expect("an account of the other profile opens in its own window");
    assert_eq!(other.facts(opened), Some(theirs));
}

/// LT-44: the profile is asked first, and what `open` refuses comes back
/// as `open`'s own reason.
#[test]
fn lt44_open_within_passes_opens_refusals_on() {
    let rows = homes();
    let mut layout = Layout::single(ContextKey::new(START), ProfileRef::new(P));
    let from = layout.focused_panel();
    let opened = layout
        .open_within(from, timeline(100, Some(A1)), OpenKind::Target, &rows)
        .expect("the first panel opens");
    let closed = layout.close(opened);
    assert_eq!(closed.err(), None, "the panel closes");
    // `opened` no longer names a panel: `open` answers `Stale`.
    let stale = layout.open_within(opened, timeline(104, Some(A2)), OpenKind::Target, &rows);
    assert_eq!(stale, Err(ProfileError::Edit(EditError::Stale)));
    // For a panel of another profile the answer is the profile's, also
    // from a stale opener.
    let foreign = layout.open_within(opened, timeline(105, Some(B1)), OpenKind::Target, &rows);
    assert_eq!(foreign, Err(ProfileError::OtherProfile));
}

/// A window that holds one timeline of each of the accounts given, as the
/// tabs of one group of the centre, in order, and the panels. The panels
/// arrive by plain `insert`, as a window whose registry rows have since
/// changed would hold them.
fn window_with(choices: &[Option<u32>], first_context: u64) -> (Layout, Vec<PanelId>) {
    let mut layout = Layout::single(ContextKey::new(START), ProfileRef::new(P));
    let start = layout.focused_panel();
    let group = layout
        .group_of(start)
        .expect("the start panel is in a group");
    let mut panels = Vec::new();
    for (context, choice) in (first_context..).zip(choices) {
        // The first one takes the start panel's place.
        let p = layout
            .insert(timeline(context, *choice), group, panels.len())
            .expect("the panel is inserted");
        panels.push(p);
    }
    let tabs = match layout.node(group) {
        Some(NodeView::TabGroup { panels, .. }) => panels,
        _ => Vec::new(),
    };
    assert_eq!(tabs, panels, "the panels are the tabs of one group");
    (layout, panels)
}

/// A small generator: the same numbers on every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        // Knuth's MMIX constants.
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let high = usize::try_from(self.0 >> 33).unwrap_or(usize::MAX);
        high % sides
    }
}

/// LT-45, LT-46: over random runs of opens, closes, undos, redos, reopens
/// and jumps in two windows of profile `P` and one of `Q`, with every
/// opened panel behind the profile check, no window ever holds a panel
/// bound to an account of another profile. Since undo,
/// redo, reopening and the jump list bring panels back from the
/// workspace's histories, that covers what the histories hold as well.
/// A refusal for the profile leaves the windows as they were.
#[test]
fn lt45_no_window_ever_holds_another_profiles_account() {
    let rows = homes();
    let profiles = [P, P, Q];
    let mut refused = 0_u32;
    for seed in 0..40_u64 {
        let mut dice = Dice(seed);
        let mut windows = profiles
            .map(|profile| Layout::single(ContextKey::new(START), ProfileRef::new(profile)));
        let mut next_context = 1000_u64;
        for step in 0..120 {
            let at = dice.roll(3);
            match dice.roll(9) {
                0..=3 => {
                    let choice = ACCOUNTS[dice.roll(ACCOUNTS.len())];
                    // Sometimes a context that may be open already.
                    let context = if dice.roll(4) == 0 {
                        1000 + u64::try_from(dice.roll(8)).unwrap_or(0)
                    } else {
                        next_context += 1;
                        next_context
                    };
                    let kind = if dice.roll(3) == 0 {
                        OpenKind::Beside(Axis::Horizontal, Side::After)
                    } else {
                        OpenKind::Target
                    };
                    let facts = timeline(context, choice);
                    let before = picture(&windows[at]);
                    let from = windows[at].focused_panel();
                    let answer = windows[at].open_within(from, facts, kind, &rows);
                    let admitted = belongs(facts.accounts, profiles[at]);
                    assert_eq!(
                        answer == Err(ProfileError::OtherProfile),
                        !admitted,
                        "seed {seed} step {step}: {facts:?} in profile {}",
                        profiles[at]
                    );
                    if !admitted {
                        refused += 1;
                        assert_eq!(picture(&windows[at]), before);
                    }
                }
                6 => {
                    let panels = windows[at].panels();
                    let pick = panels[dice.roll(panels.len())];
                    // A refusal (the last start panel) is as good as a close.
                    let _refused = windows[at].close(pick);
                }
                7 => {
                    if dice.roll(2) == 0 {
                        let _refused = windows[at].undo();
                    } else {
                        let _refused = windows[at].redo();
                    }
                }
                _ => {
                    if dice.roll(2) == 0 {
                        let _refused = windows[at].reopen_closed();
                    } else {
                        let _refused = windows[at].jump(dice.roll(2) == 0);
                    }
                }
            }
            for (window, profile) in windows.iter().zip(profiles) {
                let found = strangers(window, profile);
                assert!(
                    found.is_empty(),
                    "seed {seed} step {step}: a window of profile {profile} holds {found:?}"
                );
            }
        }
    }
    assert!(refused > 100, "the profile check refused often: {refused}");
}

/// LT-46: when an account moves to another profile, `close_account` in a
/// window of its old profile leaves no panel of it, nothing brings one
/// back, and the window holds only its profile's accounts under the new
/// rows.
#[test]
fn lt46_a_moved_accounts_panels_close_and_stay_closed() {
    let (mut layout, panels) = window_with(&[Some(A1), Some(A2), None, Some(A2)], 400);
    let closed = layout.close(panels[3]);
    assert_eq!(closed.err(), None, "one of the account's panels closes");
    // The registry moves A2 from P to Q.
    let moved_home = |account: u32| {
        if account == A2 {
            Some(Q)
        } else {
            home_of(account)
        }
    };
    layout
        .close_account(AcctRef::new(A2))
        .expect("the account's panels close");
    let bound_to_moved = |layout: &Layout| {
        picture(layout)
            .into_iter()
            .filter(|(_, facts)| facts.accounts == PanelAccounts::One(AcctRef::new(A2)))
            .count()
    };
    assert_eq!(bound_to_moved(&layout), 0);
    // Neither the closed-panel list, nor the jump list, nor undo brings one
    // back.
    for _ in 0..8 {
        let _refused = layout.reopen_closed();
        let _refused = layout.jump(true);
        let _refused = layout.undo();
        let _refused = layout.redo();
        assert_eq!(bound_to_moved(&layout), 0);
    }
    for (_, facts) in picture(&layout) {
        if let PanelAccounts::One(account) = facts.accounts {
            assert_eq!(
                moved_home(account.raw()),
                Some(P),
                "{facts:?} stays in profile P"
            );
        }
    }
}

/// The choices of [`ACCOUNTS`] a window of profile `P` admits by the
/// test's table, and the accounts it does not.
const AT_HOME_IN_P: [Option<u32>; 4] = [None, Some(0), Some(A1), Some(A2)];
const NOT_AT_HOME_IN_P: [u32; 3] = [B1, TWICE, UNLISTED];

/// A navigator's facts: a view that lists rooms and names none.
fn navigator(context: u64, choice: Option<u32>) -> PanelFacts {
    PanelFacts {
        context: ContextKey::new(context),
        role: PanelRole::Navigation,
        accounts: accounts(choice),
        per_room: false,
    }
}

/// A workspace's whole value, to compare two.
fn whole(layout: &Layout) -> String {
    format!("{layout:?}")
}

/// A window of profile `P` made through checked opens only: a navigator
/// of `A2`, and beside it a timeline of `A1`. Returns the window, the
/// timeline and the navigator. Made the same way twice, two windows are
/// twins.
fn base() -> (Layout, PanelId, PanelId) {
    let rows = homes();
    let mut layout = Layout::single(ContextKey::new(START), ProfileRef::new(P));
    let start = layout.focused_panel();
    let nav = layout
        .open_within(start, navigator(200, Some(A2)), OpenKind::Target, &rows)
        .expect("the navigator opens");
    let line = layout
        .open_within(
            nav,
            timeline(201, Some(A1)),
            OpenKind::Beside(Axis::Horizontal, Side::After),
            &rows,
        )
        .expect("the timeline opens");
    (layout, line, nav)
}

/// The four checked edits beside `open_within`.
#[derive(Clone, Copy, Debug)]
enum Adding {
    Insert,
    Split,
    Replace,
    ThreadTab,
}

const ADDING: [Adding; 4] = [
    Adding::Insert,
    Adding::Split,
    Adding::Replace,
    Adding::ThreadTab,
];

/// Runs `edit` with `facts` on `layout`, checked with `rows` or plain
/// without, at `panel` (replace, thread tab) or `group` (insert, split).
/// A plain edit's refusal comes back as `ProfileError::Edit`.
fn add(
    layout: &mut Layout,
    edit: Adding,
    (panel, group, index): (PanelId, NodeId, usize),
    facts: PanelFacts,
    rows: Option<&[AccountHome]>,
) -> Result<PanelId, ProfileError> {
    let (axis, side) = (Axis::Vertical, Side::Before);
    match (edit, rows) {
        (Adding::Insert, Some(rows)) => layout.insert_within(facts, group, index, rows),
        (Adding::Insert, None) => layout
            .insert(facts, group, index)
            .map_err(ProfileError::Edit),
        (Adding::Split, Some(rows)) => layout.split_within(group, axis, side, facts, rows),
        (Adding::Split, None) => layout
            .split(group, axis, side, facts)
            .map_err(ProfileError::Edit),
        (Adding::Replace, Some(rows)) => layout.replace_context_within(panel, facts, rows),
        (Adding::Replace, None) => layout
            .replace_context(panel, facts)
            .map_err(ProfileError::Edit),
        (Adding::ThreadTab, Some(rows)) => layout.open_thread_tab_within(panel, facts, true, rows),
        (Adding::ThreadTab, None) => layout
            .open_thread_tab(panel, facts, true)
            .map_err(ProfileError::Edit),
    }
}

/// LT-49: each of the four edits beside `open_within`, with a new context
/// of every kind of panel, at a live target: a panel the test's table
/// admits in the window is made exactly as the plain edit makes it on a
/// twin, and any other is refused for the profile with nothing changed.
/// The profile stays `P` either way (LT-48).
#[test]
fn lt49_each_checked_edit_follows_the_table() {
    let rows = homes();
    let mut made = 0_u32;
    for edit in ADDING {
        for (context, choice) in (300_u64..).zip(ACCOUNTS) {
            let facts = timeline(context, choice);
            let (mut checked, line, _) = base();
            let (mut plain, _, _) = base();
            let group = checked.group_of(line).expect("the timeline's group");
            let before = whole(&checked);
            let answer = add(&mut checked, edit, (line, group, 0), facts, Some(&rows));
            if belongs(facts.accounts, P) {
                let wanted = add(&mut plain, edit, (line, group, 0), facts, None);
                let new = wanted.expect("the plain edit makes the panel");
                assert_eq!(answer, wanted, "{edit:?} of {facts:?}");
                assert_eq!(whole(&checked), whole(&plain), "{edit:?} of {facts:?}");
                assert_eq!(checked.facts(new), Some(facts));
                made += 1;
            } else {
                assert_eq!(
                    answer,
                    Err(ProfileError::OtherProfile),
                    "{edit:?} of {facts:?}"
                );
                assert_eq!(whole(&checked), before, "a refusal changes nothing");
            }
            assert_eq!(checked.profile(), ProfileRef::new(P));
        }
    }
    assert_eq!(made, 16, "four admitted kinds of panel for each edit");
}

/// LT-49: with a panel the window admits, a checked edit passes the plain
/// edit's refusal on: at a closed panel and its group, at an index past
/// the end, and a thread tab from a panel that is not a timeline. With a
/// panel of another profile at the closed target the edit is refused and
/// nothing changes; which of the two refusals it gives is Q267's.
#[test]
fn lt49_checked_edits_pass_the_plain_edits_refusals_on() {
    let rows = homes();
    // The navigator closed: it and its group are gone.
    let closed = |layout: &mut Layout, nav: PanelId| {
        let group = layout.group_of(nav).expect("the navigator's group");
        layout.close(nav).expect("the navigator closes");
        (nav, group)
    };
    for edit in ADDING {
        let mine = timeline(400, Some(A2));
        let (mut checked, _, nav) = base();
        let (mut plain, _, _) = base();
        let (panel, group) = closed(&mut checked, nav);
        let _same = closed(&mut plain, nav);
        let before = whole(&checked);
        let answer = add(&mut checked, edit, (panel, group, 0), mine, Some(&rows));
        let wanted = add(&mut plain, edit, (panel, group, 0), mine, None);
        assert!(matches!(wanted, Err(ProfileError::Edit(_))), "{edit:?}");
        assert_eq!(answer, wanted, "{edit:?} at a closed target");
        assert_eq!(whole(&checked), before);
        for foreign in NOT_AT_HOME_IN_P {
            let theirs = timeline(401, Some(foreign));
            let answer = add(&mut checked, edit, (panel, group, 0), theirs, Some(&rows));
            let _refusal = answer.expect_err("a panel of another profile is refused");
            assert_eq!(whole(&checked), before);
        }
    }
    // An index past the end of the group.
    let (mut checked, line, _) = base();
    let (mut plain, _, _) = base();
    let group = checked.group_of(line).expect("the timeline's group");
    let mine = timeline(402, Some(A1));
    let answer = checked.insert_within(mine, group, 9, &rows);
    let wanted = plain.insert(mine, group, 9);
    assert_eq!(wanted, Err(EditError::OutOfRange));
    assert_eq!(answer, Err(ProfileError::Edit(EditError::OutOfRange)));
    // A thread tab from the navigator, which is not a timeline.
    let (mut checked, _, nav) = base();
    let (mut plain, _, _) = base();
    let answer = checked.open_thread_tab_within(nav, mine, true, &rows);
    let wanted = plain.open_thread_tab(nav, mine, true);
    let _refusal = wanted.expect_err("a navigator opens no thread tab");
    assert_eq!(answer, wanted.map_err(ProfileError::Edit));
    assert_eq!(whole(&checked), whole(&plain));
    // And the same edits with nothing wrong succeed.
    let (mut checked, line, _) = base();
    let group = checked.group_of(line).expect("the timeline's group");
    let made = checked.insert_within(mine, group, 1, &rows);
    let _made = made.expect("the insert succeeds");
    let made = checked.open_thread_tab_within(line, timeline(403, Some(A1)), true, &rows);
    let _made = made.expect("the thread tab opens");
}

/// LT-49, LT-51, LT-48: over random runs of all five checked edits, with
/// closes, undos, redos, reopens, jumps and `close_account`, in two windows
/// of profile `P` and one of `Q`: a panel the table admits is never
/// refused for the profile, any other is refused with nothing changed, no
/// window ever holds a panel of another profile's account, and every
/// window keeps the profile it was made with.
#[test]
fn lt51_checked_edits_keep_every_window_within_its_profile() {
    let rows = homes();
    let profiles = [P, P, Q];
    let mut made = [0_u32; 5];
    let mut refused = 0_u32;
    for seed in 0..40_u64 {
        let mut dice = Dice(1000 + seed);
        let mut windows = profiles
            .map(|profile| Layout::single(ContextKey::new(START), ProfileRef::new(profile)));
        let mut next_context = 2000_u64;
        for step in 0..150 {
            let at = dice.roll(3);
            let window = &mut windows[at];
            let roll = dice.roll(14);
            if roll < 10 {
                let choice = ACCOUNTS[dice.roll(ACCOUNTS.len())];
                next_context += 1;
                let facts = timeline(next_context, choice);
                let panels = window.panels();
                let panel = panels[dice.roll(panels.len())];
                let group = window.group_of(panel).expect("a panel is in a group");
                let before = whole(window);
                let which = dice.roll(5);
                let answer = match which {
                    0 => {
                        let kind = if dice.roll(3) == 0 {
                            OpenKind::Beside(Axis::Horizontal, Side::After)
                        } else {
                            OpenKind::Target
                        };
                        window.open_within(panel, facts, kind, &rows)
                    }
                    k => add(window, ADDING[k - 1], (panel, group, 0), facts, Some(&rows)),
                };
                if belongs(facts.accounts, profiles[at]) {
                    assert_ne!(
                        answer,
                        Err(ProfileError::OtherProfile),
                        "seed {seed} step {step}: {facts:?}"
                    );
                    if answer.is_ok() {
                        made[which] += 1;
                    }
                } else {
                    let _refusal = answer.expect_err("a panel of another profile is refused");
                    assert_eq!(whole(window), before, "seed {seed} step {step}");
                    refused += 1;
                }
            } else if roll == 10 {
                let panels = window.panels();
                let pick = panels[dice.roll(panels.len())];
                let _refused = window.close(pick);
            } else if roll == 11 {
                let _refused = if dice.roll(2) == 0 {
                    window.undo()
                } else {
                    window.redo()
                };
            } else if roll == 12 {
                if dice.roll(2) == 0 {
                    let _refused = window.reopen_closed();
                } else {
                    let _refused = window.jump(dice.roll(2) == 0);
                }
            } else {
                let account = [A1, A2, B1][dice.roll(3)];
                let _refused = window.close_account(AcctRef::new(account));
            }
            for (window, profile) in windows.iter().zip(profiles) {
                let found = strangers(window, profile);
                assert!(
                    found.is_empty(),
                    "seed {seed} step {step}: a window of profile {profile} holds {found:?}"
                );
                assert_eq!(window.profile(), ProfileRef::new(profile));
            }
        }
    }
    assert!(
        made.iter().all(|count| *count > 20),
        "each checked edit made panels: {made:?}"
    );
    assert!(refused > 100, "the profile check refused often: {refused}");
}

/// A region whose tree is one tab group holding `panels`, the first one
/// active.
fn one_group(panels: &[PanelFacts], size: u32) -> RegionDesc {
    RegionDesc {
        nodes: vec![NodeDesc::Tabs {
            parent: None,
            depth: 0,
            panels: (0..panels.len()).collect(),
            active: 0,
            collapsed: false,
        }],
        root: Some(0),
        panels: panels
            .iter()
            .map(|facts| PanelDesc {
                facts: *facts,
                group: 0,
                thread_of: None,
                preview_of: None,
            })
            .collect(),
        size,
        visibility: Visibility::Shown,
    }
}

/// A hidden dock with no tree.
fn empty_dock(size: u32) -> RegionDesc {
    RegionDesc {
        nodes: Vec::new(),
        root: None,
        panels: Vec::new(),
        size,
        visibility: Visibility::Hidden,
    }
}

/// A description built by hand: the centre's panels in one group, the
/// left dock's in another, focus on the centre.
fn described(centre: &[PanelFacts], left: &[PanelFacts]) -> LayoutDesc {
    LayoutDesc {
        centre: one_group(centre, 0),
        left: if left.is_empty() {
            empty_dock(DOCK_MIN_EM)
        } else {
            one_group(left, DOCK_MIN_EM)
        },
        right: empty_dock(DOCK_MIN_EM),
        bottom: empty_dock(DOCK_MIN_LINES),
        links: Vec::new(),
        focus: NodeRef {
            region: Region::Centre,
            index: 0,
        },
        mru: None,
    }
}

/// A description whose centre has no tree to load.
fn broken(mut d: LayoutDesc) -> LayoutDesc {
    d.centre.root = Some(9);
    d
}

/// A description whose left dock is not well formed: its group's active
/// tab is past its end.
fn broken_dock(mut d: LayoutDesc) -> LayoutDesc {
    if let Some(NodeDesc::Tabs { active, .. }) = d.left.nodes.first_mut() {
        *active = 9;
    }
    d
}

/// A description of panels the window admits: three timelines, of `A1`,
/// of no account and of all, and a navigator of `second` in the dock.
fn admitted(second: Option<u32>) -> LayoutDesc {
    described(
        &[
            timeline(500, Some(A1)),
            timeline(501, None),
            timeline(502, Some(0)),
        ],
        &[navigator(503, second)],
    )
}

/// LT-50, LT-48: each checked loader, over descriptions built by hand whose
/// panels the window admits, gives what the plain loader gives, of the
/// profile it was asked for: `from_nested_within`, `prune_within` with
/// panels pruned, `restore_session_within` with a whole session, a session
/// whose dock is replaced and a session that does not load, and
/// `apply_layout_within` carrying the focused timeline over. A loader's own
/// refusal is passed on.
#[test]
fn lt50_a_loader_of_admitted_panels_is_the_plain_loader() {
    let rows = homes();
    let start = ContextKey::new(START);
    let mine = ProfileRef::new(P);
    for second in AT_HOME_IN_P {
        let d = admitted(second);
        let fallback = described(&[timeline(510, Some(A2))], &[navigator(511, Some(0))]);

        let (checked, dropped) =
            Layout::from_nested_within(&d, start, mine, &rows, &[]).expect("it loads");
        assert_eq!(
            dropped,
            Dropped {
                panels: 0,
                other_profile: 0
            }
        );
        let plain = Layout::from_nested(&d, start, mine).expect("it loads");
        assert_eq!(whole(&checked), whole(&plain), "{second:?}");
        assert_eq!(checked.profile(), mine);
        assert_eq!(
            Layout::from_nested_within(&broken(admitted(second)), start, mine, &rows, &[]).err(),
            Layout::from_nested(&broken(admitted(second)), start, mine).err(),
        );

        for unavailable in [
            vec![],
            vec![PanelRef {
                region: Region::Centre,
                index: 1,
            }],
            vec![
                PanelRef {
                    region: Region::Left,
                    index: 0,
                },
                PanelRef {
                    region: Region::Centre,
                    index: 0,
                },
            ],
        ] {
            let (checked, _) =
                Layout::prune_within(&d, &unavailable, start, mine, &rows).expect("it loads");
            let plain = Layout::prune(&d, &unavailable, start, mine).expect("it loads");
            assert_eq!(whole(&checked), whole(&plain), "{unavailable:?}");
            assert_eq!(checked.profile(), mine);
        }

        for session in [
            admitted(second),
            broken_dock(admitted(second)),
            broken(admitted(second)),
        ] {
            let (checked, checked_report) =
                Layout::restore_session_within(&session, &fallback, start, mine, &rows, &[]);
            let (plain, plain_report) = Layout::restore_session(&session, &fallback, start, mine);
            assert_eq!(whole(&checked), whole(&plain));
            assert_eq!(format!("{checked_report:?}"), format!("{plain_report:?}"));
            assert_eq!(checked.profile(), mine);
        }

        let (window, _, _) = base();
        let (checked, _) = window
            .apply_layout_within(&d, &rows, &[])
            .expect("it applies");
        let plain = window.apply_layout(&d).expect("it applies");
        assert_eq!(whole(&checked), whole(&plain));
        assert_eq!(checked.profile(), mine);
        assert!(
            checked
                .panels()
                .into_iter()
                .any(|p| checked.facts(p) == Some(timeline(201, Some(A1)))),
            "the focused timeline was carried over"
        );
        assert_eq!(
            window
                .apply_layout_within(&broken(admitted(second)), &rows, &[])
                .err(),
            window.apply_layout(&broken(admitted(second))).err(),
        );
    }
}

/// LT-50, LT-51: a panel of another profile's account, or of one listed
/// twice or not at all, in each place a loader meets one (a centre tab,
/// the dock, among the pruned panels, in a session's dock that
/// `restore_session` replaces, in a fallback it does not use, and as the
/// panel `apply_layout` carries over), never reaches a window a checked
/// loader gives, and the window is of the profile asked for. The same
/// description with an admitted account in that place loads as the plain
/// loader loads it. The plain loaders show that each place does what it
/// says: they keep the panel, prune it, replace the dock, use the fallback
/// or not, and carry the panel over. Whether such a description is refused
/// whole is Q267's.
#[test]
fn lt50_no_loader_gives_a_window_another_profiles_panel() {
    let rows = homes();
    let start = ContextKey::new(START);
    let mine = ProfileRef::new(P);
    let fine = |layout: &Layout| {
        assert_eq!(strangers(layout, P), Vec::new());
        assert_eq!(layout.profile(), mine);
    };
    let fallback_with = |choice: Option<u32>| described(&[timeline(610, choice)], &[]);
    // The panel in question as the centre's second tab, or in the dock.
    let places: [fn(Option<u32>) -> LayoutDesc; 2] = [centre_tab, admitted];
    for foreign in NOT_AT_HOME_IN_P {
        for place in places {
            // The admitted twin loads as the plain loader loads it.
            let twin = place(Some(A2));
            let (checked, _) =
                Layout::from_nested_within(&twin, start, mine, &rows, &[]).expect("loads");
            let plain = Layout::from_nested(&twin, start, mine).expect("loads");
            assert_eq!(whole(&checked), whole(&plain));

            let d = place(Some(foreign));
            // The plain loaders keep the panel: the description holds it.
            let plain = Layout::from_nested(&d, start, mine).expect("the plain loader loads it");
            assert!(
                !strangers(&plain, P).is_empty(),
                "the plain loader keeps it"
            );
            let (window, _, _) = base();
            let plain = window
                .apply_layout(&d)
                .expect("the plain loader applies it");
            assert!(
                !strangers(&plain, P).is_empty(),
                "the plain loader keeps it"
            );
            if let Ok((layout, _)) = Layout::from_nested_within(&d, start, mine, &rows, &[]) {
                fine(&layout);
            }
            if let Ok((layout, _)) = Layout::prune_within(&d, &Vec::new(), start, mine, &rows) {
                fine(&layout);
            }
            let (layout, _) =
                Layout::restore_session_within(&d, &fallback_with(None), start, mine, &rows, &[]);
            fine(&layout);
            let (window, _, _) = base();
            if let Ok((layout, _)) = window.apply_layout_within(&d, &rows, &[]) {
                fine(&layout);
            }
        }
        // Among the pruned panels: the centre's second tab.
        let pruned = vec![PanelRef {
            region: Region::Centre,
            index: 1,
        }];
        let plain = Layout::prune(&centre_tab(Some(foreign)), &pruned, start, mine)
            .expect("the plain loader prunes it");
        assert_eq!(strangers(&plain, P), Vec::new(), "the panel is pruned");
        if let Ok((layout, _)) =
            Layout::prune_within(&centre_tab(Some(foreign)), &pruned, start, mine, &rows)
        {
            fine(&layout);
        }
        // In a session's dock that is replaced by the fallback's.
        let session = broken_dock(admitted(Some(foreign)));
        let fallback = described(&[timeline(611, None)], &[navigator(612, Some(A1))]);
        let (plain, report) = Layout::restore_session(&session, &fallback, start, mine);
        assert!(
            report
                .rejected
                .iter()
                .any(|(region, _)| *region == Region::Left),
            "the session's dock is replaced: {report:?}"
        );
        assert_eq!(strangers(&plain, P), Vec::new(), "with the fallback's dock");
        let (layout, _) =
            Layout::restore_session_within(&session, &fallback, start, mine, &rows, &[]);
        fine(&layout);
        // In a fallback that is not used, and one that is.
        for (session, used) in [
            (admitted(Some(A2)), false),
            (broken(admitted(Some(A2))), true),
        ] {
            let (plain, report) =
                Layout::restore_session(&session, &fallback_with(Some(foreign)), start, mine);
            assert_eq!(
                !strangers(&plain, P).is_empty(),
                used,
                "the fallback is used: {report:?}"
            );
            assert_eq!(matches!(report.case, SessionCase::AsWritten), !used);
            let (layout, _) = Layout::restore_session_within(
                &session,
                &fallback_with(Some(foreign)),
                start,
                mine,
                &rows,
                &[],
            );
            fine(&layout);
        }
        // As the focused panel `apply_layout` carries over.
        let (window, panels) = window_with(&[Some(A1), Some(foreign)], 620);
        assert_eq!(window.focused_panel(), panels[1]);
        let plain = window
            .apply_layout(&admitted(None))
            .expect("the plain loader applies it");
        assert!(
            !strangers(&plain, P).is_empty(),
            "the panel is carried over"
        );
        if let Ok((layout, _)) = window.apply_layout_within(&admitted(None), &rows, &[]) {
            fine(&layout);
        }
        let (window, _) = window_with(&[Some(A1), Some(A2)], 620);
        let (checked, _) = window
            .apply_layout_within(&admitted(None), &rows, &[])
            .expect("the admitted twin applies");
        let plain = window.apply_layout(&admitted(None)).expect("it applies");
        assert_eq!(whole(&checked), whole(&plain));
        fine(&checked);
    }
}

/// A description of a timeline of `A1` and one of `choice` as the centre's
/// two tabs, and a navigator of no account in the dock.
fn centre_tab(choice: Option<u32>) -> LayoutDesc {
    described(
        &[timeline(600, Some(A1)), timeline(601, choice)],
        &[navigator(602, None)],
    )
}

/// LT-50: each checked loader drops the panels the shell names as ones it
/// cannot show, those alone, and counts them; a dock left empty is no
/// longer shown; an entry past its region's table names nothing. The
/// shell names such panels when it restores a saved window (D110).
#[test]
fn lt50_each_checked_loader_drops_what_the_shell_cannot_show() {
    let rows = homes();
    let start = ContextKey::new(START);
    let mine = ProfileRef::new(P);
    let fallback = described(&[timeline(510, Some(A2))], &[navigator(511, Some(0))]);
    let at = |region, index| PanelRef { region, index };
    let contexts = |layout: &Layout| -> Vec<u64> {
        let mut all: Vec<u64> = picture(layout)
            .into_iter()
            .map(|(_, facts)| facts.context.raw())
            .collect();
        all.sort_unstable();
        all
    };
    for (unavailable, kept) in [
        (vec![at(Region::Centre, 1)], vec![500, 502, 503]),
        (
            vec![at(Region::Left, 0), at(Region::Centre, 0)],
            vec![501, 502],
        ),
        (vec![at(Region::Centre, 9)], vec![500, 501, 502, 503]),
    ] {
        let d = admitted(Some(A1));
        let gone: Vec<u64> = [500, 501, 502, 503]
            .into_iter()
            .filter(|c| !kept.contains(c))
            .collect();
        let dropped = Dropped {
            panels: gone.len(),
            other_profile: 0,
        };

        let (layout, counted) =
            Layout::from_nested_within(&d, start, mine, &rows, &unavailable).expect("it loads");
        assert_eq!(contexts(&layout), kept, "{unavailable:?}");
        assert_eq!(counted, dropped);
        assert_eq!(layout.profile(), mine);
        let desc = layout.describe().expect("it describes");
        assert_eq!(
            desc.left.root.is_some(),
            kept.contains(&503),
            "the dock has a tree while it has a panel"
        );

        let (layout, report) =
            Layout::restore_session_within(&d, &fallback, start, mine, &rows, &unavailable);
        assert_eq!(report.case, SessionCase::AsWritten);
        assert_eq!(contexts(&layout), kept, "{unavailable:?}");
        assert_eq!(report.dropped, dropped);
        assert_eq!(report.rejected, Vec::new());

        let (window, _, _) = base();
        let (layout, counted) = window
            .apply_layout_within(&d, &rows, &unavailable)
            .expect("it applies");
        let now = contexts(&layout);
        assert!(kept.iter().all(|c| now.contains(c)), "{now:?}");
        assert!(gone.iter().all(|c| !now.contains(c)), "{now:?}");
        assert_eq!(counted, dropped);
    }
}
