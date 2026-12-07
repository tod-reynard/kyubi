// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the layout's profile check (component 1 of verification.md,
//! LT-44 to LT-46), from the shell that is to call it. A window belongs to
//! one profile and shows only that profile's accounts (D37): the tests
//! keep their own table of which account is in which profile, written
//! apart from the specification, and check `admits`, `open_within` and
//! `transfer_within` against it, then walk random edits over three windows
//! and look for a panel of another profile's account after each one.
//! `kyubi-ui` still calls plain `open`, and no window is moved between yet.

use kyubi_core::layout::{
    AccountHome, AcctRef, Axis, ContextKey, Dest, EditError, Layout, NodeView, OpenKind,
    PanelAccounts, PanelFacts, PanelId, PanelRole, ProfileError, ProfileRef, Region, Side,
    TransferItem, admits,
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
    let mut layout = Layout::single(ContextKey::new(START));
    let from = layout.focused_panel();
    let mine = timeline(100, Some(A1));
    let opened = layout
        .open_within(from, mine, OpenKind::Target, &rows, ProfileRef::new(P))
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
            ProfileRef::new(P),
        );
        assert_eq!(refused, Err(ProfileError::OtherProfile), "account {choice}");
        assert_eq!(picture(&layout), before, "a refused open changes nothing");
    }
    // The same panels are welcome where their account is at home.
    let mut other = Layout::single(ContextKey::new(START));
    let from = other.focused_panel();
    let theirs = timeline(101, Some(B1));
    let opened = other
        .open_within(from, theirs, OpenKind::Target, &rows, ProfileRef::new(Q))
        .expect("an account of the other profile opens in its own window");
    assert_eq!(other.facts(opened), Some(theirs));
}

/// LT-44: the profile is asked first, and what `open` refuses comes back
/// as `open`'s own reason.
#[test]
fn lt44_open_within_passes_opens_refusals_on() {
    let rows = homes();
    let mut layout = Layout::single(ContextKey::new(START));
    let from = layout.focused_panel();
    let opened = layout
        .open_within(
            from,
            timeline(100, Some(A1)),
            OpenKind::Target,
            &rows,
            ProfileRef::new(P),
        )
        .expect("the first panel opens");
    let closed = layout.close(opened);
    assert_eq!(closed.err(), None, "the panel closes");
    // `opened` no longer names a panel: `open` answers `Stale`.
    let stale = layout.open_within(
        opened,
        timeline(104, Some(A2)),
        OpenKind::Target,
        &rows,
        ProfileRef::new(P),
    );
    assert_eq!(stale, Err(ProfileError::Edit(EditError::Stale)));
    // For a panel of another profile the answer is the profile's, also
    // from a stale opener.
    let foreign = layout.open_within(
        opened,
        timeline(105, Some(B1)),
        OpenKind::Target,
        &rows,
        ProfileRef::new(P),
    );
    assert_eq!(foreign, Err(ProfileError::OtherProfile));
}

/// A window that holds one timeline of each of the accounts given, as the
/// tabs of one group of the centre, in order, and the panels. The panels
/// arrive by plain `insert`, as a window whose registry rows have since
/// changed would hold them.
fn window_with(choices: &[Option<u32>], first_context: u64) -> (Layout, Vec<PanelId>) {
    let mut layout = Layout::single(ContextKey::new(START));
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

/// LT-44: `transfer_within` moves a panel into a window of its account's
/// profile, with its facts, and refuses to move it into a window of
/// another profile, leaving both windows as they were. Panels that name no
/// account, or all, move anywhere.
#[test]
fn lt44_transfer_within_refuses_another_profiles_window() {
    let rows = homes();
    for choice in ACCOUNTS {
        for to_profile in [P, Q] {
            let (mut source, panels) = window_with(&[choice, Some(A2)], 200);
            let mut dest = Layout::single(ContextKey::new(START));
            let before = (picture(&source), picture(&dest));
            let moved = source.transfer_within(
                TransferItem::Panel(panels[0]),
                &mut dest,
                Dest::Region(Region::Centre),
                &rows,
                ProfileRef::new(to_profile),
            );
            let named = accounts(choice);
            if belongs(named, to_profile) {
                let moved = moved.expect("an admitted panel moves");
                assert_eq!(moved.panels.len(), 1);
                let (old, new) = moved.panels[0];
                assert_eq!(old, panels[0]);
                assert_eq!(source.facts(old), None, "the panel left its window");
                assert_eq!(dest.facts(new), Some(timeline(200, choice)));
            } else {
                assert_eq!(
                    moved.map(|t| t.panels.len()),
                    Err(ProfileError::OtherProfile),
                    "{named:?} into profile {to_profile}"
                );
                assert_eq!((picture(&source), picture(&dest)), before);
            }
        }
    }
}

/// LT-44: a group moves whole or not at all: one panel of another
/// profile's account in it refuses the group, wherever in the group it is.
#[test]
fn lt44_a_group_with_one_stranger_does_not_move() {
    let rows = homes();
    for stranger_at in 0..3 {
        let mut choices = [Some(A1), Some(A2), None];
        choices[stranger_at] = Some(B1);
        let (mut source, panels) = window_with(&choices, 300);
        let group = source.group_of(panels[0]).expect("the panel is in a group");
        let mut dest = Layout::single(ContextKey::new(START));
        let before = (picture(&source), picture(&dest));
        let moved = source.transfer_within(
            TransferItem::Group(group),
            &mut dest,
            Dest::Region(Region::Right),
            &rows,
            ProfileRef::new(P),
        );
        assert_eq!(
            moved.map(|t| t.panels.len()),
            Err(ProfileError::OtherProfile),
            "the stranger at tab {stranger_at}"
        );
        assert_eq!((picture(&source), picture(&dest)), before);
    }
    // Without the stranger the group moves, in order.
    let (mut source, panels) = window_with(&[Some(A1), Some(A2), None], 300);
    let group = source.group_of(panels[0]).expect("the panel is in a group");
    let mut dest = Layout::single(ContextKey::new(START));
    let moved = source
        .transfer_within(
            TransferItem::Group(group),
            &mut dest,
            Dest::Region(Region::Right),
            &rows,
            ProfileRef::new(P),
        )
        .expect("a group of the profile's own accounts moves");
    let olds: Vec<PanelId> = moved.panels.iter().map(|(old, _)| *old).collect();
    assert_eq!(olds, panels);
    let none: [(u64, PanelFacts); 0] = [];
    assert_eq!(strangers(&dest, P), none);
}

/// LT-44: an item that cannot leave is refused for that reason, before the
/// profile is asked: `transfer`'s first refusals come first.
#[test]
fn lt44_an_item_that_cannot_leave_is_refused_as_before() {
    let rows = homes();
    let mut source = Layout::single(ContextKey::new(START));
    let start = source.focused_panel();
    let mut dest = Layout::single(ContextKey::new(START));
    let moved = source.transfer_within(
        TransferItem::Panel(start),
        &mut dest,
        Dest::Region(Region::Centre),
        &rows,
        ProfileRef::new(Q),
    );
    assert_eq!(
        moved.map(|t| t.panels.len()),
        Err(ProfileError::Edit(EditError::StartPanel))
    );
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

/// LT-45, LT-46: over random runs of opens, transfers, closes, undos,
/// redos, reopens and jumps in two windows of profile `P` and one of `Q`,
/// with every opened and moved panel behind the profile check, no window
/// ever holds a panel bound to an account of another profile. Since undo,
/// redo, reopening and the jump list bring panels back from the
/// workspace's histories, that covers what the histories hold as well.
/// A refusal for the profile leaves the windows as they were.
#[test]
fn lt45_no_window_ever_holds_another_profiles_account() {
    let rows = homes();
    let profiles = [P, P, Q];
    let mut refused = 0_u32;
    let mut moved = 0_u32;
    for seed in 0..40_u64 {
        let mut dice = Dice(seed);
        let mut windows = [
            Layout::single(ContextKey::new(START)),
            Layout::single(ContextKey::new(START)),
            Layout::single(ContextKey::new(START)),
        ];
        let mut next_context = 1000_u64;
        for step in 0..120 {
            let at = dice.roll(3);
            let window = ProfileRef::new(profiles[at]);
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
                    let answer = windows[at].open_within(from, facts, kind, &rows, window);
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
                4..=5 => {
                    let to = (at + 1 + dice.roll(2)) % 3;
                    let panels = windows[at].panels();
                    let pick = panels[dice.roll(panels.len())];
                    let item = match windows[at].group_of(pick) {
                        Some(group) if dice.roll(3) == 0 => TransferItem::Group(group),
                        _ => TransferItem::Panel(pick),
                    };
                    let before = (picture(&windows[at]), picture(&windows[to]));
                    let (low, high) = windows.split_at_mut(at.max(to));
                    let (source, dest) = if at < to {
                        (&mut low[at], &mut high[0])
                    } else {
                        (&mut high[0], &mut low[to])
                    };
                    let answer = source.transfer_within(
                        item,
                        dest,
                        Dest::Region(Region::Centre),
                        &rows,
                        ProfileRef::new(profiles[to]),
                    );
                    match answer {
                        Ok(_) => moved += 1,
                        Err(ProfileError::OtherProfile) => {
                            refused += 1;
                            assert_eq!(
                                (picture(&windows[at]), picture(&windows[to])),
                                before,
                                "seed {seed} step {step}: a refused transfer changes nothing"
                            );
                        }
                        Err(ProfileError::Edit(_)) => {}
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
    assert!(moved > 100, "panels moved between windows often: {moved}");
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
