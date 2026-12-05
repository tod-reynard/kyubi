// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The navigator's lists and space edits: which tabs the navigator shows
//! for the browsed account, which rooms a tab lists, which tab stays when
//! the account's spaces change, and which accounts may edit a space's
//! children.
//!
//! Component 14 of [verification.md](../../../docs/verification.md),
//! properties RL-7, RL-8 and RL-10 to RL-15. The merged cross-account room
//! list the component was first written for is superseded (D38, D59): its
//! properties RL-2, RL-4, RL-5 and RL-9 are withdrawn, and RL-1, RL-3 and
//! RL-6 wait for the navigator's all-accounts view. What is here is over
//! one account's lists, so that another navigation view can be built on
//! the same functions (D59):
//!
//! - [`nav_tabs`]: the pinned tab of rooms outside any space, then the
//!   account's top-level spaces in the order given;
//! - [`tab_lists`] and [`tab_entries`]: the pinned tab lists the rooms the
//!   account has not left that are no space and in no space's list, and a
//!   space's tab the rooms it has not left that the space's own list holds;
//! - [`kept_tab`]: the browsed tab stays while it is one of the account's
//!   tabs, and the pinned tab takes its place when it is not;
//! - [`space_editors`] and [`space_edit_permit`]: an account is offered
//!   for adding or removing a space's child exactly when it has joined the
//!   space and its power level reaches the level `m.space.child` requires
//!   there, a creator of a room whose version gives creators unlimited
//!   power being above every level (GT-6); the edit call takes the
//!   [`SpaceEditPermit`] by value.
//!
//! Accounts are the layout's interned accounts, and rooms and spaces are
//! the shell's interned keys, never room IDs.
use crate::layout::AcctRef;
use vstd::prelude::*;

verus! {

/// RL-10. The navigator's tabs for an account whose top-level joined spaces
/// are `spaces`, in that order: the pinned tab of rooms outside any space,
/// then one tab for each space.
pub closed spec fn spec_tabs(spaces: Seq<u64>) -> Seq<Tab> {
    Seq::new(
        spaces.len() + 1,
        |i: int|
            if i == 0 {
                Tab::Outside
            } else {
                Tab::Space(spaces[i - 1])
            },
    )
}

/// RL-14. Whether a tab is one of the account's tabs: the pinned tab
/// always, and a space's tab while the space is one of the account's
/// top-level joined spaces.
pub closed spec fn spec_has_tab(spaces: Seq<u64>, tab: Tab) -> bool {
    match tab {
        Tab::Outside => true,
        Tab::Space(space) => exists|i: int| 0 <= i < spaces.len() && #[trigger] spaces[i] == space,
    }
}

/// RL-14. The tab the navigator browses after the account's spaces changed:
/// the tab it browsed while that is still one of the account's tabs, and
/// the pinned tab otherwise.
pub closed spec fn spec_kept_tab(current: Tab, spaces: Seq<u64>) -> Tab {
    if spec_has_tab(spaces, current) {
        current
    } else {
        Tab::Outside
    }
}

/// Whether a space's list holds a room.
pub closed spec fn spec_list_holds(list: SpaceList, room: u64) -> bool {
    exists|j: int| 0 <= j < list.rooms@.len() && #[trigger] list.rooms@[j] == room
}

/// RL-11. Whether a room is in a space: some list, of a top-level space or
/// of a space below one, holds it.
pub closed spec fn spec_in_a_space(lists: Seq<SpaceList>, room: u64) -> bool {
    exists|i: int| 0 <= i < lists.len() && spec_list_holds(#[trigger] lists[i], room)
}

/// RL-12. Whether a room is a direct child of a space: a list of that
/// space, as a top-level space, holds it.
pub closed spec fn spec_child_of(lists: Seq<SpaceList>, space: u64, room: u64) -> bool {
    exists|i: int|
        0 <= i < lists.len() && (#[trigger] lists[i]).space == space && lists[i].top_level
            && spec_list_holds(lists[i], room)
}

/// RL-11, RL-12. Whether a tab lists a room of the browsed account. No tab
/// lists a room the account has left. The pinned tab lists a room that is
/// no space and is in no space; a space's tab lists the space's direct
/// children, rooms and subspaces alike.
pub closed spec fn spec_tab_lists(tab: Tab, room: RoomFacts, lists: Seq<SpaceList>) -> bool {
    !room.left && match tab {
        Tab::Outside => !room.is_space && !spec_in_a_space(lists, room.room),
        Tab::Space(space) => spec_child_of(lists, space, room.room),
    }
}

/// RL-7. Whether an account may add or remove a child of a space: it has
/// joined the space, and either it is a creator of a room whose version
/// gives creators unlimited power, or its power level reaches the level
/// the space requires for `m.space.child`.
pub closed spec fn spec_may_edit(account: EditorFacts) -> bool {
    account.joined && ((account.creators_unlimited && account.is_creator) || account.power
        >= account.required)
}

/// RL-15. Whether a space edit may be sent through an account: the
/// candidates name the account, and every entry that names it may edit.
pub closed spec fn spec_edit_allowed(candidates: Seq<EditorFacts>, account: AcctRef) -> bool {
    &&& exists|i: int| 0 <= i < candidates.len() && (#[trigger] candidates[i]).account == account
    &&& forall|i: int|
        0 <= i < candidates.len() && (#[trigger] candidates[i]).account == account
            ==> spec_may_edit(candidates[i])
}

/// One of the navigator's tabs for the browsed account.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    /// The pinned tab: the rooms outside any space.
    Outside,
    /// The tab of a top-level joined space, by its interned key.
    Space(u64),
}

/// One room of the browsed account's room list.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RoomFacts {
    /// The room, as an interned key.
    pub room: u64,
    /// Whether the account has left the room. A room it has joined, been
    /// invited to or knocked on is not left.
    pub left: bool,
    /// Whether the room is a space.
    pub is_space: bool,
}

/// What the browsed account knows of one joined space's rooms.
pub struct SpaceList {
    /// The space, as an interned key.
    pub space: u64,
    /// Whether the space is one of the account's top-level spaces, whose
    /// list holds its direct children; the list of a space below one holds
    /// every room under it.
    pub top_level: bool,
    /// The rooms and subspaces of the list, as interned keys.
    pub rooms: Vec<u64>,
}

/// What one local account's actor reports of a space, for an edit of the
/// space's children.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct EditorFacts {
    /// The account.
    pub account: AcctRef,
    /// Whether the account has joined the space.
    pub joined: bool,
    /// The account's power level in the space.
    pub power: i64,
    /// The level the space's power levels require for sending
    /// `m.space.child`.
    pub required: i64,
    /// Whether the space's room version gives creators unlimited power
    /// (version 12, MSC4289).
    pub creators_unlimited: bool,
    /// Whether the account's user is one of the space's creators.
    pub is_creator: bool,
}

/// What a space-edit permit names.
pub ghost struct EditModel {
    /// The account the edit is sent through.
    pub account: AcctRef,
    /// The space whose children are edited.
    pub space: u64,
}

/// The permission to add or remove one child of a space through an
/// account. Its fields are private and it cannot be copied: the only way to
/// one is [`space_edit_permit`], and the edit call takes it by value
/// (RL-15).
pub struct SpaceEditPermit {
    /// The account the edit is sent through.
    account: AcctRef,
    /// The space whose children are edited.
    space: u64,
    /// The candidates the permit was issued under. It is ghost state,
    /// erased from the built code; the underscore tells rustc the field is
    /// unread there on purpose.
    _issued: Ghost<Seq<EditorFacts>>,
}

impl View for SpaceEditPermit {
    type V = EditModel;

    closed spec fn view(&self) -> EditModel {
        EditModel { account: self.account, space: self.space }
    }
}

impl SpaceEditPermit {
    /// The candidates this permit was issued under.
    pub closed spec fn issued_under(self) -> Seq<EditorFacts> {
        self._issued@
    }

    /// RL-15. The account was one the candidates allowed the edit through
    /// when the permit was issued.
    #[verifier::type_invariant]
    spec fn issued_to_an_editor(self) -> bool {
        spec_edit_allowed(self._issued@, self@.account)
    }

    /// The account the edit is sent through.
    ///
    /// RL-15: the permit satisfies its invariant.
    pub fn account(&self) -> (account: AcctRef)
        ensures
            account == self@.account,
            spec_edit_allowed(self.issued_under(), self@.account),
    {
        proof {
            use_type_invariant(self);
        }
        self.account
    }

    /// The space whose children are edited.
    pub fn space(&self) -> (space: u64)
        ensures
            space == self@.space,
            spec_edit_allowed(self.issued_under(), self@.account),
    {
        proof {
            use_type_invariant(self);
        }
        self.space
    }
}

/// Decides the navigator's tabs for the browsed account, whose top-level
/// joined spaces are `spaces` in the order the account's actor gives them.
///
/// RL-10: the pinned tab of rooms outside any space comes first, then one
/// tab for each space, in that order and each once for each time it is
/// given. RL-8: the function has no precondition and never panics.
pub fn nav_tabs(spaces: &[u64]) -> (tabs: Vec<Tab>)
    ensures
        tabs@ == spec_tabs(spaces@),
        tabs@.len() == spaces@.len() + 1,
        tabs@[0] == Tab::Outside,
        forall|k: int|
            1 <= k <= spaces@.len() ==> #[trigger] tabs@[k] == Tab::Space(spaces@[k - 1]),
{
    let mut tabs: Vec<Tab> = Vec::new();
    tabs.push(Tab::Outside);
    let mut at: usize = 0;
    while at < spaces.len()
        invariant
            at <= spaces@.len(),
            tabs@.len() == at + 1,
            tabs@[0] == Tab::Outside,
            forall|k: int| 1 <= k <= at ==> #[trigger] tabs@[k] == Tab::Space(spaces@[k - 1]),
        decreases spaces@.len() - at,
    {
        tabs.push(Tab::Space(spaces[at]));
        at += 1;
    }
    assert(tabs@ =~= spec_tabs(spaces@));
    tabs
}

/// Decides the tab the navigator browses after the browsed account's
/// spaces changed: `current` is the tab it browsed, and `spaces` the
/// account's top-level joined spaces now.
///
/// RL-14: the tab stays while it is still one of the account's tabs, and
/// the pinned tab takes its place when its space is gone, so the navigator
/// never stays on the tab of a space the account left. RL-8: the function
/// has no precondition and never panics.
pub fn kept_tab(current: Tab, spaces: &[u64]) -> (tab: Tab)
    ensures
        tab == spec_kept_tab(current, spaces@),
        spec_has_tab(spaces@, tab),
        tab == current || tab == Tab::Outside,
        tab == current <==> spec_has_tab(spaces@, current),
{
    match current {
        Tab::Outside => Tab::Outside,
        Tab::Space(space) => {
            let mut at: usize = 0;
            while at < spaces.len()
                invariant
                    current == Tab::Space(space),
                    at <= spaces@.len(),
                    forall|i: int| 0 <= i < at ==> #[trigger] spaces@[i] != space,
                decreases spaces@.len() - at,
            {
                if spaces[at] == space {
                    return current;
                }
                at += 1;
            }
            Tab::Outside
        },
    }
}

/// Whether a space's list holds a room.
fn list_holds(list: &SpaceList, room: u64) -> (holds: bool)
    ensures
        holds == spec_list_holds(*list, room),
{
    let rooms = list.rooms.as_slice();
    let mut at: usize = 0;
    while at < rooms.len()
        invariant
            rooms@ == list.rooms@,
            at <= rooms@.len(),
            forall|j: int| 0 <= j < at ==> #[trigger] rooms@[j] != room,
        decreases rooms@.len() - at,
    {
        if rooms[at] == room {
            return true;
        }
        at += 1;
    }
    false
}

/// Decides whether a tab of the navigator lists a room of the browsed
/// account. `lists` holds, for each space the account's actor reports, the
/// rooms of its list: the direct children of a top-level space, and every
/// room under a space below one.
///
/// - RL-11: the pinned tab lists exactly the rooms the account has not
///   left that are no space and that no list holds.
/// - RL-12: a space's tab lists exactly the rooms and subspaces the account
///   has not left that the space's own top-level list holds.
/// - RL-8: the function has no precondition and never panics.
pub fn tab_lists(tab: Tab, room: RoomFacts, lists: &[SpaceList]) -> (listed: bool)
    ensures
        listed == spec_tab_lists(tab, room, lists@),
        room.left ==> !listed,
        tab is Outside && room.is_space ==> !listed,
{
    if room.left {
        return false;
    }
    match tab {
        Tab::Outside => {
            if room.is_space {
                return false;
            }
            let mut at: usize = 0;
            while at < lists.len()
                invariant
                    tab == Tab::Outside,
                    !room.left,
                    !room.is_space,
                    at <= lists@.len(),
                    forall|i: int|
                        0 <= i < at ==> !spec_list_holds(#[trigger] lists@[i], room.room),
                decreases lists@.len() - at,
            {
                if list_holds(&lists[at], room.room) {
                    return false;
                }
                at += 1;
            }
            true
        },
        Tab::Space(space) => {
            let mut at: usize = 0;
            while at < lists.len()
                invariant
                    tab == Tab::Space(space),
                    !room.left,
                    at <= lists@.len(),
                    forall|i: int|
                        0 <= i < at ==> !((#[trigger] lists@[i]).space == space
                            && lists@[i].top_level && spec_list_holds(lists@[i], room.room)),
                decreases lists@.len() - at,
            {
                if lists[at].space == space && lists[at].top_level && list_holds(
                    &lists[at],
                    room.room,
                ) {
                    return true;
                }
                at += 1;
            }
            false
        },
    }
}

/// Decides a tab's entries: the places in `rooms`, the browsed account's
/// room list, of the rooms the tab lists.
///
/// RL-13: the answer holds exactly the rooms [`tab_lists`] admits, each
/// once and in the order of `rooms`, and nothing that is not a room of the
/// browsed account's own list. RL-8: the function has no precondition and
/// never panics.
pub fn tab_entries(tab: Tab, rooms: &[RoomFacts], lists: &[SpaceList]) -> (entries: Vec<usize>)
    ensures
        forall|i: usize|
            #![trigger entries@.contains(i)]
            entries@.contains(i) <==> i < rooms@.len() && spec_tab_lists(
                tab,
                rooms@[i as int],
                lists@,
            ),
        forall|a: int, b: int|
            0 <= a < b < entries@.len() ==> #[trigger] entries@[a] < #[trigger] entries@[b],
{
    let mut entries: Vec<usize> = Vec::new();
    let mut at: usize = 0;
    while at < rooms.len()
        invariant
            at <= rooms@.len(),
            forall|a: int|
                0 <= a < entries@.len() ==> (#[trigger] entries@[a]) < at && spec_tab_lists(
                    tab,
                    rooms@[entries@[a] as int],
                    lists@,
                ),
            forall|x: int|
                0 <= x < at && spec_tab_lists(tab, #[trigger] rooms@[x], lists@)
                    ==> entries@.contains(x as usize),
            forall|a: int, b: int|
                0 <= a < b < entries@.len() ==> #[trigger] entries@[a] < #[trigger] entries@[b],
        decreases rooms@.len() - at,
    {
        if tab_lists(tab, rooms[at], lists) {
            proof {
                assert forall|x: int|
                    0 <= x < at && spec_tab_lists(
                        tab,
                        #[trigger] rooms@[x],
                        lists@,
                    ) implies entries@.push(at).contains(x as usize) by {
                    let a = choose|a: int| 0 <= a < entries@.len() && entries@[a] == x as usize;
                    assert(entries@.push(at)[a] == x as usize);
                }
                assert(entries@.push(at)[entries@.len() as int] == at);
            }
            entries.push(at);
        }
        at += 1;
    }
    entries
}

/// Whether an account may add or remove a child of a space (RL-7).
fn may_edit(account: EditorFacts) -> (may: bool)
    ensures
        may == spec_may_edit(account),
{
    account.joined && ((account.creators_unlimited && account.is_creator) || account.power
        >= account.required)
}

/// Decides which local accounts are offered for adding or removing a child
/// of a space. `candidates` holds what each account's actor reports of the
/// space, in registry order. The answer holds places in `candidates`.
///
/// RL-7: the accounts offered are exactly those that have joined the space
/// and whose power level reaches the level `m.space.child` requires there,
/// a creator of a room whose version gives creators unlimited power
/// counting as above every level (GT-6); each once, in the order given.
/// RL-8: the function has no precondition and never panics.
pub fn space_editors(candidates: &[EditorFacts]) -> (offered: Vec<usize>)
    ensures
        forall|i: usize|
            #![trigger offered@.contains(i)]
            offered@.contains(i) <==> i < candidates@.len() && spec_may_edit(candidates@[i as int]),
        forall|a: int, b: int|
            0 <= a < b < offered@.len() ==> #[trigger] offered@[a] < #[trigger] offered@[b],
{
    let mut offered: Vec<usize> = Vec::new();
    let mut at: usize = 0;
    while at < candidates.len()
        invariant
            at <= candidates@.len(),
            forall|a: int|
                0 <= a < offered@.len() ==> (#[trigger] offered@[a]) < at && spec_may_edit(
                    candidates@[offered@[a] as int],
                ),
            forall|x: int|
                0 <= x < at && spec_may_edit(#[trigger] candidates@[x]) ==> offered@.contains(
                    x as usize,
                ),
            forall|a: int, b: int|
                0 <= a < b < offered@.len() ==> #[trigger] offered@[a] < #[trigger] offered@[b],
        decreases candidates@.len() - at,
    {
        if may_edit(candidates[at]) {
            proof {
                assert forall|x: int|
                    0 <= x < at && spec_may_edit(#[trigger] candidates@[x]) implies offered@.push(
                    at,
                ).contains(x as usize) by {
                    let a = choose|a: int| 0 <= a < offered@.len() && offered@[a] == x as usize;
                    assert(offered@.push(at)[a] == x as usize);
                }
                assert(offered@.push(at)[offered@.len() as int] == at);
            }
            offered.push(at);
        }
        at += 1;
    }
    offered
}

/// Decides whether an edit of the children of `space` may be sent through
/// `account`, given what each local account's actor reports of the space.
///
/// RL-15: a permit is issued exactly when the candidates name the account
/// and every entry that names it may edit (RL-7), and it names that account
/// and that space. An account the candidates do not name, one that has not
/// joined the space and one whose power level is too low get none. RL-8:
/// the function has no precondition and never panics.
pub fn space_edit_permit(space: u64, candidates: &[EditorFacts], account: AcctRef) -> (permit:
    Option<SpaceEditPermit>)
    ensures
        permit is Some <==> spec_edit_allowed(candidates@, account),
        permit matches Some(issued) ==> issued@.account == account && issued@.space == space
            && issued.issued_under() == candidates@,
        permit is Some ==> exists|i: int|
            0 <= i < candidates@.len() && (#[trigger] candidates@[i]).account == account
                && spec_may_edit(candidates@[i]),
{
    let mut named = false;
    let mut at: usize = 0;
    while at < candidates.len()
        invariant
            at <= candidates@.len(),
            named <==> exists|i: int| 0 <= i < at && (#[trigger] candidates@[i]).account == account,
            forall|i: int|
                0 <= i < at && (#[trigger] candidates@[i]).account == account ==> spec_may_edit(
                    candidates@[i],
                ),
        decreases candidates@.len() - at,
    {
        if candidates[at].account.same(account) {
            if !may_edit(candidates[at]) {
                assert(candidates@[at as int].account == account);
                return None;
            }
            named = true;
        }
        at += 1;
    }
    if named {
        Some(SpaceEditPermit { account, space, _issued: Ghost(candidates@) })
    } else {
        None
    }
}

/// RL-10. Tab order: the pinned tab first, then the account's top-level
/// spaces in the order given, one tab for each.
pub proof fn lemma_rl10_tab_order(spaces: Seq<u64>)
    ensures
        spec_tabs(spaces).len() == spaces.len() + 1,
        spec_tabs(spaces)[0] == Tab::Outside,
        forall|i: int|
            1 <= i <= spaces.len() ==> #[trigger] spec_tabs(spaces)[i] == Tab::Space(spaces[i - 1]),
{
}

/// RL-11. The pinned tab: it lists exactly the rooms the account has not
/// left that are no space and that no space's list holds, at any level.
pub proof fn lemma_rl11_pinned_tab(room: RoomFacts, lists: Seq<SpaceList>)
    ensures
        spec_tab_lists(Tab::Outside, room, lists) <==> !room.left && !room.is_space && forall|
            i: int,
            j: int,
        |
            0 <= i < lists.len() && 0 <= j < lists[i].rooms@.len() ==> #[trigger] lists[i].rooms@[j]
                != room.room,
{
    if !room.left && !room.is_space {
        if spec_in_a_space(lists, room.room) {
            let i = choose|i: int|
                0 <= i < lists.len() && spec_list_holds(#[trigger] lists[i], room.room);
            let j = choose|j: int|
                0 <= j < lists[i].rooms@.len() && #[trigger] lists[i].rooms@[j] == room.room;
            assert(lists[i].rooms@[j] == room.room);
        }
        if exists|i: int, j: int|
            0 <= i < lists.len() && 0 <= j < lists[i].rooms@.len() && #[trigger] lists[i].rooms@[j]
                == room.room {
            let (i, j) = choose|i: int, j: int|
                0 <= i < lists.len() && 0 <= j < lists[i].rooms@.len()
                    && #[trigger] lists[i].rooms@[j] == room.room;
            assert(spec_list_holds(lists[i], room.room));
        }
    }
}

/// RL-12. A space's tab: it lists exactly the rooms and subspaces the
/// account has not left that a top-level list of that space holds. A room
/// a space's tab lists is never on the pinned tab, and a tab lists nothing
/// from a space whose list the account's actor does not report.
pub proof fn lemma_rl12_space_tab(space: u64, room: RoomFacts, lists: Seq<SpaceList>)
    ensures
        spec_tab_lists(Tab::Space(space), room, lists) <==> !room.left && exists|i: int, j: int|
            0 <= i < lists.len() && lists[i].space == space && lists[i].top_level && 0 <= j
                < lists[i].rooms@.len() && #[trigger] lists[i].rooms@[j] == room.room,
        spec_tab_lists(Tab::Space(space), room, lists) ==> !spec_tab_lists(
            Tab::Outside,
            room,
            lists,
        ),
        (forall|i: int| 0 <= i < lists.len() ==> (#[trigger] lists[i]).space != space)
            ==> !spec_tab_lists(Tab::Space(space), room, lists),
{
    if spec_child_of(lists, space, room.room) {
        let i = choose|i: int|
            0 <= i < lists.len() && (#[trigger] lists[i]).space == space && lists[i].top_level
                && spec_list_holds(lists[i], room.room);
        let j = choose|j: int|
            0 <= j < lists[i].rooms@.len() && #[trigger] lists[i].rooms@[j] == room.room;
        assert(lists[i].rooms@[j] == room.room);
        assert(spec_list_holds(lists[i], room.room));
    }
    if exists|i: int, j: int|
        0 <= i < lists.len() && lists[i].space == space && lists[i].top_level && 0 <= j
            < lists[i].rooms@.len() && #[trigger] lists[i].rooms@[j] == room.room {
        let (i, j) = choose|i: int, j: int|
            0 <= i < lists.len() && lists[i].space == space && lists[i].top_level && 0 <= j
                < lists[i].rooms@.len() && #[trigger] lists[i].rooms@[j] == room.room;
        assert(spec_list_holds(lists[i], room.room));
        assert(lists[i].space == space);
    }
}

/// RL-14. The kept tab: the navigator's tab after a change is always one
/// of the account's tabs; it is the tab browsed before exactly when that is
/// still one of them, and the pinned tab otherwise. The account's tabs are
/// those of RL-10.
pub proof fn lemma_rl14_kept_tab(current: Tab, spaces: Seq<u64>)
    ensures
        spec_has_tab(spaces, spec_kept_tab(current, spaces)),
        spec_kept_tab(current, spaces) == current <==> spec_has_tab(spaces, current),
        !spec_has_tab(spaces, current) ==> spec_kept_tab(current, spaces) == Tab::Outside,
        spec_has_tab(spaces, current) <==> spec_tabs(spaces).contains(current),
{
    let tabs = spec_tabs(spaces);
    if spec_has_tab(spaces, current) {
        match current {
            Tab::Outside => {
                assert(tabs[0] == current);
            },
            Tab::Space(space) => {
                let i = choose|i: int| 0 <= i < spaces.len() && #[trigger] spaces[i] == space;
                assert(tabs[i + 1] == current);
            },
        }
    }
    if tabs.contains(current) {
        let k = choose|k: int| 0 <= k < tabs.len() && tabs[k] == current;
        if k > 0 {
            assert(spaces[k - 1] == current->Space_0);
        }
    }
}

/// RL-7. Space edits: an account may edit a space's children exactly when
/// it has joined the space and is a creator of a room whose version gives
/// creators unlimited power, or its power level reaches the level
/// `m.space.child` requires. A creator is above every level only in such a
/// room version, as GT-6 has it.
pub proof fn lemma_rl7_space_edits(account: EditorFacts)
    ensures
        spec_may_edit(account) <==> account.joined && ((account.creators_unlimited
            && account.is_creator) || account.power >= account.required),
        !account.joined ==> !spec_may_edit(account),
        account.joined && account.creators_unlimited && account.is_creator ==> spec_may_edit(
            account,
        ),
        account.joined && !account.creators_unlimited ==> (spec_may_edit(account) <==> account.power
            >= account.required),
{
}

/// RL-15. The edit permit and the offer agree: an edit is allowed through
/// an account only when a candidate entry names it and may edit, so only
/// through an account that is offered; and where the candidates name each
/// account once, an edit is allowed through exactly the offered accounts.
pub proof fn lemma_rl15_only_offered_accounts_edit(candidates: Seq<EditorFacts>, i: int)
    requires
        0 <= i < candidates.len(),
    ensures
        spec_edit_allowed(candidates, candidates[i].account) ==> spec_may_edit(candidates[i]),
        (forall|j: int|
            0 <= j < candidates.len() && j != i ==> (#[trigger] candidates[j]).account
                != candidates[i].account) ==> (spec_edit_allowed(candidates, candidates[i].account)
            <==> spec_may_edit(candidates[i])),
        forall|account: AcctRef|
            (forall|j: int|
                0 <= j < candidates.len() ==> (#[trigger] candidates[j]).account != account)
                ==> !spec_edit_allowed(candidates, account),
{
}

} // verus!
