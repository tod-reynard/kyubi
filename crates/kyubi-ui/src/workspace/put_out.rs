// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Being removed from a room, or banned from it, as the user hears of it
//! ([D438](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, The inbox](../../../../docs/ui-and-keyboard.md#the-inbox);
//! [verification.md §110](../../../../docs/verification.md#110-the-inbox)):
//! a message of the inbox that counts as a mention, a desktop notification,
//! and in the room's panel a bar in place of the message field, each with
//! who did it and why.
//!
//! Each account keeps its list (`kyubi_matrix::account::put_out`), whose
//! rules are the core's; [`AccountModel::out`](crate::accounts::AccountModel)
//! mirrors it. A room the account is out of has left the room lists, so its
//! name and avatar come from the list, too. An entry counts as seen once
//! its panel has the focus in the active window, or by the inbox's "Mark
//! read"; neither sends anything.

use std::collections::{HashMap, HashSet};

use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, Role,
    SharedString, StatefulInteractiveElement as _, Styled, Window, div,
};
use kyubi_core::inbox::removal::{How, notice, rejoins};
use kyubi_core::room_list::Membership as CoreMembership;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::knocking::Place as KnockPlace;
use kyubi_matrix::account::membership::{MembershipChange, MembershipError, membership_reply};
use kyubi_matrix::account::notify::NotifyFacts;
use kyubi_matrix::account::put_out::OutOf;
use kyubi_matrix::account::rows::{Membership, RoomKey};

use super::knocking::{From, Wish};
use super::membership::actions::JoinAgain;
use super::people::{self, Naming};
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::{PanelKind, Workspace, id_draw, labels};
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled, spaced};

/// A room as one account sees it.
type Place = (usize, RoomKey);

/// What the window keeps of rooms its accounts were put out of, beside the
/// accounts' lists.
#[derive(Default)]
pub(super) struct PutOutUi {
    /// The rooms an account is on its way back to.
    rejoining: HashSet<Place>,
    /// The entries the user has seen, by their event, until the account's
    /// list says so.
    told: HashMap<Place, u64>,
}

impl PutOutUi {
    /// Requests sent and not answered, for the idle signal.
    pub(super) fn pending(&self) -> usize {
        self.rejoining.len()
    }

    /// Forgets the removed account `account`.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.told.retain(|(of, _), _| *of != account);
        self.rejoining.retain(|(of, _)| *of != account);
    }
}

/// The view model of the bar. Of who did it and why it says only that they
/// are there.
#[derive(Debug)]
pub struct PutOutSnap {
    /// `removed`, `banned` or `ended`.
    pub how: &'static str,
    /// Whether the ban was lifted since.
    pub lifted: bool,
    /// Whether it names who did it.
    pub by: bool,
    /// How many characters of the reason are shown.
    pub reason_chars: usize,
    /// Whether it offers to join again.
    pub rejoins: bool,
    /// Whether that is out.
    pub rejoining: bool,
}

/// What it is called that the account is out of.
const fn place_word(out: &OutOf) -> &'static str {
    if out.room.space { "space" } else { "room" }
}

/// The reason, as every text gives it: quoted, since somebody else wrote it.
fn why(out: &OutOf) -> String {
    match &out.reason {
        Some(reason) => format!(
            "\u{201c}{}{}\u{201d}",
            people::plain_name(&reason.text),
            if reason.cut { "\u{2026}" } else { "" }
        ),
        None if out.by.is_some() => "no reason was given".to_owned(),
        None => "your homeserver does not say why".to_owned(),
    }
}

/// What was done, after the name of who did it, or as a whole sentence where
/// nobody is named.
fn what(out: &OutOf) -> String {
    let place = place_word(out);
    match (out.removal.how, out.by.is_some()) {
        (How::Removed, true) => format!("removed you from this {place}"),
        (How::Banned, true) => format!("banned you from this {place}"),
        (How::Banned, false) => format!("You were banned from this {place}"),
        (How::Removed | How::Ended, _) => format!("You are no longer in this {place}"),
    }
}

/// What a message of the inbox and a notification say after the name of who
/// did it.
pub(super) fn row_words(out: &OutOf) -> String {
    let lifted = if out.removal.lifted && out.removal.how == How::Banned {
        ". The ban was lifted since"
    } else {
        ""
    };
    format!("{}: {}{lifted}", what(out), why(out))
}

/// What the button that asks to join says: "again" only of a room the
/// account was in.
pub(super) const fn join_words(out: &OutOf) -> &'static str {
    if out.quiet { "Join" } else { "Join again" }
}

/// The bar's second line.
fn second_line(out: &OutOf) -> String {
    let mut line = match &out.reason {
        // One that ends a sentence itself needs no second full stop.
        Some(reason) if reason.cut || reason.text.ends_with(['.', '!', '?']) => {
            format!("Reason: {}", why(out))
        }
        Some(_) => format!("Reason: {}.", why(out)),
        None if out.by.is_some() => "No reason was given.".to_owned(),
        None => "Your homeserver does not say why.".to_owned(),
    };
    if out.removal.how == How::Banned {
        line.push_str(match (out.removal.lifted, out.quiet) {
            (true, false) => " The ban was lifted since, so you can join again.",
            (true, true) => " The ban was lifted since, so you can ask to join.",
            (false, false) => " You can't join again until the ban is lifted.",
            (false, true) => " You can't join until the ban is lifted.",
        });
    }
    line
}

pub(super) const fn core_membership(membership: Membership) -> CoreMembership {
    match membership {
        Membership::Joined => CoreMembership::Joined,
        Membership::Invited => CoreMembership::Invited,
        Membership::Knocked => CoreMembership::Knocked,
        Membership::Left => CoreMembership::Left,
        Membership::Banned => CoreMembership::Banned,
    }
}

impl Workspace {
    /// What the account was told of being put out of `room`, while it is out
    /// of it (IB-28).
    pub(super) fn put_out_of(&self, account: usize, room: RoomKey) -> Option<&OutOf> {
        let model = self.accounts.get(account)?;
        let at = model.out.iter().position(|out| out.room.room == room)?;
        let listed = model.rooms.iter().find(|entry| entry.room == room);
        let removals: Vec<_> = model.out.iter().map(|out| out.removal).collect();
        let membership = listed.map(|entry| core_membership(entry.membership));
        notice(removals.get(at..)?, room.0, membership)
            .and_then(|further| model.out.get(at.checked_add(further)?))
    }

    /// The room `panel` shows, or whose thread it shows, where the account
    /// is out of it.
    fn put_out_in(&self, panel: kyubi_core::layout::PanelId) -> Option<&OutOf> {
        match self.panel_kind(panel) {
            PanelKind::Timeline(account, room) | PanelKind::Thread(account, room, _) => {
                self.put_out_of(account, room)
            }
            _ => None,
        }
    }

    /// Whether `panel` shows a room the account is out of, so that nothing
    /// can be written there.
    pub(super) fn is_out_of(&self, panel: kyubi_core::layout::PanelId) -> bool {
        self.put_out_in(panel).is_some()
    }

    /// An account's list, whole, as it is now.
    pub(super) fn put_out_told(
        &mut self,
        account: usize,
        list: Vec<OutOf>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(model) = self.accounts.get_mut(account) else {
            return;
        };
        let before = std::mem::replace(&mut model.out, list);
        self.put_out.told.retain(|(of, room), event| {
            *of != account
                || model.out.iter().any(|out| {
                    out.room.room == *room && out.removal.event == *event && !out.removal.seen
                })
        });
        // What the user saw while the account was paused, or since it wrote
        // this list, it is told again.
        let mut again = Vec::new();
        for out in &mut model.out {
            let room = out.room.room;
            if self.put_out.told.contains_key(&(account, room)) {
                out.removal.seen = true;
                again.push(room);
            }
        }
        if !again.is_empty() {
            let _paused = model.handle.command(Command::PutOutSeen(again));
        }
        self.inbox_put_out(account, &before);
        self.data_revision += 1;
        cx.notify();
    }

    /// An account asks for a desktop notification of what its list has first
    /// for a room.
    pub(super) fn put_out_notifies(
        &mut self,
        account: usize,
        mut facts: NotifyFacts,
        cx: &mut Context<'_, Self>,
    ) {
        let said = self.accounts.get(account).and_then(|model| {
            let mut list = model.out.iter();
            let out = list.find(|out| out.event == facts.event)?;
            Some(row_words(out))
        });
        // The list comes first, so an entry it does not have is gone again.
        let Some(said) = said else { return };
        facts.body = said;
        self.post_notification(account, &facts, cx);
    }

    /// Counts the entries of `rooms` as seen, and tells `account`. An account
    /// that is paused keeps the list it has, and is told once it runs again
    /// ([`Self::put_out_told`]).
    pub(super) fn see_put_out(
        &mut self,
        account: usize,
        rooms: &[RoomKey],
        cx: &mut Context<'_, Self>,
    ) {
        let Some(model) = self.accounts.get_mut(account).filter(|m| !m.removed) else {
            return;
        };
        let before = model.out.clone();
        let mut unseen = Vec::new();
        for out in &mut model.out {
            let room = out.room.room;
            if rooms.contains(&room) && !out.removal.seen {
                out.removal.seen = true;
                self.put_out.told.insert((account, room), out.removal.event);
                unseen.push(room);
            }
        }
        if unseen.is_empty() {
            return;
        }
        let _paused = model.handle.command(Command::PutOutSeen(unseen));
        self.inbox_put_out(account, &before);
        self.data_revision += 1;
        cx.notify();
    }

    /// Counts what the focused panel says of being put out as seen, while
    /// the window is the active one.
    pub(super) fn see_focused_put_out(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        if !window.is_window_active() {
            return;
        }
        let panel = self.layout.focused_panel();
        if let PanelKind::Timeline(account, room) | PanelKind::Thread(account, room, _) =
            self.panel_kind(panel)
            && let Some(out) = self.put_out_of(account, room)
            && !out.removal.seen
        {
            self.see_put_out(account, &[room], cx);
        }
    }

    /// The room `room::JoinAgain` is about: the focused panel's, or that of
    /// the inbox's selected row, where the account can join it again.
    fn rejoin_target(&self) -> Option<Place> {
        let panel = self.layout.focused_panel();
        let at = match self.panel_kind(panel) {
            PanelKind::Timeline(account, room) | PanelKind::Thread(account, room, _) => {
                (account, room)
            }
            PanelKind::View(crate::views::ViewKind::Notifications) => self.inbox_line()?.place()?,
            _ => return None,
        };
        let out = self.put_out_of(at.0, at.1)?;
        rejoins(&out.removal).then_some(at)
    }

    /// Whether `room::JoinAgain` would do something now.
    pub(super) fn can_rejoin(&self) -> bool {
        self.rejoin_target()
            .is_some_and(|at| !self.put_out.rejoining.contains(&at))
    }

    /// `room::JoinAgain`: joins the room the account was put out of, through
    /// that account. Where the homeserver does not let it in, it may be a
    /// room that takes requests to join (D740).
    pub(super) fn join_again(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        cx.notify();
        let Some(at) = self.rejoin_target() else {
            self.status = Some(StatusLine::refused(
                "Refused: go to a room you were removed from, which you are not banned from",
            ));
            return;
        };
        let (account, room) = at;
        if self.put_out.rejoining.contains(&at) {
            self.status = Some(StatusLine::refused(
                "Refused: the homeserver has not answered yet",
            ));
            return;
        }
        let (done, answer) = membership_reply();
        let command = Command::Rejoin { room, done };
        if self
            .accounts
            .get(account)
            .is_none_or(|model| model.handle.command(command).is_err())
        {
            self.status = Some(StatusLine::refused("Refused: the account is not connected"));
            return;
        }
        self.status = None;
        self.notice = None;
        self.put_out.rejoining.insert(at);
        self.data_revision += 1;
        let panel = self.layout.focused_panel();
        let stand = self.stand(panel, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.in_place(cx, |this, window, cx| {
                this.put_out.rejoining.remove(&at);
                match outcome {
                    Ok(Ok(MembershipChange::Joined { space: true })) => {
                        this.notice = Some("Joined the space".into());
                    }
                    Ok(Ok(_)) => this.notice = Some("Joined the room".into()),
                    Ok(Err(MembershipError::NotAllowed)) => {
                        let wish = Wish {
                            panel: panel.raw(),
                            account,
                            place: KnockPlace::Room(room),
                            join_refused: true,
                            reason: String::new(),
                            from: From::Panel(Box::new(stand)),
                        };
                        this.ask_to_knock(wish, window, cx);
                    }
                    Ok(Err(error)) => {
                        this.status = Some(StatusLine::failed(not_joined(error)));
                    }
                    Err(_stopped) => {
                        this.status = Some(StatusLine::failed("The account is not connected"));
                    }
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// The bar's view model, for the snapshot of the room's panel.
    pub(super) fn put_out_snap(&self, account: usize, room: RoomKey) -> Option<PutOutSnap> {
        let out = self.put_out_of(account, room)?;
        Some(PutOutSnap {
            how: match out.removal.how {
                How::Removed => "removed",
                How::Banned => "banned",
                How::Ended => "ended",
            },
            lifted: out.removal.lifted,
            by: out.by.is_some(),
            reason_chars: out.reason.as_ref().map_or(0, |r| r.text.chars().count()),
            rejoins: rejoins(&out.removal),
            rejoining: self.put_out.rejoining.contains(&(account, room)),
        })
    }

    /// The bar in place of the message field of `panel`, where its account
    /// is out of the room. `view` names the panel's kind in the
    /// accessibility IDs.
    pub(super) fn render_put_out(
        &self,
        view: &str,
        panel: kyubi_core::layout::PanelId,
    ) -> Option<AnyElement> {
        let out = self.put_out_in(panel)?;
        let (PanelKind::Timeline(account, room) | PanelKind::Thread(account, room, _)) =
            self.panel_kind(panel)
        else {
            return None;
        };
        let p = panel.raw();
        let t = &self.tokens;
        let model = self.accounts.get(account)?;
        let mut first = Naming::default();
        let mut said = String::new();
        if let Some(by) = &out.by {
            first.name_and_id(by);
            first.say(" ");
            said = format!("{} ", people::label_of(by));
        }
        let what = what(out);
        first.say(&what);
        said.push_str(&what);
        if let Some(when) = labels::lately(out.removal.at) {
            let when = format!(", {when}");
            first.say(&when);
            said.push_str(&when);
        }
        let second = second_line(out);
        let base = format!("kyubi.panel.{view}.{p}.put_out");
        let answer = if self.put_out.rejoining.contains(&(account, room)) {
            Some(
                div()
                    .flex_none()
                    .text_size(scaled(12.))
                    .text_color(t.text_muted)
                    .child("Joining\u{2026}")
                    .into_any_element(),
            )
        } else {
            rejoins(&out.removal).then(|| {
                self.text_button(
                    p,
                    format!("{base}.join_again"),
                    join_words(out),
                    true,
                    Box::new(JoinAgain),
                )
            })
        };
        let bar = div()
            .id(SharedString::from(format!("put-out-{p}")))
            .role(Role::Status)
            .aria_label(format!("{said}. {second} Account: {}", model.label))
            .accessibility_id(base)
            .debug_selector(|| format!("put-out-{p}"))
            .min_h(scaled(40.))
            .px(scaled(13.))
            .py(spaced(8.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(12.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(t.border)
            .bg(t.surface_raised)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(scaled(3.))
                    .child(
                        id_draw::wrapped(&first.drawn(), &[], &format!("put-out-{p}-text"))
                            .text_size(scaled(13.5))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        div()
                            .text_size(scaled(13.))
                            .text_color(t.text_muted)
                            .child(crate::emoji::text(second)),
                    ),
            )
            .children(answer);
        Some(
            div()
                .flex_none()
                .px(scaled(14.))
                .pt(spaced(6.))
                .pb(spaced(10.))
                .child(bar)
                .into_any_element(),
        )
    }
}

/// Why the account did not get back in.
fn not_joined(error: MembershipError) -> String {
    match error {
        MembershipError::Unclear => format!("No answer came back: {error}"),
        _ => format!("The room was not joined: {error}"),
    }
}
