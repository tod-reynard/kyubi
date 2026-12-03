// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The space browser
//! ([features-and-mscs.md, Spaces](../../../../docs/features-and-mscs.md#spaces);
//! [ui-and-keyboard.md, Views](../../../../docs/ui-and-keyboard.md#views)):
//! a navigation panel of context (account, space) that lists the space's
//! children from its hierarchy, page by page, and opens, joins or browses
//! into them through the panel's own account. The view is hosted here and
//! offered only where `kyubi-core` resolves the `spaces` module active for
//! the account (`kyubi-feature-spaces`).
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
    AnyElement, Context, Div, IntoElement, ParentElement, Role, SharedString, Stateful, Styled,
    Window, div, prelude::*,
};
use kyubi_core::layout::{AcctRef, OpenKind, PanelAccounts, PanelFacts, PanelId, PanelRole};
use kyubi_core::navigator::Step;
use kyubi_core::space::{BrowserContext, browse_as, hierarchy_permit};
use kyubi_matrix::account::actor::{Command, Tab};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::spaces::{
    HierarchyUpdate, Membership, Paging, SpaceChild, SpaceRef, SpaceTarget, join_reply,
};

use super::{PanelKind, Workspace, move_in};
use crate::accounts::Marker;
use crate::features::ModulesGlobal;
use crate::snapshot::{ModelSnap, SpaceEntrySnap};
use crate::views::ViewKind;

/// The ID of the module whose resolution enables the view.
const MODULE: &str = "spaces";

/// The space browser's actions, and the workspace action that opens it.
pub mod actions {
    gpui::actions!(
        space_browser,
        [
            /// Select the next child of the space.
            SelectNext,
            /// Select the previous child of the space.
            SelectPrev,
            /// Open the selected child through the panel's account: a
            /// joined room's timeline, or a subspace's own browser. An
            /// unjoined room asks to join it first.
            Open,
            /// Load the next page of the space's hierarchy through the
            /// panel's account.
            LoadMore,
            /// Join the selected room through the panel's account, after
            /// showing which account will join.
            Join,
            /// Go on with the join the browser asked about.
            ConfirmJoin,
            /// Do not join.
            CancelJoin,
            /// Browse the space as the next account of the rail: the panel
            /// then pages through that account alone.
            NextAccount,
            /// Browse the space as the previous account of the rail.
            PrevAccount,
        ]
    );

    gpui::actions!(
        workspace,
        [
            /// Open the space browser for the navigator's space tab, or for
            /// the subspace selected in a space browser.
            OpenSpaceBrowser,
        ]
    );
}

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
}

impl BrowserUi {
    fn selected(&self) -> Option<&SpaceChild> {
        self.rows.get(self.selection)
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

impl Workspace {
    /// Puts the space browser's action handlers on a panel's element: the
    /// browser's own actions on a space browser panel, and
    /// `workspace::OpenSpaceBrowser` on the navigator and on a browser,
    /// where the spaces module is linked. Elsewhere they have no handler,
    /// so the palette and the which-key overlay leave them out, as they
    /// leave out a module's actions where it is inactive.
    pub(super) fn install_browser_actions(
        element: Stateful<Div>,
        kind: PanelKind,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let linked = cx
            .try_global::<ModulesGlobal>()
            .is_some_and(|m| m.0.get(MODULE).is_some());
        let opens = linked
            && matches!(
                kind,
                PanelKind::View(ViewKind::Navigator) | PanelKind::SpaceBrowser(_)
            );
        let element = if opens {
            element.on_action(cx.listener(|this, _: &actions::OpenSpaceBrowser, w, cx| {
                this.open_space_browser(w, cx);
            }))
        } else {
            element
        };
        if !matches!(kind, PanelKind::SpaceBrowser(_)) {
            return element;
        }
        element
            .on_action(cx.listener(|this, _: &actions::SelectNext, _, cx| {
                this.browser_select(Step::Next, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::SelectPrev, _, cx| {
                this.browser_select(Step::Prev, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::Open, w, cx| {
                this.browser_open(w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::LoadMore, _, cx| {
                this.browser_load_more(cx);
            }))
            .on_action(cx.listener(|this, _: &actions::Join, _, cx| {
                this.browser_join(cx);
            }))
            .on_action(cx.listener(|this, _: &actions::ConfirmJoin, _, cx| {
                this.browser_confirm_join(cx);
            }))
            .on_action(cx.listener(|this, _: &actions::CancelJoin, _, cx| {
                this.browser_cancel_join(cx);
            }))
            .on_action(cx.listener(|this, _: &actions::NextAccount, w, cx| {
                this.browser_browse_as(Step::Next, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::PrevAccount, w, cx| {
                this.browser_browse_as(Step::Prev, w, cx);
            }))
    }

    /// Whether the spaces module is active for account `index`'s
    /// account-level context, as the core resolved it; why not, as the
    /// status line says it.
    fn spaces_active(&self, index: usize, cx: &gpui::App) -> Result<(), &'static str> {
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

    fn refuse(&mut self, why: &'static str, cx: &mut Context<'_, Self>) {
        self.status = Some(why.into());
        cx.notify();
    }

    /// `workspace::OpenSpaceBrowser`: the browser of the navigator's space
    /// tab, through the browsed account, or of the subspace selected in a
    /// space browser, through that browser's account.
    pub(super) fn open_space_browser(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let focused = self.layout.focused_panel();
        let target = match self.panel_kind(focused) {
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
            return;
        };
        self.open_browser(account, space, OpenKind::Target, window, cx);
    }

    /// Opens, or focuses, the browser of (`account`, `space`) from the
    /// focused panel, and loads its first page through that account.
    fn open_browser(
        &mut self,
        account: usize,
        space: RoomKey,
        kind: OpenKind,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Err(why) = self.spaces_active(account, cx) {
            self.refuse(why, cx);
            return;
        }
        let Ok(raw) = u32::try_from(account + 1) else {
            return;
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
        let from = self.layout.focused_panel();
        self.edit(window, cx, |l| l.open(from, facts, kind));
        if fresh {
            self.start_browser(context, SpaceTarget::Room(space), cx);
        }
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

    /// The focused panel's browser, if it is a space browser.
    fn focused_browser(&self) -> Option<u64> {
        self.browser_of(self.layout.focused_panel())
    }

    /// Moves the focused browser's selection by one child (NV-2); reaching
    /// the last child loads the next page.
    pub(super) fn browser_select(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        let Some(context) = self.focused_browser() else {
            return;
        };
        let at_end = if let Some(ui) = self.browsers.get_mut(&context) {
            ui.selection = move_in(Some(ui.selection), ui.rows.len(), step).unwrap_or(0);
            ui.confirm = None;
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

    /// `space_browser::LoadMore`.
    pub(super) fn browser_load_more(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(context) = self.focused_browser() {
            self.page(context, cx);
        }
    }

    /// `space_browser::Open`: a subspace opens in a browser of its own, a
    /// joined room's timeline opens through the panel's account, and an
    /// unjoined room asks to join first.
    pub(super) fn browser_open(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(context) = self.focused_browser() else {
            return;
        };
        let Some((account, child)) = self
            .browsers
            .get(&context)
            .and_then(|ui| ui.selected().map(|c| (ui.account, c.clone())))
        else {
            self.refuse("Refused: no room selected", cx);
            return;
        };
        if child.is_space {
            self.open_browser(account, child.room, OpenKind::Target, window, cx);
        } else if child.membership == Membership::Joined {
            self.open_room(account, child.room, OpenKind::Target, window, cx);
        } else {
            self.ask_join(context, child.room, cx);
        }
    }

    /// `space_browser::Join`: asks before joining, showing the account.
    pub(super) fn browser_join(&mut self, cx: &mut Context<'_, Self>) {
        let Some(context) = self.focused_browser() else {
            return;
        };
        let Some(child) = self
            .browsers
            .get(&context)
            .and_then(|ui| ui.selected().cloned())
        else {
            self.refuse("Refused: no room selected", cx);
            return;
        };
        if child.membership == Membership::Joined {
            self.refuse("Refused: the account has joined it already", cx);
            return;
        }
        self.ask_join(context, child.room, cx);
    }

    fn ask_join(&mut self, context: u64, room: RoomKey, cx: &mut Context<'_, Self>) {
        if let Some(ui) = self.browsers.get_mut(&context) {
            ui.confirm = Some(room);
        }
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// `space_browser::CancelJoin`.
    pub(super) fn browser_cancel_join(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(ui) = self
            .focused_browser()
            .and_then(|c| self.browsers.get_mut(&c))
        {
            ui.confirm = None;
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `space_browser::ConfirmJoin`: joins through the browser's own
    /// account, over the child's `via` servers (the actor's choice).
    pub(super) fn browser_confirm_join(&mut self, cx: &mut Context<'_, Self>) {
        let Some(context) = self.focused_browser() else {
            return;
        };
        let Some((account, room)) = self
            .browsers
            .get_mut(&context)
            .and_then(|ui| ui.confirm.take().map(|r| (ui.account, r)))
        else {
            return;
        };
        let Some(model) = self.accounts.get(account) else {
            return;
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
            return;
        }
        self.data_revision += 1;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let outcome = joined.await;
            let _updated = this.update(cx, |this, cx| {
                this.status = Some(if matches!(outcome, Ok(Ok(()))) {
                    "Joined".into()
                } else {
                    "Join failed".into()
                });
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// `space_browser::NextAccount` and `PrevAccount`: browse the panel's
    /// space as the next account of the rail. The core gives the new
    /// context (SH-3); the layout replaces the panel; the old account's
    /// browser closes, and the new account's opens and pages.
    pub(super) fn browser_browse_as(
        &mut self,
        step: Step,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel();
        let Some(context) = self.browser_of(panel) else {
            return;
        };
        let Some(ui) = self.browsers.get(&context) else {
            return;
        };
        let Some(next) = move_in(Some(ui.account), self.accounts.len(), step) else {
            return;
        };
        if next == ui.account {
            return;
        }
        let Some(handle) = ui.handle.clone() else {
            self.refuse("Refused: the space has not opened yet", cx);
            return;
        };
        if let Err(why) = self.spaces_active(next, cx) {
            self.refuse(why, cx);
            return;
        }
        let (Ok(from_raw), Ok(to_raw)) = (u32::try_from(ui.account + 1), u32::try_from(next + 1))
        else {
            return;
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
            },
        );
        self.edit(window, cx, |l| l.replace_context(panel, facts));
        if self.revision == before {
            self.browsers.remove(&new_context);
            return;
        }
        if let Some(model) = self.accounts.get(old_account) {
            let _sent = model
                .handle
                .command(Command::CloseHierarchy { browser: context });
        }
        self.browsers.remove(&context);
        self.start_browser(new_context, SpaceTarget::Ref(handle), cx);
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
        let ui = self.browsers.get(&context)?;
        let account = ui.account;
        let label = self.accounts.get(account)?.label.clone();
        let rows: Vec<SpaceChild> = ui.rows.iter().cloned().collect();
        let selection = ui.selection;
        let confirm = ui.confirm;
        let paging = ui.paging_name();
        let space = ui.space;
        let space_name = ui.name.clone();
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
            })
            .collect();
        Some(ModelSnap::SpaceBrowser {
            account: account + 1,
            account_label: label,
            space,
            space_name,
            paging,
            entries,
            confirm: confirm.map(|r| r.0),
        })
    }

    /// Draws a space browser: a header that names the space and the
    /// account it is browsed as, the children, the join question while it
    /// waits, and where paging stands.
    pub(super) fn render_space_browser(&mut self, panel: PanelId, context: u64) -> AnyElement {
        let t = self.tokens.clone();
        let p = panel.raw();
        let Some(ui) = self.browsers.get(&context) else {
            return div().into_any_element();
        };
        let account = ui.account;
        let rows: Vec<SpaceChild> = ui.rows.iter().cloned().collect();
        let selection = ui.selection;
        let confirm = ui.confirm;
        let paging = ui.paging_name();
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
                div()
                    .id(SharedString::from(format!("sbentry-{p}-{k}")))
                    .role(Role::ListBoxOption)
                    .aria_label(format!(
                        "{}, {kind}, {} members, {state}, as {label}",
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
                            .child(format!("{} members, {state}", c.members)),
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
