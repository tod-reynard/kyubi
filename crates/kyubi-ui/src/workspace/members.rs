// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The members view of a room
//! ([ui-and-keyboard.md, Views](../../../../docs/ui-and-keyboard.md#views)):
//! a navigation panel of (account, room) listing the room's members through
//! the panel's own account (D11), from which a member's direct room opens
//! and a member can be reported (`reporting::ReportUser`).
//!
//! `timeline::OpenMembers` (`space o m`) opens it from a timeline panel,
//! where the layout core's `open(from, facts, OpenKind::Target)` places it
//! (D8, D17), and asks the account's actor to follow the room's member list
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
//! The selected member's identity: when the selection moves to a member,
//! the view asks the panel's account how it trusts that member's identity
//! (`Command::MemberIdentityStatus`), which the actor reads from its own
//! store and sends nothing for
//! ([accounts-and-crypto.md, Verification](../../../../docs/accounts-and-crypto.md#verification)).
//! The answer is shown one to one: verified, not verified, or no identity
//! known. It is kept by (account, member) while a members view has that
//! member selected, and asked again on `members::Refresh` and whenever one
//! of the account's verifications moves on. The store turns a member
//! verified only once a later key query brings the signature back, so an
//! answer read just as a verification ends may still say "not verified";
//! `members::Refresh` reads it again.

//!
//! The same view stands inside a timeline panel as a sidebar at its right
//! ([ui-and-keyboard.md, The member sidebar](../../../../docs/ui-and-keyboard.md#the-member-sidebar)):
//! `timeline::ToggleMembers` shows and hides it, and `FocusMembers` puts
//! the keys in it, where the members view's keys work as in its own panel.
//! Its state is the timeline panel's, under the same `PanelId`, so
//! [`Workspace::members_of`] is all that tells the two apart.

use std::collections::HashMap;
use std::ops::Range;

use crate::a11y::Pressable as _;
use crate::scroll::scroll_bar;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, Context, Entity, FocusHandle, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement as _, ParentElement as _, Role, ScrollStrategy,
    SharedString, StatefulInteractiveElement, Styled as _, Subscription, UniformListScrollHandle,
    Window, div, px, uniform_list,
};
use gpui_base::input::{Input, InputAccessibility, InputEvent, InputState};
use kyubi_core::layout::{
    AcctRef, ContextKey, OpenKind, PanelAccounts, PanelFacts, PanelId, PanelRole,
};
use kyubi_core::members::{MemberSeen, member_order};
use kyubi_core::navigator::Step;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::crypto::{IdentityStatus, identity_reply};
use kyubi_matrix::account::members::{
    ChatError, Member, MembersCommand, MembersEvent, Membership, Power, Role as MemberRole,
    chat_reply,
};
use kyubi_matrix::account::rows::{RoomKey, UserKey};

use super::context_menu::HasMenu as _;
use super::context_menu::actions::Subject;
use super::navigator_view::{id_text, id_tip};
use super::staged::InPlace as _;
use super::{PanelKind, Workspace, move_in};
use crate::accounts::Reader;
use crate::assets::{Icon, MONO};
use crate::palette::fold;
use crate::snapshot::{ChatAskSnap, MemberSnap, ModelSnap};
use crate::theme::{RADIUS_CONTROL, scaled};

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
            /// Show the next membership: joined, invited, left, banned.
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
            /// Go back from a timeline's member sidebar to its messages,
            /// leaving the sidebar open.
            LeaveSidebar,
        ]
    );

    gpui::actions!(
        timeline,
        [
            /// Open the members of the focused room, through the panel's account.
            OpenMembers,
            /// Show or hide the room's members at the side of the focused
            /// timeline.
            ToggleMembers,
            /// Put the keys in the focused timeline's member sidebar, showing it if it is hidden.
            FocusMembers,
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
    /// Asked for, nothing back yet.
    Asked,
    /// Read.
    Shown,
    /// The actor could not read it.
    Failed,
}

impl Listing {
    fn name(self) -> &'static str {
        match self {
            Self::Asked => "loading",
            Self::Shown => "shown",
            Self::Failed => "failed",
        }
    }
}

/// What a members view knows of a member's identity, as the account's
/// actor read it from its own store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Identity {
    /// Asked for, nothing back yet.
    Reading,
    /// The actor's answer.
    Read(IdentityStatus),
    /// The actor could not read it.
    Failed,
}

impl Identity {
    /// Its name in snapshots.
    const fn name(self) -> &'static str {
        match self {
            Self::Reading => "reading",
            Self::Read(IdentityStatus::Unknown) => "unknown",
            Self::Read(IdentityStatus::Verified) => "verified",
            Self::Read(IdentityStatus::Unverified) => "unverified",
            Self::Failed => "failed",
        }
    }

    /// What the view says of it.
    const fn text(self) -> &'static str {
        match self {
            Self::Reading => "Reading the member's identity",
            Self::Read(IdentityStatus::Unknown) => "This account knows no identity of the member",
            Self::Read(IdentityStatus::Verified) => "Identity verified by this account",
            Self::Read(IdentityStatus::Unverified) => "Identity not verified by this account",
            Self::Failed => "The member's identity could not be read",
        }
    }
}

/// One (account, room)'s members, as the actor last sent them.
struct MemberList {
    members: Vec<Member>,
    listing: Listing,
}

/// One members panel's own state.
struct PanelState {
    /// The membership shown.
    membership: Membership,
    /// The selected member, by key.
    selected: Option<UserKey>,
    /// The places in the list's members to draw, in the core's order: the
    /// answer of `member_order` for the membership shown and the filter.
    shown: Vec<usize>,
    /// The list's lines: `shown` with a heading before each role.
    lines: Vec<Line>,
    /// The `uniform_list`'s scroll position.
    scroll: UniformListScrollHandle,
    /// The member the panel asks about starting a direct chat with, while
    /// the question waits.
    chat: Option<UserKey>,
    /// Whether a direct chat the user agreed to is being created: until
    /// the account answers, the panel neither asks again nor starts
    /// another, so one answer creates one room.
    starting: bool,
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

/// A timeline panel's member sidebar, while it is shown.
struct Sidebar {
    focus: FocusHandle,
    /// Whether the panel's keys go to it rather than to the messages.
    active: bool,
}

/// How high one line of a members list is, in design pixels.
const MEMBER_LINE: f32 = 38.;
/// How wide the sidebar is, in design pixels.
const SIDEBAR: f32 = 204.;

impl Default for PanelState {
    fn default() -> Self {
        Self {
            membership: Membership::Joined,
            selected: None,
            shown: Vec::new(),
            lines: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            chat: None,
            starting: false,
        }
    }
}

impl PanelState {
    /// Scrolls to the member at place `at` of `shown`.
    fn scroll_to(&self, at: usize) {
        if let Some(line) = self.lines.iter().position(|l| *l == Line::Member(at)) {
            self.scroll.scroll_to_item(line, ScrollStrategy::Nearest);
        }
    }
}

/// What the status line says while a direct chat is being created.
const CHAT_STARTING: &str = "Refused: a direct chat is being started from this panel";

/// A members panel's filter field.
struct Filter {
    input: Entity<InputState>,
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
    filters: HashMap<u64, Filter>,
    /// The member sidebars shown in timeline panels, by `PanelId`.
    sidebars: HashMap<u64, Sidebar>,
    /// The identities of the members selected in a members view, by
    /// (account, member).
    identities: HashMap<(usize, UserKey), Identity>,
    /// Identity reads in flight, for the idle signal.
    pending: usize,
}

impl MembersUi {
    /// Forgets every panel's state and filter field, for a newly loaded
    /// workspace whose panel numbers mean other panels (`layouts.rs`).
    pub(super) fn forget_panels(&mut self) {
        self.panels.clear();
        self.filters.clear();
        self.sidebars.clear();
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
fn member_name(member: &Member) -> Option<String> {
    member
        .display_name
        .as_deref()
        .map(|name| name.replace(['\n', '\r'], " "))
}

/// What a member's row says after the name: the role and the power level
/// the actor read.
fn member_power(member: &Member) -> String {
    match member.power {
        Power::Creator => member.role.name().to_owned(),
        Power::Level(level) => format!("{}, power {level}", member.role.name()),
    }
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

    /// `timeline::OpenMembers`: opens the focused timeline's room's members
    /// view, through the panel's account, where the layout core's open
    /// rules place it, and follows the members.
    pub(super) fn open_members(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let from = self.layout.focused_panel();
        let PanelKind::Timeline(account, room) = self.panel_kind(from) else {
            self.status = Some("Refused: open the members from a room's timeline".into());
            cx.notify();
            return;
        };
        let Some(facts) = self.members_facts(account, room) else {
            return;
        };
        self.edit(window, cx, |l| l.open(from, facts, OpenKind::Target));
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

    /// Whether timeline panel `panel` shows its member sidebar.
    pub(super) fn members_shown(&self, panel: u64) -> bool {
        self.members.sidebars.contains_key(&panel)
    }

    /// The focus handle of panel `panel`'s member sidebar, while the
    /// panel's keys go to it.
    pub(super) fn active_sidebar(&self, panel: u64) -> Option<&FocusHandle> {
        self.members
            .sidebars
            .get(&panel)
            .filter(|s| s.active)
            .map(|s| &s.focus)
    }

    /// The member selected in panel `panel`'s members view or sidebar.
    pub(super) fn members_selected(&self, panel: u64) -> Option<UserKey> {
        self.members.panels.get(&panel)?.selected
    }

    /// Says whether panel `panel`'s keys go to its member sidebar.
    pub(super) fn activate_sidebar(&mut self, panel: u64, active: bool) {
        if let Some(sidebar) = self.members.sidebars.get_mut(&panel) {
            sidebar.active = active;
        }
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

    /// The focused timeline panel and its room, or none, which the status
    /// line says.
    fn sidebar_place(&mut self, cx: &mut Context<'_, Self>) -> Option<(u64, usize, RoomKey)> {
        let panel = self.layout.focused_panel();
        if let PanelKind::Timeline(account, room) = self.panel_kind(panel) {
            return Some((panel.raw(), account, room));
        }
        self.status = Some("Refused: the focused panel is no timeline".into());
        cx.notify();
        None
    }

    /// `timeline::ToggleMembers`: shows the focused timeline's members at
    /// its side and follows them, or hides them. Whether they are shown is
    /// saved with the window (D118).
    pub(super) fn toggle_members(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((p, account, room)) = self.sidebar_place(cx) else {
            return;
        };
        if self.members.sidebars.remove(&p).is_some() {
            // Its list is followed no more once nothing shows it
            // (`reconcile_members`).
            self.members.panels.remove(&p);
            self.members.filters.remove(&p);
            self.sync_focus(window, cx);
        } else {
            self.show_member_sidebar(p, account, room, cx);
        }
        self.status = None;
        self.data_revision += 1;
        self.open_state_changed(cx);
        cx.notify();
    }

    /// Shows the members of (account, room) at the side of timeline panel
    /// `p` and follows them: for `timeline::ToggleMembers`, and for a
    /// restored panel whose member list was shown when it was saved
    /// (`session.rs`, D118). The keys stay with the timeline.
    pub(super) fn show_member_sidebar(
        &mut self,
        p: u64,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) {
        if self.members.sidebars.contains_key(&p) {
            return;
        }
        self.members.sidebars.insert(
            p,
            Sidebar {
                focus: cx.focus_handle(),
                active: false,
            },
        );
        if self.members.lists.contains_key(&(account, room)) {
            self.order_members(p, cx);
        } else {
            self.ask_members(account, room, MembersCommand::Open { room }, cx);
        }
    }

    /// `timeline::FocusMembers`: puts the keys in the focused timeline's
    /// member sidebar, showing it first if it is hidden.
    pub(super) fn focus_members(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((p, ..)) = self.sidebar_place(cx) else {
            return;
        };
        if !self.members_shown(p) {
            self.toggle_members(window, cx);
        }
        self.activate_sidebar(p, true);
        if self
            .members
            .panels
            .get(&p)
            .is_none_or(|s| s.selected.is_none())
        {
            self.step_member(Step::Next, cx);
        }
        self.sync_focus(window, cx);
        cx.notify();
    }

    /// `members::LeaveSidebar`: the keys go back to the messages.
    pub(super) fn leave_sidebar(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let p = self.layout.focused_panel().raw();
        self.activate_sidebar(p, false);
        self.sync_focus(window, cx);
        cx.notify();
    }

    /// `members::Refresh`: reads the focused members view's list again, and
    /// its selected member's identity.
    pub(super) fn refresh_members(&mut self, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        if let Some((account, room)) = self.members_of(panel) {
            self.ask_members(account, room, MembersCommand::Refresh { room }, cx);
            if let Some(user) = self
                .members
                .panels
                .get(&panel.raw())
                .and_then(|s| s.selected)
            {
                self.ask_identity(account, user, true, cx);
            }
        }
    }

    /// Asks account `account`'s actor, and no other (D11), how it trusts
    /// member `user`'s identity (`Command::MemberIdentityStatus`: a read of
    /// its own store; nothing is sent). An answer held or on its way is
    /// kept unless `again`.
    fn ask_identity(
        &mut self,
        account: usize,
        user: UserKey,
        again: bool,
        cx: &mut Context<'_, Self>,
    ) {
        if !again && self.members.identities.contains_key(&(account, user)) {
            return;
        }
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let (done, answer) = identity_reply();
        if model
            .handle
            .command(Command::MemberIdentityStatus { user, done })
            .is_err()
        {
            self.members
                .identities
                .insert((account, user), Identity::Failed);
            return;
        }
        self.members
            .identities
            .insert((account, user), Identity::Reading);
        self.members.pending += 1;
        cx.spawn(async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.update(cx, |this, cx| {
                this.members.pending = this.members.pending.saturating_sub(1);
                let identity = match outcome {
                    Ok(Ok(status)) => Identity::Read(status),
                    Ok(Err(_)) | Err(_) => Identity::Failed,
                };
                // An answer for a member no view selects any more is dropped
                // with its entry. The actor answers in the order it was
                // asked, so each answer is newer than the one held.
                if let Some(held) = this.members.identities.get_mut(&(account, user)) {
                    *held = identity;
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// One of account `account`'s verifications moved on: the identities
    /// its members views show are read again, since a verification is what
    /// changes them.
    pub(super) fn verification_moved(&mut self, account: usize, cx: &mut Context<'_, Self>) {
        let users: Vec<UserKey> = self
            .members
            .identities
            .keys()
            .filter(|(a, _)| *a == account)
            .map(|(_, u)| *u)
            .collect();
        for user in users {
            self.ask_identity(account, user, true, cx);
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
            self.status = Some("Refused: the account has stopped".into());
            cx.notify();
            return;
        }
        let list = self
            .members
            .lists
            .entry((account, room))
            .or_insert(MemberList {
                members: Vec::new(),
                listing: Listing::Asked,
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
        let MembersEvent::List { room, outcome } = event;
        let Some(list) = self.members.lists.get_mut(&(account, room)) else {
            return;
        };
        match outcome {
            Ok(members) => {
                list.members = members;
                list.listing = Listing::Shown;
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

    /// Asks the core which members panel `panel` lists, and in which order
    /// (`member_order`, MB-1 to MB-7): those of the membership shown, with
    /// their names and the filter's text folded alike. The selection stays
    /// on its member while that member is listed, and is dropped otherwise.
    fn order_members(&mut self, panel: u64, cx: &gpui::App) {
        let Some((account, room)) = self.members_of_raw(panel) else {
            return;
        };
        let filter = self
            .members
            .filters
            .get(&panel)
            .map_or_default(|f| fold(&f.input.read(cx).value()));
        let state = self.members.panels.entry(panel).or_default();
        let members: &[Member] = self
            .members
            .lists
            .get(&(account, room))
            .map_or(&[], |l| l.members.as_slice());
        // The places of the membership shown, and what the core is told of
        // each, in the order the actor sent them.
        let (places, seen): (Vec<usize>, Vec<MemberSeen>) = members
            .iter()
            .enumerate()
            .filter(|(_, m)| m.membership == state.membership)
            .map(|(i, m)| (i, seen(m)))
            .unzip();
        state.shown = member_order(&seen, &filter)
            .into_iter()
            .filter_map(|at| places.get(at).copied())
            .collect();
        let roles: Vec<MemberRole> = state
            .shown
            .iter()
            .filter_map(|i| members.get(*i).map(|m| m.role))
            .collect();
        state.lines = lines(&roles);
        if let Some(key) = state.selected
            && !state
                .shown
                .iter()
                .any(|i| members.get(*i).is_some_and(|m| m.user == key))
        {
            state.selected = None;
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
        self.members.sidebars.retain(|raw, _| live.contains(raw));
        self.keep_identities();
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
    #[cfg(test)]
    pub(super) fn member_filter(&self, panel: u64) -> Option<Entity<InputState>> {
        self.members.filters.get(&panel).map(|f| f.input.clone())
    }

    /// The members of (account, room), as last read.
    fn member_list(&self, account: usize, room: RoomKey) -> &[Member] {
        self.members
            .lists
            .get(&(account, room))
            .map_or(&[], |l| l.members.as_slice())
    }

    /// The members panel `panel` lists, in the core's order.
    fn listed_members(&self, panel: u64, account: usize, room: RoomKey) -> Vec<&Member> {
        let members = self.member_list(account, room);
        self.members
            .panels
            .get(&panel)
            .map_or_default(|s| s.shown.iter().filter_map(|i| members.get(*i)).collect())
    }

    /// `members::SelectNext` and `SelectPrev`: moves the focused members
    /// view's selection where the core says (NV-1 to NV-5), over the members
    /// it lists.
    pub(super) fn step_member(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let Some((account, room)) = self.members_of(panel) else {
            return;
        };
        let keys: Vec<UserKey> = self
            .listed_members(panel.raw(), account, room)
            .iter()
            .map(|m| m.user)
            .collect();
        let state = self.members.panels.entry(panel.raw()).or_default();
        let at = state
            .selected
            .and_then(|key| keys.iter().position(|k| *k == key));
        let to = move_in(at, keys.len(), step);
        state.selected = to.and_then(|i| keys.get(i).copied());
        if let Some(i) = to {
            state.scroll_to(i);
        }
        if let Some(user) = state.selected {
            self.ask_identity(account, user, false, cx);
        }
        self.keep_identities();
        self.data_revision += 1;
        cx.notify();
    }

    /// `members::Select`: selects the member whose interned key is
    /// `member`, where the focused members view lists them, as `j` and `k`
    /// move the selection.
    pub(super) fn select_member(&mut self, member: u64, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let Some((account, room)) = self.members_of(panel) else {
            self.status = Some("Refused: the focused panel shows no members".into());
            cx.notify();
            return;
        };
        let at = self
            .listed_members(panel.raw(), account, room)
            .iter()
            .position(|m| m.user.0 == member);
        let Some(at) = at else {
            self.status = Some("Refused: the members view lists no such member".into());
            cx.notify();
            return;
        };
        let state = self.members.panels.entry(panel.raw()).or_default();
        state.selected = Some(UserKey(member));
        state.scroll_to(at);
        self.status = None;
        self.ask_identity(account, UserKey(member), false, cx);
        self.keep_identities();
        self.data_revision += 1;
        cx.notify();
    }

    /// Forgets the identities no members view has selected.
    fn keep_identities(&mut self) {
        let selected: Vec<(usize, UserKey)> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|p| {
                let (account, _) = self.members_of(p)?;
                Some((account, self.members.panels.get(&p.raw())?.selected?))
            })
            .collect();
        self.members
            .identities
            .retain(|key, _| selected.contains(key));
    }

    /// The identity members view `panel` shows for its selected member.
    fn selected_identity(&self, panel: u64, account: usize) -> Option<Identity> {
        let user = self.members.panels.get(&panel)?.selected?;
        self.members.identities.get(&(account, user)).copied()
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
        self.order_members(panel.raw(), cx);
        self.data_revision += 1;
        cx.notify();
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
            self.status = Some("Refused: no member selected".into());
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
            self.status = Some("Refused: the account has stopped".into());
            cx.notify();
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.in_place(cx, |this, window, cx| {
                match outcome {
                    Ok(Ok(room)) => {
                        this.status = None;
                        this.open_room(account, room, OpenKind::Target, window, cx);
                    }
                    Ok(Err(ChatError::NoChat)) => this.ask_member_chat(panel.raw(), member, cx),
                    Ok(Err(e)) => this.status = Some(format!("Refused: {e}").into()),
                    Err(_gone) => this.status = Some("Refused: the account has stopped".into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Puts the question before a new direct chat with `member` in members
    /// panel `panel`, unless another dialog waits there.
    fn ask_member_chat(&mut self, panel: u64, member: UserKey, cx: &gpui::App) {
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
        state.chat = Some(member);
        self.status = None;
        self.data_revision += 1;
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
    fn take_member_chat(&mut self) -> Option<(u64, usize, UserKey)> {
        let panel = self.layout.focused_panel();
        let (account, _) = self.members_of(panel)?;
        let member = self.members.panels.get_mut(&panel.raw())?.chat.take()?;
        self.data_revision += 1;
        Some((panel.raw(), account, member))
    }

    /// `room::StartDm`: answers the focused members panel's question yes.
    /// The member it asked about goes to the panel's account again,
    /// confirmed, and the room the actor answers opens where the layout
    /// core's open rules place it.
    pub(super) fn start_member_dm(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((panel, account, member)) = self.take_member_chat() else {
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
            .command(Command::Members(MembersCommand::StartChat { member, done }))
            .is_err()
        {
            self.status = Some("Refused: the account has stopped".into());
            cx.notify();
            return;
        }
        if let Some(state) = self.members.panels.get_mut(&panel) {
            state.starting = true;
        }
        self.status = Some("Starting the direct chat".into());
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.in_place(cx, |this, window, cx| {
                if let Some(state) = this.members.panels.get_mut(&panel) {
                    state.starting = false;
                }
                match outcome {
                    Ok(Ok(room)) => {
                        this.status = None;
                        this.open_room(account, room, OpenKind::Target, window, cx);
                    }
                    Ok(Err(e)) => this.status = Some(format!("Refused: {e}").into()),
                    Err(_gone) => this.status = Some("Refused: the account has stopped".into()),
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
    /// labelled with the question and the keys that answer it. It names
    /// no member: the list's selection and the question may differ.
    fn render_member_chat(&self, p: u64) -> Option<AnyElement> {
        self.members.panels.get(&p)?.chat?;
        Some(self.dialog(
            format!("members-{p}-chat"),
            format!("{}.chat", self.members_id(p)),
            CHAT_ASK.to_owned(),
            vec![
                "enter: start the chat".to_owned(),
                "escape: cancel".to_owned(),
            ],
            &[],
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
        let members = self.member_list(account, room);
        // Only the lines on screen.
        state
            .lines
            .get(range.start..range.end.min(state.lines.len()))
            .unwrap_or_default()
            .iter()
            .filter_map(|line| match line {
                Line::Role(role, count) => Some(self.role_line(*role, *count)),
                Line::Member(at) => {
                    let member = members.get(*state.shown.get(*at)?)?;
                    Some(self.member_line(panel, (account, room), member, *at, state))
                }
            })
            .collect()
    }

    /// The heading of a role, with how many have it.
    fn role_line(&self, role: MemberRole, count: usize) -> AnyElement {
        div()
            .w_full()
            .h(scaled(MEMBER_LINE))
            .px(scaled(12.))
            .pb(scaled(3.))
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
        let name = member_name(member);
        let power = member_power(member);
        let holds_keys = self.members.sidebars.get(&panel).is_none_or(|s| s.active);
        // The sidebar is narrow, and its headings say the roles.
        let wide = !self.members_shown(panel);
        let label = name.as_deref().unwrap_or(UNNAMED);
        let tooltip = name.as_ref().map_or_else(
            || member.user_id.clone(),
            |name| format!("{name} \u{b7} {}", member.user_id),
        );
        let named = name.is_some();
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
                    .font_family(MONO)
                    .text_size(scaled(if named { 10. } else { 11. }))
                    .line_height(scaled(14.))
                    .text_color(if named {
                        t.text_muted
                    } else {
                        t.hashed(member.face.seed)
                    })
                    .child(id_text(member.user_id.clone(), &[member.user_id.as_str()])),
            );
        div()
            .id(SharedString::from(format!("members-{panel}-{key}")))
            .role(Role::ListItem)
            .aria_label(format!("{label}, {power}"))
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
                crate::a11y::click_handler(None, Box::new(actions::Select { member: key })),
            )
            .menu_of(Subject::Member { panel, member: key })
            .tooltip(id_tip(tooltip, &[member.user_id.as_str()]))
            .cursor_pointer()
            .h(scaled(MEMBER_LINE))
            .mx(scaled(6.))
            .px(scaled(6.))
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
            .child(self.person_avatar(
                account,
                room,
                member.face,
                member.display_name.as_deref().unwrap_or(&member.user_id),
                24.,
                None,
            ))
            .child(names)
            .when(wide, |d| {
                d.child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .text_size(scaled(11.5))
                        .text_color(t.text_muted)
                        .child(power),
                )
            })
            .into_any_element()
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
        let t = &self.tokens;
        let p = panel.raw();
        let Some(sidebar) = self.members.sidebars.get(&p) else {
            return div().into_any_element();
        };
        let context = if self.member_chat_asking(p) {
            "Navigation Members MembersSidebar chat_asking"
        } else {
            "Navigation Members MembersSidebar"
        };
        let region = div()
            .id(SharedString::from(format!("members-{p}-sidebar")))
            .role(Role::Complementary)
            .aria_label("Members")
            .accessibility_id(self.members_id(p))
            .key_context(context)
            .track_focus(&sidebar.focus)
            .relative()
            .child(self.sidebar_area(p))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.activate_sidebar(p, true);
                    cx.notify();
                }),
            )
            .flex_none()
            .w(scaled(SIDEBAR))
            .h_full()
            .flex()
            .flex_col()
            .border_l_1()
            .border_color(if sidebar.active { t.accent } else { t.divider });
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
    /// list's state, its members with the selection, the selected member's
    /// identity, and the question before a new direct chat.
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
        let status = match list.map(|l| l.listing) {
            None | Some(Listing::Asked) if count == 0 => Some("Reading the members"),
            Some(Listing::Failed) => Some("The members could not be read"),
            _ if count == 0 => Some("No members"),
            _ => None,
        };
        let room_name = self
            .accounts
            .get(account)
            .map_or_else(String::new, |m| m.room_name(room));
        let id = self.members_id(p);
        let shown = format!("{} members: {count}", membership.name());
        let heading = match membership {
            Membership::Joined => "Members".to_owned(),
            other => format!("Members, {}", other.name()),
        };
        let note = |part: &str, text: &'static str| {
            div()
                .id(SharedString::from(format!("members-{p}-{part}")))
                .role(Role::Status)
                .aria_label(text)
                .accessibility_id(format!("{id}.{part}"))
                .px(scaled(12.))
                .py(scaled(6.))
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
                    .border_b_1()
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
                            .child(
                                div()
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(t.text_muted)
                                    .child(count.to_string()),
                            ),
                    )
                    .children(close),
            )
            .when_some(self.members.filters.get(&p), |d, filter| {
                let focus = filter.input.read(cx).focus_handle(cx);
                d.child(
                    div()
                        .key_context("MembersFilter")
                        .relative()
                        .child(crate::a11y::field_target(format!("{id}.filter"), focus))
                        .flex_none()
                        .mx(scaled(8.))
                        .mt(scaled(7.))
                        .h(scaled(26.))
                        .px(scaled(8.))
                        .flex()
                        .items_center()
                        .rounded(RADIUS_CONTROL)
                        .border_1()
                        .border_color(t.divider)
                        .bg(t.background)
                        .text_size(scaled(12.))
                        .child(Input::new(&filter.input)),
                )
            })
            .children(status.map(|status| note("state", status)))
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
            .children(
                self.selected_identity(p, account)
                    .map(|identity| note("identity", identity.text())),
            )
            .children(self.render_member_chat(p))
            .into_any_element()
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
            })
            .collect();
        Some(ModelSnap::Members {
            account: account + 1,
            account_label: model.label.clone(),
            room: room.0,
            room_name: model.room_name(room),
            state: list.map_or(Listing::Asked, |l| l.listing).name(),
            membership: state.map_or(Membership::Joined, |s| s.membership).name(),
            filter: self
                .members
                .filters
                .get(&panel.raw())
                .map_or_default(|f| f.input.read(cx).value().to_string()),
            members,
            selected: state.and_then(|s| s.selected).map(|k| k.0),
            identity: self
                .selected_identity(panel.raw(), account)
                .map(Identity::name),
            report: self.report_snap(panel.raw(), cx),
            chat: state.and_then(|s| s.chat).map(|member| ChatAskSnap {
                member: member.0,
                text: CHAT_ASK.to_owned(),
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
            (
                "MembersUi.sidebars",
                self.sidebars.keys().copied().collect(),
            ),
        ]
    }
}
