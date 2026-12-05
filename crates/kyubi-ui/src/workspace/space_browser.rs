// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The space browser
//! ([features-and-mscs.md, Spaces](../../../../docs/features-and-mscs.md#spaces);
//! [ui-and-keyboard.md, Views](../../../../docs/ui-and-keyboard.md#views)):
//! a navigation panel of context (account, space) that lists the space's
//! children from its hierarchy, page by page, and opens, joins or browses
//! into them through the panel's own account. The view is hosted here and
//! offered only where `kyubi-core` resolves the `spaces` module active for
//! the account (`kyubi-feature-spaces`). The actions are the module's
//! (`spaces::*`): their handlers, installed here on browsers and the
//! navigator only, hand a `HostRequest` to the view host, which passes it
//! to [`Workspace::space_request`] for the panel the handler ran on.
//!
//! Which account may load a page is `kyubi_core::space::hierarchy_permit`
//! (SH-1 to SH-4): this file asks it with the panel's context as the
//! layout holds it and the account whose actor holds the browser, and
//! sends the permit to the actor of the account it names, which takes it
//! by value. "Browse as" asks `kyubi_core::space::browse_as` for the next
//! context, replaces the panel through the layout's `replace_context`, and
//! from then on pages through the chosen account alone. Other accounts are
//! never asked for the hierarchy (D11).
//!
//! The browser is flat: one space's direct children, as the SDK's
//! `SpaceRoomList` pages them (`max_depth` 1). Opening a subspace opens a
//! browser of its own, for (account, subspace), with its own permit;
//! expanding a subspace in place would page a second space under one
//! panel, which `hierarchy_permit` does not allow (TODO.md, the space
//! browser's tree).

use eyeball_im::Vector;
use gpui::{
    AnyElement, App, Context, Div, IntoElement, KeyContext, ParentElement, Role, SharedString,
    Stateful, Styled, Toggled, Window, div, prelude::*,
};
use kyubi_core::layout::{AcctRef, OpenKind, PanelAccounts, PanelFacts, PanelId, PanelRole};
use kyubi_core::navigator::Step;
use kyubi_core::space::{BrowserContext, browse_as, hierarchy_permit};
use kyubi_feature_api::host::{HostError, HostRequest};
use kyubi_matrix::account::actor::{Command, Tab};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::spaces::{
    ChildPreview, HierarchyError, HierarchyUpdate, LeaveRoom, Membership, Paging, SpaceChild,
    SpaceRef, SpaceTarget, join_reply, space_reply,
};

use super::space_edit::EditUi;
use super::{PanelKind, Workspace, move_in};
use crate::accounts::Marker;
use crate::features::ModulesGlobal;
use crate::snapshot::{LeaveRoomSnap, ModelSnap, SpaceEntrySnap, SpaceLeaveSnap, SpacePreviewSnap};
use crate::views::ViewKind;

/// The ID of the module whose resolution enables the view.
const MODULE: &str = "spaces";

/// One space browser's state, by its context key. The browser's number on
/// the account's actor is that key.
pub(super) struct BrowserUi {
    /// The account whose actor holds the browser, by its index in
    /// `Workspace::accounts`.
    pub(super) account: usize,
    /// The space, as this window interns it for `kyubi_core::space`: kept
    /// when the panel browses as another account.
    pub(super) space: u64,
    /// The space's key in the account's interner, once known.
    pub(super) room: Option<RoomKey>,
    /// The space's handle, once the actor opened the browser.
    pub(super) handle: Option<SpaceRef>,
    /// The space's name, from its first page.
    pub(super) name: String,
    /// The children, in the SDK's order.
    pub(super) rows: Vector<SpaceChild>,
    /// Where paging stands.
    pub(super) paging: Paging,
    /// The selected child's place.
    pub(super) selection: usize,
    /// A child the browser asks to join, waiting for the user.
    pub(super) confirm: Option<RoomKey>,
    /// A child's summary, while the browser shows it.
    pub(super) preview: Option<PreviewUi>,
    /// The leave question, while it waits for the user.
    pub(super) leave: Option<LeaveUi>,
    /// An edit of the space's children, while it waits for the user
    /// (`space_edit.rs`).
    pub(super) edit: Option<EditUi>,
}

/// A child's summary in a browser (`spaces::Preview`).
pub(super) struct PreviewUi {
    /// The child.
    room: RoomKey,
    /// The summary, once the account's actor answered.
    state: PreviewState,
}

/// Where a summary stands.
enum PreviewState {
    /// Asked for.
    Loading,
    /// Shown.
    Shown(ChildPreview),
    /// The server gave none.
    Failed,
}

/// The leave question (`spaces::Leave`): the space and the rooms under it
/// that the account has joined, each chosen to leave with it or not.
#[derive(Default)]
pub(super) struct LeaveUi {
    /// The rooms, in the SDK's order, once the actor listed them.
    rooms: Vec<LeaveRoom>,
    /// Whether each is chosen. The space itself always is.
    chosen: Vec<bool>,
    /// The selected room's place.
    cursor: usize,
    /// Whether the actor has not listed them yet.
    loading: bool,
}

impl LeaveUi {
    /// The question for `rooms`: only the space chosen, the first room
    /// selected.
    fn listing(rooms: Vec<LeaveRoom>) -> Self {
        let chosen = rooms.iter().map(|r| r.is_target).collect();
        Self {
            rooms,
            chosen,
            cursor: 0,
            loading: false,
        }
    }

    /// Chooses the selected room, or no longer; the space itself stays
    /// chosen. Whether it changed anything.
    fn toggle(&mut self) -> bool {
        let target = self.rooms.get(self.cursor).is_none_or(|r| r.is_target);
        if target {
            return false;
        }
        if let Some(chosen) = self.chosen.get_mut(self.cursor) {
            *chosen = !*chosen;
        }
        true
    }

    /// The rooms to leave with the space: the chosen ones but the space.
    fn to_leave(&self) -> Vec<RoomKey> {
        self.rooms
            .iter()
            .zip(&self.chosen)
            .filter(|(r, chosen)| **chosen && !r.is_target)
            .map(|(r, _)| r.room)
            .collect()
    }
}

impl BrowserUi {
    fn selected(&self) -> Option<&SpaceChild> {
        self.rows.get(self.selection)
    }

    /// The panel's key context: `confirming` while a join waits,
    /// `previewing` while a summary shows, `leaving` while the leave
    /// question waits.
    pub(super) fn key_context(&self) -> &'static str {
        if self.leave.is_some() {
            "Navigation SpaceBrowser leaving"
        } else if self.edit.is_some() {
            "Navigation SpaceBrowser editing"
        } else if self.confirm.is_some() {
            "Navigation SpaceBrowser confirming"
        } else if self.preview.is_some() {
            "Navigation SpaceBrowser previewing"
        } else {
            "Navigation SpaceBrowser"
        }
    }

    /// Paging's written-out state, for snapshots and the panel.
    pub(super) fn paging_name(&self) -> &'static str {
        match self.paging {
            Paging::Idle { end: false } => "more",
            Paging::Idle { end: true } => "end",
            Paging::Loading => "loading",
            Paging::Failed => "failed",
        }
    }
}

/// A summary's snapshot, also what the panel draws.
fn preview_snap(preview: &PreviewUi) -> SpacePreviewSnap {
    let found = match &preview.state {
        PreviewState::Shown(found) => Some(found),
        PreviewState::Loading | PreviewState::Failed => None,
    };
    SpacePreviewSnap {
        room: preview.room.0,
        state: match preview.state {
            PreviewState::Loading => "loading",
            PreviewState::Shown(_) => "shown",
            PreviewState::Failed => "failed",
        },
        name: found.and_then(|f| f.name.clone()),
        topic: found.and_then(|f| f.topic.clone()),
        members: found.map_or(0, |f| f.members),
        join_rule: found.map_or("other", |f| f.join_rule.name()),
        is_space: found.is_some_and(|f| f.is_space),
        world_readable: found.and_then(|f| f.world_readable),
        membership: found.map_or("none", |f| f.membership.name()),
    }
}

impl Workspace {
    /// Puts the spaces module's action handlers on a panel's element, for
    /// the panel's account and where the core resolves the module active
    /// for it: every one on a space browser, through the browser's account,
    /// and those whose palette entry is meant for the navigator
    /// (`spaces::OpenBrowser`) on the navigator, through the browsed
    /// account. Elsewhere they have no handler, so the palette and the
    /// which-key overlay leave them out.
    pub(super) fn install_space_actions(
        &self,
        element: Stateful<Div>,
        kind: PanelKind,
        panel: u64,
        cx: &App,
    ) -> Stateful<Div> {
        let (account, navigator) = match kind {
            PanelKind::SpaceBrowser(context) => match self.browsers.get(&context) {
                Some(ui) => (ui.account, false),
                None => return element,
            },
            PanelKind::View(ViewKind::Navigator) => (self.nav.account, true),
            _ => return element,
        };
        let (Some(modules), Some(model)) =
            (cx.try_global::<ModulesGlobal>(), self.accounts.get(account))
        else {
            return element;
        };
        let resolutions: Vec<_> = self
            .features
            .resolutions(account, None)
            .iter()
            .filter(|(id, _)| id.as_str() == MODULE)
            .copied()
            .collect();
        let here = KeyContext::parse(ViewKind::Navigator.key_context()).unwrap_or_default();
        modules.0.install_actions_where(
            element,
            &resolutions,
            &model.handle,
            None,
            panel,
            |entry| !navigator || entry.meant_for(&here),
        )
    }

    /// Puts the handlers of the modules active for a room panel's (account,
    /// room) on its element, except the spaces module's: its actions act on
    /// space browsers and the navigator alone, which take them from
    /// [`Self::install_space_actions`].
    pub(super) fn install_room_actions(
        &self,
        element: Stateful<Div>,
        account: usize,
        room: RoomKey,
        panel: u64,
        cx: &App,
    ) -> Stateful<Div> {
        let (Some(modules), Some(model)) =
            (cx.try_global::<ModulesGlobal>(), self.accounts.get(account))
        else {
            return element;
        };
        modules.0.install_actions_where(
            element,
            self.features.resolutions(account, Some(room)),
            &model.handle,
            Some(room),
            panel,
            |entry| entry.module.as_str() != MODULE,
        )
    }

    /// Whether `request` is the spaces module's, which
    /// [`Self::space_request`] carries out.
    pub(super) fn is_space_request(request: HostRequest) -> bool {
        matches!(
            request,
            HostRequest::OpenSpaceBrowser
                | HostRequest::SelectNextSpaceChild
                | HostRequest::SelectPrevSpaceChild
                | HostRequest::OpenSpaceChild
                | HostRequest::LoadMoreSpaceChildren
                | HostRequest::JoinSpaceChild
                | HostRequest::ConfirmJoinSpaceChild
                | HostRequest::CancelJoinSpaceChild
                | HostRequest::BrowseSpaceAsNext
                | HostRequest::BrowseSpaceAsPrev
                | HostRequest::PreviewSpaceChild
                | HostRequest::CloseSpacePreview
                | HostRequest::LeaveSpace
                | HostRequest::ToggleLeaveRoom
                | HostRequest::ConfirmLeaveSpace
                | HostRequest::CancelLeaveSpace
                | HostRequest::AddSpaceChild
                | HostRequest::RemoveSpaceChild
                | HostRequest::NextSpaceEditor
                | HostRequest::ConfirmSpaceEdit
                | HostRequest::CancelSpaceEdit
        )
    }

    /// Carries out a spaces module request for `panel`, the panel its
    /// handler ran on: the navigator for `spaces::OpenBrowser`, a space
    /// browser for the rest. A refusal says why in the status line.
    pub(super) fn space_request(
        &mut self,
        request: HostRequest,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        // A refusal left from an earlier request is not this one's.
        self.status = None;
        let kind = self.panel_kind(panel);
        let context = match kind {
            PanelKind::SpaceBrowser(context) => Some(context),
            PanelKind::View(ViewKind::Navigator) if request == HostRequest::OpenSpaceBrowser => {
                None
            }
            _ => {
                self.refuse("Refused: this panel is not a space browser", cx);
                return Err(HostError::NotHere);
            }
        };
        // While the leave question waits, only its own requests and moves
        // through its rooms are taken.
        let leaving = context
            .and_then(|c| self.browsers.get(&c))
            .is_some_and(|ui| ui.leave.is_some());
        let answers_leave = matches!(
            request,
            HostRequest::SelectNextSpaceChild
                | HostRequest::SelectPrevSpaceChild
                | HostRequest::ToggleLeaveRoom
                | HostRequest::ConfirmLeaveSpace
                | HostRequest::CancelLeaveSpace
        );
        if leaving && !answers_leave {
            self.refuse(
                "Refused: answer the leave question first (y leave, escape cancel)",
                cx,
            );
            return Err(HostError::NotHere);
        }
        match (request, context) {
            (HostRequest::OpenSpaceBrowser, _) => self.open_space_browser(panel, window, cx),
            (
                HostRequest::SelectNextSpaceChild | HostRequest::SelectPrevSpaceChild,
                Some(context),
            ) if leaving => {
                let step = if request == HostRequest::SelectNextSpaceChild {
                    Step::Next
                } else {
                    Step::Prev
                };
                if let Some(leave) = self
                    .browsers
                    .get_mut(&context)
                    .and_then(|ui| ui.leave.as_mut())
                {
                    leave.cursor =
                        move_in(Some(leave.cursor), leave.rooms.len(), step).unwrap_or(0);
                }
                Ok(())
            }
            (HostRequest::SelectNextSpaceChild, Some(context)) => {
                self.browser_select(context, Step::Next, cx);
                Ok(())
            }
            (HostRequest::SelectPrevSpaceChild, Some(context)) => {
                self.browser_select(context, Step::Prev, cx);
                Ok(())
            }
            (HostRequest::OpenSpaceChild, Some(context)) => self.browser_open(context, window, cx),
            (HostRequest::LoadMoreSpaceChildren, Some(context)) => {
                self.page(context, cx);
                Ok(())
            }
            (HostRequest::JoinSpaceChild, Some(context)) => self.browser_join(context, cx),
            (HostRequest::ConfirmJoinSpaceChild, Some(context)) => {
                self.browser_confirm_join(context, cx)
            }
            (HostRequest::CancelJoinSpaceChild, Some(context)) => {
                self.browser_cancel_join(context, cx);
                Ok(())
            }
            (HostRequest::BrowseSpaceAsNext, Some(_)) => {
                self.browser_browse_as(panel, Step::Next, window, cx)
            }
            (HostRequest::BrowseSpaceAsPrev, Some(_)) => {
                self.browser_browse_as(panel, Step::Prev, window, cx)
            }
            (HostRequest::PreviewSpaceChild, Some(context)) => self.browser_preview(context, cx),
            (HostRequest::CloseSpacePreview, Some(context)) => {
                if let Some(ui) = self.browsers.get_mut(&context) {
                    ui.preview = None;
                }
                Ok(())
            }
            (HostRequest::LeaveSpace, Some(context)) => self.browser_leave(context, cx),
            (HostRequest::ToggleLeaveRoom, Some(context)) => self.browser_toggle_leave(context, cx),
            (HostRequest::ConfirmLeaveSpace, Some(context)) => {
                self.browser_confirm_leave(context, cx)
            }
            (HostRequest::CancelLeaveSpace, Some(context)) => {
                self.browser_cancel_leave(context);
                Ok(())
            }
            (HostRequest::AddSpaceChild, Some(context)) => self.browser_edit(context, true, cx),
            (HostRequest::RemoveSpaceChild, Some(context)) => self.browser_edit(context, false, cx),
            (HostRequest::NextSpaceEditor, Some(context)) => self.browser_next_editor(context, cx),
            (HostRequest::ConfirmSpaceEdit, Some(context)) => {
                self.browser_confirm_edit(context, window, cx)
            }
            (HostRequest::CancelSpaceEdit, Some(context)) => {
                self.browser_cancel_edit(context);
                Ok(())
            }
            _ => Err(HostError::NotHere),
        }
    }

    /// Whether the spaces module is active for account `index`'s
    /// account-level context, as the core resolved it; why not, as the
    /// status line says it.
    fn spaces_active(&self, index: usize, cx: &App) -> Result<(), &'static str> {
        let linked = cx
            .try_global::<ModulesGlobal>()
            .is_some_and(|m| m.0.get(MODULE).is_some());
        if !linked {
            return Err("Refused: the spaces module is not in this build");
        }
        match self
            .features
            .resolutions(index, None)
            .iter()
            .find(|(id, _)| id.as_str() == MODULE)
        {
            Some((_, r)) if r.active => Ok(()),
            Some(_) => Err("Refused: spaces are off for this account"),
            None => Err("Refused: the account's server has not been read yet"),
        }
    }

    /// The context key of the space browser a panel shows, if it shows one.
    pub(super) fn browser_of(&self, panel: PanelId) -> Option<u64> {
        let context = self.layout.facts(panel)?.context.raw();
        self.browsers.contains_key(&context).then_some(context)
    }

    pub(super) fn refuse(&mut self, why: &'static str, cx: &mut Context<'_, Self>) {
        self.status = Some(why.into());
        cx.notify();
    }

    /// `spaces::OpenBrowser` on `panel`: the browser of the navigator's
    /// space tab, through the browsed account, or of the subspace selected
    /// in a space browser, through that browser's account.
    fn open_space_browser(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let target = match self.panel_kind(panel) {
            PanelKind::View(ViewKind::Navigator) => match self.nav.tab {
                Tab::Space(space) => Some((self.nav.account, space)),
                Tab::Outside => None,
            },
            PanelKind::SpaceBrowser(context) => self.browsers.get(&context).and_then(|ui| {
                ui.selected()
                    .filter(|c| c.is_space)
                    .map(|c| (ui.account, c.room))
            }),
            _ => None,
        };
        let Some((account, space)) = target else {
            self.refuse(
                "Refused: choose a space tab in the navigator, or a subspace in a space browser",
                cx,
            );
            return Err(HostError::NothingSelected);
        };
        self.open_browser(panel, account, space, window, cx)
    }

    /// Opens, or focuses, the browser of (`account`, `space`) from `from`,
    /// and loads its first page through that account.
    fn open_browser(
        &mut self,
        from: PanelId,
        account: usize,
        space: RoomKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        if let Err(why) = self.spaces_active(account, cx) {
            self.refuse(why, cx);
            return Err(HostError::NotHere);
        }
        let Ok(raw) = u32::try_from(account + 1) else {
            return Err(HostError::NotHere);
        };
        let existing = self
            .browsers
            .iter()
            .find(|(_, ui)| ui.account == account && ui.room == Some(space))
            .map(|(k, _)| *k);
        let (context, fresh) = if let Some(context) = existing {
            (context, false)
        } else {
            let context = self.next_context;
            let space_key = self.next_context + 1;
            self.next_context += 2;
            self.browsers.insert(
                context,
                BrowserUi {
                    account,
                    space: space_key,
                    room: Some(space),
                    handle: None,
                    name: String::new(),
                    rows: Vector::new(),
                    paging: Paging::Idle { end: false },
                    selection: 0,
                    confirm: None,
                    preview: None,
                    leave: None,
                    edit: None,
                },
            );
            (context, true)
        };
        let facts = PanelFacts {
            context: kyubi_core::layout::ContextKey::new(context),
            role: PanelRole::Navigation,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: true,
        };
        self.edit(window, cx, |l| l.open(from, facts, OpenKind::Target));
        if fresh {
            self.start_browser(context, SpaceTarget::Room(space), cx);
        }
        Ok(())
    }

    /// Asks the browser's account to open it, then loads the first page.
    fn start_browser(&mut self, context: u64, target: SpaceTarget, cx: &mut Context<'_, Self>) {
        let Some(ui) = self.browsers.get(&context) else {
            return;
        };
        let Some(model) = self.accounts.get(ui.account) else {
            return;
        };
        let Ok(raw) = u32::try_from(ui.account + 1) else {
            return;
        };
        let _sent = model.handle.command(Command::OpenHierarchy {
            browser: context,
            target,
            account: AcctRef::new(raw),
            space: ui.space,
        });
        self.page(context, cx);
    }

    /// Loads the next page of a browser's hierarchy, under the core's
    /// permit (SH-1): the panel's context is read from the layout, the
    /// asking account is the one whose actor holds the browser, and the
    /// permit goes to the actor of the account it names.
    pub(super) fn page(&mut self, context: u64, cx: &mut Context<'_, Self>) {
        // Which local accounts have joined each child: their local room
        // lists, asked again with each page (no request, D11).
        self.refresh_joined(cx);
        let Some(ui) = self.browsers.get(&context) else {
            return;
        };
        if matches!(ui.paging, Paging::Loading | Paging::Idle { end: true }) {
            return;
        }
        let panel_context = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|p| self.layout.facts(p))
            .find(|f| f.context.raw() == context)
            .and_then(|f| match f.accounts {
                PanelAccounts::One(account) => Some(BrowserContext {
                    account,
                    space: ui.space,
                }),
                _ => None,
            });
        let Ok(raw) = u32::try_from(ui.account + 1) else {
            return;
        };
        let Some(permit) = hierarchy_permit(panel_context, AcctRef::new(raw), ui.space) else {
            self.refuse(
                "Refused: only the panel's own account may load this space",
                cx,
            );
            return;
        };
        let through = (permit.account().raw() as usize).saturating_sub(1);
        let Some(model) = self.accounts.get(through) else {
            return;
        };
        if model
            .handle
            .command(Command::PageHierarchy {
                browser: context,
                permit,
            })
            .is_err()
        {
            self.refuse("Refused: the account has stopped", cx);
            return;
        }
        if let Some(ui) = self.browsers.get_mut(&context) {
            ui.paging = Paging::Loading;
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Applies what account `account`'s actor says about browser `browser`.
    /// Updates from an account the browser no longer browses as are
    /// dropped.
    pub(super) fn apply_hierarchy(
        &mut self,
        account: usize,
        browser: u64,
        update: HierarchyUpdate,
    ) {
        let Some(ui) = self.browsers.get_mut(&browser) else {
            return;
        };
        if ui.account != account {
            return;
        }
        match update {
            HierarchyUpdate::Opened { space, handle } => {
                ui.room = Some(space);
                ui.handle = Some(handle);
            }
            HierarchyUpdate::Space { name, .. } => ui.name = name,
            HierarchyUpdate::Rooms(diffs) => {
                for diff in diffs {
                    diff.apply(&mut ui.rows);
                }
                if ui.selection >= ui.rows.len() {
                    ui.selection = ui.rows.len().saturating_sub(1);
                }
            }
            HierarchyUpdate::Paging(paging) => ui.paging = paging,
        }
    }

    /// Moves a browser's selection by one child (NV-2); reaching the last
    /// child loads the next page.
    fn browser_select(&mut self, context: u64, step: Step, cx: &mut Context<'_, Self>) {
        let at_end = if let Some(ui) = self.browsers.get_mut(&context) {
            ui.selection = move_in(Some(ui.selection), ui.rows.len(), step).unwrap_or(0);
            ui.confirm = None;
            ui.preview = None;
            ui.selection + 1 >= ui.rows.len()
        } else {
            false
        };
        if at_end {
            self.page(context, cx);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The panel that shows browser `context`.
    fn browser_panel(&self, context: u64) -> Option<PanelId> {
        self.layout.panels().into_iter().find(|p| {
            self.layout
                .facts(*p)
                .is_some_and(|f| f.context.raw() == context)
        })
    }

    /// `spaces::Open`: a subspace opens in a browser of its own, a joined
    /// room's timeline opens through the panel's account, and an unjoined
    /// room asks to join first.
    fn browser_open(
        &mut self,
        context: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let Some((account, child)) = self
            .browsers
            .get(&context)
            .and_then(|ui| ui.selected().map(|c| (ui.account, c.clone())))
        else {
            self.refuse("Refused: no room selected", cx);
            return Err(HostError::NothingSelected);
        };
        if child.is_space {
            let from = self.browser_panel(context).ok_or(HostError::NotHere)?;
            self.open_browser(from, account, child.room, window, cx)
        } else if child.membership == Membership::Joined {
            self.open_room(account, child.room, OpenKind::Target, window, cx);
            Ok(())
        } else {
            self.ask_join(context, child.room, cx);
            Ok(())
        }
    }

    /// `spaces::Join`: asks before joining, showing the account.
    fn browser_join(&mut self, context: u64, cx: &mut Context<'_, Self>) -> Result<(), HostError> {
        let Some(child) = self
            .browsers
            .get(&context)
            .and_then(|ui| ui.selected().cloned())
        else {
            self.refuse("Refused: no room selected", cx);
            return Err(HostError::NothingSelected);
        };
        if child.membership == Membership::Joined {
            self.refuse("Refused: the account has joined it already", cx);
            return Err(HostError::NotHere);
        }
        self.ask_join(context, child.room, cx);
        Ok(())
    }

    fn ask_join(&mut self, context: u64, room: RoomKey, cx: &mut Context<'_, Self>) {
        if let Some(ui) = self.browsers.get_mut(&context) {
            ui.confirm = Some(room);
        }
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// `spaces::CancelJoin`.
    fn browser_cancel_join(&mut self, context: u64, cx: &mut Context<'_, Self>) {
        if let Some(ui) = self.browsers.get_mut(&context) {
            ui.confirm = None;
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `spaces::ConfirmJoin`: joins through the browser's own account,
    /// over the child's `via` servers (the actor's choice).
    fn browser_confirm_join(
        &mut self,
        context: u64,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let Some((account, room)) = self
            .browsers
            .get_mut(&context)
            .and_then(|ui| ui.confirm.take().map(|r| (ui.account, r)))
        else {
            self.refuse("Refused: no join is waiting", cx);
            return Err(HostError::NothingSelected);
        };
        let Some(model) = self.accounts.get(account) else {
            return Err(HostError::NotHere);
        };
        let (done, joined) = join_reply();
        if model
            .handle
            .command(Command::JoinChild {
                browser: context,
                room,
                done,
            })
            .is_err()
        {
            self.refuse("Refused: the account has stopped", cx);
            return Err(HostError::NotHere);
        }
        self.data_revision += 1;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let outcome = joined.await;
            let _updated = this.update(cx, |this, cx| {
                // A join is no edit: success is a notice, and a failure
                // the status line's refusal.
                if matches!(outcome, Ok(Ok(()))) {
                    this.notice = Some("Joined".into());
                } else {
                    this.status = Some("Join failed".into());
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    /// `spaces::Preview`: asks the browser's own account for a summary of
    /// the selected child (D11), and shows it when it comes.
    fn browser_preview(
        &mut self,
        context: u64,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let Some((account, room)) = self
            .browsers
            .get(&context)
            .and_then(|ui| ui.selected().map(|c| (ui.account, c.room)))
        else {
            self.refuse("Refused: no room selected", cx);
            return Err(HostError::NothingSelected);
        };
        let Some(model) = self.accounts.get(account) else {
            return Err(HostError::NotHere);
        };
        let (done, answer) = space_reply();
        if model
            .handle
            .command(Command::PreviewChild {
                browser: context,
                room,
                done,
            })
            .is_err()
        {
            self.refuse("Refused: the account has stopped", cx);
            return Err(HostError::NotHere);
        }
        if let Some(ui) = self.browsers.get_mut(&context) {
            ui.confirm = None;
            ui.preview = Some(PreviewUi {
                room,
                state: PreviewState::Loading,
            });
        }
        cx.spawn(async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.update(cx, |this, cx| {
                if let Some(preview) = this
                    .browsers
                    .get_mut(&context)
                    .and_then(|ui| ui.preview.as_mut())
                    .filter(|p| p.room == room && matches!(p.state, PreviewState::Loading))
                {
                    preview.state = match outcome {
                        Ok(Ok(found)) => PreviewState::Shown(found),
                        _ => PreviewState::Failed,
                    };
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    /// `spaces::Leave`: asks the browser's own account which rooms under
    /// its space it has joined, and opens the leave question with them,
    /// only the space chosen.
    fn browser_leave(&mut self, context: u64, cx: &mut Context<'_, Self>) -> Result<(), HostError> {
        let Some(account) = self.browsers.get(&context).map(|ui| ui.account) else {
            return Err(HostError::NotHere);
        };
        let Some(model) = self.accounts.get(account) else {
            return Err(HostError::NotHere);
        };
        let (done, answer) = space_reply();
        if model
            .handle
            .command(Command::PrepareLeave {
                browser: context,
                done,
            })
            .is_err()
        {
            self.refuse("Refused: the account has stopped", cx);
            return Err(HostError::NotHere);
        }
        if let Some(ui) = self.browsers.get_mut(&context) {
            ui.confirm = None;
            ui.preview = None;
            ui.leave = Some(LeaveUi {
                loading: true,
                ..LeaveUi::default()
            });
        }
        cx.spawn(async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.update(cx, |this, cx| {
                let Some(ui) = this.browsers.get_mut(&context) else {
                    return;
                };
                if !ui.leave.as_ref().is_some_and(|l| l.loading) {
                    return;
                }
                match outcome {
                    Ok(Ok(rooms)) => ui.leave = Some(LeaveUi::listing(rooms)),
                    Ok(Err(HierarchyError::NotJoined)) => {
                        ui.leave = None;
                        this.status = Some("Refused: the account has not joined this space".into());
                    }
                    _ => {
                        ui.leave = None;
                        this.status =
                            Some("Refused: the rooms to leave could not be listed".into());
                    }
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    /// `spaces::ToggleLeaveRoom`: chooses the leave question's selected
    /// room to leave with the space, or no longer. The space itself is
    /// always left.
    fn browser_toggle_leave(
        &mut self,
        context: u64,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let Some(leave) = self
            .browsers
            .get_mut(&context)
            .and_then(|ui| ui.leave.as_mut())
            .filter(|l| !l.loading)
        else {
            self.refuse("Refused: no leave question is open", cx);
            return Err(HostError::NothingSelected);
        };
        if !leave.toggle() {
            self.refuse("Refused: the space itself is always left", cx);
            return Err(HostError::NotHere);
        }
        Ok(())
    }

    /// `spaces::ConfirmLeave`: leaves the space and the chosen rooms
    /// through the browser's own account, and says how it went.
    fn browser_confirm_leave(
        &mut self,
        context: u64,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let Some((account, space, rooms)) = self.browsers.get_mut(&context).and_then(|ui| match ui
            .leave
            .take()
        {
            Some(leave) if !leave.loading => Some((ui.account, ui.room, leave.to_leave())),
            waiting => {
                ui.leave = waiting;
                None
            }
        }) else {
            self.refuse("Refused: no leave question is ready", cx);
            return Err(HostError::NothingSelected);
        };
        let Some(model) = self.accounts.get(account) else {
            return Err(HostError::NotHere);
        };
        let count = rooms.len();
        let (done, answer) = space_reply();
        if model
            .handle
            .command(Command::LeaveSpace {
                browser: context,
                rooms,
                done,
            })
            .is_err()
        {
            self.refuse("Refused: the account has stopped", cx);
            return Err(HostError::NotHere);
        }
        cx.spawn(async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.update(cx, |this, cx| {
                if matches!(outcome, Ok(Ok(()))) {
                    this.leave_nav_tab(account, space);
                }
                match outcome {
                    Ok(Ok(())) if count == 0 => this.notice = Some("Left the space".into()),
                    Ok(Ok(())) => {
                        this.notice =
                            Some(format!("Left the space and {count} of its rooms").into());
                    }
                    // The SDK stops at the first failure: what came before
                    // it was left.
                    _ => {
                        this.status =
                            Some("Leave failed; rooms listed before the failure were left".into());
                    }
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    /// After account `account` left `space`: if the navigator browses that
    /// space's tab, it browses the first tab, the pinned one, as the left
    /// space's tab goes (the core's `First` move, NV-3). Done here rather
    /// than when the tabs change, since the SDK replaces the list of
    /// spaces as a clear and an append, which a batch may split.
    fn leave_nav_tab(&mut self, account: usize, space: Option<RoomKey>) {
        let Some(space) = space else {
            return;
        };
        if self.nav.account != account || self.nav.tab != Tab::Space(space) {
            return;
        }
        let tabs = self.nav_tabs();
        let Some(tab) = move_in(None, tabs.len(), Step::First).and_then(|i| tabs.get(i).copied())
        else {
            return;
        };
        if let Some(model) = self.accounts.get(account) {
            let _sent = model.handle.command(Command::BrowseTab { tab });
        }
        self.nav.tab = tab;
        self.nav.selection = 0;
    }

    /// `spaces::CancelLeave`: drops the leave question here and on the
    /// account's actor.
    fn browser_cancel_leave(&mut self, context: u64) {
        let Some(ui) = self.browsers.get_mut(&context) else {
            return;
        };
        ui.leave = None;
        if let Some(model) = self.accounts.get(ui.account) {
            let _sent = model
                .handle
                .command(Command::CancelLeave { browser: context });
        }
    }

    /// `spaces::NextAccount` and `PrevAccount` on browser panel `panel`:
    /// browse its space as the next account of the rail. The core gives
    /// the new context (SH-3); the layout replaces the panel; the old
    /// account's browser closes, and the new account's opens and pages.
    fn browser_browse_as(
        &mut self,
        panel: PanelId,
        step: Step,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let Some(context) = self.browser_of(panel) else {
            return Err(HostError::NotHere);
        };
        let Some(ui) = self.browsers.get(&context) else {
            return Err(HostError::NotHere);
        };
        let Some(next) = move_in(Some(ui.account), self.accounts.len(), step) else {
            return Ok(());
        };
        if next == ui.account {
            return Ok(());
        }
        let Some(handle) = ui.handle.clone() else {
            self.refuse("Refused: the space has not opened yet", cx);
            return Err(HostError::NotHere);
        };
        if let Err(why) = self.spaces_active(next, cx) {
            self.refuse(why, cx);
            return Err(HostError::NotHere);
        }
        let (Ok(from_raw), Ok(to_raw)) = (u32::try_from(ui.account + 1), u32::try_from(next + 1))
        else {
            return Err(HostError::NotHere);
        };
        let now = BrowserContext {
            account: AcctRef::new(from_raw),
            space: ui.space,
        };
        let then = browse_as(now, AcctRef::new(to_raw));
        let new_context = self.next_context;
        self.next_context += 1;
        let facts = PanelFacts {
            context: kyubi_core::layout::ContextKey::new(new_context),
            role: PanelRole::Navigation,
            accounts: PanelAccounts::One(then.account),
            per_room: true,
        };
        let before = self.revision;
        let name = ui.name.clone();
        let old_account = ui.account;
        self.browsers.insert(
            new_context,
            BrowserUi {
                account: (then.account.raw() as usize).saturating_sub(1),
                space: then.space,
                room: None,
                handle: Some(handle.clone()),
                name,
                rows: Vector::new(),
                paging: Paging::Idle { end: false },
                selection: 0,
                confirm: None,
                preview: None,
                leave: None,
                edit: None,
            },
        );
        self.edit(window, cx, |l| l.replace_context(panel, facts));
        if self.revision == before {
            self.browsers.remove(&new_context);
            return Err(HostError::NotHere);
        }
        if let Some(model) = self.accounts.get(old_account) {
            let _sent = model
                .handle
                .command(Command::CloseHierarchy { browser: context });
        }
        self.browsers.remove(&context);
        self.start_browser(new_context, SpaceTarget::Ref(handle), cx);
        Ok(())
    }

    /// Drops the state of browsers no panel shows any more, and closes them
    /// on their accounts.
    pub(super) fn reconcile_browsers(&mut self) {
        let live: Vec<u64> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|p| self.layout.facts(p))
            .map(|f| f.context.raw())
            .collect();
        let gone: Vec<(u64, usize)> = self
            .browsers
            .iter()
            .filter(|(k, _)| !live.contains(k))
            .map(|(k, ui)| (*k, ui.account))
            .collect();
        for (context, account) in gone {
            self.browsers.remove(&context);
            if let Some(model) = self.accounts.get(account) {
                let _sent = model
                    .handle
                    .command(Command::CloseHierarchy { browser: context });
            }
        }
    }

    /// The panel's tab title: the space and the account, so two browsers of
    /// one space through two accounts are told apart (D38).
    pub(super) fn browser_title(&self, context: u64) -> String {
        let Some(ui) = self.browsers.get(&context) else {
            return "Space".to_owned();
        };
        let label = self
            .accounts
            .get(ui.account)
            .map_or_else(String::new, |a| a.label.clone());
        let name = if ui.name.is_empty() {
            "Space"
        } else {
            ui.name.as_str()
        };
        format!("{name} - {label}")
    }

    /// The browser's view model for the snapshot.
    pub(super) fn browser_model(&self, context: u64) -> Option<ModelSnap> {
        let marks: Vec<Vec<usize>> = match self.browsers.get(&context) {
            Some(ui) => {
                let handles: Vec<_> = ui.rows.iter().map(|c| c.handle.clone()).collect();
                handles.iter().map(|h| self.joined.joined(h)).collect()
            }
            None => Vec::new(),
        };
        let ui = self.browsers.get(&context)?;
        let account = ui.account;
        let label = self.accounts.get(account)?.label.clone();
        let rows: Vec<SpaceChild> = ui.rows.iter().cloned().collect();
        let selection = ui.selection;
        let confirm = ui.confirm;
        let paging = ui.paging_name();
        let space = ui.space;
        let space_name = ui.name.clone();
        let preview = ui.preview.as_ref().map(preview_snap);
        let leave = ui.leave.as_ref().map(|l| SpaceLeaveSnap {
            loading: l.loading,
            rooms: l
                .rooms
                .iter()
                .zip(&l.chosen)
                .enumerate()
                .map(|(i, (r, chosen))| LeaveRoomSnap {
                    entry: self.interned_context(account, r.room).unwrap_or(0),
                    room: r.room.0,
                    name: r.name.clone(),
                    is_space: r.is_space,
                    target: r.is_target,
                    last_owner: r.last_owner,
                    chosen: *chosen,
                    selected: i == l.cursor,
                })
                .collect(),
        });
        let entries = rows
            .iter()
            .enumerate()
            .map(|(i, c)| SpaceEntrySnap {
                entry: self.interned_context(account, c.room).unwrap_or(0),
                room: c.room.0,
                name: c.name.clone(),
                topic: c.topic.clone(),
                is_space: c.is_space,
                members: c.members,
                join_rule: c.join_rule.name(),
                membership: c.membership.name(),
                suggested: c.suggested,
                selected: i == selection,
                joined_by: marks
                    .get(i)
                    .map_or_else(Vec::new, |m| m.iter().map(|a| a + 1).collect()),
            })
            .collect();
        let edit = ui.edit.as_ref().map(EditUi::snap);
        Some(ModelSnap::SpaceBrowser {
            account: account + 1,
            account_label: label,
            space,
            space_name,
            paging,
            entries,
            confirm: confirm.map(|r| r.0),
            preview,
            leave,
            edit,
        })
    }

    /// Draws a space browser: a header that names the space and the
    /// account it is browsed as, the children, the join question while it
    /// waits, and where paging stands.
    pub(super) fn render_space_browser(&mut self, panel: PanelId, context: u64) -> AnyElement {
        let t = self.tokens.clone();
        let p = panel.raw();
        let marks: Vec<Vec<usize>> = match self.browsers.get(&context) {
            Some(ui) => {
                let handles: Vec<_> = ui.rows.iter().map(|c| c.handle.clone()).collect();
                handles.iter().map(|h| self.joined.joined(h)).collect()
            }
            None => Vec::new(),
        };
        let Some(ui) = self.browsers.get(&context) else {
            return div().into_any_element();
        };
        let account = ui.account;
        let rows: Vec<SpaceChild> = ui.rows.iter().cloned().collect();
        let selection = ui.selection;
        let confirm = ui.confirm;
        let paging = ui.paging_name();
        let preview = ui.preview.as_ref().map(preview_snap);
        let leave = ui
            .leave
            .as_ref()
            .map(|l| (l.loading, l.rooms.clone(), l.chosen.clone(), l.cursor));
        let space_name = if ui.name.is_empty() {
            "Space".to_owned()
        } else {
            ui.name.clone()
        };
        let (label, marker, short) = self.accounts.get(account).map_or_else(
            || (String::new(), Marker::default(), String::new()),
            |a| (a.label.clone(), a.marker.clone(), Self::marker_text(a)),
        );
        let count = rows.len();
        let entries: Vec<AnyElement> = rows
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let selected = i == selection;
                let k = self.timeline_context(account, c.room).raw();
                let kind = if c.is_space { "space" } else { "room" };
                let state = match c.membership {
                    Membership::Joined => "joined",
                    Membership::Invited => "invited",
                    _ => c.join_rule.name(),
                };
                // The local accounts that have joined it, as the core's
                // `joined_by` names them (SH-7).
                let joined: Vec<String> = marks.get(i).map_or_else(Vec::new, |m| {
                    m.iter()
                        .filter_map(|a| self.accounts.get(*a).map(Self::marker_text))
                        .collect()
                });
                let joined_text = if joined.is_empty() {
                    String::new()
                } else {
                    format!(", joined by {}", joined.join(" "))
                };
                div()
                    .id(SharedString::from(format!("sbentry-{p}-{k}")))
                    .role(Role::ListBoxOption)
                    .aria_label(format!(
                        "{}, {kind}, {} members, {state}{joined_text}, as {label}",
                        c.name, c.members
                    ))
                    .aria_selected(selected)
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(count)
                    .accessibility_id(format!("kyubi.panel.space_browser.{p}.entry.{k}"))
                    .when(selected, StatefulInteractiveElement::aria_active_descendant)
                    .px_1()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .when(selected, |d| d.bg(t.accent_bg))
                    .child(div().text_color(t.muted).child(kind))
                    .child(c.name.clone())
                    .child(
                        div()
                            .text_color(t.muted)
                            .child(format!("{} members, {state}{joined_text}", c.members)),
                    )
                    .into_any_element()
            })
            .collect();
        let question = confirm.and_then(|room| {
            rows.iter().find(|c| c.room == room).map(|c| {
                div()
                    .id(SharedString::from(format!("sbconfirm-{p}")))
                    .role(Role::AlertDialog)
                    .aria_label(format!("Join {} as {label}?", c.name))
                    .accessibility_id(format!("kyubi.panel.space_browser.{p}.confirm"))
                    .flex()
                    .flex_row()
                    .gap_2()
                    .child(self.marker(&marker, &short, true))
                    .child(format!(
                        "Join {} as {label}?  y join  escape cancel",
                        c.name
                    ))
            })
        });
        let summary = preview.map(|s| {
            let title = s.name.clone().unwrap_or_else(|| "Unnamed room".to_owned());
            let text = match s.state {
                "loading" => "Loading the summary".to_owned(),
                "failed" => "The server gave no summary".to_owned(),
                _ => format!(
                    "{}, {} members, {}, {}{}",
                    if s.is_space { "space" } else { "room" },
                    s.members,
                    s.join_rule,
                    s.membership,
                    match s.world_readable {
                        Some(true) => ", history readable by anyone",
                        _ => "",
                    }
                ),
            };
            div()
                .id(SharedString::from(format!("sbpreview-{p}")))
                .role(Role::Group)
                .aria_label(format!("Summary of {title}, as {label}: {text}"))
                .accessibility_id(format!("kyubi.panel.space_browser.{p}.preview"))
                .flex()
                .flex_col()
                .border_t_1()
                .border_color(t.border)
                .child(title)
                .child(div().text_color(t.muted).child(text))
                .children(s.topic.clone())
                .child(div().text_color(t.muted).text_sm().child("escape  close"))
        });
        let leaving = leave.map(|(loading, rooms, chosen, cursor)| {
            let size = rooms.len();
            let items: Vec<AnyElement> = rooms
                .iter()
                .zip(&chosen)
                .enumerate()
                .map(|(i, (r, chosen))| {
                    let k = self.timeline_context(account, r.room).raw();
                    let selected = i == cursor;
                    let mark = if *chosen { "[x]" } else { "[ ]" };
                    let note = match (r.is_target, r.last_owner) {
                        (true, true) => " (this space; you are its last owner)",
                        (true, false) => " (this space)",
                        (false, true) => " (you are its last owner)",
                        (false, false) => "",
                    };
                    div()
                        .id(SharedString::from(format!("sbleave-{p}-{k}")))
                        .role(Role::CheckBox)
                        .aria_label(format!("Leave {}{note}", r.name))
                        .aria_toggled(if *chosen {
                            Toggled::True
                        } else {
                            Toggled::False
                        })
                        .aria_selected(selected)
                        .aria_position_in_set(i + 1)
                        .aria_size_of_set(size)
                        .accessibility_id(format!("kyubi.panel.space_browser.{p}.leave.{k}"))
                        .px_1()
                        .when(selected, |d| d.bg(t.accent_bg))
                        .child(format!("{mark} {}{note}", r.name))
                        .into_any_element()
                })
                .collect();
            let prompt = if loading {
                format!("Leave {space_name} as {label}? Listing its rooms")
            } else {
                format!("Leave {space_name} as {label}?  x choose  y leave  escape cancel")
            };
            div()
                .id(SharedString::from(format!("sbleave-{p}")))
                .role(Role::AlertDialog)
                .aria_label(format!("Leave {space_name} as {label}?"))
                .accessibility_id(format!("kyubi.panel.space_browser.{p}.leave"))
                .flex()
                .flex_col()
                .border_t_1()
                .border_color(t.border)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .child(self.marker(&marker, &short, true))
                        .child(prompt),
                )
                .children(items)
        });
        let editing = self
            .browsers
            .get(&context)
            .and_then(|ui| ui.edit.as_ref())
            .map(|e| {
                let label = e
                    .snap()
                    .account
                    .and_then(|n| self.accounts.get(n - 1))
                    .map(|a| a.label.clone());
                let prompt = e.prompt(&space_name, label.as_deref());
                div()
                    .id(SharedString::from(format!("sbedit-{p}")))
                    .role(Role::AlertDialog)
                    .aria_label(prompt.clone())
                    .accessibility_id(format!("kyubi.panel.space_browser.{p}.edit"))
                    .border_t_1()
                    .border_color(t.border)
                    .child(prompt)
            });
        let footer = match paging {
            "more" => "m  load more",
            "loading" => "Loading",
            "failed" => "Loading failed; m tries again",
            _ => "",
        };
        div()
            .id(SharedString::from(format!("space-browser-{p}")))
            .role(Role::Navigation)
            .aria_label(format!("Space browser, {space_name}, as {label}"))
            .flex()
            .flex_col()
            .gap_1()
            .size_full()
            .child(
                div()
                    .id(SharedString::from(format!("sbheader-{p}")))
                    .role(Role::Heading)
                    .aria_label(format!("{space_name}, as {label}"))
                    .flex()
                    .flex_row()
                    .gap_2()
                    .border_b_1()
                    .border_color(t.border)
                    .child(self.marker(&marker, &short, true))
                    .child(space_name.clone()),
            )
            .child(
                div()
                    .id(SharedString::from(format!("sbtree-{p}")))
                    .role(Role::ListBox)
                    .aria_label(format!("Rooms of {space_name}, as {label}"))
                    .flex()
                    .flex_col()
                    .children(entries),
            )
            .children(question)
            .children(summary)
            .children(leaving)
            .children(editing)
            .child(
                div()
                    .id(SharedString::from(format!("sbpaging-{p}")))
                    .role(Role::Status)
                    .aria_label(paging)
                    .accessibility_id(format!("kyubi.panel.space_browser.{p}.paging"))
                    .text_color(t.muted)
                    .text_sm()
                    .child(footer),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use kyubi_matrix::account::rows::RoomKey;
    use kyubi_matrix::account::spaces::LeaveRoom;

    use super::{BrowserUi, LeaveUi};

    fn room(key: u64, is_target: bool) -> LeaveRoom {
        LeaveRoom {
            room: RoomKey(key),
            name: format!("room {key}"),
            is_space: is_target,
            is_target,
            last_owner: false,
        }
    }

    /// The leave question starts with the space alone chosen; a room can
    /// be chosen and unchosen, the space never; and only the chosen rooms
    /// but the space are sent, as the space is always left.
    #[test]
    fn the_leave_question_keeps_the_space_chosen() {
        let mut leave = LeaveUi::listing(vec![room(1, false), room(2, false), room(9, true)]);
        assert_eq!(leave.chosen, [false, false, true]);
        assert_eq!(leave.to_leave(), Vec::<RoomKey>::new());
        assert!(leave.toggle(), "the first room");
        leave.cursor = 2;
        assert!(!leave.toggle(), "the space stays chosen");
        assert_eq!(leave.chosen, [true, false, true]);
        assert_eq!(leave.to_leave(), [RoomKey(1)]);
        leave.cursor = 0;
        assert!(leave.toggle());
        assert_eq!(leave.to_leave(), Vec::<RoomKey>::new());
        leave.cursor = 7;
        assert!(!leave.toggle(), "no room there");
    }

    /// A browser's key context names the question that waits, the leave
    /// question first.
    #[test]
    fn the_key_context_names_what_waits() {
        let mut ui = BrowserUi {
            account: 0,
            space: 1,
            room: None,
            handle: None,
            name: String::new(),
            rows: eyeball_im::Vector::new(),
            paging: kyubi_matrix::account::spaces::Paging::Idle { end: false },
            selection: 0,
            confirm: None,
            preview: None,
            leave: None,
            edit: None,
        };
        assert_eq!(ui.key_context(), "Navigation SpaceBrowser");
        ui.confirm = Some(RoomKey(3));
        assert_eq!(ui.key_context(), "Navigation SpaceBrowser confirming");
        ui.leave = Some(LeaveUi::default());
        assert_eq!(ui.key_context(), "Navigation SpaceBrowser leaving");
    }
}
