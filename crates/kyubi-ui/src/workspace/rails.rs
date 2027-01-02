// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Arranging the account rail and the space rail
//! ([D940, D941](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Arranging the rails](../../../../docs/ui-and-keyboard.md#arranging-the-rails)).
//!
//! An account or a space is moved by dragging it along its rail, from its
//! menu, from the palette or with the keys. Letting go dispatches the action
//! that says the same (D25). Where a drop or a step ends is
//! `kyubi_core::rail_order`'s (RA-7 to RA-9). The rail changes at once; the
//! account's actor keeps a space's place, and the account manager the order
//! of the accounts, and what they answer is what stands.

use gpui::{
    AppContext as _, Bounds, Context, Div, DragMoveEvent, InteractiveElement, ParentElement as _,
    Pixels, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Task,
    prelude::FluentBuilder as _,
};
use kyubi_core::navigator::Step;
use kyubi_core::rail_order::{arrange_accounts, drop_to, step_to};
use kyubi_core::room_order::WriteScope;
use kyubi_matrix::account::actor::{Command, Tab};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::groups::{AccountRail, Navigator};
use serde_json::Value;
use tokio::sync::oneshot;

use super::Workspace;
use super::drag::{Ghost, SOURCE_OPACITY};

use super::removal::manager;
use super::status::StatusLine;
use crate::accounts::navigator as actions;
use crate::theme::scaled;

const ACCOUNT_RAIL: &str = "interface.navigator.account_rail";

/// What stands on a rail.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum OnRail {
    /// An account, by its index.
    Account(usize),
    /// A space of the browsed account.
    Space(RoomKey),
}

impl OnRail {
    /// Whether both stand on one rail.
    const fn beside(self, other: Self) -> bool {
        matches!(
            (self, other),
            (Self::Account(_), Self::Account(_)) | (Self::Space(_), Self::Space(_))
        )
    }
}

/// What a drag along a rail carries.
struct RailDrag {
    what: OnRail,
    /// The account browsed when it began, by its index: a space's key means
    /// another space in another account.
    browsed: usize,
    /// Its name, as the window draws it.
    title: SharedString,
}

impl RailDrag {
    /// Whether `other` stands on the rail this came from, while the account
    /// `browsed` is.
    fn shares_rail(&self, other: OnRail, browsed: usize) -> bool {
        self.what.beside(other) && (matches!(other, OnRail::Account(_)) || self.browsed == browsed)
    }
}

/// Where a drag along a rail stands.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Over {
    what: OnRail,
    /// Whether it is over the later half of `what`.
    after: bool,
}

/// The rails being arranged.
#[derive(Default)]
pub(super) struct RailsUi {
    dragged: Option<OnRail>,
    over: Option<Over>,
    /// Where the rail of the drag is drawn, which clips what is scrolled out
    /// of it.
    drawn: Option<Bounds<Pixels>>,
    /// The last order of the accounts on its way to the registry. Each waits
    /// for the one before it.
    saving: Option<Task<()>>,
    /// How many are on their way.
    moves: usize,
}

impl Workspace {
    /// Where the browsed account's profile has the account rail.
    pub(super) fn account_rail(&self) -> AccountRail {
        self.nav_style().account_rail
    }

    /// The things on the rail of `what`, first to last.
    fn rail_of(&self, what: OnRail) -> Vec<OnRail> {
        match what {
            OnRail::Account(_) => self
                .live_accounts()
                .into_iter()
                .map(OnRail::Account)
                .collect(),
            OnRail::Space(_) => self
                .accounts
                .get(self.nav.account)
                .into_iter()
                .flat_map(|m| m.strip.iter())
                .map(|s| OnRail::Space(s.space))
                .collect(),
        }
    }

    /// The place of `what` on its rail, and how many stand there.
    pub(super) fn rail_place(&self, what: OnRail) -> Option<(usize, usize)> {
        let rail = self.rail_of(what);
        let at = rail.iter().position(|one| *one == what)?;
        Some((at, rail.len()))
    }

    /// The action that moves `what` to the place `to`, from 0.
    fn move_action(what: OnRail, to: usize) -> Box<dyn gpui::Action> {
        let place = to + 1;
        match what {
            OnRail::Account(index) => Box::new(actions::MoveAccount {
                account: index + 1,
                place,
            }),
            OnRail::Space(space) => Box::new(actions::MoveSpace {
                space: space.0,
                place,
            }),
        }
    }

    /// The action that moves `what` one step, for its menu; none at the end
    /// it would leave by.
    pub(super) fn step_action(&self, what: OnRail, forward: bool) -> Option<Box<dyn gpui::Action>> {
        let (at, len) = self.rail_place(what)?;
        step_to(at, len, forward).map(|to| Self::move_action(what, to))
    }

    /// Whether `what` can take one step back, and one on, along its rail.
    pub(super) fn steps(&self, what: OnRail) -> [bool; 2] {
        [false, true].map(|forward| self.step_action(what, forward).is_some())
    }

    /// Forgets the last drag once GPUI has ended it. Each frame starts so.
    pub(super) fn settle_rail_drag(&mut self, cx: &gpui::App) {
        if !cx.has_active_drag() && self.rails.dragged.is_some() {
            self.rails.dragged = None;
            self.rails.over = None;
            self.rails.drawn = None;
        }
    }

    /// Lets the rail in `frame` say whether the pointer is over it. `on` is
    /// one of the things on it, whichever: what a rail takes is of its kind.
    pub(super) fn rail_frame<E: InteractiveElement>(
        frame: E,
        on: OnRail,
        cx: &Context<'_, Self>,
    ) -> E {
        frame.on_drag_move(
            cx.listener(move |this, event: &DragMoveEvent<RailDrag>, _, cx| {
                let what = event.drag(cx).what;
                if !what.beside(on) {
                    return;
                }
                if this.rails.dragged != Some(what) {
                    this.rails.dragged = Some(what);
                    cx.notify();
                }
                this.rails.drawn = Some(event.bounds);
                if !event.bounds.contains(&event.event.position) && this.rails.over.take().is_some()
                {
                    cx.notify();
                }
            }),
        )
    }

    /// Lets `item`, which stands for `what` on its rail, be dragged along it
    /// and dropped on: its first half puts what is dropped before it, its
    /// other half after it. A line shows which. The rails' drags are for the
    /// pointer alone: the menu, the palette and the keys do the same.
    pub(super) fn rail_item(
        &self,
        item: Stateful<Div>,
        what: OnRail,
        title: String,
        cx: &Context<'_, Self>,
    ) -> Stateful<Div> {
        let tokens = self.tokens.clone();
        let title = SharedString::from(title);
        let line = self.lands_beside(what).map(|after| {
            let line = gpui::div()
                .absolute()
                .bg(self.tokens.accent)
                .debug_selector(|| "rail-drop".to_owned());
            match what {
                OnRail::Account(_) => line.top_0().bottom_0().w(scaled(2.5)).map(|d| {
                    if after {
                        d.right(scaled(-4.))
                    } else {
                        d.left(scaled(-4.))
                    }
                }),
                OnRail::Space(_) => {
                    line.left(scaled(6.))
                        .right(scaled(6.))
                        .h(scaled(2.5))
                        .map(|d| {
                            if after {
                                d.bottom(scaled(-2.))
                            } else {
                                d.top(scaled(-2.))
                            }
                        })
                }
            }
        });
        let carried = RailDrag {
            what,
            browsed: self.nav.account,
            title,
        };
        item.on_drag(carried, move |dragging, offset, _, cx| {
            let ghost = Ghost::new(dragging.title.clone(), tokens.clone(), offset);
            cx.new(|_| ghost)
        })
        .when(self.rails.dragged == Some(what), |d| {
            d.opacity(SOURCE_OPACITY)
        })
        .on_drag_move(
            cx.listener(move |this, event: &DragMoveEvent<RailDrag>, _, cx| {
                let at = event.event.position;
                let drawn = this.rails.drawn.is_none_or(|rail| rail.contains(&at));
                let same_rail = event.drag(cx).shares_rail(what, this.nav.account);
                if !same_rail || !drawn || !event.bounds.contains(&at) {
                    return;
                }
                let centre = event.bounds.center();
                let after = match what {
                    OnRail::Account(_) => at.x >= centre.x,
                    OnRail::Space(_) => at.y >= centre.y,
                };
                let over = Some(Over { what, after });
                if this.rails.over != over {
                    this.rails.over = over;
                    cx.notify();
                }
            }),
        )
        .children(line)
    }

    /// Where letting go of `what` now puts it, if that is another place.
    fn landing(&self, what: OnRail) -> Option<usize> {
        let over = self.rails.over?;
        let (from, len) = self.rail_place(what)?;
        let (at, _) = self.rail_place(over.what)?;
        drop_to(from, at + usize::from(over.after), len)
    }

    /// Whether the drag would land beside `what`, and then whether after it.
    fn lands_beside(&self, what: OnRail) -> Option<bool> {
        let over = self.rails.over.filter(|over| over.what == what)?;
        self.landing(self.rails.dragged?).map(|_| over.after)
    }

    /// Hears a drag along a rail let go of, over the whole window.
    pub(super) fn rail_root(root: Stateful<Div>, cx: &Context<'_, Self>) -> Stateful<Div> {
        root.on_drop(cx.listener(|this, dragging: &RailDrag, window, cx| {
            let same_rail = dragging.shares_rail(dragging.what, this.nav.account);
            if same_rail && let Some(to) = this.landing(dragging.what) {
                window.dispatch_action(Self::move_action(dragging.what, to), cx);
            }
            this.rails.dragged = None;
            this.rails.over = None;
            this.rails.drawn = None;
            cx.notify();
        }))
    }

    fn refuse_move(&mut self, why: impl Into<StatusLine>, cx: &mut Context<'_, Self>) {
        self.status = Some(why.into());
        cx.notify();
    }

    /// The space whose tab the navigator shows.
    fn shown_space(&self) -> Option<RoomKey> {
        match self.nav.tab {
            Tab::Space(space) => Some(space),
            Tab::Outside | Tab::Direct => None,
        }
    }

    /// `navigator::MoveSpaceUp` and `MoveSpaceDown`: moves the space shown
    /// one place, and stops at the ends.
    pub(super) fn step_space(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        let Some(space) = self.shown_space() else {
            self.refuse_move("Refused: show the space to move first", cx);
            return;
        };
        let place = self.rail_place(OnRail::Space(space));
        if let Some(to) = place.and_then(|(at, len)| step_to(at, len, step == Step::Next)) {
            self.arrange_space(space, to, cx);
        }
    }

    /// `navigator::MoveSpace`.
    pub(super) fn move_space(&mut self, action: &actions::MoveSpace, cx: &mut Context<'_, Self>) {
        let space = RoomKey(action.space);
        let Some((from, len)) = self.rail_place(OnRail::Space(space)) else {
            self.refuse_move("Refused: no such space on the rail", cx);
            return;
        };
        match action.place.checked_sub(1).filter(|to| *to < len) {
            Some(to) if to == from => {}
            Some(to) => self.arrange_space(space, to, cx),
            None => self.refuse_move("Refused: the rail has no such place", cx),
        }
    }

    /// Puts `space` of the browsed account at `to`, on the rail at once and
    /// through its account, which keeps it.
    fn arrange_space(&mut self, space: RoomKey, to: usize, cx: &mut Context<'_, Self>) {
        let index = self.nav.account;
        let Some(model) = self.accounts.get_mut(index).filter(|m| !m.removed) else {
            return;
        };
        let (done, answer) = oneshot::channel();
        // An account that stopped drops `done`, which the answer says.
        let _stopped = model
            .handle
            .command(Command::ArrangeSpace { space, to, done });
        if let Some(from) = model.strip.iter().position(|s| s.space == space) {
            let tab = model.strip.remove(from);
            model.strip.insert(to.min(model.strip.len()), tab);
        }
        model.space_moves += 1;
        self.status = None;
        self.data_revision += 1;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _gone = this.update(cx, |ws, cx| {
                if let Some(model) = ws.accounts.get_mut(index) {
                    model.space_moves = model.space_moves.saturating_sub(1);
                    // The actor's report came before its answer. With no move
                    // on its way it is the rail, also where one failed.
                    if model.space_moves == 0 {
                        model.strip = model.spaces.clone();
                    }
                }
                let why = match answer {
                    Ok(Ok(())) => None,
                    Ok(Err(why)) => Some(why.to_string()),
                    Err(_) => Some("the account has stopped".to_owned()),
                };
                if let Some(why) = why {
                    let said = format!("The order of the spaces was not saved: {why}");
                    ws.status = Some(StatusLine::failed(said));
                }
                ws.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// The space selected in the navigator's list, if it can be pinned.
    pub(super) fn pinnable(&self) -> Option<RoomKey> {
        let row = self.nav_selected().filter(|row| row.space)?;
        let on_rail = self.rail_place(OnRail::Space(row.room)).is_some();
        (!on_rail).then_some(row.room)
    }

    /// `navigator::PinSpace`: gives the space the action names, or the one
    /// selected in the tree, a tab on the space rail.
    pub(super) fn pin_space(&mut self, action: &actions::PinSpace, cx: &mut Context<'_, Self>) {
        let selected = || self.nav_selected().filter(|row| row.space).map(|r| r.room);
        let Some(space) = action.space.map(RoomKey).or_else(selected) else {
            self.refuse_move("Refused: select a space in the list first", cx);
            return;
        };
        if self.rail_place(OnRail::Space(space)).is_some() {
            self.refuse_move("Refused: that space is on the rail already", cx);
            return;
        }
        self.set_pinned(space, true, cx);
    }

    /// `navigator::UnpinSpace`: takes the space the action names, or the one
    /// shown, off the space rail.
    pub(super) fn unpin_space(&mut self, action: &actions::UnpinSpace, cx: &mut Context<'_, Self>) {
        let space = action.space.map(RoomKey).or_else(|| self.shown_space());
        let Some(space) = space.filter(|s| self.rail_place(OnRail::Space(*s)).is_some()) else {
            self.refuse_move("Refused: show the space to unpin first", cx);
            return;
        };
        self.set_pinned(space, false, cx);
    }

    /// Has the browsed account keep whether `space` has a tab. The rail
    /// changes with the account's report.
    fn set_pinned(&mut self, space: RoomKey, pinned: bool, cx: &mut Context<'_, Self>) {
        let index = self.nav.account;
        let Some(model) = self.accounts.get(index).filter(|m| !m.removed) else {
            return;
        };
        let (done, answer) = oneshot::channel();
        // An account that stopped drops `done`, which the answer says.
        let _stopped = model.handle.command(Command::PinSpace {
            space,
            pinned,
            done,
        });
        self.status = None;
        if !pinned {
            // It comes into a list as one row, not with all its rooms.
            self.navigator.fold_too(index, &[space]);
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _gone = this.update(cx, |ws, cx| {
                ws.status = match answer {
                    Ok(Ok(())) if pinned => return,
                    Ok(Ok(())) => {
                        let model = ws.accounts.get(index);
                        let outside = model.is_some_and(|m| m.outside_spaces.contains(&space));
                        let said = if outside {
                            "The space is among the rooms outside spaces now"
                        } else {
                            "The space is in the list of the space it belongs to"
                        };
                        Some(said.into())
                    }
                    Ok(Err(why)) => Some(StatusLine::failed(format!(
                        "The space rail was not saved: {why}"
                    ))),
                    Err(_) => Some(StatusLine::failed(
                        "The space rail was not saved: the account has stopped",
                    )),
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// `navigator::BrowseNthAccount`: browses the account at place `nth`,
    /// from 1, of the rail.
    pub(super) fn browse_nth_account(&mut self, nth: usize, cx: &mut Context<'_, Self>) {
        let live = self.live_accounts();
        let index = nth.checked_sub(1).and_then(|at| live.get(at)).copied();
        self.browse_account(index.unwrap_or(usize::MAX), cx);
    }

    /// `navigator::MoveAccountLeft` and `MoveAccountRight`: moves the browsed
    /// account one place, and stops at the ends.
    pub(super) fn step_browsed_account(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        let index = self.nav.account;
        let Some((at, len)) = self.rail_place(OnRail::Account(index)) else {
            self.refuse_move("Refused: there is no account to move", cx);
            return;
        };
        if let Some(to) = step_to(at, len, step == Step::Next) {
            self.arrange_account(index, to, cx);
        }
    }

    /// `navigator::MoveAccount`.
    pub(super) fn move_account(
        &mut self,
        action: &actions::MoveAccount,
        cx: &mut Context<'_, Self>,
    ) {
        let index = action.account.checked_sub(1);
        let place = index.and_then(|i| Some((i, self.rail_place(OnRail::Account(i))?)));
        let Some((index, (from, len))) = place else {
            self.refuse_move("Refused: no such account on the rail", cx);
            return;
        };
        match action.place.checked_sub(1).filter(|to| *to < len) {
            Some(to) if to == from => {}
            Some(to) => self.arrange_account(index, to, cx),
            None => self.refuse_move("Refused: the rail has no such place", cx),
        }
    }

    /// Puts account `index` at `to`, on the rail at once and in the profile's
    /// account list.
    fn arrange_account(&mut self, index: usize, to: usize, cx: &mut Context<'_, Self>) {
        let live = self.live_accounts();
        let numbered: Vec<(u64, u32)> = live
            .iter()
            .filter_map(|i| Some((*i as u64, self.accounts.get(*i)?.order)))
            .collect();
        let arranged = live
            .iter()
            .position(|i| *i == index)
            .and_then(|from| arrange_accounts(&numbered, from, to));
        let (Some(arranged), Some(&onto)) = (arranged, live.get(to)) else {
            self.refuse_move("Refused: the account cannot go there", cx);
            return;
        };
        for (model, at) in self.accounts.iter_mut().zip(0_u64..) {
            if let Some((_, order)) = arranged.iter().find(|(i, _)| *i == at) {
                model.order = *order;
            }
        }
        self.status = None;
        self.data_revision += 1;
        cx.notify();
        let acct_of = |i: usize| self.accounts.get(i).map(|m| m.acct);
        let (Some(manager), Some(acct), Some(onto)) = (manager(cx), acct_of(index), acct_of(onto))
        else {
            return;
        };
        self.rails.moves += 1;
        let before = self.rails.saving.take();
        self.rails.saving = Some(cx.spawn(async move |this, cx| {
            if let Some(before) = before {
                before.await;
            }
            let saved = manager.arrange_account(acct, onto).await;
            let _gone = this.update(cx, |ws, cx| {
                ws.rails.moves = ws.rails.moves.saturating_sub(1);
                let (ok, orders) = saved.unwrap_or_default();
                // The registry's order stands, once no newer move is on its
                // way to it.
                if ws.rails.moves == 0 {
                    for (acct, order) in orders {
                        let mut models = ws.accounts.iter_mut();
                        if let Some(model) = models.find(|m| !m.removed && m.acct == acct) {
                            model.order = order;
                        }
                    }
                }
                if !ok {
                    ws.status = Some(StatusLine::failed(
                        "The order of the accounts was not saved",
                    ));
                }
                ws.data_revision += 1;
                cx.notify();
            });
        }));
    }

    /// `navigator::ToggleAccountRail`: puts the account rail at the bottom of
    /// the navigator, or back at its top, in the profile's settings.
    pub(super) fn toggle_account_rail(&mut self, cx: &mut Context<'_, Self>) {
        let (rail, name) = match self.account_rail() {
            AccountRail::Top => (AccountRail::Bottom, "bottom"),
            AccountRail::Bottom => (AccountRail::Top, "top"),
        };
        let wanted = |style: &Navigator| style.account_rail == rail;
        self.write_nav_style(
            (ACCOUNT_RAIL, Value::from(name)),
            WriteScope::Profile,
            &wanted,
            cx,
        );
    }
}
