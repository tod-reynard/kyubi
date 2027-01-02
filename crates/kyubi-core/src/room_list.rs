// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The navigator's lists and space edits: which tabs the navigator shows
//! for the browsed account, which rooms a tab lists, which tab stays when
//! the account's spaces change, and which accounts may edit a space's
//! children.
//!
//! Component 14 of [verification.md](../../../docs/verification.md),
//! properties RL-7, RL-8 and RL-10 to RL-26. The merged cross-account room
//! list the component was first written for is superseded (D38, D59): its
//! properties RL-2, RL-4, RL-5 and RL-9 are withdrawn, and RL-1, RL-3 and
//! RL-6 wait for the navigator's all-accounts view. What is here is over
//! one account's lists, so that another navigation view can be built on
//! the same functions (D59):
//!
//! - [`nav_tabs`]: the two pinned tabs, the Rooms tab ([`Tab::Outside`]) and
//!   the tab of direct messages ([`Tab::Direct`], D176), then the account's
//!   top-level spaces in the order given;
//! - [`tab_lists`] and [`tab_entries`]: of the rooms the account has not
//!   left, the Rooms tab lists those that are no space, in no space's list
//!   and not direct, the tab of direct messages every direct room that is no
//!   space, and a space's tab those the space's own list holds; a space the
//!   account has not joined, as an invitation to one, counts as a room;
//! - [`kept_tab`]: the browsed tab stays while it is one of the account's
//!   tabs, and the Rooms tab takes its place when it is not;
//! - [`kept_tab_after`]: the same over the batches the account's spaces
//!   change in, where the navigator waits while a batch has cleared the
//!   list and the spaces that replace it have not arrived;
//! - [`strip_after`]: what the tab strip does over the same batches: it
//!   holds the tabs it draws while the navigator waits and shows the
//!   account's spaces otherwise, so the tab browsed is always drawn;
//! - [`space_editors`] and [`space_edit_permit`]: an account is offered
//!   for adding or removing a space's child exactly when it has joined the
//!   space and its power level reaches the level `m.space.child` requires
//!   there, a creator of a room whose version gives creators unlimited
//!   power being above every level (GT-6); the edit call takes the
//!   [`SpaceEditPermit`] by value;
//! - [`first_editor`] and [`next_editor`]: of the accounts offered, the
//!   first is shown first, and each next one in turn, round the list;
//! - [`parent_offered`] and [`space_add_permit`]: adding a child may also
//!   make the space the child room's canonical parent, an `m.space.parent`
//!   event in the child room, exactly when the user asked for it and the
//!   account may send that event there; the add call takes the
//!   [`SpaceAddPermit`] by value, which names both rooms and says whether
//!   it names the second event (RL-21, RL-22, D81). A removal goes under a
//!   [`SpaceEditPermit`], which names `m.space.child` alone.
//!
//! What the account's actor converts on the way in is decided here too:
//! [`room_facts`] says which memberships count as having left a room and
//! which spaces count as one, and [`required_level`] what a space without
//! a level for `m.space.child` asks of an editor. And [`room_face`] says
//! whether a room is drawn with a person's outline, as a direct chat with
//! one other person is, and which picture it has (RL-25, RL-26, D1380).
//!
//! Accounts are the layout's interned accounts, and rooms and spaces are
//! the shell's interned keys, never room IDs.
use crate::layout::AcctRef;
use crate::timeline::DiffKind;
use vstd::prelude::*;

verus! {

/// RL-10. The navigator's tabs for an account whose top-level joined spaces
/// are `spaces`, in that order: the two pinned tabs, the Rooms tab and then
/// the tab of direct messages, whatever spaces the account has, and then one
/// tab for each space.
pub closed spec fn spec_tabs(spaces: Seq<u64>) -> Seq<Tab> {
    Seq::new(
        spaces.len() + 2,
        |i: int|
            if i == 0 {
                Tab::Outside
            } else if i == 1 {
                Tab::Direct
            } else {
                Tab::Space(spaces[i - 2])
            },
    )
}

/// RL-14. Whether a tab is one of the account's tabs: the two pinned tabs
/// always, and a space's tab while the space is one of the account's
/// top-level joined spaces.
pub closed spec fn spec_has_tab(spaces: Seq<u64>, tab: Tab) -> bool {
    match tab {
        Tab::Outside | Tab::Direct => true,
        Tab::Space(space) => exists|i: int| 0 <= i < spaces.len() && #[trigger] spaces[i] == space,
    }
}

/// RL-14. The tab the navigator browses after the account's spaces changed:
/// the tab it browsed while that is still one of the account's tabs, and
/// the Rooms tab otherwise.
pub closed spec fn spec_kept_tab(current: Tab, spaces: Seq<u64>) -> Tab {
    if spec_has_tab(spaces, current) {
        current
    } else {
        Tab::Outside
    }
}

/// RL-16. Whether the navigator waits after a batch of changes to the
/// account's spaces: the batch holds nothing, or its last change is a
/// clear, which leaves the list empty until the spaces that replace it
/// arrive.
pub closed spec fn spec_waits(batch: Seq<DiffKind>) -> bool {
    batch.len() == 0 || batch.last() is Clear
}

/// RL-16. What the navigator does with its tab after a batch of changes to
/// the account's spaces, which are `spaces` once the batch is applied: it
/// waits while the list is being replaced; otherwise it keeps its tab when
/// RL-14 keeps it, and browses the tab RL-14 names when not.
pub closed spec fn spec_kept_tab_after(
    current: Tab,
    batch: Seq<DiffKind>,
    spaces: Seq<u64>,
) -> TabStep {
    if spec_waits(batch) {
        TabStep::Wait
    } else if spec_kept_tab(current, spaces) == current {
        TabStep::Keep
    } else {
        TabStep::Browse(spec_kept_tab(current, spaces))
    }
}

/// RL-16. The tab the navigator browses once it has carried a step out: the
/// one named when the step names one, and the one it browsed otherwise.
pub closed spec fn spec_tab_after(current: Tab, step: TabStep) -> Tab {
    match step {
        TabStep::Wait | TabStep::Keep => current,
        TabStep::Browse(tab) => tab,
    }
}

/// RL-20. What the tab strip does after a batch of changes to an account's
/// spaces: it holds the tabs it draws exactly while the navigator waits
/// (RL-16), and otherwise shows the account's spaces as they are.
pub closed spec fn spec_strip_after(batch: Seq<DiffKind>) -> StripStep {
    if spec_waits(batch) {
        StripStep::Hold
    } else {
        StripStep::Show
    }
}

/// RL-20. The spaces whose tabs the strip draws once it has carried a step
/// out: `shown`, the spaces it drew, when it holds; and `spaces`, the
/// account's spaces once the batch is applied, when it shows them.
pub closed spec fn spec_strip_spaces(shown: Seq<u64>, step: StripStep, spaces: Seq<u64>) -> Seq<
    u64,
> {
    match step {
        StripStep::Hold => shown,
        StripStep::Show => spaces,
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

/// RL-11, RL-12, RL-23. Whether a tab lists a room of the browsed account.
/// No tab lists a room the account has left. The Rooms tab lists a room that
/// is no space, is in no space and is not direct; the tab of direct messages
/// a direct room that is no space, also one in a space; a space's tab lists
/// the space's direct children, rooms and subspaces alike, direct or not.
pub closed spec fn spec_tab_lists(tab: Tab, room: RoomFacts, lists: Seq<SpaceList>) -> bool {
    !room.left && match tab {
        Tab::Outside => !room.is_space && !room.direct && !spec_in_a_space(lists, room.room),
        Tab::Direct => !room.is_space && room.direct,
        Tab::Space(space) => spec_child_of(lists, space, room.room),
    }
}

/// RL-17. Whether an account's membership of a room counts as having left
/// it, so that no tab lists the room: it left the room, or it is banned
/// from it. A room it has joined, been invited to or knocked on is not
/// left.
pub closed spec fn spec_has_left(membership: Membership) -> bool {
    membership is Left || membership is Banned
}

/// RL-24. Whether a room counts as a space for the tabs: it is a space, and
/// the account has joined it. A space it has not joined has no tab of its
/// own, so it is listed like a room.
pub closed spec fn spec_counts_as_space(membership: Membership, is_space: bool) -> bool {
    is_space && membership is Joined
}

/// RL-25, RL-26. Whether a room is a direct chat with one person: the
/// account's `m.direct` names it for exactly one user ID, and it has at most
/// one member besides the account.
pub closed spec fn spec_with_one_person(direct_with: u64, others: u64) -> bool {
    direct_with == 1 && others <= 1
}

/// RL-25, RL-26. How a room is drawn. It has a person's outline when it is a
/// direct chat with one person and has no picture of its own, or that
/// person's. Its picture is its own where it has one, and that person's
/// where it has none and is such a chat.
pub closed spec fn spec_room_face(
    direct_with: u64,
    others: u64,
    own: Option<u64>,
    theirs: Option<u64>,
) -> RoomFace {
    RoomFace {
        person: spec_with_one_person(direct_with, others) && (own is None || own == theirs),
        picture: if own is Some {
            own
        } else if spec_with_one_person(direct_with, others) {
            theirs
        } else {
            None
        },
    }
}

/// RL-18. The level `m.space.child` requires of an editor, from what the
/// space's power levels give for it: that level, and the highest level
/// there is when they give none.
pub closed spec fn spec_required_level(level: Option<i64>) -> i64 {
    match level {
        Some(level) => level,
        None => i64::MAX,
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

/// RL-21. Whether an account may make a space the canonical parent of a
/// child room: its actor reported the child room, the report is of that
/// account, and by it the account may send `m.space.parent` there, by the
/// rule RL-7 has for `m.space.child` in a space. `in_child` is `None` when
/// the actor reported nothing of the child room.
pub closed spec fn spec_parent_allowed(in_child: Option<EditorFacts>, account: AcctRef) -> bool {
    in_child matches Some(facts) && facts.account == account && spec_may_edit(facts)
}

/// RL-22. What asking to add `child` to `space` through `account` gives:
/// the refusal `Space` when the edit of the space's children is not allowed
/// through the account (RL-15); else the refusal `Parent` when the user
/// asked for the canonical parent and the account may not send it in the
/// child room (RL-21); else a permit that names the account, both rooms,
/// and the child room's `m.space.parent` exactly when the user asked for
/// it.
pub closed spec fn spec_add(
    space: u64,
    candidates: Seq<EditorFacts>,
    account: AcctRef,
    child: u64,
    in_child: Option<EditorFacts>,
    ask: ParentAsk,
) -> Result<AddModel, AddRefusal> {
    if !spec_edit_allowed(candidates, account) {
        Err(AddRefusal::Space)
    } else if ask is Canonical && !spec_parent_allowed(in_child, account) {
        Err(AddRefusal::Parent)
    } else {
        Ok(AddModel { account, space, child, parent: ask is Canonical })
    }
}

/// RL-19. The place, among `count` offered accounts, of the account shown
/// first: the first offered, when any is.
pub closed spec fn spec_first_editor(count: usize) -> Option<usize> {
    if count == 0 {
        None
    } else {
        Some(0usize)
    }
}

/// RL-19. The place, among `count` offered accounts, of the account shown
/// after the one at `shown`: the next, and after the last the first again.
pub closed spec fn spec_next_editor(count: usize, shown: usize) -> Option<usize> {
    if count == 0 {
        None
    } else if shown + 1 < count {
        Some((shown + 1) as usize)
    } else {
        Some(0usize)
    }
}

/// One of the navigator's tabs for the browsed account.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    /// The first pinned tab, the Rooms tab: the rooms outside any space that
    /// are not direct.
    Outside,
    /// The second pinned tab: the account's direct messages, in a space or
    /// not (D176).
    Direct,
    /// The tab of a top-level joined space, by its interned key.
    Space(u64),
}

/// What the navigator does with the tab it browses after a batch of
/// changes to the browsed account's spaces (RL-16).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TabStep {
    /// Nothing yet: the list of spaces is being replaced, and the tab is
    /// decided when the spaces that replace it arrive.
    Wait,
    /// Nothing: the tab browsed is still one of the account's tabs.
    Keep,
    /// Browse this tab, one of the account's tabs: the space of the tab
    /// browsed is gone.
    Browse(Tab),
}

/// What the navigator's tab strip does after a batch of changes to an
/// account's spaces (RL-20).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StripStep {
    /// Keep drawing the tabs it draws: the list of spaces is being
    /// replaced, and the strip is decided when the spaces that replace it
    /// arrive.
    Hold,
    /// Draw the tabs of the account's spaces as they are once the batch is
    /// applied.
    Show,
}

/// One room of the browsed account's room list.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RoomFacts {
    /// The room, as an interned key.
    pub room: u64,
    /// Whether the account has left the room. A room it has joined, been
    /// invited to or knocked on is not left.
    pub left: bool,
    /// Whether the room is a space the account has joined. A space it has
    /// not joined counts as a room (RL-24).
    pub is_space: bool,
    /// Whether the account's `m.direct` account data names the room. An
    /// invitation is not in it until it is accepted.
    pub direct: bool,
}

/// How a room is drawn wherever its picture is (RL-25, RL-26, D1380).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RoomFace {
    /// Whether the room has a person's outline, which follows
    /// `appearance.shape.round_people`, and not a room's.
    pub person: bool,
    /// The picture drawn, as an interned key, or none: the initials of the
    /// room's name then stand in the same outline.
    pub picture: Option<u64>,
}

/// An account's membership of a room, by the names of matrix-sdk's
/// `RoomState` (matrix-sdk-base 0.20.0).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Membership {
    /// The account has joined the room.
    Joined,
    /// The account has left the room.
    Left,
    /// The account is invited to the room.
    Invited,
    /// The account has knocked on the room.
    Knocked,
    /// The account is banned from the room.
    Banned,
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

/// What the user chose in the add dialog (RL-22, D81).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ParentAsk {
    /// The option is not ticked, or was not shown: the add sends
    /// `m.space.child` in the space and nothing else.
    ChildOnly,
    /// The option is ticked: the add also makes the space the child room's
    /// canonical parent, an `m.space.parent` event with `canonical: true`
    /// in the child room.
    Canonical,
}

/// Why no permit for an add was issued (RL-22).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AddRefusal {
    /// The account may not edit the space's children (RL-15).
    Space,
    /// The user asked for the canonical parent, and the account may not
    /// send `m.space.parent` in the child room (RL-21). Nothing is sent,
    /// the `m.space.child` event included.
    Parent,
}

/// What a space-add permit names.
pub ghost struct AddModel {
    /// The account the add is sent through.
    pub account: AcctRef,
    /// The space that gains a child: the room `m.space.child` is sent in.
    pub space: u64,
    /// The child room.
    pub child: u64,
    /// Whether the permit also names `m.space.parent` with
    /// `canonical: true`, sent in the child room.
    pub parent: bool,
}

/// The permission to add one child to a space through an account, and to
/// make the space the child's canonical parent when the permit names that
/// too. Its fields are private and it cannot be copied: the only way to one
/// is [`space_add_permit`], and the add call takes it by value (RL-22).
pub struct SpaceAddPermit {
    /// The account the add is sent through.
    account: AcctRef,
    /// The space that gains a child.
    space: u64,
    /// The child room.
    child: u64,
    /// Whether the permit names the child room's `m.space.parent`.
    parent: bool,
    /// The candidates the permit was issued under. It is ghost state,
    /// erased from the built code; the underscore tells rustc the field is
    /// unread there on purpose.
    _issued: Ghost<Seq<EditorFacts>>,
    /// What the account's actor reported of the child room when the permit
    /// was issued. Ghost state, as above.
    _in_child: Ghost<Option<EditorFacts>>,
}

impl View for SpaceAddPermit {
    type V = AddModel;

    closed spec fn view(&self) -> AddModel {
        AddModel {
            account: self.account,
            space: self.space,
            child: self.child,
            parent: self.parent,
        }
    }
}

impl SpaceAddPermit {
    /// The candidates this permit was issued under.
    pub closed spec fn issued_under(self) -> Seq<EditorFacts> {
        self._issued@
    }

    /// What was reported of the child room when this permit was issued.
    pub closed spec fn issued_in_child(self) -> Option<EditorFacts> {
        self._in_child@
    }

    /// RL-22. The account was one the candidates allowed the edit through
    /// when the permit was issued, and a permit that names the child
    /// room's `m.space.parent` was issued to an account that may send it
    /// there.
    #[verifier::type_invariant]
    spec fn issued_to_an_editor(self) -> bool {
        &&& spec_edit_allowed(self._issued@, self@.account)
        &&& self@.parent ==> spec_parent_allowed(self._in_child@, self@.account)
    }

    /// The account the add is sent through.
    ///
    /// RL-22: the permit satisfies its invariant.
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

    /// The space that gains a child: the room `m.space.child` is sent in.
    pub fn space(&self) -> (space: u64)
        ensures
            space == self@.space,
    {
        self.space
    }

    /// The child room: the state key of the `m.space.child` event, and the
    /// room `m.space.parent` is sent in when [`SpaceAddPermit::parent`]
    /// says so.
    pub fn child(&self) -> (child: u64)
        ensures
            child == self@.child,
    {
        self.child
    }

    /// Whether the permit also names the child room's `m.space.parent`
    /// with `canonical: true`. The actor sends that event only under a
    /// permit that answers `true`, in the room [`SpaceAddPermit::child`]
    /// names.
    ///
    /// RL-22: a permit that names it was issued to an account that may
    /// send it there.
    pub fn parent(&self) -> (parent: bool)
        ensures
            parent == self@.parent,
            parent ==> spec_parent_allowed(self.issued_in_child(), self@.account),
    {
        proof {
            use_type_invariant(self);
        }
        self.parent
    }
}

/// Converts what an account's actor knows of one room of its room list
/// into the facts a tab's rule reads.
///
/// RL-17: the room counts as left exactly when the account left it or is
/// banned from it, which is how matrix-sdk-ui's own filter of rooms not
/// left reads the membership (0.20.0). So a room the account is banned from
/// is on no tab, and a room it has joined, been invited to or knocked on is
/// not left. RL-24: it counts as a space exactly when it is one and the
/// account has joined it, so an invitation to a space is listed like one to a
/// room. `membership` must be the account's own, and not taken for `Joined`
/// because the room is on a list. RL-23: `direct` is whether the account's `m.direct` account data
/// names the room, and is passed on unchanged. The caller must not answer it
/// from an invitation's own `is_direct` flag, which matrix-sdk's
/// `Room::is_direct` reads for a room the account is invited to (0.20.1);
/// the room's `direct_targets` are `m.direct`'s in every state. RL-8: the
/// function has no precondition and never panics.
pub fn room_facts(room: u64, membership: Membership, is_space: bool, direct: bool) -> (facts:
    RoomFacts)
    ensures
        facts.room == room,
        facts.is_space == spec_counts_as_space(membership, is_space),
        facts.is_space <==> is_space && membership is Joined,
        facts.direct == direct,
        facts.left == spec_has_left(membership),
        facts.left <==> membership is Left || membership is Banned,
{
    RoomFacts {
        room,
        left: matches!(membership, Membership::Left | Membership::Banned),
        is_space: is_space && matches!(membership, Membership::Joined),
        direct,
    }
}

/// Decides how a room is drawn: with a person's outline or a room's, and with
/// which picture (D1380).
///
/// `direct_with` is how many user IDs the account's `m.direct` names the room
/// for, and `others` how many members it has besides the account and the
/// service members it declares, joined or invited; if all of them have left,
/// as many of those who left as its summary names. `own` is the room's own
/// picture and `theirs` that of the one other member, or of who left where
/// nobody is there, if the account knows it, as interned keys that are equal
/// exactly when the `mxc://` URIs are.
///
/// RL-25: the room has a person's outline exactly when `m.direct` names it for
/// one user ID, it has at most one other member, and it has no picture of its
/// own or has that person's. RL-26: its picture is its own where it has one;
/// else that person's where it is a direct chat with one person; else none, so
/// a group never shows one member's picture. RL-8: the function has no
/// precondition and never panics.
pub fn room_face(direct_with: u64, others: u64, own: Option<u64>, theirs: Option<u64>) -> (face:
    RoomFace)
    ensures
        face == spec_room_face(direct_with, others, own, theirs),
        // RL-25 again: what makes it a room, and what is left to the picture.
        direct_with == 0 || direct_with >= 2 || others >= 2 ==> !face.person,
        direct_with == 1 && others < 2 && own is None ==> face.person,
        direct_with == 1 && others < 2 && own is Some ==> (face.person <==> theirs == own),
        // RL-26 again, by the room's own picture and the outline.
        own is Some ==> face.picture == own,
        own is None && face.person ==> face.picture == theirs,
        own is None && !face.person ==> face.picture is None,
{
    let with_one_person = direct_with == 1 && others <= 1;
    RoomFace {
        person: with_one_person && (own.is_none() || own == theirs),
        picture: if own.is_some() {
            own
        } else if with_one_person {
            theirs
        } else {
            None
        },
    }
}

/// Decides the level `m.space.child` requires of an editor of a space, from
/// the level the space's power levels give for it, or none when the
/// account's actor read no level. The answer is the `required` of the
/// account's [`EditorFacts`].
///
/// RL-18: a level is passed on unchanged, and a space without one asks for
/// the highest level there is. An account's power reaches that only when
/// it is the highest level itself, so otherwise only a creator of a room
/// whose version gives creators unlimited power may edit (RL-7). RL-8: the
/// function has no precondition and never panics.
pub fn required_level(level: Option<i64>) -> (required: i64)
    ensures
        required == spec_required_level(level),
        level matches Some(given) ==> required == given,
        level is None ==> required == i64::MAX,
{
    level.unwrap_or(i64::MAX)
}

/// Decides the navigator's tabs for the browsed account, whose top-level
/// joined spaces are `spaces` in the order the account's actor gives them.
///
/// RL-10: the Rooms tab comes first and the tab of direct messages second,
/// also for an account without a space or a direct message, then one tab for
/// each space, in that order and each once for each time it is given. RL-8: the function has no precondition and never panics.
pub fn nav_tabs(spaces: &[u64]) -> (tabs: Vec<Tab>)
    ensures
        tabs@ == spec_tabs(spaces@),
        tabs@.len() == spaces@.len() + 2,
        tabs@[0] == Tab::Outside,
        tabs@[1] == Tab::Direct,
        forall|k: int|
            2 <= k < spaces@.len() + 2 ==> #[trigger] tabs@[k] == Tab::Space(spaces@[k - 2]),
{
    let mut tabs: Vec<Tab> = Vec::new();
    tabs.push(Tab::Outside);
    tabs.push(Tab::Direct);
    let mut at: usize = 0;
    while at < spaces.len()
        invariant
            at <= spaces@.len(),
            tabs@.len() == at + 2,
            tabs@[0] == Tab::Outside,
            tabs@[1] == Tab::Direct,
            forall|k: int| 2 <= k < at + 2 ==> #[trigger] tabs@[k] == Tab::Space(spaces@[k - 2]),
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
/// RL-14: the tab stays while it is still one of the account's tabs, which
/// the two pinned tabs always are, and the Rooms tab takes its place when
/// its space is gone, so the navigator never stays on the tab of a space the
/// account left. RL-8: the function
/// has no precondition and never panics.
pub fn kept_tab(current: Tab, spaces: &[u64]) -> (tab: Tab)
    ensures
        tab == spec_kept_tab(current, spaces@),
        spec_has_tab(spaces@, tab),
        tab == current || tab == Tab::Outside,
        tab == current <==> spec_has_tab(spaces@, current),
        // RL-14. Neither pinned tab is ever left.
        current is Outside || current is Direct ==> tab == current,
{
    match current {
        Tab::Outside | Tab::Direct => current,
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

/// Decides what the navigator does with the tab it browses after one batch
/// of changes to the browsed account's spaces. `batch` holds the kinds of
/// the batch's changes in order, and `spaces` the account's top-level
/// joined spaces once the batch is applied.
///
/// matrix-sdk-ui replaces the list of spaces with a clear and an append,
/// and its stream may hand the two over in separate batches (0.20.0,
/// `spaces/mod.rs`). Asked between them, [`kept_tab`] would find no space
/// and leave the tab.
///
/// - RL-16: the answer is `Wait` exactly when the batch holds nothing or
///   its last change is a clear. So a clear and the append that follows it
///   decide as the one change they are, whether they come in one batch or
///   in two.
/// - RL-14: in every other case the answer follows the tab RL-14 keeps for
///   `spaces`. It is `Keep` exactly when the tab browsed is still one of
///   the account's tabs, and otherwise `Browse` of the Rooms tab. Every
///   tab the answer names is one of the account's tabs and is not the tab
///   browsed, so the navigator moves only when the answer names a tab.
/// - RL-8: the function has no precondition and never panics.
pub fn kept_tab_after(current: Tab, batch: &[DiffKind], spaces: &[u64]) -> (step: TabStep)
    ensures
        step == spec_kept_tab_after(current, batch@, spaces@),
        // RL-16. It waits exactly while the list is being replaced.
        step is Wait <==> batch@.len() == 0 || batch@[batch@.len() - 1] is Clear,
        // RL-14. It keeps the tab exactly while that is one of the
        // account's tabs.
        step is Keep <==> !(step is Wait) && spec_has_tab(spaces@, current),
        // RL-14. A tab it names is the Rooms tab, one of the account's
        // tabs, and not the tab browsed.
        step matches TabStep::Browse(tab) ==> tab == spec_kept_tab(current, spaces@) && tab
            == Tab::Outside && spec_has_tab(spaces@, tab) && tab != current,
{
    let count = batch.len();
    if count == 0 {
        return TabStep::Wait;
    }
    if matches!(batch[count - 1], DiffKind::Clear) {
        return TabStep::Wait;
    }
    let tab = kept_tab(current, spaces);
    let kept = match (tab, current) {
        (Tab::Outside, Tab::Outside) | (Tab::Direct, Tab::Direct) => true,
        (Tab::Space(now), Tab::Space(before)) => now == before,
        _ => false,
    };
    if kept {
        TabStep::Keep
    } else {
        TabStep::Browse(tab)
    }
}

/// Decides what the navigator's tab strip does after one batch of changes
/// to an account's spaces: `batch` holds the kinds of the batch's changes
/// in order, as [`kept_tab_after`] takes them. The strip draws the tabs
/// [`nav_tabs`] gives for the spaces it shows. On `Hold` it goes on showing
/// the spaces it showed; on `Show` it shows the account's spaces as they
/// are once the batch is applied.
///
/// Drawn from the account's list while matrix-sdk-ui replaces it, the strip
/// would show the pinned tabs alone between the clear and the append, while
/// the navigator stays on its space's tab (RL-16).
///
/// - RL-20: the answer is `Hold` exactly when the batch holds nothing or
///   its last change is a clear, which is exactly when [`kept_tab_after`]
///   answers `Wait` for that batch, whatever tab is browsed. So the strip
///   and the tab browsed change in the same steps, and a tab the strip
///   draws when the navigator browses it is drawn for as long as it is
///   browsed.
/// - RL-8: the function has no precondition and never panics.
pub fn strip_after(batch: &[DiffKind]) -> (step: StripStep)
    ensures
        step == spec_strip_after(batch@),
        // RL-20. The strip holds exactly while the list is being replaced.
        step is Hold <==> batch@.len() == 0 || batch@[batch@.len() - 1] is Clear,
        // RL-20. It holds exactly when the navigator's tab waits (RL-16),
        // whatever tab is browsed and whatever the spaces are.
        forall|current: Tab, spaces: Seq<u64>|
            step is Hold <==> (#[trigger] spec_kept_tab_after(current, batch@, spaces)) is Wait,
{
    let count = batch.len();
    if count == 0 {
        return StripStep::Hold;
    }
    if matches!(batch[count - 1], DiffKind::Clear) {
        StripStep::Hold
    } else {
        StripStep::Show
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
/// - RL-11: the Rooms tab lists exactly the rooms the account has not left
///   that are no space, that no list holds and that are not direct.
/// - RL-12: a space's tab lists exactly the rooms and subspaces the account
///   has not left that the space's own top-level list holds, direct rooms
///   among them.
/// - RL-23: the tab of direct messages lists exactly the direct rooms the
///   account has not left that are no space, whatever `lists` holds.
/// - RL-8: the function has no precondition and never panics.
pub fn tab_lists(tab: Tab, room: RoomFacts, lists: &[SpaceList]) -> (listed: bool)
    ensures
        listed == spec_tab_lists(tab, room, lists@),
        room.left ==> !listed,
        tab is Outside && room.is_space ==> !listed,
        // RL-11. A direct room is not on the Rooms tab.
        tab is Outside && room.direct ==> !listed,
        // RL-23. The tab of direct messages reads the room alone.
        tab is Direct ==> (listed <==> room.direct && !room.is_space && !room.left),
{
    if room.left {
        return false;
    }
    match tab {
        Tab::Outside => {
            if room.is_space || room.direct {
                return false;
            }
            let mut at: usize = 0;
            while at < lists.len()
                invariant
                    tab == Tab::Outside,
                    !room.left,
                    !room.is_space,
                    !room.direct,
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
        Tab::Direct => room.direct && !room.is_space,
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

/// Decides whether the add dialog offers to make the space the child
/// room's canonical parent. `in_child` is what `account`'s actor reports of
/// the child room, with `required` the level that room's power levels give
/// for `m.space.parent` (through [`required_level`]), or `None` when the
/// actor reported nothing of the room.
///
/// RL-21: the option is offered exactly when the report is there, is of
/// `account`, and by it the account has joined the child room and its
/// power level reaches the level `m.space.parent` requires there, a
/// creator of a room whose version gives creators unlimited power counting
/// as above every level. RL-8: the function has no precondition and never
/// panics.
pub fn parent_offered(in_child: Option<EditorFacts>, account: AcctRef) -> (offered: bool)
    ensures
        offered == spec_parent_allowed(in_child, account),
        // RL-21. The rule over the report's own fields.
        offered <==> (in_child matches Some(facts) && facts.account == account && facts.joined && ((
        facts.creators_unlimited && facts.is_creator) || facts.power >= facts.required)),
        // RL-21. Nothing reported of the child room: not offered.
        in_child is None ==> !offered,
{
    match in_child {
        Some(facts) => facts.account.same(account) && may_edit(facts),
        None => false,
    }
}

/// Decides whether `child` may be added to `space` through `account`, and
/// whether the add may also make the space the child room's canonical
/// parent. `candidates` holds what each local account's actor reports of
/// the space, as [`space_edit_permit`] takes them; `in_child` what
/// `account`'s actor reports of the child room, as [`parent_offered`] takes
/// it; and `ask` what the user chose in the add dialog.
///
/// RL-22: the permit is issued exactly when the edit of the space's
/// children is allowed through the account (RL-15) and, where the user
/// asked for the canonical parent, the account may send `m.space.parent`
/// in the child room (RL-21). It names the account, the space and the
/// child room, and the child room's `m.space.parent` exactly when the user
/// asked for it, so never by itself.
///
/// # Errors
///
/// RL-22: `Space` exactly when the edit of the space's children is not
/// allowed through the account, whatever was asked of the parent; `Parent`
/// exactly when it is allowed, the user asked for the canonical parent and
/// the account may not send it in the child room. RL-8: the function has no
/// precondition and never panics.
pub fn space_add_permit(
    space: u64,
    candidates: &[EditorFacts],
    account: AcctRef,
    child: u64,
    in_child: Option<EditorFacts>,
    ask: ParentAsk,
) -> (r: Result<SpaceAddPermit, AddRefusal>)
    ensures
        match r {
            Ok(permit) => spec_add(space, candidates@, account, child, in_child, ask) == Ok::<
                AddModel,
                AddRefusal,
            >(permit@),
            Err(refusal) => spec_add(space, candidates@, account, child, in_child, ask) == Err::<
                AddModel,
                AddRefusal,
            >(refusal),
        },
        // RL-22. Issued exactly when the edit is allowed and, if the parent
        // was asked for, the parent is allowed too.
        r is Ok <==> spec_edit_allowed(candidates@, account) && (ask is ChildOnly
            || spec_parent_allowed(in_child, account)),
        // RL-22. Each refusal exactly on its condition; the space's first.
        r matches Err(AddRefusal::Space) <==> !spec_edit_allowed(candidates@, account),
        r matches Err(AddRefusal::Parent) <==> spec_edit_allowed(candidates@, account)
            && ask is Canonical && !spec_parent_allowed(in_child, account),
        // RL-22. What the permit names: the account, both rooms, and the
        // parent exactly when it was asked for.
        r matches Ok(permit) ==> {
            &&& permit@.account == account
            &&& permit@.space == space
            &&& permit@.child == child
            &&& permit@.parent <==> ask is Canonical
            &&& permit.issued_under() == candidates@
            &&& permit.issued_in_child() == in_child
        },
        // RL-22. Unasked, the parent is never named, whatever the account
        // may do in the child room.
        ask is ChildOnly ==> (r matches Ok(permit) ==> !permit@.parent),
{
    // RL-15's permit for the edit of the space's children: issued exactly
    // when the edit is allowed through the account. It names
    // `m.space.child` alone, so it is only read here, not handed on.
    if space_edit_permit(space, candidates, account).is_none() {
        return Err(AddRefusal::Space);
    }
    let parent = matches!(ask, ParentAsk::Canonical);
    if parent && !parent_offered(in_child, account) {
        return Err(AddRefusal::Parent);
    }
    Ok(
        SpaceAddPermit {
            account,
            space,
            child,
            parent,
            _issued: Ghost(candidates@),
            _in_child: Ghost(in_child),
        },
    )
}

/// Decides which of the accounts [`space_editors`] offers is shown first,
/// as a place in the offered list of `count` accounts.
///
/// RL-19: the first offered, which is the first in the order the candidates
/// were given; none when none is offered. The function has no precondition
/// and never panics.
pub fn first_editor(count: usize) -> (place: Option<usize>)
    ensures
        place == spec_first_editor(count),
        place is None <==> count == 0,
        place matches Some(p) ==> p == 0 && p < count,
{
    if count == 0 {
        None
    } else {
        Some(0)
    }
}

/// Decides which offered account is shown after the one at place `shown`,
/// among `count` offered accounts.
///
/// RL-19: the next place, and after the last the first again, so the place
/// shown is always one of the offered; none when none is offered. A place
/// outside the list is followed by the first. The function has no
/// precondition and never panics.
pub fn next_editor(count: usize, shown: usize) -> (place: Option<usize>)
    ensures
        place == spec_next_editor(count, shown),
        place is None <==> count == 0,
        place matches Some(p) ==> p < count,
        shown < count ==> place == Some(((shown + 1) % (count as int)) as usize),
{
    proof {
        lemma_rl19_the_next_place_wraps(count, shown);
    }
    if count == 0 {
        None
    } else if shown < count - 1 {
        Some(shown + 1)
    } else {
        Some(0)
    }
}

/// RL-10. Tab order: the Rooms tab, the tab of direct messages, then the
/// account's top-level spaces in the order given, one tab for each. In
/// values: an account without a space has the two pinned tabs, and one with
/// the spaces 7 and 5 has four tabs.
pub proof fn lemma_rl10_tab_order(spaces: Seq<u64>)
    ensures
        spec_tabs(spaces).len() == spaces.len() + 2,
        spec_tabs(spaces)[0] == Tab::Outside,
        spec_tabs(spaces)[1] == Tab::Direct,
        forall|i: int|
            0 <= i < spaces.len() ==> spec_tabs(spaces)[i + 2] == Tab::Space(#[trigger] spaces[i]),
        spec_tabs(Seq::<u64>::empty()) =~= seq![Tab::Outside, Tab::Direct],
        spec_tabs(seq![7u64, 5]) =~= seq![Tab::Outside, Tab::Direct, Tab::Space(7), Tab::Space(5)],
{
}

/// RL-11. The Rooms tab: it lists exactly the rooms the account has not left
/// that are no space, that no space's list holds, at any level, and that are
/// not direct.
pub proof fn lemma_rl11_pinned_tab(room: RoomFacts, lists: Seq<SpaceList>)
    ensures
        spec_tab_lists(Tab::Outside, room, lists) <==> !room.left && !room.is_space && !room.direct
            && forall|i: int, j: int|
            0 <= i < lists.len() && 0 <= j < lists[i].rooms@.len() ==> #[trigger] lists[i].rooms@[j]
                != room.room,
{
    if !room.left && !room.is_space && !room.direct {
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
/// a space's tab lists is never on the Rooms tab, and a tab lists nothing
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

/// RL-23. The tab of direct messages, in values: it lists a direct room the
/// account has not left that is no space, and no other: not a room that is
/// not direct, not a direct room the account has left, and not a space
/// `m.direct` names. What the spaces hold does not matter: the room of these
/// cases is in a space or not as `lists` says.
pub proof fn lemma_rl23_direct_tab(room: u64, lists: Seq<SpaceList>)
    ensures
        ({
            let facts = |left: bool, is_space: bool, direct: bool|
                RoomFacts { room, left, is_space, direct };
            &&& spec_tab_lists(Tab::Direct, facts(false, false, true), lists)
            &&& !spec_tab_lists(Tab::Direct, facts(false, false, false), lists)
            &&& !spec_tab_lists(Tab::Direct, facts(true, false, true), lists)
            &&& !spec_tab_lists(Tab::Direct, facts(false, true, true), lists)
        }),
{
}

/// RL-11, RL-12 and RL-23. What being direct changes: it moves a room that no
/// list holds from the Rooms tab to the tab of direct messages, adds a room a
/// list holds to that tab, and changes no space's tab.
pub proof fn lemma_rl23_direct_moves_a_room_between_the_pinned_tabs(
    room: RoomFacts,
    lists: Seq<SpaceList>,
)
    ensures
        ({
            let told = RoomFacts { direct: true, ..room };
            let untold = RoomFacts { direct: false, ..room };
            &&& !spec_tab_lists(Tab::Outside, told, lists)
            &&& !spec_tab_lists(Tab::Direct, untold, lists)
            &&& spec_tab_lists(Tab::Outside, untold, lists) ==> spec_tab_lists(
                Tab::Direct,
                told,
                lists,
            )
            &&& forall|space: u64| #[trigger]
                spec_tab_lists(Tab::Space(space), told, lists) == spec_tab_lists(
                    Tab::Space(space),
                    untold,
                    lists,
                )
        }),
{
}

/// RL-11 and RL-23. No room falls between the two pinned tabs, and none is on
/// both: a room the account has not left that is no space and that no list
/// holds is on exactly one of them.
pub proof fn lemma_rl23_a_room_no_space_holds_is_on_one_pinned_tab(
    room: RoomFacts,
    lists: Seq<SpaceList>,
)
    ensures
        !(spec_tab_lists(Tab::Outside, room, lists) && spec_tab_lists(Tab::Direct, room, lists)),
        !room.left && !room.is_space && (forall|i: int, j: int|
            0 <= i < lists.len() && 0 <= j < lists[i].rooms@.len() ==> #[trigger] lists[i].rooms@[j]
                != room.room) ==> spec_tab_lists(Tab::Outside, room, lists) != spec_tab_lists(
            Tab::Direct,
            room,
            lists,
        ),
{
}

/// RL-24. A space the account has not joined is listed as a room is: an
/// invitation to one that no list holds, or a request to join one, is on the
/// Rooms tab, or on the tab of direct messages when `m.direct` names it. A
/// space the account has joined is on neither, whether or not `m.direct`
/// names it. A space's own tab lists the space the same whether the account
/// has joined it or is invited to it.
pub proof fn lemma_rl24_a_space_not_joined_is_listed_as_a_room(
    room: u64,
    direct: bool,
    lists: Seq<SpaceList>,
)
    ensures
        ({
            let facts = |membership: Membership|
                RoomFacts {
                    room,
                    left: spec_has_left(membership),
                    is_space: spec_counts_as_space(membership, true),
                    direct,
                };
            let invited = facts(Membership::Invited);
            let knocked = facts(Membership::Knocked);
            let joined = facts(Membership::Joined);
            &&& !direct && (forall|i: int, j: int|
                0 <= i < lists.len() && 0 <= j < lists[i].rooms@.len()
                    ==> #[trigger] lists[i].rooms@[j] != room) ==> spec_tab_lists(
                Tab::Outside,
                invited,
                lists,
            ) && spec_tab_lists(Tab::Outside, knocked, lists)
            &&& spec_tab_lists(Tab::Direct, invited, lists) <==> direct
            &&& spec_tab_lists(Tab::Direct, knocked, lists) <==> direct
            &&& !spec_tab_lists(Tab::Outside, joined, lists)
            &&& !spec_tab_lists(Tab::Direct, joined, lists)
            &&& forall|space: u64| #[trigger]
                spec_tab_lists(Tab::Space(space), invited, lists) == spec_tab_lists(
                    Tab::Space(space),
                    joined,
                    lists,
                )
        }),
{
}

/// RL-25 and RL-26, in values, each a case of D1380. `face` is somebody's
/// picture and `photo` another one. The first is the usual chat: one other
/// person, and no picture of the room's own.
pub proof fn lemma_rl25_faces_in_values(face: u64, photo: u64)
    requires
        face != photo,
    ensures
        spec_room_face(1, 1, None, Some(face)) == (RoomFace { person: true, picture: Some(face) }),
        // Nor have they, or the account does not know it: initials.
        spec_room_face(1, 1, None, None) == (RoomFace { person: true, picture: None }),
        // They left, and nobody else is there: the same still.
        spec_room_face(1, 0, None, Some(face)) == (RoomFace { person: true, picture: Some(face) }),
        // A bridge gave the chat their picture.
        spec_room_face(1, 1, Some(face), Some(face)) == (RoomFace {
            person: true,
            picture: Some(face),
        }),
        // Somebody gave it a photo.
        spec_room_face(1, 1, Some(photo), Some(face)) == (RoomFace {
            person: false,
            picture: Some(photo),
        }),
        // It has a picture, and the account does not know theirs.
        spec_room_face(1, 1, Some(face), None) == (RoomFace { person: false, picture: Some(face) }),
        // A third person came.
        spec_room_face(1, 2, None, Some(face)) == (RoomFace { person: false, picture: None }),
        spec_room_face(1, 2, Some(face), Some(face)) == (RoomFace {
            person: false,
            picture: Some(face),
        }),
        // `m.direct` names it for two people, or not at all.
        spec_room_face(2, 1, None, Some(face)) == (RoomFace { person: false, picture: None }),
        spec_room_face(0, 1, None, Some(face)) == (RoomFace { person: false, picture: None }),
{
}

/// RL-26. Whose picture is shown. Somebody's picture stands for a room that
/// has none only in a person's outline. In a room that is no direct chat with
/// one person, what the account knows of anybody's picture changes nothing.
/// And giving a chat with one person that person's own picture changes
/// nothing either.
pub proof fn lemma_rl26_whose_picture_is_shown(
    direct_with: u64,
    others: u64,
    own: Option<u64>,
    theirs: Option<u64>,
)
    ensures
        own is None && spec_room_face(direct_with, others, own, theirs).picture is Some
            ==> spec_room_face(direct_with, others, own, theirs).person,
        direct_with != 1 || others > 1 ==> spec_room_face(direct_with, others, own, theirs)
            == spec_room_face(direct_with, others, own, None),
        direct_with == 1 && others <= 1 ==> spec_room_face(direct_with, others, theirs, theirs)
            == spec_room_face(direct_with, others, None, theirs),
{
}

/// RL-14. The kept tab: the navigator's tab after a change is always one
/// of the account's tabs; it is the tab browsed before exactly when that is
/// still one of them, and the Rooms tab otherwise. The account's tabs are
/// those of RL-10. The two pinned tabs stay whatever the spaces are.
pub proof fn lemma_rl14_kept_tab(current: Tab, spaces: Seq<u64>)
    ensures
        spec_has_tab(spaces, spec_kept_tab(current, spaces)),
        spec_kept_tab(current, spaces) == current <==> spec_has_tab(spaces, current),
        !spec_has_tab(spaces, current) ==> spec_kept_tab(current, spaces) == Tab::Outside,
        spec_has_tab(spaces, current) <==> spec_tabs(spaces).contains(current),
        spec_kept_tab(Tab::Outside, spaces) == Tab::Outside,
        spec_kept_tab(Tab::Direct, spaces) == Tab::Direct,
{
    let tabs = spec_tabs(spaces);
    if spec_has_tab(spaces, current) {
        match current {
            Tab::Outside => {
                assert(tabs[0] == current);
            },
            Tab::Direct => {
                assert(tabs[1] == current);
            },
            Tab::Space(space) => {
                let i = choose|i: int| 0 <= i < spaces.len() && #[trigger] spaces[i] == space;
                assert(tabs[i + 2] == current);
            },
        }
    }
    if tabs.contains(current) {
        let k = choose|k: int| 0 <= k < tabs.len() && tabs[k] == current;
        if k > 1 {
            assert(spaces[k - 2] == current->Space_0);
        }
    }
}

/// RL-16. Over batches: the navigator waits exactly when a batch holds
/// nothing or ends in a clear. Otherwise the tab it browses after the step
/// is the tab RL-14 keeps, which is one of the account's tabs: it keeps its
/// tab exactly while that is one of them, and the tab it is told to browse
/// is the Rooms tab. A step it waits on leaves its tab as it was.
pub proof fn lemma_rl16_waits_or_follows_rl14(current: Tab, batch: Seq<DiffKind>, spaces: Seq<u64>)
    ensures
        spec_waits(batch) <==> batch.len() == 0 || batch.last() is Clear,
        spec_kept_tab_after(current, batch, spaces) is Wait <==> spec_waits(batch),
        spec_kept_tab_after(current, batch, spaces) is Keep <==> !spec_waits(batch) && spec_has_tab(
            spaces,
            current,
        ),
        spec_kept_tab_after(current, batch, spaces) matches TabStep::Browse(tab) ==> tab
            == Tab::Outside && tab != current && !spec_has_tab(spaces, current),
        spec_waits(batch) ==> spec_tab_after(current, spec_kept_tab_after(current, batch, spaces))
            == current,
        !spec_waits(batch) ==> spec_tab_after(current, spec_kept_tab_after(current, batch, spaces))
            == spec_kept_tab(current, spaces) && spec_has_tab(
            spaces,
            spec_tab_after(current, spec_kept_tab_after(current, batch, spaces)),
        ),
{
}

/// RL-16. A replacement split over two batches is one change. When the
/// first batch ends in a clear, the navigator keeps its tab through it,
/// whatever the list holds in between, and the two steps end on the tab
/// that one step over both batches gives. So when the tab's space is still
/// among the account's spaces after the append, the navigator never left
/// it.
pub proof fn lemma_rl16_a_split_replacement_is_one_change(
    current: Tab,
    first: Seq<DiffKind>,
    between: Seq<u64>,
    second: Seq<DiffKind>,
    spaces: Seq<u64>,
)
    requires
        spec_waits(first),
        second.len() > 0,
    ensures
        spec_tab_after(current, spec_kept_tab_after(current, first, between)) == current,
        spec_kept_tab_after(current, first + second, spaces) == spec_kept_tab_after(
            current,
            second,
            spaces,
        ),
        spec_tab_after(
            spec_tab_after(current, spec_kept_tab_after(current, first, between)),
            spec_kept_tab_after(
                spec_tab_after(current, spec_kept_tab_after(current, first, between)),
                second,
                spaces,
            ),
        ) == spec_tab_after(current, spec_kept_tab_after(current, first + second, spaces)),
        spec_has_tab(spaces, current) ==> spec_tab_after(
            current,
            spec_kept_tab_after(current, second, spaces),
        ) == current,
{
    assert((first + second).last() == second.last());
}

/// RL-16. Why the navigator waits: asked while the list is cleared, RL-14
/// would leave the tab of every space for the Rooms tab, and a batch that
/// is only a clear asks the navigator to wait instead.
pub proof fn lemma_rl16_a_cleared_list_would_leave_the_tab(space: u64)
    ensures
        spec_kept_tab(Tab::Space(space), Seq::<u64>::empty()) == Tab::Outside,
        spec_kept_tab_after(Tab::Space(space), seq![DiffKind::Clear], Seq::<u64>::empty())
            == TabStep::Wait,
        spec_kept_tab_after(Tab::Space(space), seq![DiffKind::Clear, DiffKind::Append], seq![space])
            == TabStep::Keep,
{
    let both = seq![DiffKind::Clear, DiffKind::Append];
    assert(both.last() == DiffKind::Append);
    assert(seq![space][0] == space);
}

/// RL-20. The strip and the tab browsed, after one batch. While the
/// navigator waits both are what they were. Otherwise the strip shows the
/// account's spaces and the tab browsed is one of its tabs, whatever the
/// strip showed. So a tab that was on the strip before a step is on it
/// after: the navigator never browses a tab its strip does not draw.
pub proof fn lemma_rl20_the_tab_browsed_is_on_the_strip(
    current: Tab,
    shown: Seq<u64>,
    batch: Seq<DiffKind>,
    spaces: Seq<u64>,
)
    ensures
        spec_strip_after(batch) is Hold <==> spec_waits(batch),
        spec_strip_after(batch) is Hold <==> spec_kept_tab_after(current, batch, spaces) is Wait,
        spec_waits(batch) ==> spec_strip_spaces(shown, spec_strip_after(batch), spaces) == shown
            && spec_tab_after(current, spec_kept_tab_after(current, batch, spaces)) == current,
        !spec_waits(batch) ==> spec_strip_spaces(shown, spec_strip_after(batch), spaces) == spaces
            && spec_has_tab(
            spaces,
            spec_tab_after(current, spec_kept_tab_after(current, batch, spaces)),
        ),
        spec_has_tab(shown, current) ==> spec_has_tab(
            spec_strip_spaces(shown, spec_strip_after(batch), spaces),
            spec_tab_after(current, spec_kept_tab_after(current, batch, spaces)),
        ),
{
}

/// RL-20. A replacement split over two batches is one change for the strip
/// too. Through a first batch that ends in a clear the strip draws what it
/// drew, whatever the list holds in between, and after the second batch it
/// draws what one step over both batches gives: the account's spaces, when
/// the second does not end in a clear itself.
pub proof fn lemma_rl20_the_strip_holds_through_a_split_replacement(
    shown: Seq<u64>,
    first: Seq<DiffKind>,
    between: Seq<u64>,
    second: Seq<DiffKind>,
    spaces: Seq<u64>,
)
    requires
        spec_waits(first),
        second.len() > 0,
    ensures
        spec_strip_spaces(shown, spec_strip_after(first), between) == shown,
        spec_strip_after(first + second) == spec_strip_after(second),
        spec_strip_spaces(
            spec_strip_spaces(shown, spec_strip_after(first), between),
            spec_strip_after(second),
            spaces,
        ) == spec_strip_spaces(shown, spec_strip_after(first + second), spaces),
        !spec_waits(second) ==> spec_strip_spaces(
            spec_strip_spaces(shown, spec_strip_after(first), between),
            spec_strip_after(second),
            spaces,
        ) == spaces,
{
}

/// RL-20. Why the strip holds: drawn from the list while it is cleared, the
/// strip would show the pinned tabs alone, neither of which is the tab of
/// the space the navigator still browses (RL-16); held, it still draws that
/// tab.
pub proof fn lemma_rl20_a_cleared_list_would_show_the_pinned_tabs_alone(space: u64)
    ensures
        spec_tabs(Seq::<u64>::empty()) == seq![Tab::Outside, Tab::Direct],
        !spec_has_tab(Seq::<u64>::empty(), Tab::Space(space)),
        spec_strip_after(seq![DiffKind::Clear]) == StripStep::Hold,
        spec_has_tab(
            spec_strip_spaces(seq![space], spec_strip_after(seq![DiffKind::Clear]), Seq::empty()),
            Tab::Space(space),
        ),
{
    assert(seq![space][0] == space);
}

/// RL-17. Left rooms: a room counts as left exactly when the account left
/// it or is banned from it, and a room that counts as left is on no tab.
pub proof fn lemma_rl17_a_left_or_banned_room_is_on_no_tab(
    membership: Membership,
    tab: Tab,
    room: u64,
    is_space: bool,
    direct: bool,
    lists: Seq<SpaceList>,
)
    ensures
        spec_has_left(membership) <==> membership is Left || membership is Banned,
        !spec_has_left(Membership::Joined) && !spec_has_left(Membership::Invited) && !spec_has_left(
            Membership::Knocked,
        ),
        spec_has_left(membership) ==> !spec_tab_lists(
            tab,
            RoomFacts { room, left: spec_has_left(membership), is_space, direct },
            lists,
        ),
{
}

/// RL-18. A missing level: a space whose power levels give no level for
/// `m.space.child` asks for the highest level there is. An account whose
/// power is below that may edit exactly when it has joined and is a creator
/// with unlimited power, and with a level the rule is RL-7 over that level.
pub proof fn lemma_rl18_a_missing_level_is_the_highest(account: EditorFacts, level: Option<i64>)
    requires
        account.required == spec_required_level(level),
    ensures
        level matches Some(required) ==> account.required == required,
        level is None ==> account.required == i64::MAX,
        level is None && account.power < i64::MAX ==> (spec_may_edit(account) <==> account.joined
            && account.creators_unlimited && account.is_creator),
        level is None && !account.creators_unlimited && account.power < i64::MAX ==> !spec_may_edit(
            account,
        ),
{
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

/// RL-21. The parent's offer in values, for an account `me` in a child
/// room, `other` being another account. A member at the level `m.space.parent` requires is offered it; one
/// level below is not; an account that has not joined is not, whatever its
/// level; a creator of a room whose version gives creators unlimited power
/// is, below the level; a creator of a room of an older version is not; a
/// report of another account, and no report, offer nothing; and in a room
/// that gives no level for the event (RL-18) a member at the highest level
/// short of it is not offered.
pub proof fn lemma_rl21_cases(me: AcctRef, other: AcctRef)
    requires
        me != other,
    ensures
        ({
            let member = EditorFacts {
                account: me,
                joined: true,
                power: 50,
                required: 50,
                creators_unlimited: false,
                is_creator: false,
            };
            &&& spec_parent_allowed(Some(member), me)
            &&& !spec_parent_allowed(Some(EditorFacts { power: 49, ..member }), me)
            &&& !spec_parent_allowed(Some(EditorFacts { joined: false, power: 100, ..member }), me)
            &&& spec_parent_allowed(
                Some(
                    EditorFacts { power: 0, creators_unlimited: true, is_creator: true, ..member },
                ),
                me,
            )
            &&& !spec_parent_allowed(Some(EditorFacts { power: 0, is_creator: true, ..member }), me)
            &&& !spec_parent_allowed(Some(member), other)
            &&& !spec_parent_allowed(None, me)
            &&& !spec_parent_allowed(
                Some(
                    EditorFacts {
                        power: 9007199254740991,
                        required: spec_required_level(None),
                        ..member
                    },
                ),
                me,
            )
        }),
{
}

/// RL-22. The add's permit and the two offers agree. Without the option an
/// add is permitted exactly when the edit is (RL-15), and its permit never
/// names the parent, whatever the account may do in the child room. With
/// the option it is permitted exactly when the edit is and the parent is
/// offered (RL-21), and its permit names the parent. The space's refusal
/// comes first and does not turn on the option, and the parent's refusal
/// is given only with the option. The permit names the account, the space
/// and the child that were asked about.
pub proof fn lemma_rl22_the_add_agrees_with_the_offers(
    space: u64,
    candidates: Seq<EditorFacts>,
    account: AcctRef,
    child: u64,
    in_child: Option<EditorFacts>,
    ask: ParentAsk,
)
    ensures
        ({
            let plain = spec_add(space, candidates, account, child, in_child, ParentAsk::ChildOnly);
            let both = spec_add(space, candidates, account, child, in_child, ParentAsk::Canonical);
            let asked = spec_add(space, candidates, account, child, in_child, ask);
            &&& plain is Ok <==> spec_edit_allowed(candidates, account)
            &&& plain matches Ok(named) ==> !named.parent
            &&& both is Ok <==> spec_edit_allowed(candidates, account) && spec_parent_allowed(
                in_child,
                account,
            )
            &&& both matches Ok(named) ==> named.parent
            &&& both is Ok ==> plain is Ok
            &&& (asked matches Err(AddRefusal::Space)) <==> !spec_edit_allowed(candidates, account)
            &&& (asked matches Err(AddRefusal::Parent)) ==> ask is Canonical && plain is Ok
                && !spec_parent_allowed(in_child, account)
            &&& asked matches Ok(named) ==> named.account == account && named.space == space
                && named.child == child && (named.parent <==> ask is Canonical)
        }),
{
}

/// RL-19. The place after `shown` is one place on, counted round the
/// offered list.
proof fn lemma_rl19_the_next_place_wraps(count: usize, shown: usize)
    ensures
        shown < count ==> spec_next_editor(count, shown) == Some(
            ((shown + 1) % (count as int)) as usize,
        ),
{
    if shown < count {
        if shown + 1 < count {
            vstd::arithmetic::div_mod::lemma_small_mod((shown + 1) as nat, count as nat);
        } else {
            vstd::arithmetic::div_mod::lemma_mod_self_0(count as int);
        }
    }
}

/// RL-19. The account shown is always an offered one, and every offered
/// account has its turn: the first shown is the first offered, each next
/// place is inside the list, and each place of the list is the next of
/// some place in it.
pub proof fn lemma_rl19_every_offered_account_has_its_turn(count: usize, place: usize)
    requires
        place < count,
    ensures
        spec_first_editor(count) == Some(0usize),
        spec_next_editor(count, place) matches Some(next) && next < count,
        exists|before: usize| before < count && spec_next_editor(count, before) == Some(place),
        spec_first_editor(0) is None,
        spec_next_editor(0, place) is None,
{
    if place == 0 {
        assert(spec_next_editor(count, (count - 1) as usize) == Some(place));
    } else {
        assert(spec_next_editor(count, (place - 1) as usize) == Some(place));
    }
}

} // verus!
