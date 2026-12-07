// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The members view of a room
//! ([ui-and-keyboard.md, Views](../../../../docs/ui-and-keyboard.md#views)):
//! a navigation panel of (account, room) listing the room's joined members
//! through the panel's own account (D11), from which a member can be
//! reported (`reporting::ReportUser`).
//!
//! `timeline::OpenMembers` (`space o m`) opens it from a timeline panel,
//! where the layout core's `open(from, facts, OpenKind::Target)` places it
//! (D8, D17), and asks the account's actor for the members once
//! (`Command::Members`). `j`/`k` (`members::SelectNext`, `SelectPrev`) move
//! the selection, and `members::Refresh` asks again. The panel names each
//! member by the actor's interned key and shows the display name, or says
//! the member has none: no user ID reaches the view, its accessibility
//! IDs or its snapshot. The order is the SDK's; sorting and filtering are
//! not decided (TODO.md).
//!
//! In the panel `reporting::ReportUser` opens the report dialog for the
//! selected member, through the panel's account; the reporting module's
//! handlers are installed on the panel where the core resolves the module
//! active for that account (`reporting.rs`).

use std::collections::HashMap;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
};
use kyubi_core::layout::{
    AcctRef, ContextKey, OpenKind, PanelAccounts, PanelFacts, PanelId, PanelRole,
};
use kyubi_core::navigator::Step;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::members::{Member, members_reply};
use kyubi_matrix::account::rows::RoomKey;

use super::{PanelKind, Workspace, move_in};
use crate::snapshot::{MemberSnap, ModelSnap};

/// The view name in accessibility IDs, and its key context.
pub(super) const MEMBERS_VIEW: &str = "members";

/// The members view's actions (D25).
pub mod actions {
    gpui::actions!(
        members,
        [
            /// Select the next member.
            SelectNext,
            /// Select the previous member.
            SelectPrev,
            /// Read the room's members again.
            Refresh,
        ]
    );

    gpui::actions!(
        timeline,
        [
            /// Open the members of the focused room, through the panel's account.
            OpenMembers,
        ]
    );
}

/// What a member says when they set no display name.
const UNNAMED: &str = "A member without a display name";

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

/// One (account, room)'s members, as the actor sent them.
struct MemberList {
    members: Vec<Member>,
    listing: Listing,
}

/// The workspace's members views.
#[derive(Default)]
pub(super) struct MembersUi {
    /// The interned contexts: context key to (account, room).
    contexts: HashMap<u64, (usize, RoomKey)>,
    /// Each (account, room)'s list.
    lists: HashMap<(usize, RoomKey), MemberList>,
    /// Each panel's selected member, by `PanelId`, as an index.
    selected: HashMap<u64, usize>,
}

impl MembersUi {
    /// What a context key names, if it is a members view's.
    pub(super) fn kind(&self, context: u64) -> Option<PanelKind> {
        self.contexts
            .get(&context)
            .map(|(account, room)| PanelKind::Members(*account, *room))
    }
}

/// What a member is called in the view: the display name, or that there is
/// none.
fn member_name(member: &Member) -> String {
    let name = member.display_name.as_deref().unwrap_or(UNNAMED);
    if member.own {
        format!("{name} (this account)")
    } else {
        name.to_owned()
    }
}

impl Workspace {
    /// The context key of (account, room)'s members view, interned on
    /// first use.
    fn members_context(&mut self, account: usize, room: RoomKey) -> ContextKey {
        if let Some((key, _)) = self
            .members
            .contexts
            .iter()
            .find(|(_, v)| **v == (account, room))
        {
            return ContextKey::new(*key);
        }
        let key = self.next_context;
        self.next_context += 1;
        self.members.contexts.insert(key, (account, room));
        ContextKey::new(key)
    }

    /// `timeline::OpenMembers`: opens the focused timeline's room's members
    /// view, through the panel's account, where the layout core's open
    /// rules place it, and reads the members.
    pub(super) fn open_members(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let from = self.layout.focused_panel();
        let PanelKind::Timeline(account, room) = self.panel_kind(from) else {
            self.status = Some("Refused: open the members from a room's timeline".into());
            cx.notify();
            return;
        };
        let Ok(raw) = u32::try_from(account + 1) else {
            return;
        };
        let context = self.members_context(account, room);
        let facts = PanelFacts {
            context,
            role: PanelRole::Navigation,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: true,
        };
        self.edit(window, cx, |l| l.open(from, facts, OpenKind::Target));
        if !self.members.lists.contains_key(&(account, room)) {
            self.read_members(account, room, cx);
        }
    }

    /// `members::Refresh`: reads the focused members view's list again.
    pub(super) fn refresh_members(&mut self, cx: &mut Context<'_, Self>) {
        if let PanelKind::Members(account, room) = self.panel_kind(self.layout.focused_panel()) {
            self.read_members(account, room, cx);
        }
    }

    /// Asks the account's actor, and no other (D11), for the room's joined
    /// members.
    fn read_members(&mut self, account: usize, room: RoomKey, cx: &mut Context<'_, Self>) {
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let (done, answer) = members_reply();
        if model
            .handle
            .command(Command::Members { room, done })
            .is_err()
        {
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
        cx.spawn(async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.update(cx, |this, cx| {
                this.members_read(account, room, outcome.ok(), cx);
            });
        })
        .detach();
    }

    /// Keeps what the actor answered for (account, room)'s members: the
    /// list, or that it could not be read.
    fn members_read(
        &mut self,
        account: usize,
        room: RoomKey,
        outcome: Option<kyubi_matrix::account::members::MembersOutcome>,
        cx: &mut Context<'_, Self>,
    ) {
        let list = self
            .members
            .lists
            .entry((account, room))
            .or_insert(MemberList {
                members: Vec::new(),
                listing: Listing::Asked,
            });
        match outcome {
            Some(Ok(members)) => {
                list.members = members;
                list.listing = Listing::Shown;
            }
            Some(Err(e)) => {
                list.listing = Listing::Failed;
                self.status = Some(format!("Refused: {e}").into());
            }
            None => {
                list.listing = Listing::Failed;
                self.status = Some("Refused: the account has stopped".into());
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Forgets the selections of closed panels and the lists no members
    /// view shows any more.
    pub(super) fn reconcile_members(&mut self) {
        let panels = self.layout.panels();
        let live: Vec<u64> = panels.iter().map(PanelId::raw).collect();
        self.members.selected.retain(|raw, _| live.contains(raw));
        let shown: Vec<(usize, RoomKey)> = panels
            .iter()
            .filter_map(|p| match self.panel_kind(*p) {
                PanelKind::Members(account, room) => Some((account, room)),
                _ => None,
            })
            .collect();
        self.members.lists.retain(|key, _| shown.contains(key));
    }

    /// The members of (account, room), as last read.
    fn member_list(&self, account: usize, room: RoomKey) -> &[Member] {
        self.members
            .lists
            .get(&(account, room))
            .map_or(&[], |l| l.members.as_slice())
    }

    /// `members::SelectNext` and `SelectPrev`: moves the focused members
    /// view's selection where the core says (NV-1 to NV-5).
    pub(super) fn step_member(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let PanelKind::Members(account, room) = self.panel_kind(panel) else {
            return;
        };
        let len = self.member_list(account, room).len();
        let at = self.members.selected.get(&panel.raw()).copied();
        match move_in(at, len, step) {
            Some(i) => {
                self.members.selected.insert(panel.raw(), i);
            }
            None => {
                self.members.selected.remove(&panel.raw());
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The selected member of members view `panel`.
    pub(super) fn selected_member(&self, panel: u64) -> Option<&Member> {
        let kind = self
            .layout
            .panels()
            .into_iter()
            .find(|p| p.raw() == panel)
            .map(|p| self.panel_kind(p));
        let Some(PanelKind::Members(account, room)) = kind else {
            return None;
        };
        let at = *self.members.selected.get(&panel)?;
        self.member_list(account, room).get(at)
    }

    /// A members view's tab title.
    pub(super) fn members_title(&self, account: usize, room: RoomKey) -> String {
        self.accounts.get(account).map_or_else(
            || "Members".to_owned(),
            |a| format!("Members of {} - {}", a.room_name(room), a.label),
        )
    }

    /// Draws a members view: its state, its members with the selection, and
    /// the report dialog while it is open.
    pub(super) fn render_members(
        &self,
        panel: PanelId,
        account: usize,
        room: RoomKey,
    ) -> AnyElement {
        let t = &self.tokens;
        let p = panel.raw();
        let list = self.members.lists.get(&(account, room));
        let state = match list.map(|l| l.listing) {
            None | Some(Listing::Asked) => Some("Reading the members"),
            Some(Listing::Failed) => Some("The members could not be read"),
            Some(Listing::Shown) if self.member_list(account, room).is_empty() => {
                Some("No members")
            }
            Some(Listing::Shown) => None,
        };
        let selected = self.members.selected.get(&p).copied();
        let rows = self
            .member_list(account, room)
            .iter()
            .enumerate()
            .map(|(i, member)| {
                let key = member.user.0;
                let is_selected = selected == Some(i);
                let name = member_name(member);
                div()
                    .id(SharedString::from(format!("members-{p}-{key}")))
                    .role(Role::ListItem)
                    .aria_label(name.clone())
                    .aria_selected(is_selected)
                    .accessibility_id(format!("kyubi.panel.{MEMBERS_VIEW}.{p}.member.{key}"))
                    .px_1()
                    .rounded_sm()
                    .when(is_selected, |d| d.bg(t.accent_bg).text_color(t.fg))
                    .when(member.display_name.is_none(), |d| d.text_color(t.muted))
                    .child(name)
            });
        let room_name = self
            .accounts
            .get(account)
            .map_or_else(String::new, |m| m.room_name(room));
        div()
            .flex()
            .flex_col()
            .gap_1()
            .flex_grow(1.)
            .min_h_0()
            .when_some(state, |d, state| {
                d.child(
                    div()
                        .id(SharedString::from(format!("members-{p}-state")))
                        .role(Role::Status)
                        .aria_label(state)
                        .accessibility_id(format!("kyubi.panel.{MEMBERS_VIEW}.{p}.state"))
                        .text_sm()
                        .text_color(t.muted)
                        .child(state),
                )
            })
            .child(
                div()
                    .id(SharedString::from(format!("members-{p}-list")))
                    .role(Role::List)
                    .aria_label(format!("Members of {room_name}"))
                    .accessibility_id(format!("kyubi.panel.{MEMBERS_VIEW}.{p}.list"))
                    .flex()
                    .flex_col()
                    .flex_grow(1.)
                    .overflow_hidden()
                    .children(rows),
            )
            .children(self.render_report(p, &room_name))
            .into_any_element()
    }

    /// A members view's view model.
    pub(super) fn members_model(&self, panel: PanelId, cx: &gpui::App) -> Option<ModelSnap> {
        let PanelKind::Members(account, room) = self.panel_kind(panel) else {
            return None;
        };
        let model = self.accounts.get(account)?;
        let list = self.members.lists.get(&(account, room));
        let selected = self.members.selected.get(&panel.raw()).copied();
        let members = self
            .member_list(account, room)
            .iter()
            .map(|m| MemberSnap {
                user: m.user.0,
                display_name: m.display_name.clone(),
                own: m.own,
            })
            .collect();
        Some(ModelSnap::Members {
            account: account + 1,
            account_label: model.label.clone(),
            room: room.0,
            room_name: model.room_name(room),
            state: list.map_or(Listing::Asked, |l| l.listing).name(),
            members,
            selected: selected
                .and_then(|i| self.member_list(account, room).get(i))
                .map(|m| m.user.0),
            report: self.report_snap(panel.raw(), cx),
        })
    }
}
