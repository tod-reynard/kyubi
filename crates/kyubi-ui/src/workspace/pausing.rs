// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Accounts that rest while their profile is connected
//! ([D594, D595](../../../../docs/architecture.md#decision-records);
//! [verification.md §146](../../../../docs/verification.md#146-when-an-account-is-connected)).
//!
//! The user pauses an account and connects it again, in its place: it keeps
//! its number, its panels and what they show. An account whose
//! `accounts.connection.start_mode` is `on-demand` rests until the user turns to it,
//! and pauses by itself once it was unused for as long as
//! `accounts.connection.idle_pause_minutes` says and a random time more.
//!
//! This file tells what happened and when: which act moved the focus, how
//! long an account was unused, whether something of it is under way. What
//! follows from that is the core's (`kyubi_core::connect_when`), and
//! `kyubi_matrix::account::restart` carries it out. An act that could be
//! something else than the user turning to an account connects nothing.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Context, FutureExt as _, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    div,
};
use kyubi_core::account_state::AccountState;
use kyubi_core::connect_when::{self, Cause, IdleFacts, IdleStep, StartMode};
use kyubi_core::layout::{PanelId, Region};
use kyubi_core::profiles::Phase;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::storage::StoreError;
use kyubi_matrix::storage::keys::random_seed;
use kyubi_settings::groups;
use kyubi_settings::store::{Context as Scope, Place, Settings};
use tokio::sync::oneshot;

use super::account_page::actions as account;
use super::reroute::For;
use super::{PanelKind, Workspace};
use crate::settings::SettingsGlobal;
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled, spaced};
use crate::views::ViewKind;
use crate::waking::{Asked, Look, after_waking};

/// The setting that says when an account connects.
const START_MODE: &str = "accounts.connection.start_mode";

/// How soon a pause must be asked for again to be done although something
/// waits to be sent.
const ASKED_FOR: Duration = Duration::from_secs(30);

/// How long an account may take to say what waits to be sent. One that says
/// nothing, such as one that is only starting, sends nothing either.
const COUNTING: Duration = Duration::from_secs(2);

/// What the window knows of accounts that rest, or may.
#[derive(Default)]
pub(super) struct Rests {
    /// The accounts the user paused.
    by_hand: HashSet<usize>,
    /// When each account was last used.
    uses: HashMap<usize, Use>,
    /// When each account is looked at again.
    looks: HashMap<usize, Look>,
    /// The accounts whose last pause or connection could not be written to
    /// the registry.
    unsaved: HashSet<usize>,
    /// The account one of whose panels has the focus, in a window the user
    /// is in.
    focused: Option<usize>,
    /// Whether the user is in the window.
    window_active: bool,
    /// Whether the focus moves for a notification just now.
    notified: bool,
    /// Whether the profile is being disconnected.
    left: bool,
    /// The account whose pause was held back because something waits to be
    /// sent, and when.
    warned: Option<(usize, Instant)>,
    /// Counts that are out, for the idle signal.
    counting: usize,
    /// What times are counted from.
    began: Option<Instant>,
    /// What the account manager was asked for, which no view test has.
    #[cfg(test)]
    pub(super) asked: Vec<(usize, For)>,
    /// What the random waits are drawn from.
    pub(super) draw: Draw,
}

/// Draws the seed of a random wait: from the system's random numbers, and in
/// a test from where it says.
pub(super) struct Draw(pub(super) fn() -> Result<u64, StoreError>);

impl Default for Draw {
    fn default() -> Self {
        Self(random_seed)
    }
}

/// The last use of an account.
#[derive(Clone, Copy)]
struct Use {
    /// When, in the milliseconds of [`Workspace::now_ms`].
    last: u64,
    /// What draws the time it may stay unused, kept until its next use.
    seed: u64,
}

/// Where the focus was before an edit of the layout.
pub(super) struct FocusWas {
    panel: PanelId,
    account: Option<usize>,
    /// The panels there were.
    panels: Vec<PanelId>,
}

impl Rests {
    /// Counts that are out.
    pub(super) const fn pending(&self) -> usize {
        self.counting
    }

    /// Account `index` was listed: `enabled` is false where the user paused
    /// it, and `unsaved` says that the registry does not know of it.
    pub(super) fn listed(&mut self, index: usize, enabled: bool, unsaved: bool) {
        if enabled {
            self.by_hand.remove(&index);
        } else {
            self.by_hand.insert(index);
        }
        if unsaved {
            self.unsaved.insert(index);
        } else {
            self.unsaved.remove(&index);
        }
    }

    /// Whether the user paused account `index`.
    pub(super) fn by_hand(&self, index: usize) -> bool {
        self.by_hand.contains(&index)
    }

    /// The window came to the front, or another one did.
    pub(super) const fn window_is(&mut self, active: bool) {
        self.window_active = active;
    }

    /// Whether the window is the one the user is in.
    pub(super) const fn is_active(&self) -> bool {
        self.window_active
    }

    /// The profile is being disconnected: nothing connects any more.
    pub(super) fn leave(&mut self) {
        self.left = true;
        self.looks.clear();
    }

    /// Whether the account's profile is connected.
    const fn phase(&self) -> Phase {
        if self.left {
            Phase::Stopping
        } else {
            Phase::Active
        }
    }

    /// Account `index` left the window.
    pub(super) fn forget_account(&mut self, index: usize) {
        self.by_hand.remove(&index);
        self.unsaved.remove(&index);
        self.uses.remove(&index);
        self.looks.remove(&index);
        self.focused.take_if(|focused| *focused == index);
        self.warned.take_if(|(warned, _)| *warned == index);
    }
}

/// When account `acct` connects, as `settings` have it now. A value that
/// cannot be read, or that only stands in for one that cannot, is not known,
/// and the account then rests (D595).
#[must_use]
pub fn start_mode(settings: &Settings, acct: &str) -> StartMode {
    let scope = Scope::Account {
        account: acct,
        place: Place::Account,
    };
    let read = settings.stack(&scope).and_then(|stack| {
        let mode = stack.group::<groups::Accounts>()?.start_mode;
        Ok((mode, stack.inspect(START_MODE)?.stands_in()))
    });
    match read {
        Ok((groups::StartMode::Auto, false)) => StartMode::Auto,
        Ok((groups::StartMode::Paused, false)) => StartMode::Paused,
        Ok((groups::StartMode::OnDemand, false)) => StartMode::OnDemand,
        Ok((_, true)) | Err(_) => StartMode::Unread,
    }
}

/// What the status line says of a pause held back by `waiting` messages,
/// edits, reactions and deletions that were not sent, or by something that is
/// being sent.
fn held_back(waiting: usize) -> SharedString {
    let what = match waiting {
        0 => "the account is still sending something, which would be cut off".to_owned(),
        1 => "1 message or change to one waits to be sent. It is kept, and sent once you \
              connect the account"
            .to_owned(),
        n => format!(
            "{n} messages or changes to them wait to be sent. They are kept, and sent once you \
             connect the account"
        ),
    };
    format!("Refused: {what}. Pause it again to do so all the same").into()
}

impl Workspace {
    /// The time as an account's last use is counted: milliseconds of a clock
    /// that never goes back.
    fn now_ms(&mut self, cx: &Context<'_, Self>) -> u64 {
        let now = cx.background_executor().now();
        let began = *self.rests.began.get_or_insert(now);
        u64::try_from(now.saturating_duration_since(began).as_millis()).unwrap_or(u64::MAX)
    }

    /// When account `index` connects, and after how many unused minutes it
    /// pauses.
    fn rest_settings(&self, index: usize, cx: &gpui::App) -> (StartMode, Option<u32>) {
        let (Some(model), Some(settings)) =
            (self.accounts.get(index), cx.try_global::<SettingsGlobal>())
        else {
            return (StartMode::Auto, None);
        };
        let acct = model.acct.to_string();
        let scope = Scope::Account {
            account: &acct,
            place: Place::Account,
        };
        let limit = settings
            .0
            .stack(&scope)
            .and_then(|stack| stack.group::<groups::Accounts>())
            .ok()
            .map(|accounts| accounts.idle_pause_minutes);
        (start_mode(&settings.0, &acct), limit)
    }

    /// Whether account `index` rests: nothing of it is connected until the
    /// user connects it or turns to it.
    pub(super) fn rests(&self, index: usize) -> bool {
        self.accounts
            .get(index)
            .is_some_and(|a| !a.removed && a.state == AccountState::Paused)
    }

    /// `account::Pause`.
    pub(super) fn pause_meant(&mut self, number: Option<usize>, cx: &mut Context<'_, Self>) {
        if let Err(why) = self
            .account_meant(number)
            .and_then(|i| self.ask_pause(i, cx))
        {
            self.status = Some(why.into());
        }
        cx.notify();
    }

    /// `account::Resume`.
    pub(super) fn connect_meant(&mut self, number: Option<usize>, cx: &mut Context<'_, Self>) {
        let done = self.account_meant(number).and_then(|index| {
            if self.connects(index, Cause::Connect, cx) {
                self.connect_resting(index, For::Connect, cx)
            } else {
                Err("Refused: the account is not paused".into())
            }
        });
        if let Err(why) = done {
            self.status = Some(why.into());
        }
        cx.notify();
    }

    /// Whether `cause` connects account `index` (CW-3).
    fn connects(&self, index: usize, cause: Cause, cx: &gpui::App) -> bool {
        let Some(model) = self.accounts.get(index).filter(|a| !a.removed) else {
            return false;
        };
        let (mode, _) = self.rest_settings(index, cx);
        let enabled = !self.rests.by_hand(index);
        connect_when::connects(self.rests.phase(), model.state, enabled, mode, cause)
    }

    /// The user may have turned to account `index`: `cause` says how. One
    /// that rests until then is connected.
    pub(super) fn turned_to(&mut self, index: usize, cause: Cause, cx: &mut Context<'_, Self>) {
        if self.connects(index, cause, cx)
            && let Err(why) = self.connect_resting(index, For::TurnedTo, cx)
        {
            self.status = Some(why.into());
            cx.notify();
        }
    }

    /// Connects account `index`, which rests.
    fn connect_resting(
        &mut self,
        index: usize,
        why: For,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), SharedString> {
        self.note_use(index, cx);
        self.replace_actor(index, why, cx)
    }

    /// Asks whether account `index` may be paused at once: not while
    /// something of it waits to be sent, unless the user asks again.
    fn ask_pause(&mut self, index: usize, cx: &mut Context<'_, Self>) -> Result<(), SharedString> {
        let Some(model) = self.accounts.get(index) else {
            return Err("Refused: no such account".into());
        };
        if !self.can_pause(index) {
            return Err("Refused: you have paused this account already".into());
        }
        if self.account_changes(index) {
            return Err("Refused: another change to this account is not finished".into());
        }
        let now = cx.background_executor().now();
        let again = self
            .rests
            .warned
            .take()
            .is_some_and(|(warned, at)| warned == index && now - at <= ASKED_FOR);
        // Only an account that runs can say what waits, or is cut off.
        let runs = matches!(
            model.state,
            AccountState::Syncing | AccountState::Offline | AccountState::Error
        );
        if again || !runs {
            return self.replace_actor(index, For::Pause, cx);
        }
        if model.handle.busy() > 0 || self.tasks.go_on_at(index) {
            self.rests.warned = Some((index, now));
            return Err(held_back(0));
        }
        self.count_waiting(index, cx, move |this, waiting, cx| {
            // The user's word stands over an account that says nothing.
            let waiting = waiting.unwrap_or(0);
            if waiting > 0 {
                this.rests.warned = Some((index, cx.background_executor().now()));
                this.status = Some(held_back(waiting).into());
            } else if let Err(why) = this.replace_actor(index, For::Pause, cx) {
                this.status = Some(why.into());
            }
        });
        Ok(())
    }

    /// Asks account `index` how many of its messages wait to be sent, and
    /// gives `then` the answer; none where it did not come in time.
    fn count_waiting(
        &mut self,
        index: usize,
        cx: &mut Context<'_, Self>,
        then: impl FnOnce(&mut Self, Option<usize>, &mut Context<'_, Self>) + 'static,
    ) {
        let (done, counted) = oneshot::channel();
        if let Some(model) = self.accounts.get(index) {
            let _sent = model.handle.command(Command::CountWaiting { done });
        }
        self.rests.counting += 1;
        let run = self.reroutes.run_of(index);
        let counted = counted.with_timeout(COUNTING, cx.background_executor());
        cx.spawn(async move |this, cx| {
            // An account whose actor has ended sends nothing.
            let waiting = counted.await.ok().map(|n| n.unwrap_or(0));
            let _gone = this.update(cx, |this, cx| {
                this.rests.counting -= 1;
                // Another actor has taken its place, or is about to: this
                // was asked of the one before.
                if this.reroutes.run_of(index) == run && !this.account_changes(index) {
                    then(this, waiting, cx);
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// Notes that account `index` is used now, and draws anew how long it
    /// may stay unused. Without a seed it is not paused by itself.
    fn note_use(&mut self, index: usize, cx: &Context<'_, Self>) {
        let last = self.now_ms(cx);
        match (self.rests.draw.0)() {
            Ok(seed) => self.rests.uses.insert(index, Use { last, seed }),
            Err(_) => self.rests.uses.remove(&index),
        };
    }

    /// Looks at which account's panel has the focus now, in a window the
    /// user is in: the time of the one that lost it begins to run.
    pub(super) fn follow_focus(&mut self, cx: &mut Context<'_, Self>) {
        let focused = (self.rests.window_active && self.shown)
            .then(|| self.panel_account(self.layout.focused_panel()))
            .flatten();
        let before = std::mem::replace(&mut self.rests.focused, focused);
        if before == focused {
            return;
        }
        for index in [before, focused].into_iter().flatten() {
            self.note_use(index, cx);
            self.look_whether_unused(index, cx);
        }
    }

    /// Looks at every account's use again: a setting changed.
    pub(super) fn look_at_uses(&mut self, cx: &mut Context<'_, Self>) {
        for index in self.live_accounts() {
            self.look_whether_unused(index, cx);
        }
    }

    /// Asks the core whether account `index` was unused for long enough to
    /// pause, or when to look again (CW-6).
    ///
    /// After the computer slept the times of several accounts are over at
    /// once: each then waits a time of its own first, as its sync does
    /// (D107), whatever asks for the look.
    pub(super) fn look_whether_unused(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let now = cx.background_executor().now();
        match self.rests.looks.get(&index).map(|look| look.asked(now)) {
            Some(Asked::Waits) => return,
            Some(Asked::HeldUp) => {
                if let Ok(seed) = (self.rests.draw.0)() {
                    return self.look_in(index, after_waking(seed), true, cx);
                }
            }
            Some(Asked::Now) | None => {}
        }
        self.rests.looks.remove(&index);
        match self.idle_step(index, false, cx) {
            IdleStep::Never => {}
            IdleStep::LookIn(ms) => self.look_in(index, Duration::from_millis(ms), false, cx),
            // What waits to be sent is asked last, since the account has to
            // be asked for it.
            IdleStep::Pause => self.count_waiting(index, cx, move |this, waiting, cx| {
                match this.idle_step(index, waiting != Some(0), cx) {
                    IdleStep::Never => {}
                    IdleStep::LookIn(ms) => {
                        this.look_in(index, Duration::from_millis(ms), false, cx);
                    }
                    IdleStep::Pause => {
                        if this.replace_actor(index, For::PauseUnused, cx).is_err() {
                            let wait = Duration::from_millis(connect_when::BUSY_LOOK_MS);
                            this.look_in(index, wait, false, cx);
                        }
                    }
                }
            }),
        }
    }

    /// The core's answer for account `index` as it is now.
    fn idle_step(&mut self, index: usize, sends: bool, cx: &Context<'_, Self>) -> IdleStep {
        let now = self.now_ms(cx);
        let (mode, limit_minutes) = self.rest_settings(index, cx);
        let Some(model) = self.accounts.get(index).filter(|a| !a.removed) else {
            return IdleStep::Never;
        };
        let (state, handle, acct) = (model.state, Arc::clone(&model.handle), model.acct);
        if self.rests.left {
            return IdleStep::Never;
        }
        if !self.rests.uses.contains_key(&index) {
            self.note_use(index, cx);
        }
        let Some(&Use { last, seed }) = self.rests.uses.get(&index) else {
            return IdleStep::Never;
        };
        let busy = sends
            || handle.busy() > 0
            || self.tasks.go_on_at(index)
            || self.account_changes(index)
            || self.recoveries.get(&index) == Some(&"recovering")
            || self.verification.under_way(index)
            || self.has_room_text(acct);
        connect_when::idle(IdleFacts {
            state,
            mode,
            limit_minutes,
            last_use: last,
            seed,
            now,
            focused: self.rests.focused == Some(index),
            busy,
        })
    }

    /// Looks at account `index` again after `wait`. `woke` says that the
    /// wait is the one after a sleep.
    fn look_in(&mut self, index: usize, wait: Duration, woke: bool, cx: &mut Context<'_, Self>) {
        let due = cx.background_executor().now() + wait;
        let timer = cx.background_executor().timer(wait);
        let task = cx.spawn(async move |this, cx| {
            timer.await;
            let _gone = this.update(cx, |this, cx| this.look_whether_unused(index, cx));
        });
        self.rests.looks.insert(index, Look::new(due, woke, task));
    }

    /// Where the focus is before an edit.
    pub(super) fn focus_was(&self) -> FocusWas {
        let panel = self.layout.focused_panel();
        FocusWas {
            panel,
            account: self.own_account(panel),
            panels: self.layout.panels(),
        }
    }

    /// The account whose own panel `panel` is. The navigator lists the
    /// rooms of an account and is a panel of none.
    fn own_account(&self, panel: PanelId) -> Option<usize> {
        match self.panel_kind(panel) {
            PanelKind::View(ViewKind::Navigator) => None,
            _ => self.panel_account(panel),
        }
    }

    /// The layout was edited, and the focus `was` elsewhere before: it may
    /// be that the user turned to an account.
    pub(super) fn focus_went(&mut self, was: &FocusWas, cx: &mut Context<'_, Self>) {
        self.follow_focus(cx);
        let panel = self.layout.focused_panel();
        let account = self.own_account(panel);
        if (panel, account) == (was.panel, was.account) {
            return;
        }
        let Some(account) = account else {
            return;
        };
        let cause = if self.rests.notified {
            Cause::Notification
        } else if panel == was.panel || !was.panels.contains(&panel) {
            Cause::PanelOpened
        } else if self.is_out_of_sight(was.panel) {
            Cause::FocusFell
        } else {
            Cause::FocusMoved
        };
        self.turned_to(account, cause, cx);
    }

    /// Whether `panel` was closed, or went with its dock.
    fn is_out_of_sight(&self, panel: PanelId) -> bool {
        let region = self
            .layout
            .group_of(panel)
            .and_then(|group| self.layout.region_of(group));
        match region {
            None => true,
            Some(Region::Centre) => false,
            Some(dock) => !self.dock_is_drawn(dock),
        }
    }

    /// Runs `open`, which opens what a notification names: that is not the
    /// user turning to an account.
    pub(super) fn for_a_notification(&mut self, open: impl FnOnce(&mut Self)) {
        self.rests.notified = true;
        open(self);
        self.rests.notified = false;
    }

    /// The strip over a panel of an account that rests: that it does, and
    /// the way out.
    pub(super) fn render_rests(&self, panel: PanelId, view: &str) -> Option<AnyElement> {
        let account = self.own_account(panel).filter(|i| self.rests(*i))?;
        let t = &self.tokens;
        let p = panel.raw();
        let base = format!("kyubi.panel.{view}.{p}.paused");
        let text =
            "This account is paused: nothing is fetched, sent or loaded until you connect it.";
        let connect = account::Resume {
            account: Some(account + 1),
        };
        Some(
            div()
                .flex_none()
                .m(scaled(6.))
                .px(scaled(11.))
                .py(spaced(6.))
                .rounded(RADIUS_CONTROL)
                .border(OUTLINE)
                .border_color(t.divider)
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(scaled(8.))
                .child(
                    div()
                        .id(SharedString::from(format!("paused-{p}")))
                        .role(Role::Status)
                        .aria_label(text)
                        .accessibility_id(base.clone())
                        .flex_1()
                        .min_w(scaled(180.))
                        .text_size(scaled(12.))
                        .child(text),
                )
                .child(self.text_button(
                    p,
                    format!("{base}.connect"),
                    "Connect",
                    true,
                    Box::new(connect),
                ))
                .into_any_element(),
        )
    }

    /// The window came to the front or left it.
    pub(super) fn window_activity(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        self.rests.window_is(window.is_window_active());
        self.follow_focus(cx);
    }

    /// Whether account `index` can be paused: it is there, and the user has
    /// not paused it already, or that could not be saved and may be now.
    pub(super) fn can_pause(&self, index: usize) -> bool {
        self.accounts.get(index).is_some_and(|a| !a.removed)
            && (!self.rests.by_hand(index) || self.rests.unsaved.contains(&index))
    }

    /// What the page of account `index` says of it while it rests: why, and
    /// what ends it. Also what the next start will not know of.
    pub(super) fn rest_words(&self, index: usize, cx: &gpui::App) -> Option<&'static str> {
        if !self.rests(index) {
            return self.rests.unsaved.contains(&index).then_some(
                "You connected this account, but that could not be saved: it is paused again \
                 when Kyubi starts next.",
            );
        }
        let words = match self.rest_settings(index, cx).0 {
            _ if self.rests.by_hand(index) && self.rests.unsaved.contains(&index) => {
                "You paused this account, but that could not be saved: the next start of Kyubi \
                 does not know of it. Pause it again to save it."
            }
            _ if self.rests.by_hand(index) => {
                "You paused this account. Nothing is fetched or sent for it, and it does not \
                 notify, until you connect it."
            }
            StartMode::OnDemand => {
                "This account rests: it connects when you open or select something of it."
            }
            StartMode::Unread => {
                "This account rests because its settings can't be read, so Kyubi doesn't know \
                 whether it may connect."
            }
            StartMode::Paused | StartMode::Auto => {
                "This account rests: its settings leave it paused until you connect it."
            }
        };
        Some(words)
    }
}
