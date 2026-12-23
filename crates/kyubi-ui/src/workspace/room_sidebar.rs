// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sidebar of a timeline panel: its room's members or its threads, one
//! at a time ([ui-and-keyboard.md, The room's sidebar](../../../../docs/ui-and-keyboard.md#the-rooms-sidebar),
//! D610, D611).
//!
//! What a press or a key leaves of it, whether it is drawn, and whether a
//! list's button is on are `kyubi_core::room_sidebar`'s answers (RB-1 to
//! RB-6). This file keeps each panel's sidebar, measures whether it fits
//! beside the messages and carries the answers out; `members.rs` and
//! `threads_view.rs` draw the lists.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, Context, Div, FocusHandle, Hsla, InteractiveElement as _, MouseButton,
    ParentElement as _, Pixels, Rems, Stateful, Styled as _, WeakEntity, Window, container_query,
    div,
};
use kyubi_core::layout::PanelId;
use kyubi_core::room_sidebar::{
    RoomSidebar, SidebarList, SidebarPlace, button_on, focus_list, give_keys, placement,
    press_button,
};
use kyubi_matrix::account::rows::RoomKey;

use super::timeline_view::THREADS;
use super::{PanelKind, Workspace};
use crate::theme::scaled;

/// How wide the member list is.
pub(super) const MEMBERS_WIDTH: Rems = scaled(204.);
/// How wide the thread list is: its entries hold two lines of text.
pub(super) const THREADS_WIDTH: Rems = scaled(264.);
/// The messages keep this width beside a list; where they cannot, it lies
/// over them.
const MESSAGES: f32 = 306.;
/// The narrowest panel with room for each list beside the messages.
const BESIDE_MEMBERS: Rems = scaled(MESSAGES + 204.);
const BESIDE_THREADS: Rems = scaled(MESSAGES + 264.);

/// Which lists fit beside the messages of a panel, as last drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Fits {
    members: bool,
    threads: bool,
}

impl Fits {
    /// What fits in a panel of `width`.
    fn of(width: Pixels, window: &Window) -> Self {
        let rem = window.rem_size();
        Self {
            members: width >= BESIDE_MEMBERS.to_pixels(rem),
            threads: width >= BESIDE_THREADS.to_pixels(rem),
        }
    }

    const fn list(self, list: SidebarList) -> bool {
        match list {
            SidebarList::Members => self.members,
            SidebarList::Threads => self.threads,
        }
    }
}

/// A timeline panel's sidebar.
struct Sidebar {
    state: RoomSidebar,
    focus: FocusHandle,
}

/// The sidebars of a window's timeline panels, by `PanelId`.
#[derive(Default)]
pub(super) struct Sidebars {
    held: HashMap<u64, Sidebar>,
    /// Written as the panels are laid out.
    fits: Rc<RefCell<HashMap<u64, Fits>>>,
}

impl Sidebars {
    /// Forgets every panel's sidebar, for a newly loaded workspace whose
    /// panel numbers mean other panels (`layouts.rs`).
    pub(super) fn forget_panels(&mut self) {
        self.held.clear();
        self.fits.borrow_mut().clear();
    }

    /// Keeps the sidebars of the `live` panels alone.
    pub(super) fn keep(&mut self, live: &[u64]) {
        self.held.retain(|raw, _| live.contains(raw));
        self.fits.borrow_mut().retain(|raw, _| live.contains(raw));
    }

    /// The panels this keeps state for, by what it keeps, for the
    /// workspace walk's check that each names a live panel.
    #[cfg(test)]
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![
            ("Sidebars.held", self.held.keys().copied().collect()),
            (
                "Sidebars.fits",
                self.fits.borrow().keys().copied().collect(),
            ),
        ]
    }

    /// Whether `list` fits beside the messages of panel `panel`. One not
    /// drawn yet is taken to be wide enough.
    fn fits(&self, panel: u64, list: SidebarList) -> bool {
        self.fits
            .borrow()
            .get(&panel)
            .is_none_or(|fits| fits.list(list))
    }
}

/// What the sidebar and the messages it stands beside are drawn from.
pub(super) struct Beside {
    panel: u64,
    held: Option<RoomSidebar>,
    fits: Rc<RefCell<HashMap<u64, Fits>>>,
    workspace: WeakEntity<Workspace>,
    back: Hsla,
}

impl Beside {
    /// `messages` with what stands `below` them, its dialogs and the
    /// composer, and the `sidebar` at the right of both. Where the panel is
    /// too narrow for that, a sidebar that has the keys lies over the
    /// messages' right part, and what is below them keeps its place
    /// (RB-1).
    pub(super) fn draw(
        self,
        messages: Div,
        below: Div,
        sidebar: Option<AnyElement>,
    ) -> impl gpui::IntoElement {
        container_query(move |size, window, cx| {
            let fits = Fits::of(size.width, window);
            let before = self.fits.borrow_mut().insert(self.panel, fits);
            // The header was drawn from what fitted before.
            if self.held.is_some() && before != Some(fits) {
                let workspace = self.workspace.clone();
                cx.defer(move |cx| {
                    let _gone = workspace.update(cx, |_, cx| cx.notify());
                });
            }
            let place = placement(self.held, self.held.is_none_or(|s| fits.list(s.list)));
            let column = div().flex().flex_col().flex_1().min_w_0();
            match place {
                SidebarPlace::Beside => div()
                    .size_full()
                    .flex()
                    .flex_row()
                    .child(column.child(messages).child(below))
                    .children(sidebar),
                SidebarPlace::Over | SidebarPlace::Hidden => {
                    let over = sidebar
                        .filter(|_| place == SidebarPlace::Over)
                        .map(|sidebar| {
                            div()
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .right_0()
                                .max_w_full()
                                .occlude()
                                .overflow_hidden()
                                .shadow_lg()
                                .bg(self.back)
                                .child(sidebar)
                        });
                    let messages = column.min_h_0().relative().child(messages).children(over);
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .child(messages)
                        .child(below)
                }
            }
        })
    }
}

/// A header's button of a sidebar's list. A press on it leaves the keys
/// where they are until it acts: taking them first would hide a list that
/// lies over the messages, and the press would show it again.
pub(super) fn keeps_keys(button: Stateful<Div>) -> Stateful<Div> {
    button.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
}

/// The accessibility ID of the header button of `list` in timeline panel
/// `panel`.
pub(super) fn button_id(panel: u64, list: SidebarList) -> String {
    let name = match list {
        SidebarList::Members => "members",
        SidebarList::Threads => "threads",
    };
    format!("kyubi.panel.timeline.{panel}.{name}")
}

impl Workspace {
    /// The sidebar timeline panel `panel` holds, drawn or not. Its threads
    /// are not to be had while the threads module is off for the account.
    fn held_sidebar(&self, panel: u64) -> Option<RoomSidebar> {
        let state = self.sidebars.held.get(&panel)?.state;
        let there = match state.list {
            SidebarList::Members => true,
            SidebarList::Threads => self
                .panel_numbered(panel)
                .and_then(|id| self.panel_account(id))
                .is_some_and(|account| {
                    self.features.account_active(account, THREADS) == Some(true)
                }),
        };
        there.then_some(state)
    }

    /// The list timeline panel `panel` has at its side, drawn or waiting
    /// for room.
    pub(super) fn sidebar_list(&self, panel: u64) -> Option<SidebarList> {
        self.held_sidebar(panel).map(|s| s.list)
    }

    /// The list timeline panel `panel` is saved with. One of a module that
    /// is off comes back with the module.
    pub(super) fn sidebar_to_save(&self, panel: u64) -> Option<SidebarList> {
        self.sidebars.held.get(&panel).map(|s| s.state.list)
    }

    /// Whether timeline panel `panel` has its room's members at its side.
    pub(super) fn members_shown(&self, panel: u64) -> bool {
        self.sidebar_list(panel) == Some(SidebarList::Members)
    }

    /// Whether timeline panel `panel` has its room's threads at its side.
    pub(super) fn threads_shown(&self, panel: u64) -> bool {
        self.sidebar_list(panel) == Some(SidebarList::Threads)
    }

    /// Whether the button of `list` in timeline panel `panel` is on: while
    /// that list is drawn (RB-2).
    pub(super) fn sidebar_on(&self, panel: u64, list: SidebarList) -> bool {
        button_on(
            self.held_sidebar(panel),
            list,
            self.sidebars.fits(panel, list),
        )
    }

    /// The list that has timeline panel `panel`'s keys, if one has.
    pub(super) fn active_list(&self, panel: u64) -> Option<SidebarList> {
        self.held_sidebar(panel).filter(|s| s.keys).map(|s| s.list)
    }

    /// The focus handle of panel `panel`'s sidebar, while the panel's keys
    /// go to it.
    pub(super) fn active_sidebar(&self, panel: u64) -> Option<&FocusHandle> {
        self.active_list(panel)?;
        self.sidebar_focus(panel)
    }

    /// The focus handle of panel `panel`'s sidebar.
    pub(super) fn sidebar_focus(&self, panel: u64) -> Option<&FocusHandle> {
        self.sidebars.held.get(&panel).map(|s| &s.focus)
    }

    /// Says whether panel `panel`'s keys go to its sidebar (RB-5).
    pub(super) fn activate_sidebar(&mut self, panel: u64, active: bool) {
        if let Some(sidebar) = self.sidebars.held.get_mut(&panel)
            && let Some(state) = give_keys(Some(sidebar.state), active)
        {
            sidebar.state = state;
        }
    }

    /// What the sidebar of `panel` is drawn from.
    pub(super) fn beside(&self, panel: u64, cx: &Context<'_, Self>) -> Beside {
        Beside {
            panel,
            held: self.held_sidebar(panel),
            fits: Rc::clone(&self.sidebars.fits),
            workspace: cx.weak_entity(),
            back: self.tokens.background,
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

    /// `timeline::ToggleMembers` and `threads::ToggleList`: hides `list` of
    /// the focused timeline where it is drawn, and otherwise shows it at
    /// the timeline's side, in place of the other list (RB-3).
    pub(super) fn toggle_sidebar(
        &mut self,
        list: SidebarList,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((p, account, room)) = self.sidebar_place(cx) else {
            return;
        };
        let (held, fits) = (self.held_sidebar(p), self.sidebars.fits(p, list));
        let next = press_button(held, list, fits);
        self.put_sidebar(p, next, account, room, cx);
        // Without a change of the keys they stay where they are, such as in
        // the composer.
        if [held, next].into_iter().flatten().any(|s| s.keys) {
            self.sync_focus(window, cx);
        }
        self.sidebar_changed(cx);
    }

    /// `timeline::FocusMembers` and `threads::FocusList`: puts the keys in
    /// `list` of the focused timeline, showing it first if it is hidden
    /// (RB-4).
    pub(super) fn focus_sidebar(
        &mut self,
        list: SidebarList,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((p, account, room)) = self.sidebar_place(cx) else {
            return;
        };
        self.put_sidebar(p, Some(focus_list(list)), account, room, cx);
        match list {
            SidebarList::Members => self.select_first_member(p, cx),
            SidebarList::Threads => self.select_first_thread(p, account, room),
        }
        self.sync_focus(window, cx);
        self.sidebar_changed(cx);
    }

    /// `members::LeaveSidebar`: the keys go back to the messages.
    pub(super) fn leave_sidebar(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let p = self.layout.focused_panel().raw();
        self.activate_sidebar(p, false);
        self.sync_focus(window, cx);
        cx.notify();
    }

    /// Shows `list` of (account, room) at the side of timeline panel `p`,
    /// for a restored panel that had it when it was saved (`session.rs`,
    /// D118). The keys stay with the timeline.
    pub(super) fn show_sidebar(
        &mut self,
        p: u64,
        list: SidebarList,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) {
        let state = give_keys(Some(focus_list(list)), false);
        self.put_sidebar(p, state, account, room, cx);
    }

    /// Makes `next` the sidebar of timeline panel `p`, which shows (account,
    /// room), and asks for what a list that was not there yet shows. A list
    /// that goes takes its panel's state along, and is followed no more once
    /// nothing shows it (`reconcile_members`, `reconcile_threads`).
    fn put_sidebar(
        &mut self,
        p: u64,
        next: Option<RoomSidebar>,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) {
        let before = self.sidebars.held.get(&p).map(|s| s.state.list);
        let now = next.map(|s| s.list);
        if before != now {
            match before {
                Some(SidebarList::Members) => self.members.forget_panel(p),
                Some(SidebarList::Threads) => self.threads.forget_list_panel(p),
                None => {}
            }
        }
        let Some(state) = next else {
            self.sidebars.held.remove(&p);
            return;
        };
        self.sidebars
            .held
            .entry(p)
            .or_insert_with(|| Sidebar {
                state,
                focus: cx.focus_handle(),
            })
            .state = state;
        if before != now {
            match state.list {
                SidebarList::Members => self.fill_member_sidebar(p, account, room, cx),
                SidebarList::Threads => self.refresh_thread_list(account, room),
            }
        }
    }

    /// Which list is shown is saved with the window (D118).
    fn sidebar_changed(&mut self, cx: &mut Context<'_, Self>) {
        self.status = None;
        self.data_revision += 1;
        self.open_state_changed(cx);
        cx.notify();
    }

    /// A press beside panel `p`'s sidebar takes the keys back from it.
    pub(super) fn leaves_sidebar(
        p: u64,
        cx: &Context<'_, Self>,
    ) -> impl Fn(&gpui::MouseDownEvent, &mut Window, &mut gpui::App) + use<> {
        let me = cx.weak_entity();
        move |_, _, cx| {
            let _gone = me.update(cx, |this, _| this.activate_sidebar(p, false));
        }
    }

    /// The box a list stands in at the side of timeline panel `panel`,
    /// `width` wide, with what both lists share: a press in it gives it the
    /// panel's keys.
    pub(super) fn sidebar_box(
        &self,
        panel: PanelId,
        id: String,
        width: Rems,
        focus: &FocusHandle,
        cx: &Context<'_, Self>,
    ) -> Stateful<Div> {
        let p = panel.raw();
        let t = &self.tokens;
        let active = self.active_sidebar(p).is_some();
        div()
            .id(gpui::SharedString::from(id.clone()))
            .debug_selector(move || id.clone())
            .track_focus(focus)
            .relative()
            .child(self.sidebar_area(p))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.activate_sidebar(p, true);
                    cx.notify();
                }),
            )
            .flex_none()
            .w(width)
            .h_full()
            .flex()
            .flex_col()
            .border_l_1()
            .border_color(if active { t.accent } else { t.divider })
    }
}
