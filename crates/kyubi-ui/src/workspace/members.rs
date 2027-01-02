// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The members view of a room
//! ([ui-and-keyboard.md, Views](../../../../docs/ui-and-keyboard.md#views)):
//! a navigation panel of (account, room) listing the room's members through
//! the panel's own account (D11), from which a member's direct room opens
//! and a member can be reported (`reporting::ReportUser`).
//!
//! `timeline::OpenMembers` (`space o m`) opens it from a timeline panel,
//! where the layout core places a view beside a room (`one_place.rs`, D8,
//! D961), and asks the account's actor to follow the room's member list
//! (`MembersCommand::Open`): the actor sends it when read and again
//! whenever the room's members or power levels change, until no members
//! view shows the room (`MembersCommand::Close`). `members::Refresh` reads
//! it again.
//!
//! The panel shows one membership at a time, `joined` first;
//! `members::NextMembership` and `PrevMembership` show the next or previous
//! of joined, invited, left and banned. Which of that membership's members
//! it lists, under the filter field's text, and in which order, is the
//! core's `member_order` (verification.md §38, MB-1 to MB-7): the view
//! folds each display name and the filter's text with the palette's
//! folding (EX-3) and draws the places answered, in a `uniform_list`. It
//! asks again when the list arrives, the filter changes or another
//! membership is shown, never while drawing. Each member shows its role
//! and power level as the actor read them from the room's power levels.
//!
//! The panel names each member by the actor's interned key and shows the
//! display name, or says the member has none: no user ID reaches the view,
//! its accessibility IDs or its snapshot. The selection is held by the
//! member's key, so it stays on its member while the list changes; where it
//! goes when its member is no longer listed is not decided (TODO.md, the
//! members view), and the view selects nothing then.
//!
//! `members::OpenChat` (`enter`) opens the joined direct room the panel's
//! account shares with the selected member, as the core's `link_opens`
//! answers in the actor. With none the core answers `AskChat`, and the
//! panel asks whether to start one, as a link to the member would: an
//! `AlertDialog` (`kyubi.panel.members.<p>.chat`, the key context's
//! `chat_asking`) that keeps the member it asks about, whatever the
//! selection does meanwhile. `room::StartDm` (`enter`) sends the member to
//! the account again, confirmed (`MembersCommand::StartChat`), whose actor
//! asks the core again and creates the direct room only on its `Chat`
//! (inventory row 47); `room::CancelStartDm` (`escape`) drops the question.
//! Nothing is created without the question.
//!
//! In the panel `reporting::ReportUser` opens the report dialog for the
//! selected member, through the panel's account; the reporting module's
//! handlers are installed on the panel where the core resolves the module
//! active for that account (`reporting.rs`).
//!

//!
//! The same view stands inside a timeline panel as a sidebar at its right
//! ([ui-and-keyboard.md, The member sidebar](../../../../docs/ui-and-keyboard.md#the-member-sidebar)):
//! `timeline::ToggleMembers` shows and hides it, and `FocusMembers` puts
//! the keys in it, where the members view's keys work as in its own panel.
//! Its state is the timeline panel's, under the same `PanelId`, so
//! [`Workspace::members_of`] is all that tells the two apart.
//!
//! What can be done to the members (D473) acts on the ticked ones, or on
//! the selected one while none is ticked: `members::Remove`, `Ban`,
//! `Unban`, `SetRole` and `LetIn` hand them to `acting.rs`, which asks
//! first. Members are ticked as in every list (D1010, `tick.rs`): by the
//! box at a row's left, `Mark`, `MarkNext` and `MarkAll`. What each does,
//! and whom an act takes, is the core's (`kyubi_core::ticks`); this view
//! says where the rows are, and tells the ticks whenever they change
//! ([`Workspace::show_order`]). Ticks belong to the list shown: they go
//! when another membership is shown, and a member who leaves the list
//! loses theirs. Which acts the menu and the bar offer is the core's
//! answer for these members (`Rights::refuses`).

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use crate::a11y::Pressable as _;
use crate::scroll::scroll_bar;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, Context, Entity, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement as _, ParentElement as _, Role, ScrollStrategy,
    SharedString, StatefulInteractiveElement, Styled as _, Subscription, Task,
    UniformListScrollHandle, Window, div, px, uniform_list,
};
use gpui_base::input::{Input, InputAccessibility, InputEvent, InputState};
use kyubi_core::knocking::{ShownReason, shown_reason};
use kyubi_core::layout::{
    AcctRef, ContextKey, PanelAccounts, PanelFacts, PanelId, PanelRole, SidePlace,
};
use kyubi_core::members::{MemberSeen, member_order};
use kyubi_core::moderation::Act;
use kyubi_core::navigator::Step;
use kyubi_core::ticks::{Counts, MenuBy, Step as TickStep, Takes, Ticks};
use kyubi_matrix::account::actor::{Command, Tab};
use kyubi_matrix::account::members::{
    ChatError, Member, MembersCommand, MembersEvent, Membership, Power, Rest, Role as MemberRole,
    chat_reply,
};
use kyubi_matrix::account::moderation::Rights;
use kyubi_matrix::account::reach::OwnAsked;
use kyubi_matrix::account::rows::{RoomKey, UserKey};

use super::acting::{ROLES, RoleWords, Target, Wanted, role_words};
use super::context_menu::HasMenu as _;
use super::context_menu::actions::Subject;
use super::navigator_view::{id_text, tip};
use super::questions::Answer;
use super::room_sidebar::MEMBERS_WIDTH;
use super::several_messages::MessageAct;
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::{CLEAR_FILTER, PanelKind, Workspace, id_draw, move_in};
use crate::accounts::Reader;
use crate::assets::{Icon, icon};
use crate::palette::fold;
use crate::snapshot::{ChatAskSnap, MemberSnap, ModelSnap};
use crate::theme::{OUTLINE, RADIUS_CONTROL, fonts, row_height, scaled, spaced};
use crate::workspace::tick::{
    RowTick, TICK_MARGIN, TickBar, TickPlace, act_beside_count, act_on_all,
};

/// The view name in accessibility IDs, and its key context.
pub(super) const MEMBERS_VIEW: &str = "members";

/// The members view's actions (D25).
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument structs hold integers"
    )]

    gpui::actions!(
        members,
        [
            /// Select the next member.
            SelectNext,
            /// Select the previous member.
            SelectPrev,
            /// Read the room's members again.
            Refresh,
            /// Tick the selected member, or take the tick off: an act on the
            /// members takes the ticked ones.
            Mark,
            /// Tick the selected member and the next one, and go there.
            MarkNext,
            /// Tick the selected member and the previous one, and go there.
            MarkPrev,
            /// Tick every member the list shows, or take their ticks off
            /// once all have one.
            MarkAll,
            /// Take every tick off.
            ClearMarks,
            /// Remove the ticked members from the room, or the selected
            /// one. Turns down who asked to join, and takes an invitation
            /// back.
            Remove,
            /// Ban the ticked members from the room, or the selected one.
            Ban,
            /// Lift the ban of the ticked members, or of the selected one.
            Unban,
            /// Change the role of the ticked members, or of the selected
            /// one.
            SetRole,
            /// Let the ticked people who asked to join in, or the selected
            /// one; anyone else who is not in the room is invited.
            LetIn,
            /// Show the next membership: joined, invited, asking to join,
            /// left, banned.
            NextMembership,
            /// Show the previous membership.
            PrevMembership,
            /// Put focus in the filter field.
            FocusFilter,
            /// Clear the filter and go back to the list.
            ClearFilter,
            /// Keep the filter and go back to the list.
            LeaveFilter,
            /// Open the direct room the panel's account shares with the
            /// selected member.
            OpenChat,
            /// Go back from a timeline's sidebar, its members or its threads, to its messages,
            /// leaving the sidebar open.
            LeaveSidebar,
        ]
    );

    gpui::actions!(
        timeline,
        [
            /// Open the members of the focused room, through the panel's account.
            OpenMembers,
            /// Open the members view of the room shown or selected at those
            /// who ask to join it.
            OpenRequests,
            /// Show or hide the room's members at the side of the focused
            /// timeline.
            ToggleMembers,
            /// Put the keys in the focused timeline's member sidebar, showing it if it is hidden.
            FocusMembers,
            /// Open the members of the space the navigator shows.
            OpenSpaceMembers,
            /// Remove the selected message's sender from the room.
            RemoveSender,
            /// Ban the selected message's sender from the room.
            BanSender,
        ]
    );

    gpui::actions!(
        room,
        [
            /// Answer the members view's question yes: start a direct chat
            /// with the member it asks about, through the panel's account.
            /// It creates a room and invites them.
            StartDm,
            /// Answer the members view's question no: start nothing.
            CancelStartDm,
        ]
    );

    /// Select a member of the focused members view by their interned key,
    /// as in their `.member.<k>` ID. What selecting a member through the
    /// accessibility tree does.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = members)]
    pub struct Select {
        /// The member's interned key.
        pub member: u64,
    }

    /// Tick a member of the focused members view by their interned key, or
    /// take the tick off: what a click on their box does, and one on their
    /// row with `ctrl` (`cmd` on macOS).
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = members)]
    pub struct MarkMember {
        /// The member's interned key.
        pub member: u64,
    }

    /// Tick everyone from the selected member of the focused members view to
    /// the one of this interned key: what a click with `shift` does.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = members)]
    pub struct MarkTo {
        /// The member's interned key.
        pub member: u64,
    }

    /// Which of a room's member lists to show.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum List {
        /// Who has joined.
        Joined,
        /// Who is invited.
        Invited,
        /// Who asks to join.
        Asking,
        /// Who has left.
        Left,
        /// Who is banned.
        Banned,
    }

    /// Show one of the room's member lists in the focused members view.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = members)]
    pub struct Show {
        /// Which.
        pub list: List,
    }
}

/// Listens to the acts on members on the workspace's root.
pub(super) fn on_acts<E: gpui::InteractiveElement>(root: E, cx: &mut Context<'_, Workspace>) -> E {
    root.on_action(cx.listener(|this, _: &actions::Mark, _, cx| {
        this.mark_member(None, cx);
    }))
    .on_action(cx.listener(|this, a: &actions::MarkMember, _, cx| {
        this.mark_member(Some(a.member), cx);
    }))
    .on_action(cx.listener(|this, a: &actions::MarkTo, _, cx| {
        this.tick_members(cx, |rows, _| place(rows, a.member).map(TickStep::Draw));
    }))
    .on_action(cx.listener(|this, _: &actions::MarkNext, _, cx| {
        this.tick_members(cx, |rows, at| {
            move_in(at, rows.len(), Step::Next).map(TickStep::Draw)
        });
    }))
    .on_action(cx.listener(|this, _: &actions::MarkPrev, _, cx| {
        this.tick_members(cx, |rows, at| {
            move_in(at, rows.len(), Step::Prev).map(TickStep::Draw)
        });
    }))
    .on_action(cx.listener(|this, _: &actions::MarkAll, _, cx| {
        this.tick_members(cx, |_, _| Some(TickStep::All));
    }))
    .on_action(cx.listener(|this, _: &actions::ClearMarks, _, cx| {
        this.tick_members(cx, |_, _| Some(TickStep::Clear));
    }))
    .on_action(cx.listener(|this, a: &actions::Show, _, cx| {
        this.show_membership(a.list, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Remove, w, cx| {
        this.act_on_members(MemberAct::Remove, w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Ban, w, cx| {
        this.act_on_members(MemberAct::Ban, w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Unban, w, cx| {
        this.act_on_members(MemberAct::Unban, w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::SetRole, w, cx| {
        this.act_on_members(MemberAct::SetRole, w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::LetIn, w, cx| {
        this.act_on_members(MemberAct::LetIn, w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::RemoveSender, w, cx| {
        this.act_on_sender(Act::Remove, w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::BanSender, w, cx| {
        this.act_on_sender(Act::Ban, w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::OpenSpaceMembers, w, cx| {
        this.open_space_members(w, cx);
    }))
}

/// The place of the member of this key among `rows`.
fn place(rows: &[u64], key: u64) -> Option<usize> {
    rows.iter().position(|row| *row == key)
}

/// An act on the members of a list, as the menu and the bar offer it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MemberAct {
    LetIn,
    SetRole,
    Remove,
    Ban,
    Unban,
}

impl MemberAct {
    /// The acts that make sense for people of `membership`, in the order
    /// offered.
    const fn of(membership: Membership) -> &'static [Self] {
        match membership {
            Membership::Joined => &[Self::SetRole, Self::Remove, Self::Ban],
            Membership::Invited => &[Self::Remove, Self::Ban],
            Membership::Asking => &[Self::LetIn, Self::Remove, Self::Ban],
            Membership::Left => &[Self::LetIn, Self::Ban],
            Membership::Banned => &[Self::Unban],
        }
    }

    /// Its part of an accessibility ID.
    pub(super) const fn id(self) -> &'static str {
        match self {
            Self::LetIn => "let_in",
            Self::SetRole => "set_role",
            Self::Remove => "remove",
            Self::Ban => "ban",
            Self::Unban => "unban",
        }
    }

    /// What it is called for people of `membership`.
    pub(super) const fn label(self, membership: Membership) -> &'static str {
        match (self, membership) {
            (Self::LetIn, Membership::Asking) => "Let in",
            (Self::LetIn, _) => "Invite",
            (Self::SetRole, _) => "Change role",
            (Self::Remove, Membership::Invited) => "Take back invitation",
            (Self::Remove, Membership::Asking) => "Turn down",
            (Self::Remove, _) => "Remove from room",
            (Self::Ban, _) => "Ban from room",
            (Self::Unban, _) => "Lift ban",
        }
    }

    pub(super) fn action(self) -> Box<dyn gpui::Action> {
        match self {
            Self::LetIn => Box::new(actions::LetIn),
            Self::SetRole => Box::new(actions::SetRole),
            Self::Remove => Box::new(actions::Remove),
            Self::Ban => Box::new(actions::Ban),
            Self::Unban => Box::new(actions::Unban),
        }
    }
}

/// What a member's label says when they set no display name: no label
/// carries a user ID (D25).
const UNNAMED: &str = "A member without a display name";

/// The members view's question before a new direct chat.
const CHAT_ASK: &str = "This account has no direct chat with this member. Start one? It \
                        creates a room and invites them.";

/// Where a room's member list stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Listing {
    /// Asked for, not every member back yet.
    Asked,
    /// Read.
    Shown,
    /// The actor could not read it.
    Failed,
}

/// Whose members a list holds: the account, and its room.
type Whose = (usize, RoomKey);

/// One (account, room)'s members, as the actor last sent them.
struct MemberList {
    members: Arc<Vec<Member>>,
    /// How many of them have each membership, counted once: the tabs show
    /// it in every frame.
    counts: Vec<(Membership, usize)>,
    /// What the account may do to them, as read with the list.
    rights: Option<Rights>,
    listing: Listing,
    /// Which members the list may lack, as the actor last said of it. A
    /// refresh does not make a list with some of them a whole one.
    lacks: Rest,
}

impl MemberList {
    /// Whether some of the members are shown, and the rest is asked for.
    fn partly(&self) -> bool {
        self.listing == Listing::Asked
            && !self.members.is_empty()
            && matches!(self.lacks, Rest::Coming | Rest::Unread)
    }

    /// The written-out state, for snapshots.
    fn state(&self) -> &'static str {
        match self.listing {
            Listing::Asked if self.partly() => "partly",
            Listing::Asked => "loading",
            Listing::Shown if self.lacks == Rest::SomeWhoLeft => "shown_but_left",
            Listing::Shown => "shown",
            Listing::Failed => "failed",
        }
    }
}

/// One members panel's own state.
struct PanelState {
    /// The membership shown.
    membership: Membership,
    /// The selected member, by key.
    selected: Option<UserKey>,
    /// Who is selected once the list names them: a list may be asked for as
    /// its view opens.
    wanted: Option<UserKey>,
    /// The ticked members of the membership shown, by key.
    ticks: Ticks,
    /// What the bar under the list says and offers, worked out once for
    /// each change; none while nobody is ticked.
    bar: Option<Bar>,
    /// Whether the account may do something to somebody of the list, so that
    /// its rows have boxes.
    boxes: bool,
    /// The members `shown` holds places of, and whose they are. It is the
    /// list last put in order, which a newer one replaces only with its
    /// own order: a place never names a member of another list.
    of: Option<(Whose, Arc<Vec<Member>>)>,
    /// The membership `shown` lists.
    drawn: Membership,
    /// The order being worked out beside the window's thread, if one is.
    ordering: Option<Task<()>>,
    /// The places in the list's members to draw, in the core's order: the
    /// answer of `member_order` for the membership shown and the filter.
    shown: Vec<usize>,
    /// The list's lines: `shown` with a heading before each role.
    lines: Vec<Line>,
    /// The `uniform_list`'s scroll position.
    scroll: UniformListScrollHandle,
    /// The member the panel asks about starting a direct chat with, while
    /// the question waits.
    chat: Option<(UserKey, Option<OwnAsked>)>,
    /// Whether a direct chat the user agreed to is being created: until
    /// the account answers, the panel neither asks again nor starts
    /// another, so one answer creates one room.
    starting: bool,
}

/// What `rights` lets the account do to `member` of the list of
/// `membership`.
fn acts_on<'a>(
    rights: &'a Rights,
    room: RoomKey,
    membership: Membership,
    member: &'a Member,
) -> impl Iterator<Item = MemberAct> + use<'a> {
    let allows = move |act| rights.refuses(room, member, act).is_none();
    MemberAct::of(membership)
        .iter()
        .copied()
        .filter(move |act| match act {
            MemberAct::LetIn => allows(Act::Invite),
            MemberAct::Remove => allows(Act::Remove),
            MemberAct::Ban => allows(Act::Ban),
            MemberAct::Unban => allows(Act::Unban),
            // Some role other than the one they have.
            MemberAct::SetRole => ROLES
                .iter()
                .map(|(_, level)| *level)
                .chain([rights.users_default])
                .any(|level| allows(Act::SetLevel(level))),
        })
}

/// What the bar under a list with ticked members says and offers.
struct Bar {
    counts: Counts,
    acts: Vec<Offer>,
}

/// An act a menu or the bar offers for the members it would take.
#[derive(Clone, Copy, Debug)]
pub(super) struct Offer {
    pub(super) act: MemberAct,
    /// What it is called in the list shown.
    label: &'static str,
    /// To how many of them the account may do it.
    may: usize,
    /// How many there are.
    of: usize,
}

impl Offer {
    /// The act's name, and to how many it would be done where there are
    /// several.
    pub(super) fn said(self) -> String {
        act_on_all(self.label, self.may, self.of)
    }

    /// The same beside a text that says how many there are: only an act that
    /// leaves some out says how many it takes.
    fn beside_count(self) -> String {
        act_beside_count(self.label, self.may, self.of)
    }
}

/// One line of a members list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    /// The members of a role follow, this many.
    Role(MemberRole, usize),
    /// The member at this place of `shown`.
    Member(usize),
}

/// The lines for members whose roles are `roles`, in order: a heading
/// where the role changes. The core orders by power level, which the roles
/// follow, so each role has one.
fn lines(roles: &[MemberRole]) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut at = 0;
    for run in roles.chunk_by(|a, b| a == b) {
        if let Some(role) = run.first() {
            lines.push(Line::Role(*role, run.len()));
        }
        lines.extend((at..at + run.len()).map(Line::Member));
        at += run.len();
    }
    lines
}

/// A role's heading.
const fn role_heading(role: MemberRole) -> &'static str {
    match role {
        MemberRole::Creator => "Creators",
        MemberRole::Administrator => "Admins",
        MemberRole::Moderator => "Moderators",
        MemberRole::User => "Members",
    }
}

/// How high one line of a members list is, in design pixels.
fn member_line() -> f32 {
    row_height(38., 30.)
}
/// How much higher a line is that has somebody's reason to ask.
const REASON_LINE: f32 = 16.;

/// How high the lines of a list are: all of one list alike, as the list
/// needs them.
fn line_height(list: Membership) -> f32 {
    match list {
        Membership::Asking => member_line() + REASON_LINE,
        _ => member_line(),
    }
}

/// A reason as it is drawn, with a mark where it goes on.
pub(super) fn with_end(reason: &ShownReason) -> String {
    if reason.cut {
        format!("{}…", reason.text)
    } else {
        reason.text.clone()
    }
}

impl Default for PanelState {
    fn default() -> Self {
        Self {
            membership: Membership::Joined,
            selected: None,
            wanted: None,
            ticks: Ticks::new(),
            bar: None,
            boxes: false,
            of: None,
            drawn: Membership::Joined,
            ordering: None,
            shown: Vec::new(),
            lines: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            chat: None,
            starting: false,
        }
    }
}

impl PanelState {
    /// Takes every tick off, since the list shows other people now.
    fn forget_ticks(&mut self) {
        self.ticks.step(&[], None, TickStep::Clear);
        self.bar = None;
    }

    /// Scrolls to the member at place `at` of `shown`.
    fn scroll_to(&self, at: usize) {
        if let Some(line) = self.lines.iter().position(|l| *l == Line::Member(at)) {
            self.scroll.scroll_to_item(line, ScrollStrategy::Nearest);
        }
    }
}

/// What the status line says while a direct chat is being created.
const CHAT_STARTING: &str = "Refused: a direct chat is being started from this panel";

/// What the status line says of a chat that was started while the user went
/// elsewhere.
const CHAT_STARTED: &str = "The direct chat was started";

/// A members panel's filter field.
pub(super) struct Filter {
    pub(super) input: Entity<InputState>,
    _changes: Subscription,
}

/// The workspace's members views.
#[derive(Default)]
pub(super) struct MembersUi {
    /// The interned contexts: context key to (account, room).
    contexts: HashMap<u64, (usize, RoomKey)>,
    /// Each (account, room)'s list.
    lists: HashMap<(usize, RoomKey), MemberList>,
    /// Each members panel's state, by `PanelId`.
    panels: HashMap<u64, PanelState>,
    /// Each members panel's filter field, by `PanelId`.
    pub(super) filters: HashMap<u64, Filter>,
    /// Identity reads in flight, for the idle signal.
    pending: usize,
}

impl MembersUi {
    /// Forgets every panel's state and filter field, for a newly loaded
    /// workspace whose panel numbers mean other panels (`layouts.rs`).
    pub(super) fn forget_panels(&mut self) {
        self.panels.clear();
        self.filters.clear();
    }

    /// Forgets panel `panel`'s state and filter field: its member sidebar
    /// is gone.
    pub(super) fn forget_panel(&mut self, panel: u64) {
        self.panels.remove(&panel);
        self.filters.remove(&panel);
    }

    /// Identity reads in flight.
    pub(super) const fn pending(&self) -> usize {
        self.pending
    }

    /// What a context key names, if it is a members view's.
    pub(super) fn kind(&self, context: u64) -> Option<PanelKind> {
        self.contexts
            .get(&context)
            .map(|(account, room)| PanelKind::Members(*account, *room))
    }
}

/// The member's display name, if they set one. It is the member's own
/// text, so its line breaks become spaces: every row of the `uniform_list`
/// is as high as the next.
pub(super) fn member_name(member: &Member) -> Option<String> {
    member
        .display_name
        .as_deref()
        .map(|name| name.replace(['\n', '\r'], " "))
}

/// A member's power level where it is not the one the role usually has:
/// the role is in the heading above, and says the rest.
fn member_power(member: &Member) -> Option<String> {
    let Power::Level(level) = member.power else {
        return None;
    };
    let usual = match member.role {
        MemberRole::Creator => return None,
        MemberRole::Administrator => 100,
        MemberRole::Moderator => 50,
        MemberRole::User => 0,
    };
    (level != usual).then(|| format!("power {level}"))
}

/// The membership after or before `membership`, wrapping.
fn next_membership(membership: Membership, forward: bool) -> Membership {
    let all = Membership::ALL;
    let at = all.iter().position(|m| *m == membership).unwrap_or(0);
    let next = if forward {
        (at + 1) % all.len()
    } else {
        (at + all.len() - 1) % all.len()
    };
    all.get(next).copied().unwrap_or(Membership::Joined)
}

/// The most members put in order while the window waits. A longer list is
/// put in order beside the window's thread.
const AT_ONCE: usize = 2_000;

/// What a members panel draws of a list.
struct Ordered {
    shown: Vec<usize>,
    lines: Vec<Line>,
}

/// Asks the core which of `members` to list, and in which order
/// (`member_order`, MB-1 to MB-7): those of `membership`, with their names
/// folded as the filter's text is.
fn ordered(members: &[Member], membership: Membership, filter: &[u32]) -> Ordered {
    // The places of the membership shown, and what the core is told of each,
    // in the order the actor sent them.
    let (places, seen): (Vec<usize>, Vec<MemberSeen>) = members
        .iter()
        .enumerate()
        .filter(|(_, m)| m.membership == membership)
        .map(|(i, m)| (i, seen(m)))
        .unzip();
    let shown: Vec<usize> = member_order(&seen, filter)
        .into_iter()
        .filter_map(|at| places.get(at).copied())
        .collect();
    let roles: Vec<MemberRole> = shown
        .iter()
        .filter_map(|i| members.get(*i).map(|m| m.role))
        .collect();
    // Those who ask have no role in the room yet.
    let lines = if membership == Membership::Asking {
        (0..roles.len()).map(Line::Member).collect()
    } else {
        lines(&roles)
    };
    Ordered { shown, lines }
}

/// What the core is told of a member: the creator flag, the power level,
/// and the display name folded (EX-3), empty for none.
fn seen(member: &Member) -> MemberSeen {
    let (creator, power) = match member.power {
        Power::Creator => (true, 0),
        Power::Level(level) => (false, level),
    };
    MemberSeen {
        creator,
        power,
        name: member.display_name.as_deref().map_or_default(fold),
    }
}

impl Workspace {
    /// Makes context `key`, a restored panel's, the members view of
    /// (account, room), once the account answered that it still has the
    /// room (`session.rs`, D110). The panel keeps its context, so the core
    /// is not asked to change anything.
    pub(super) fn adopt_members_context(&mut self, key: u64, account: usize, room: RoomKey) {
        self.members.contexts.insert(key, (account, room));
    }

    /// The context key of (account, room)'s members view, interned on
    /// first use.
    fn members_context(&mut self, account: usize, room: RoomKey) -> ContextKey {
        let interned = self.pick_key(
            self.members
                .contexts
                .iter()
                .filter(|(_, v)| **v == (account, room))
                .map(|(key, _)| *key),
        );
        if let Some(key) = interned {
            return ContextKey::new(key);
        }
        let key = self.next_context;
        self.next_context += 1;
        self.members.contexts.insert(key, (account, room));
        ContextKey::new(key)
    }

    /// `timeline::OpenMembers`: opens the members view of the room in focus,
    /// or of the one selected in the navigator, through its account, where
    /// the layout core's open rules place it, and follows the members.
    pub(super) fn open_members(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((account, room)) = self.room_acted_on() else {
            self.status = Some("Refused: open the members from a room".into());
            cx.notify();
            return;
        };
        self.open_members_of(account, room, window, cx);
    }

    /// `timeline::OpenSpaceMembers`: opens the members view of the space
    /// whose tab the navigator shows.
    fn open_space_members(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Tab::Space(space) = self.nav.tab else {
            self.status = Some("Refused: choose a space in the navigator".into());
            cx.notify();
            return;
        };
        self.open_members_of(self.nav.account, space, window, cx);
    }

    pub(super) fn open_members_of(
        &mut self,
        account: usize,
        room: RoomKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let from = self.layout.focused_panel();
        let Some(facts) = self.members_facts(account, room) else {
            return;
        };
        // From the navigator they stand in the place of the room looked at;
        // from a timeline, where the core puts what it opens.
        if self.panel_kind(from) == PanelKind::View(crate::views::ViewKind::Navigator) {
            self.open_in_preview(facts, window, cx);
        } else {
            self.open_beside(from, facts, SidePlace::Beside, window, cx);
        }
        self.follow_members(account, room, cx);
    }

    /// What the members view of (account, room) is to the core: for an
    /// open, and for a restored layout (`session.rs`).
    pub(super) fn members_facts(&mut self, account: usize, room: RoomKey) -> Option<PanelFacts> {
        let raw = u32::try_from(account + 1).ok()?;
        Some(PanelFacts {
            context: self.members_context(account, room),
            role: PanelRole::Navigation,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: true,
        })
    }

    /// Follows the members of (account, room) unless they are already.
    pub(super) fn follow_members(
        &mut self,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.members.lists.contains_key(&(account, room)) {
            self.ask_members(account, room, MembersCommand::Open { room }, cx);
        }
    }

    /// The (account, room) whose members panel `panel` shows: a members
    /// view's own, or a timeline's while its sidebar is shown.
    pub(super) fn members_of(&self, panel: PanelId) -> Option<(usize, RoomKey)> {
        match self.panel_kind(panel) {
            PanelKind::Members(account, room) => Some((account, room)),
            PanelKind::Timeline(account, room) if self.members_shown(panel.raw()) => {
                Some((account, room))
            }
            _ => None,
        }
    }

    /// [`Self::members_of`] by the panel's number.
    fn members_of_raw(&self, panel: u64) -> Option<(usize, RoomKey)> {
        let panel = self
            .layout
            .panels()
            .into_iter()
            .find(|p| p.raw() == panel)?;
        self.members_of(panel)
    }

    /// The member selected in panel `panel`'s members view or sidebar.
    pub(super) fn members_selected(&self, panel: u64) -> Option<UserKey> {
        self.members.panels.get(&panel)?.selected
    }

    /// What the `accessibility_id`s of panel `panel`'s member list start
    /// with: the members view's own, or a timeline's with its part.
    fn members_id(&self, panel: u64) -> String {
        if self.members_shown(panel) {
            format!("kyubi.panel.timeline.{panel}.{MEMBERS_VIEW}")
        } else {
            format!("kyubi.panel.{MEMBERS_VIEW}.{panel}")
        }
    }

    /// Fills the member sidebar timeline panel `p` was just given with the
    /// members of (account, room), and follows them.
    pub(super) fn fill_member_sidebar(
        &mut self,
        p: u64,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) {
        if self.members.lists.contains_key(&(account, room)) {
            self.order_members(p, cx);
        } else {
            self.ask_members(account, room, MembersCommand::Open { room }, cx);
        }
    }

    /// Selects the first member of the focused panel `p`'s member sidebar
    /// when none is.
    pub(super) fn select_first_member(&mut self, p: u64, cx: &mut Context<'_, Self>) {
        if self.members_selected(p).is_none() {
            self.step_member(Step::Next, cx);
        }
    }

    /// Reads the list of (`account`, `room`) again, whole, if a view shows it.
    pub(super) fn reread_open_list(
        &mut self,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) {
        if self.members.lists.contains_key(&(account, room)) {
            self.ask_members(account, room, MembersCommand::Refresh { room }, cx);
        }
    }

    /// `members::Refresh`: reads the focused members view's list again.
    pub(super) fn refresh_members(&mut self, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        if let Some((account, room)) = self.members_of(panel) {
            self.ask_members(account, room, MembersCommand::Refresh { room }, cx);
        }
    }

    /// Has account `account`'s actor, which is another than before, follow
    /// the members shown of it.
    pub(super) fn members_again(&mut self, account: usize, cx: &mut Context<'_, Self>) {
        let rooms: Vec<RoomKey> = self
            .members
            .lists
            .keys()
            .filter(|(of, _)| *of == account)
            .map(|(_, room)| *room)
            .collect();
        for room in rooms {
            self.ask_members(account, room, MembersCommand::Open { room }, cx);
        }
    }

    /// Asks the account's actor, and no other (D11), to read the room's
    /// members: to follow them (`Open`), or to read them again (`Refresh`).
    fn ask_members(
        &mut self,
        account: usize,
        room: RoomKey,
        command: MembersCommand,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        if model.handle.command(Command::Members(command)).is_err() {
            self.status = Some("Refused: the account is not connected".into());
            cx.notify();
            return;
        }
        let list = self
            .members
            .lists
            .entry((account, room))
            .or_insert(MemberList {
                members: Arc::default(),
                counts: Vec::new(),
                rights: None,
                listing: Listing::Asked,
                lacks: Rest::Coming,
            });
        list.listing = Listing::Asked;
        self.data_revision += 1;
        cx.notify();
    }

    /// Takes what `account`'s actor sent about a member list: the list, or
    /// that it could not be read. A list no members view shows any more is
    /// dropped.
    pub(super) fn members_event(
        &mut self,
        account: usize,
        event: MembersEvent,
        cx: &mut Context<'_, Self>,
    ) {
        let MembersEvent::List {
            room,
            outcome,
            rest,
            rights,
        } = event;
        self.keep_rights((account, room), rights);
        let Some(list) = self.members.lists.get_mut(&(account, room)) else {
            return;
        };
        match outcome {
            Ok(members) => {
                list.counts = Membership::ALL
                    .into_iter()
                    .map(|of| (of, members.iter().filter(|m| m.membership == of).count()))
                    .collect();
                list.members = Arc::new(members);
                list.rights = rights;
                list.lacks = rest;
                list.listing = match rest {
                    Rest::Nothing | Rest::SomeWhoLeft => Listing::Shown,
                    Rest::Coming => Listing::Asked,
                    Rest::Unread => Listing::Failed,
                };
            }
            Err(e) => {
                list.listing = Listing::Failed;
                self.status = Some(format!("Refused: {e}").into());
            }
        }
        let panels: Vec<u64> = self
            .layout
            .panels()
            .into_iter()
            .filter(|p| self.members_of(*p) == Some((account, room)))
            .map(|p| p.raw())
            .collect();
        for panel in panels {
            self.order_members(panel, cx);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Works out which members panel `panel` lists, and in which order
    /// ([`ordered`]): those of the membership shown that the filter keeps.
    /// More than [`AT_ONCE`] members are put in order beside the window's
    /// thread, and until then the panel draws what it drew before, or that it
    /// is loading. A later call takes the place of one that still runs.
    fn order_members(&mut self, panel: u64, cx: &mut Context<'_, Self>) {
        let Some(key) = self.members_of_raw(panel) else {
            return;
        };
        let filter = self
            .members
            .filters
            .get(&panel)
            .map_or_default(|f| fold(&f.input.read(cx).value()));
        let of = self
            .members
            .lists
            .get(&key)
            .map_or_default(|l| Arc::clone(&l.members));
        let state = self.members.panels.entry(panel).or_default();
        let membership = state.membership;
        state.ordering = None;
        if of.len() <= AT_ONCE {
            let order = ordered(&of, membership, &filter);
            self.show_order(panel, key, of, order);
            return;
        }
        // What was drawn stays only while it is of the same room and
        // membership.
        if state.of.as_ref().is_none_or(|(whose, _)| *whose != key) || state.drawn != membership {
            state.shown.clear();
            state.lines.clear();
        }
        let members = Arc::clone(&of);
        let work =
            cx.background_spawn(async move { ordered(members.as_slice(), membership, &filter) });
        state.ordering = Some(cx.spawn(async move |this, cx| {
            let order = work.await;
            let _closed = this.update(cx, |this, cx| {
                if this.members_of_raw(panel) == Some(key) {
                    this.show_order(panel, key, of, order);
                    this.data_revision += 1;
                    cx.notify();
                }
            });
        }));
    }

    /// Has panel `panel` draw `order`, worked out from the members `of` of
    /// `key`. The selection stays on its member while that member is listed,
    /// and is dropped otherwise.
    fn show_order(
        &mut self,
        panel: u64,
        key: (usize, RoomKey),
        of: Arc<Vec<Member>>,
        order: Ordered,
    ) {
        let before: Vec<UserKey> = self
            .listed_members(panel, key.0, key.1)
            .iter()
            .filter(|m| m.membership == Membership::Asking)
            .map(|m| m.user)
            .collect();
        let state = self.members.panels.entry(panel).or_default();
        // Who stood where the open range starts.
        let start = state.ticks.range_start().and_then(|at| {
            let (_, members) = state.of.as_ref()?;
            Some(members.get(*state.shown.get(at)?)?.user)
        });
        state.ordering = None;
        state.drawn = state.membership;
        state.shown = order.shown;
        let mut now = state.shown.iter().filter_map(|i| of.get(*i));
        let same = before
            .iter()
            .all(|user| now.next().is_some_and(|m| m.user == *user));
        let moved = state.drawn == Membership::Asking && !same;
        state.lines = order.lines;
        let still: Vec<u64> = of
            .iter()
            .filter(|m| m.membership == state.membership)
            .map(|m| m.user.0)
            .collect();
        let start = start.and_then(|user| {
            state
                .shown
                .iter()
                .position(|i| of.get(*i).is_some_and(|m| m.user == user))
        });
        state.ticks.relist(&still, start);
        if let Some(key) = state.selected
            && !state
                .shown
                .iter()
                .any(|i| of.get(*i).is_some_and(|m| m.user == key))
        {
            state.selected = None;
        }
        let membership = state.membership;
        let rights = self.members.lists.get(&key).and_then(|l| l.rights);
        let boxes = rights.is_some_and(|rights| {
            of.iter()
                .filter(|m| m.membership == membership)
                .any(|m| acts_on(&rights, key.1, membership, m).next().is_some())
        });
        let state = self.members.panels.entry(panel).or_default();
        state.boxes = boxes;
        let place = |user| {
            let mut shown = state.shown.iter();
            shown.position(|i| of.get(*i).is_some_and(|m| m.user == user))
        };
        if let Some(at) = state.wanted.and_then(place) {
            state.selected = state.wanted.take();
            state.scroll_to(at);
        }
        state.of = Some((key, of));
        self.count_ticked(panel);
        if moved {
            self.askers_moved();
        }
    }

    /// Makes a filter field for every members panel that has none, and
    /// forgets the state of closed panels and the lists no members view
    /// shows any more, telling their actors to stop following them.
    pub(super) fn reconcile_members(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panels = self.layout.panels();
        let live: Vec<u64> = panels.iter().map(PanelId::raw).collect();
        self.members.panels.retain(|raw, _| live.contains(raw));
        self.members.filters.retain(|raw, _| live.contains(raw));
        let shown: Vec<(u64, (usize, RoomKey))> = panels
            .iter()
            .filter_map(|p| Some((p.raw(), self.members_of(*p)?)))
            .collect();
        let gone: Vec<(usize, RoomKey)> = self
            .members
            .lists
            .keys()
            .filter(|key| !shown.iter().any(|(_, s)| s == *key))
            .copied()
            .collect();
        for (account, room) in gone {
            self.members.lists.remove(&(account, room));
            if let Some(model) = self.accounts.get(account) {
                // A stopped actor follows nothing any more.
                let _stopped = model
                    .handle
                    .command(Command::Members(MembersCommand::Close { room }));
            }
        }
        for (panel, (account, room)) in shown {
            if self.members.filters.contains_key(&panel) {
                continue;
            }
            let room_name = self
                .accounts
                .get(account)
                .map_or_else(String::new, |m| m.room_name(room));
            let id = format!("{}.filter", self.members_id(panel));
            let input = cx.new(|cx| {
                let mut state = InputState::new(window, cx).placeholder("Filter by name");
                state.set_accessibility(
                    InputAccessibility::new(Some(Role::SearchInput))
                        .with_label(Some(format!("Filter the members of {room_name}").into()))
                        .with_placeholder(Some("Filter by name".into()))
                        .with_accessibility_id(Some(id.into())),
                );
                state
            });
            let changes =
                cx.subscribe_in(&input, window, move |this, _, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.order_members(panel, cx);
                        this.data_revision += 1;
                        cx.notify();
                    }
                });
            self.members.filters.insert(
                panel,
                Filter {
                    input,
                    _changes: changes,
                },
            );
            self.order_members(panel, cx);
        }
    }

    /// Members panel `panel`'s filter field, once made.
    pub(super) fn member_filter(&self, panel: u64) -> Option<Entity<InputState>> {
        self.members.filters.get(&panel).map(|f| f.input.clone())
    }

    /// The members of (account, room), as last read.
    pub(super) fn member_list(&self, account: usize, room: RoomKey) -> &[Member] {
        self.members
            .lists
            .get(&(account, room))
            .map_or(&[], |l| l.members.as_slice())
    }

    /// The members of (account, room) that panel `panel`'s order is of.
    fn ordered_list(&self, panel: u64, account: usize, room: RoomKey) -> &[Member] {
        let key = (account, room);
        self.members
            .panels
            .get(&panel)
            .and_then(|state| state.of.as_ref())
            .filter(|(whose, _)| *whose == key && self.members.lists.contains_key(&key))
            .map_or(&[], |(_, members)| members.as_slice())
    }

    /// The members panel `panel` lists, in the core's order.
    fn listed_members(&self, panel: u64, account: usize, room: RoomKey) -> Vec<&Member> {
        let members = self.ordered_list(panel, account, room);
        self.members
            .panels
            .get(&panel)
            .map_or_default(|s| s.shown.iter().filter_map(|i| members.get(*i)).collect())
    }

    /// The keys of the members panel `panel` lists, in its order, and the
    /// place of the selected one.
    fn member_places(&self, panel: u64) -> Option<(Vec<u64>, Option<usize>)> {
        let (account, room) = self.members_of_raw(panel)?;
        let rows: Vec<u64> = self
            .listed_members(panel, account, room)
            .iter()
            .map(|m| m.user.0)
            .collect();
        let at = self
            .members_selected(panel)
            .and_then(|key| place(&rows, key.0));
        Some((rows, at))
    }

    /// Does to the focused members list what `step` makes of its rows and
    /// the place of its selection, by the core's rule for ticks (TC-1 to
    /// TC-6).
    fn tick_members(
        &mut self,
        cx: &mut Context<'_, Self>,
        step: impl FnOnce(&[u64], Option<usize>) -> Option<TickStep>,
    ) {
        let panel = self.layout.focused_panel().raw();
        let Some((rows, at)) = self.member_places(panel) else {
            self.status = Some("Refused: go to a member list first".into());
            cx.notify();
            return;
        };
        let Some(step) = step(&rows, at) else {
            self.status = Some("Refused: select a member first".into());
            cx.notify();
            return;
        };
        let state = self.members.panels.entry(panel).or_default();
        let next = state.ticks.step(&rows, at, step);
        state.wanted = None;
        state.selected = next.and_then(|at| rows.get(at)).copied().map(UserKey);
        if let Some(next) = next
            && !matches!(step, TickStep::All | TickStep::Clear)
        {
            state.scroll_to(next);
        }
        self.status = None;
        self.count_ticked(panel);
        self.data_revision += 1;
        cx.notify();
    }

    /// Works out what the bar of panel `panel`'s list says and offers.
    fn count_ticked(&mut self, panel: u64) {
        let bar = self
            .members
            .panels
            .get(&panel)
            .filter(|state| state.ticks.any())
            .and_then(|state| {
                let (rows, _) = self.member_places(panel)?;
                Some(Bar {
                    counts: state.ticks.counts(&rows),
                    acts: self.member_acts(panel),
                })
            });
        if let Some(state) = self.members.panels.get_mut(&panel) {
            state.bar = bar;
        }
    }

    /// `members::SelectNext` and `SelectPrev`: moves the focused members
    /// view's selection where the core says (NV-1 to NV-5), over the members
    /// it lists.
    pub(super) fn step_member(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel().raw();
        // An empty list has nowhere to go, which is nothing to refuse.
        let anybody = self
            .member_places(panel)
            .is_some_and(|(rows, _)| !rows.is_empty());
        if anybody {
            self.tick_members(cx, |rows, at| {
                move_in(at, rows.len(), step).map(TickStep::Move)
            });
            self.asker_chosen(cx);
        }
    }

    /// `members::Select`: selects the member whose interned key is
    /// `member`, where the focused members view lists them, as `j` and `k`
    /// move the selection.
    pub(super) fn select_member(&mut self, member: u64, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let Some((account, room)) = self.members_of(panel) else {
            self.status = Some("Refused: go to a member list first".into());
            cx.notify();
            return;
        };
        let listed = self
            .listed_members(panel.raw(), account, room)
            .iter()
            .any(|m| m.user.0 == member);
        if !listed {
            self.status = Some("Refused: the members view lists no such member".into());
            cx.notify();
            return;
        }
        self.tick_members(cx, |rows, _| place(rows, member).map(TickStep::Move));
    }

    /// Whether a menu that `by` opened on `member` of panel `panel` is about
    /// them alone, whoever is ticked (TC-7). Then [`Self::about_alone`] fills
    /// it.
    pub(super) fn menu_is_alone(&self, panel: u64, member: u64, by: MenuBy) -> bool {
        let Some((rows, _)) = self.member_places(panel) else {
            return false;
        };
        self.members
            .panels
            .get(&panel)
            .zip(place(&rows, member))
            .is_some_and(|(state, at)| state.ticks.menu(&rows, at, by) == Takes::Selected)
    }

    /// `members::NextMembership` and `PrevMembership`: shows the next or
    /// previous membership in the focused members view.
    pub(super) fn switch_membership(&mut self, forward: bool, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        if self.members_of(panel).is_none() {
            return;
        }
        let state = self.members.panels.entry(panel.raw()).or_default();
        state.membership = next_membership(state.membership, forward);
        state.wanted = None;
        state.forget_ticks();
        self.order_members(panel.raw(), cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// The list the members panel `panel` shows; `None` for another panel.
    pub(super) fn shown_membership(&self, panel: PanelId) -> Option<Membership> {
        self.members_of(panel)?;
        let state = self.members.panels.get(&panel.raw());
        Some(state.map_or(Membership::Joined, |state| state.membership))
    }

    /// `members::Show`: shows one of the lists in the focused members view.
    pub(super) fn show_membership(&mut self, list: actions::List, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        if self.members_of(panel).is_none() {
            self.status = Some("Refused: go to a member list first".into());
            cx.notify();
            return;
        }
        let state = self.members.panels.entry(panel.raw()).or_default();
        let membership = match list {
            actions::List::Joined => Membership::Joined,
            actions::List::Invited => Membership::Invited,
            actions::List::Asking => Membership::Asking,
            actions::List::Left => Membership::Left,
            actions::List::Banned => Membership::Banned,
        };
        if state.membership != membership {
            state.membership = membership;
            state.wanted = None;
            state.forget_ticks();
        }
        state.wanted = None;
        self.order_members(panel.raw(), cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// Selects `user` in the focused members view, once its list names them.
    pub(super) fn want_member(&mut self, user: UserKey, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        if self.members_of(panel).is_none() {
            return;
        }
        let state = self.members.panels.entry(panel.raw()).or_default();
        state.wanted = Some(user);
        self.order_members(panel.raw(), cx);
    }

    /// `members::Mark` and `MarkMember`: ticks `member`, or the selected
    /// one, or takes the tick off.
    pub(super) fn mark_member(&mut self, member: Option<u64>, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let Some((account, room)) = self.members_of(panel) else {
            return;
        };
        let member = member.or_else(|| self.members_selected(panel.raw()).map(|key| key.0));
        let listed = member.filter(|key| {
            self.listed_members(panel.raw(), account, room)
                .iter()
                .any(|m| m.user.0 == *key)
        });
        let Some(key) = listed else {
            self.status = Some("Refused: select a member first".into());
            cx.notify();
            return;
        };
        self.tick_members(cx, |rows, _| place(rows, key).map(TickStep::Tick));
    }

    /// Whom an act in panel `panel` takes (TC-11, TC-12): the ticked
    /// members in the order of the list, then those a filter hides; the
    /// selected one while none is ticked; nobody once the ticked ones are
    /// all gone from the list. In a menu about one member, them alone.
    fn acted_on(&self, panel: u64, account: usize, room: RoomKey) -> Vec<&Member> {
        let members = self.member_list(account, room);
        if let Some((at, member)) = self.alone
            && at == panel
        {
            return members.iter().filter(|m| m.user.0 == member).collect();
        }
        let Some(state) = self.members.panels.get(&panel) else {
            return Vec::new();
        };
        let Some((rows, at)) = self.member_places(panel) else {
            return Vec::new();
        };
        let here = || members.iter().filter(|m| m.membership == state.membership);
        let all: Vec<u64> = here().map(|m| m.user.0).collect();
        let of: HashMap<u64, &Member> = here().map(|m| (m.user.0, m)).collect();
        state
            .ticks
            .taken(&rows, at, &all)
            .iter()
            .filter_map(|key| of.get(key).copied())
            .collect()
    }

    /// Whether the members of panel `panel`'s list have boxes to tick: the
    /// account may do something to one of them.
    pub(super) fn members_have_boxes(&self, panel: u64) -> bool {
        self.members.panels.get(&panel).is_some_and(|s| s.boxes)
    }

    /// Whether an act of panel `panel` takes several members.
    pub(super) fn takes_several(&self, panel: u64) -> bool {
        self.members_of_raw(panel)
            .is_some_and(|(account, room)| self.acted_on(panel, account, room).len() > 1)
    }

    /// Whether `member` is ticked in panel `panel`'s list.
    pub(super) fn member_is_ticked(&self, panel: u64, member: u64) -> bool {
        self.members
            .panels
            .get(&panel)
            .is_some_and(|state| state.ticks.is_ticked(member))
    }

    /// Whether anybody is ticked in panel `panel`'s list.
    pub(super) fn members_ticked(&self, panel: u64) -> bool {
        self.members
            .panels
            .get(&panel)
            .is_some_and(|state| state.ticks.any())
    }

    /// Whether an act of panel `panel` would be about somebody.
    pub(super) fn acts_on_anybody(&self, panel: u64) -> bool {
        self.members_of_raw(panel)
            .is_some_and(|(account, room)| !self.acted_on(panel, account, room).is_empty())
    }

    /// The role of whom panel `panel` would act on, where that is one joined
    /// member.
    pub(super) fn chosen_role(&self, panel: u64) -> Option<RoleWords> {
        let (account, room) = self.members_of_raw(panel)?;
        match self.acted_on(panel, account, room).as_slice() {
            [member] if member.membership == Membership::Joined => {
                // Without the room's levels it is not known what the ordinary
                // one is called.
                let rights = self.members.lists.get(&(account, room))?.rights?;
                Some(role_words(member.role, member.power, rights.users_default))
            }
            _ => None,
        }
    }

    /// The role `user` has in `room` now, by the account's member list, if
    /// that was read.
    pub(super) fn role_now(
        &self,
        account: usize,
        room: RoomKey,
        user: UserKey,
    ) -> Option<(MemberRole, Power)> {
        let members = self.member_list(account, room);
        let member = members.iter().find(|m| m.user == user)?;
        Some((member.role, member.power))
    }

    /// The acts panel `panel` offers for whom it would take, with what each
    /// is called: those the core allows for one of them at least.
    pub(super) fn member_acts(&self, panel: u64) -> Vec<Offer> {
        let Some((account, room)) = self.members_of_raw(panel) else {
            return Vec::new();
        };
        let Some(rights) = self
            .members
            .lists
            .get(&(account, room))
            .and_then(|l| l.rights)
        else {
            return Vec::new();
        };
        let membership = self
            .members
            .panels
            .get(&panel)
            .map_or(Membership::Joined, |s| s.membership);
        let people = self.acted_on(panel, account, room);
        let of = people.len();
        let mut may: HashMap<&'static str, usize> = HashMap::new();
        for act in people
            .iter()
            .flat_map(|m| acts_on(&rights, room, membership, m))
        {
            *may.entry(act.id()).or_default() += 1;
        }
        MemberAct::of(membership)
            .iter()
            .filter_map(|act| {
                Some(Offer {
                    act: *act,
                    label: act.label(membership),
                    may: *may.get(act.id())?,
                    of,
                })
            })
            .collect()
    }

    /// `members::Remove`, `Ban`, `Unban`, `SetRole` and `LetIn`: hands the
    /// ticked members, or the selected one, to the question (`acting.rs`).
    pub(super) fn act_on_members(
        &mut self,
        act: MemberAct,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel();
        let Some((account, room)) = self.members_of(panel) else {
            self.status = Some("Refused: go to a member list first".into());
            cx.notify();
            return;
        };
        let people = self.acted_on(panel.raw(), account, room);
        let level = people.first().map_or(0, |m| match m.power {
            Power::Creator => i64::MAX,
            Power::Level(level) => level,
        });
        let targets: Vec<Target> = people
            .into_iter()
            .map(|m| Target {
                room,
                user: m.user,
                name: member_name(m),
                id: Some(m.user_id.clone()),
            })
            .collect();
        if targets.is_empty() {
            let state = self.members.panels.get(&panel.raw());
            let lost = state.is_some_and(|state| state.ticks.is_lost());
            self.status = Some(StatusLine::refused(if lost {
                "Refused: whoever was selected is not in this list any more"
            } else {
                "Refused: select a member first"
            }));
            cx.notify();
            return;
        }
        let does = match act {
            MemberAct::LetIn => Act::Invite,
            MemberAct::SetRole => Act::SetLevel(level),
            MemberAct::Remove => Act::Remove,
            MemberAct::Ban => Act::Ban,
            MemberAct::Unban => Act::Unban,
        };
        let wanted = Wanted {
            // Of those it lists as asking to join.
            answers: self.shown_membership(panel) == Some(Membership::Asking),
            choose: act == MemberAct::SetRole,
            ..Wanted::chosen(account, does, targets)
        };
        self.act_on_people(wanted, window, cx);
    }

    /// `timeline::RemoveSender` and `BanSender`: asks about the sender of
    /// the selected message.
    pub(super) fn act_on_sender(
        &mut self,
        act: Act,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let several = match act {
            Act::Ban => MessageAct::Ban,
            _ => MessageAct::Remove,
        };
        if self.act_on_ticked(several, window, cx) {
            return;
        }
        let Some((account, room)) = self.room_acted_on() else {
            return;
        };
        let Some((_, row)) = self.chosen_in_focus(cx) else {
            return;
        };
        let Some(user) = row.sender else {
            self.status = Some("Refused: nobody sent what is selected".into());
            cx.notify();
            return;
        };
        let wanted = Wanted::chosen(account, act, vec![Target::sender(room, user, &row)]);
        self.act_on_people(wanted, window, cx);
    }

    /// `members::FocusFilter`: puts focus in the focused members view's
    /// filter field.
    pub(super) fn focus_member_filter(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel().raw();
        if let Some(filter) = self.members.filters.get(&panel) {
            let handle = filter.input.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        }
    }

    /// `members::ClearFilter` and `LeaveFilter`: goes back from the filter
    /// field to the list, clearing the filter first or keeping it.
    pub(super) fn leave_member_filter(
        &mut self,
        clear: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel().raw();
        if clear && let Some(filter) = self.members.filters.get(&panel) {
            let input = filter.input.clone();
            input.update(cx, |state, cx| state.set_value("", window, cx));
            self.order_members(panel, cx);
            self.data_revision += 1;
        }
        self.sync_focus(window, cx);
        cx.notify();
    }

    /// `members::OpenChat`: asks the panel's account for the joined direct
    /// room it shares with the selected member, and opens it where the
    /// layout core's open rules place it. With none, the panel asks whether
    /// to start one; nothing is created.
    pub(super) fn open_member_chat(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let Some((account, _)) = self.members_of(panel) else {
            return;
        };
        if self.member_chat_asking(panel.raw()) {
            self.status = Some(super::link_opener::LINK_WAITS.into());
            cx.notify();
            return;
        }
        if self.member_chat_starting(panel.raw()) {
            self.status = Some(CHAT_STARTING.into());
            cx.notify();
            return;
        }
        let Some(member) = self.selected_member(panel.raw()).map(|m| m.user) else {
            self.status = Some("Refused: select a member first".into());
            cx.notify();
            return;
        };
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let (done, answer) = chat_reply();
        if model
            .handle
            .command(Command::Members(MembersCommand::OpenChat { member, done }))
            .is_err()
        {
            self.status = Some("Refused: the account is not connected".into());
            cx.notify();
            return;
        }
        let asked = self.asked_at(panel);
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.in_place(cx, |this, window, cx| {
                match outcome {
                    // The user went elsewhere while the answer was under way.
                    Ok(Ok(_)) if !this.still_asking(asked) => {}
                    Ok(Ok(room)) => {
                        this.status = None;
                        this.show_room_later(account, room, window, cx);
                    }
                    // The question is of the panel's account.
                    Ok(Err(ChatError::NoChat(_))) if !this.still_shows(asked.at, cx) => {}
                    Ok(Err(ChatError::NoChat(own))) => {
                        this.ask_member_chat(panel.raw(), (member, own), cx);
                    }
                    Ok(Err(e)) => this.status = Some(format!("Refused: {e}").into()),
                    Err(_gone) => {
                        this.status = Some("Refused: the account is not connected".into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Puts the question before a new direct chat with a member in members
    /// panel `panel`, unless another dialog waits there. `chat` says too
    /// what there is to ask of an account of the user's own (D821).
    fn ask_member_chat(&mut self, panel: u64, chat: (UserKey, Option<OwnAsked>), cx: &gpui::App) {
        if self.report_snap(panel, cx).is_some() {
            self.status = Some(super::link_opener::LINK_WAITS.into());
            return;
        }
        let Some(state) = self.members.panels.get_mut(&panel) else {
            return;
        };
        if state.chat.is_some() {
            self.status = Some(super::link_opener::LINK_WAITS.into());
            return;
        }
        if state.starting {
            self.status = Some(CHAT_STARTING.into());
            return;
        }
        state.chat = Some(chat);
        self.status = None;
        self.data_revision += 1;
    }

    /// The key context of members panel `panel`: `chat_asking` while it asks
    /// about a new direct chat, `ticked` while somebody is ticked and
    /// `members_banned` while it lists who is banned, since `u` and `shift-u`
    /// open a profile anywhere else in it.
    pub(super) fn members_key_context(&self, panel: u64) -> &'static str {
        if self.member_chat_asking(panel) {
            return "Navigation Members chat_asking";
        }
        let state = self.members.panels.get(&panel);
        let banned = state.is_some_and(|s| s.membership == Membership::Banned);
        match (self.members_ticked(panel), banned) {
            (false, false) => "Navigation Members",
            (true, false) => "Navigation Members ticked",
            (false, true) => "Navigation Members members_banned",
            (true, true) => "Navigation Members ticked members_banned",
        }
    }

    /// Whether members panel `panel` asks about a new direct chat.
    pub(super) fn member_chat_asking(&self, panel: u64) -> bool {
        self.members
            .panels
            .get(&panel)
            .is_some_and(|s| s.chat.is_some())
    }

    /// Whether members panel `panel` waits for the account to create a
    /// direct chat the user agreed to.
    fn member_chat_starting(&self, panel: u64) -> bool {
        self.members.panels.get(&panel).is_some_and(|s| s.starting)
    }

    /// The focused members panel's question, taken from it, with the
    /// panel and its account.
    fn take_member_chat(&mut self) -> Option<(u64, usize, (UserKey, Option<OwnAsked>))> {
        let panel = self.layout.focused_panel();
        let (account, _) = self.members_of(panel)?;
        let chat = self.members.panels.get_mut(&panel.raw())?.chat.take()?;
        self.data_revision += 1;
        Some((panel.raw(), account, chat))
    }

    /// `room::StartDm`: answers the focused members panel's question yes.
    /// The member it asked about goes to the panel's account again,
    /// confirmed, and the room the actor answers opens where the layout
    /// core's open rules place it.
    pub(super) fn start_member_dm(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((panel, account, (member, own))) = self.take_member_chat() else {
            self.status = Some("Refused: no direct chat is offered here".into());
            cx.notify();
            return;
        };
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let (done, answer) = chat_reply();
        if model
            .handle
            .command(Command::Members(MembersCommand::StartChat {
                member,
                own,
                done,
            }))
            .is_err()
        {
            self.status = Some("Refused: the account is not connected".into());
            cx.notify();
            return;
        }
        if let Some(state) = self.members.panels.get_mut(&panel) {
            state.starting = true;
        }
        self.status = Some("Starting the direct chat".into());
        cx.notify();
        let at = self.panel_at(self.layout.focused_panel());
        let asked = self.asked_at(self.layout.focused_panel());
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.in_place(cx, |this, window, cx| {
                if this.shows(at)
                    && let Some(state) = this.members.panels.get_mut(&panel)
                {
                    state.starting = false;
                }
                match outcome {
                    Ok(Ok(_)) if !this.still_asking(asked) => {
                        this.status = Some(CHAT_STARTED.into());
                    }
                    Ok(Ok(room)) => {
                        this.status = None;
                        this.show_room_later(account, room, window, cx);
                    }
                    // The member became an account of the user's own since
                    // the question was shown.
                    Ok(Err(ChatError::NoChat(own @ Some(_)))) if this.still_shows(asked.at, cx) => {
                        this.ask_member_chat(panel, (member, own), cx);
                    }
                    Ok(Err(e)) => this.status = Some(format!("Refused: {e}").into()),
                    Err(_gone) => {
                        this.status = Some("Refused: the account is not connected".into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// `room::CancelStartDm`: drops the focused members panel's question.
    pub(super) fn cancel_member_dm(&mut self, cx: &mut Context<'_, Self>) {
        if self.take_member_chat().is_some() {
            self.status = None;
            cx.notify();
        }
    }

    /// Members panel `p`'s question, while it waits: an `AlertDialog`
    /// labelled with the question and the keys that answer it. The label
    /// names no member: the list's selection and the question may differ.
    fn render_member_chat(&self, p: u64) -> Option<AnyElement> {
        let (account, room) = self.members_of_raw(p)?;
        let (member, own) = self.members.panels.get(&p)?.chat?;
        let other = self
            .member_list(account, room)
            .iter()
            .find(|m| m.user == member && own.is_some())
            .map(|m| m.user_id.as_str());
        let ids = own.map_or_default(|_| self.own_ids(account, other));
        Some(self.ask(
            p,
            &format!("{}.chat", self.members_id(p)),
            self.with_own_text(CHAT_ASK, account, own, other),
            vec![
                Answer::strong("start", "Start the chat".to_owned(), actions::StartDm),
                Answer::cancel(actions::CancelStartDm),
            ],
            &ids,
        ))
    }

    /// The selected member of members view `panel`.
    pub(super) fn selected_member(&self, panel: u64) -> Option<&Member> {
        let (account, room) = self.members_of_raw(panel)?;
        let key = self.members.panels.get(&panel)?.selected?;
        self.member_list(account, room)
            .iter()
            .find(|m| m.user == key)
    }

    /// A members view's tab title.
    pub(super) fn members_title(&self, reader: Reader, account: usize, room: RoomKey) -> String {
        self.accounts.get(account).map_or_else(
            || "Members".to_owned(),
            |a| format!("Members of {} - {}", a.room_name(room), a.name(reader)),
        )
    }

    /// The lines of members panel `panel` in `range` of its list, for its
    /// `uniform_list`: the roles' headings and the members.
    fn member_rows(
        &self,
        panel: u64,
        account: usize,
        room: RoomKey,
        range: Range<usize>,
    ) -> Vec<AnyElement> {
        let Some(state) = self.members.panels.get(&panel) else {
            return Vec::new();
        };
        let members = self.ordered_list(panel, account, room);
        // Only the lines on screen.
        state
            .lines
            .get(range.start..range.end.min(state.lines.len()))
            .unwrap_or_default()
            .iter()
            .filter_map(|line| match line {
                Line::Role(role, count) => {
                    Some(self.role_line(*role, *count, line_height(state.membership)))
                }
                Line::Member(at) => {
                    let member = members.get(*state.shown.get(*at)?)?;
                    let line = self.member_line(panel, (account, room), member, *at, state);
                    // The list gives an entry with margins the width of its
                    // text, which would then never be cut with dots.
                    Some(
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .child(line)
                            .into_any_element(),
                    )
                }
            })
            .collect()
    }

    /// The heading of a role, with how many have it.
    fn role_line(&self, role: MemberRole, count: usize, height: f32) -> AnyElement {
        div()
            .w_full()
            .h(scaled(height))
            .px(scaled(12.))
            .pb(spaced(3.))
            .flex()
            .flex_row()
            .items_end()
            .justify_between()
            .text_size(scaled(11.5))
            .text_color(self.tokens.text_muted)
            .child(role_heading(role))
            .child(count.to_string())
            .into_any_element()
    }

    /// One member: their avatar, their name in their colour and their user
    /// ID under it, or the user ID alone for a member without a name. The
    /// user ID is drawn, and in no label (D92).
    fn member_line(
        &self,
        panel: u64,
        (account, room): (usize, RoomKey),
        member: &Member,
        at: usize,
        state: &PanelState,
    ) -> AnyElement {
        let t = &self.tokens;
        let key = member.user.0;
        let selected = state.selected == Some(member.user);
        let ticked = state.ticks.is_ticked(key);
        let name = member_name(member);
        let power = member_power(member);
        let bot = self.is_bot(account, room, member.user);
        let holds_keys = !self.members_shown(panel) || self.active_sidebar(panel).is_some();
        let label = name.as_deref().unwrap_or(UNNAMED);
        let id = member.user_id.as_str();
        let mut tooltip = match &name {
            Some(name) => {
                let at = name.len() + " \u{b7} ".len();
                let said = format!("{name} \u{b7} {id}");
                id_draw::tip_text(&said, std::slice::from_ref(&(at..said.len())))
            }
            None => id_draw::tip_text(id, std::slice::from_ref(&(0..id.len()))),
        };
        // A display name has its person's colour, and the ID after it none
        // (D123).
        if let Some(name) = &name {
            tooltip.people = vec![(0..name.len(), member.face.seed)];
        }
        let named = name.is_some();
        let group = SharedString::from(format!("members-{panel}-{key}-row"));
        let names = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .children(name.as_ref().map(|name| {
                div()
                    .truncate()
                    .text_size(scaled(12.5))
                    .line_height(scaled(16.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.hashed(member.face.seed))
                    .child(crate::emoji::text(name.clone()))
            }))
            .child(
                div()
                    .truncate()
                    .font_family(fonts::code())
                    .text_size(scaled(if named { 10. } else { 11. }))
                    .line_height(scaled(14.))
                    .text_color(if named {
                        t.text_muted
                    } else {
                        t.hashed(member.face.seed)
                    })
                    .child(id_text(member.user_id.clone(), &[member.user_id.as_str()])),
            );
        // What a stranger wrote: cut as the core does, and on one line.
        let reason = (member.membership == Membership::Asking)
            .then(|| member.reason.as_deref().and_then(shown_reason))
            .flatten();
        if let Some(reason) = &reason {
            tooltip.text.push('\n');
            tooltip.text.push_str(&with_end(reason));
        }
        let names = names.children(reason.as_ref().map(|reason| {
            div()
                .truncate()
                .text_size(scaled(11.5))
                .line_height(scaled(REASON_LINE))
                .text_color(t.text)
                .child(crate::emoji::text(
                    with_end(reason).replace(char::is_whitespace, " "),
                ))
        }));
        // With people ticked the acts are for them all, from the bar.
        let asks = member.membership == Membership::Asking && !self.members_ticked(panel);
        let answers = (asks && !self.members_shown(panel))
            .then(|| self.asker_buttons(panel, (account, room), member));
        div()
            .id(SharedString::from(format!("members-{panel}-{key}")))
            .role(Role::ListItem)
            .aria_label({
                let mut said = format!("{label}, {}", member.role.name());
                if bot {
                    said.push_str(", bot");
                }
                if let Some(reason) = &reason {
                    said.push_str(", reason: ");
                    said.push_str(&with_end(reason));
                }
                for more in power
                    .iter()
                    .map(String::as_str)
                    .chain(ticked.then_some("ticked"))
                {
                    said.push_str(", ");
                    said.push_str(more);
                }
                said
            })
            // A sidebar's list is chosen in only while it has the keys: the
            // focus is the timeline's otherwise, and so is what a reader
            // says.
            .when(
                selected && holds_keys,
                StatefulInteractiveElement::aria_active_descendant,
            )
            .aria_selected(selected)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(state.shown.len())
            .on_a11y_action(
                gpui::AccessibleAction::Click,
                crate::a11y::select_handler(Some(panel), Box::new(actions::Select { member: key })),
            )
            .pressable(
                format!("{}.member.{key}", self.members_id(panel)),
                move |event, window, cx| {
                    let held = event.modifiers();
                    let act: Box<dyn gpui::Action> = if held.shift {
                        Box::new(actions::MarkTo { member: key })
                    } else if held.secondary(cx) {
                        Box::new(actions::MarkMember { member: key })
                    } else {
                        Box::new(actions::Select { member: key })
                    };
                    window.dispatch_action(act, cx);
                },
            )
            .menu_of(Subject::Member { panel, member: key })
            .tooltip(self.drawn_tip(tooltip))
            .cursor_pointer()
            .group(group.clone())
            .relative()
            .h(scaled(line_height(state.membership)))
            .mr(scaled(6.))
            .pl(scaled(TICK_MARGIN))
            .pr(scaled(6.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .rounded(RADIUS_CONTROL)
            .map(|d| {
                if selected {
                    d.bg(t.selection)
                } else {
                    d.hover(|d| d.bg(t.hover))
                }
            })
            .children(state.boxes.then(|| {
                self.row_tick(RowTick {
                    panel: None,
                    id: format!("{}.member.{key}.tick", self.members_id(panel)),
                    group,
                    label: label.to_owned().into(),
                    on: ticked,
                    any: state.bar.is_some(),
                    tick: Box::new(actions::MarkMember { member: key }),
                    draw: Box::new(actions::MarkTo { member: key }),
                    place: TickPlace::MIDDLE,
                })
            }))
            .child(
                self.sender_face(
                    account,
                    room,
                    member.face,
                    member.display_name.as_deref().unwrap_or(&member.user_id),
                    24.,
                )
                .id(SharedString::from(format!("members-{panel}-{key}-avatar")))
                .debug_selector(|| format!("members-{panel}-{key}-avatar"))
                .map(|d| super::timeline_view::opens_person(d, panel, Some(member.user))),
            )
            .child(names)
            .children(
                bot.then(|| super::bot_marks::told(self, format!("members-{panel}-{key}-bot"))),
            )
            .children(power.map(|power| {
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_size(scaled(11.5))
                    .text_color(t.text_muted)
                    .child(power)
            }))
            .children(answers.into_iter().flatten())
            .into_any_element()
    }

    /// The buttons that let in and turn down `member`, who asks to join:
    /// those of the two that the account may do.
    fn asker_buttons(
        &self,
        panel: u64,
        (account, room): (usize, RoomKey),
        member: &Member,
    ) -> Vec<AnyElement> {
        let key = member.user.0;
        let rights = self
            .members
            .lists
            .get(&(account, room))
            .and_then(|list| list.rights);
        [
            (MemberAct::LetIn, Act::Invite),
            (MemberAct::Remove, Act::Remove),
        ]
        .into_iter()
        .filter(|(_, act)| rights.is_some_and(|r| r.refuses(room, member, *act).is_none()))
        .map(|(act, _)| {
            self.text_button_for(
                panel,
                format!("{}.member.{key}.{}", self.members_id(panel), act.id()),
                act.label(Membership::Asking),
                act == MemberAct::LetIn,
                vec![Box::new(actions::Select { member: key }), act.action()],
            )
        })
        .collect()
    }

    /// A timeline panel's member sidebar: a heading with how many, a
    /// button that hides it, and the member list, whose keys work here
    /// while it has the panel's focus.
    pub(super) fn render_member_sidebar(
        &self,
        panel: PanelId,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let p = panel.raw();
        let Some(focus) = self.sidebar_focus(p) else {
            return div().into_any_element();
        };
        let context = format!("{} MembersSidebar", self.members_key_context(p));
        let region = self
            .sidebar_box(
                panel,
                format!("members-{p}-sidebar"),
                MEMBERS_WIDTH,
                focus,
                cx,
            )
            .role(Role::Complementary)
            .aria_label("Members")
            .accessibility_id(self.members_id(p))
            .key_context(gpui::KeyContext::parse(&context).unwrap_or_default());
        let close = self.icon_button(
            format!("{}.close", self.members_id(p)),
            Icon::Close,
            "Hide the members",
            false,
            Some(p),
            Box::new(actions::ToggleMembers),
        );
        self.install_member_reports(region, account, p, cx)
            .child(self.render_member_list(p, account, room, Some(close.into_any_element()), cx))
            .into_any_element()
    }

    /// Draws a members view: its list, and the report dialog while it is
    /// open.
    pub(super) fn render_members(
        &self,
        panel: PanelId,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let p = panel.raw();
        let room_name = self
            .accounts
            .get(account)
            .map_or_else(String::new, |m| m.room_name(room));
        div()
            .flex()
            .flex_col()
            .flex_grow(1.)
            .min_h_0()
            .child(self.render_member_list(p, account, room, None, cx))
            .children(self.render_report(p, &room_name))
            .into_any_element()
    }

    /// The membership shown with `close` beside it, the filter field, the
    /// list's state, its members with the selection, and the question before
    /// a new direct chat.
    fn render_member_list(
        &self,
        p: u64,
        account: usize,
        room: RoomKey,
        close: Option<AnyElement>,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let list = self.members.lists.get(&(account, room));
        let state = self.members.panels.get(&p);
        let membership = state.map_or(Membership::Joined, |s| s.membership);
        let count = state.map_or(0, |s| s.shown.len());
        let lines = state.map_or(0, |s| s.lines.len());
        let reading = count == 0
            && (matches!(list.map(|l| l.listing), None | Some(Listing::Asked))
                || state.is_some_and(|s| s.ordering.is_some()));
        let filtered = self
            .members
            .filters
            .get(&p)
            .is_some_and(|filter| !filter.input.read(cx).value().trim().is_empty());
        let known = list.map_or(0, |l| l.members.len());
        let partly = list.is_some_and(MemberList::partly);
        let status = match list.map(|l| l.listing) {
            _ if reading => Some("Loading members\u{2026}"),
            _ if partly => Some("Loading the rest\u{2026}"),
            Some(Listing::Failed) if known > 0 => Some("The members could not all be read"),
            Some(Listing::Failed) => Some("The members could not be read"),
            _ if membership == Membership::Left
                && list.is_some_and(|l| l.lacks == Rest::SomeWhoLeft) =>
            {
                Some("Not everybody who left is known")
            }
            _ if count == 0 && filtered => Some("Nobody here has that name"),
            _ if count == 0 => Some("Nobody"),
            _ => None,
        };
        let room_name = self
            .accounts
            .get(account)
            .map_or_else(String::new, |m| m.room_name(room));
        let id = self.members_id(p);
        // Nobody is counted before the list has come.
        let shown = if reading {
            format!("{} members", membership.name())
        } else if partly {
            format!("{} members: {count} so far", membership.name())
        } else {
            format!("{} members: {count}", membership.name())
        };
        let heading = match membership {
            Membership::Joined => "Members".to_owned(),
            Membership::Asking => "Asking to join".to_owned(),
            other => format!("Members, {}", other.name()),
        };
        let note = |part: &str, text: &'static str| {
            div()
                .id(SharedString::from(format!("members-{p}-{part}")))
                .role(Role::Status)
                .aria_label(text)
                .accessibility_id(format!("{id}.{part}"))
                .px(scaled(12.))
                .py(spaced(6.))
                .text_size(scaled(11.5))
                .text_color(t.text_muted)
                .child(text)
        };
        let rows = uniform_list(
            SharedString::from(format!("members-{p}-rows")),
            lines,
            cx.processor(move |this, range: Range<usize>, _window, _cx| {
                this.member_rows(p, account, room, range)
            }),
        )
        .flex_grow(1.)
        .min_h(px(0.))
        .when_some(state.map(|s| s.scroll.clone()), |l, scroll| {
            l.track_scroll(&scroll)
        });
        div()
            .flex()
            .flex_col()
            .flex_grow(1.)
            .min_h_0()
            .child(
                div()
                    .flex_none()
                    .h(scaled(34.))
                    .pl(scaled(12.))
                    .pr(scaled(5.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .border_b(OUTLINE)
                    .border_color(t.divider)
                    .child(
                        div()
                            .id(SharedString::from(format!("members-{p}-membership")))
                            .role(Role::Heading)
                            .aria_label(shown)
                            .accessibility_id(format!("{id}.membership"))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(scaled(6.))
                            .text_size(scaled(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(heading)
                            .when(!reading, |d| {
                                d.child(
                                    div()
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(t.text_muted)
                                        .child(if partly {
                                            format!("{count} so far")
                                        } else {
                                            count.to_string()
                                        }),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .child(self.icon_button(
                                format!("{id}.invite"),
                                Icon::Plus,
                                "Invite someone",
                                false,
                                Some(p),
                                Box::new(super::invites::actions::Open),
                            ))
                            .child(self.icon_button(
                                format!("{id}.manage"),
                                Icon::Settings,
                                "Manage",
                                false,
                                Some(p),
                                Box::new(super::manage::actions::Open),
                            ))
                            .children(close),
                    ),
            )
            .when_some(self.members.filters.get(&p), |d, filter| {
                let focus = filter.input.read(cx).focus_handle(cx);
                d.child(
                    div()
                        .key_context("MembersFilter")
                        .relative()
                        .child(crate::a11y::field_target(format!("{id}.filter"), focus))
                        .child(crate::a11y::field_border(&filter.input, t))
                        .flex_none()
                        .mx(scaled(8.))
                        .mt(scaled(7.))
                        .h(scaled(26.))
                        .px(scaled(8.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(scaled(6.))
                        .rounded(RADIUS_CONTROL)
                        .bg(t.background)
                        .text_size(scaled(12.))
                        .child(icon(Icon::Search, 13.).text_color(t.text_muted))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .child(Input::new(&filter.input)),
                        )
                        .map(|d| {
                            let clear = self.clear_button(
                                p,
                                format!("{id}.filter.clear"),
                                CLEAR_FILTER,
                                &filter.input,
                                Box::new(actions::ClearFilter),
                                cx,
                            );
                            match clear {
                                Some(clear) => d.child(clear),
                                None => d.children(
                                    self.frame_keys
                                        .member_filter(p)
                                        .map(|keys| self.key_cap(&keys)),
                                ),
                            }
                        }),
                )
            })
            .children(self.render_member_lists(p, &id, account, room, membership))
            .children(status.map(|status| note("state", status)))
            .when(count == 0 && filtered && !reading, |d| {
                d.child(
                    div()
                        .flex_none()
                        .px(scaled(12.))
                        .flex()
                        .child(self.text_button(
                            p,
                            format!("{id}.show_all"),
                            CLEAR_FILTER,
                            false,
                            Box::new(actions::ClearFilter),
                        )),
                )
            })
            .child(
                div()
                    .id(SharedString::from(format!("members-{p}-list")))
                    .role(Role::List)
                    .aria_label(format!("Members of {room_name}"))
                    .accessibility_id(format!("{id}.list"))
                    .flex()
                    .flex_col()
                    .flex_grow(1.)
                    .min_h_0()
                    .relative()
                    .overflow_hidden()
                    .child(rows)
                    .children(state.map(|s| scroll_bar(&s.scroll))),
            )
            // Under the list, so that no row moves from under the pointer as
            // the first tick brings it up.
            .children(self.render_ticked_bar(p, &id))
            .children(self.render_member_chat(p))
            .into_any_element()
    }

    /// The room's member lists that have somebody, to go from one to the
    /// other by mouse; nothing while everybody has joined. Each is an icon
    /// and a count, so that all of them stand on one line of a sidebar. The
    /// heading says in words which one is shown, and a tooltip what each is.
    fn render_member_lists(
        &self,
        p: u64,
        id: &str,
        account: usize,
        room: RoomKey,
        shown: Membership,
    ) -> Option<AnyElement> {
        let t = &self.tokens;
        let lists: Vec<(Membership, usize)> = self
            .members
            .lists
            .get(&(account, room))?
            .counts
            .iter()
            .copied()
            .filter(|(list, count)| *count > 0 || *list == shown || *list == Membership::Joined)
            .collect();
        if lists.len() < 2 {
            return None;
        }
        let tabs = lists.into_iter().map(|(list, count)| {
            let (picture, word, which) = match list {
                Membership::Joined => (Icon::Members, "Joined", actions::List::Joined),
                Membership::Invited => (Icon::Invited, "Invited", actions::List::Invited),
                Membership::Asking => (Icon::Asking, "Asking to join", actions::List::Asking),
                Membership::Left => (Icon::Left, "Left", actions::List::Left),
                Membership::Banned => (Icon::Banned, "Banned", actions::List::Banned),
            };
            let on = list == shown;
            let waits = list == Membership::Asking;
            let ink = if on || waits { t.text } else { t.text_muted };
            let tab = format!("{id}.show.{}", list.name());
            div()
                .id(SharedString::from(tab.clone()))
                .role(Role::Tab)
                .aria_label(format!("{word}, {count}"))
                .aria_selected(on)
                .pressable(
                    tab,
                    crate::a11y::click_handler(Some(p), Box::new(actions::Show { list: which })),
                )
                .debug_selector(|| format!("members-show-{}", list.name()))
                .cursor_pointer()
                .px(scaled(4.))
                .py(spaced(2.))
                .rounded(RADIUS_CONTROL)
                .text_size(scaled(11.))
                .text_color(ink)
                .when(on, |d| d.bg(t.selection))
                .when(!on, |d| d.hover(|d| d.bg(t.hover)))
                .tooltip(tip(format!("{word}: {count}")))
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(3.))
                .child(icon(picture, 13.).text_color(ink))
                .child(count.to_string())
        });
        Some(
            div()
                .id(SharedString::from(format!("members-{p}-lists")))
                .role(Role::TabList)
                .aria_label("Member lists")
                .flex_none()
                .mx(scaled(8.))
                .mt(scaled(6.))
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(scaled(1.))
                .children(tabs)
                .into_any_element(),
        )
    }

    /// How many members are ticked, and what can be done to them. Its labels
    /// leave out where, since a sidebar is narrow and the question says it.
    fn render_ticked_bar(&self, p: u64, id: &str) -> Option<AnyElement> {
        let bar = self.members.panels.get(&p)?.bar.as_ref()?;
        let acts = bar
            .acts
            .iter()
            .map(|offer| {
                self.text_button(
                    p,
                    format!("{id}.ticked.{}", offer.act.id()),
                    offer.beside_count().replacen(" from room", "", 1),
                    false,
                    offer.act.action(),
                )
            })
            .collect();
        self.tick_bar(TickBar {
            panel: p,
            id: format!("{id}.ticked"),
            counts: bar.counts,
            all: "everybody shown",
            acts,
            narrow: true,
            tick_all: &actions::MarkAll,
            clear: &actions::ClearMarks,
        })
    }

    /// The view model of a timeline's member sidebar, while it is shown.
    pub(super) fn sidebar_model(&self, panel: PanelId, cx: &gpui::App) -> Option<ModelSnap> {
        let mut model = self.members_model(panel, cx)?;
        if let ModelSnap::Members { report, .. } = &mut model {
            *report = None;
        }
        Some(model)
    }

    /// A members view's view model: the members it lists, in its order.
    pub(super) fn members_model(&self, panel: PanelId, cx: &gpui::App) -> Option<ModelSnap> {
        let (account, room) = self.members_of(panel)?;
        let model = self.accounts.get(account)?;
        let list = self.members.lists.get(&(account, room));
        let state = self.members.panels.get(&panel.raw());
        let members = self
            .listed_members(panel.raw(), account, room)
            .into_iter()
            .map(|m| MemberSnap {
                user: m.user.0,
                display_name: m.display_name.clone(),
                own: m.own,
                membership: m.membership.name(),
                power: match m.power {
                    Power::Creator => None,
                    Power::Level(level) => Some(level),
                },
                role: m.role.name(),
                marked: state.is_some_and(|s| s.ticks.is_ticked(m.user.0)),
            })
            .collect();
        Some(ModelSnap::Members {
            account: account + 1,
            account_label: model.label.clone(),
            room: room.0,
            room_name: model.room_name(room),
            state: list.map_or("loading", MemberList::state),
            membership: state.map_or(Membership::Joined, |s| s.membership).name(),
            filter: self
                .members
                .filters
                .get(&panel.raw())
                .map_or_default(|f| f.input.read(cx).value().to_string()),
            members,
            selected: state.and_then(|s| s.selected).map(|k| k.0),
            report: self.report_snap(panel.raw(), cx),
            chat: state.and_then(|s| s.chat).map(|(member, own)| ChatAskSnap {
                member: member.0,
                text: self.with_own_text(CHAT_ASK, account, own, None).label,
            }),
        })
    }
}

#[cfg(test)]
impl MembersUi {
    /// The panels this keeps state for, by what it keeps, for the
    /// workspace walk's check that each names a live panel.
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![
            ("MembersUi.panels", self.panels.keys().copied().collect()),
            ("MembersUi.filters", self.filters.keys().copied().collect()),
        ]
    }
}
