// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The inbox's folded line of bans from rooms an account was never in
//! ([D439](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, The inbox](../../../../docs/ui-and-keyboard.md#the-inbox);
//! [verification.md §110](../../../../docs/verification.md#110-the-inbox)).
//!
//! They ask for nothing: they are in no number, no mention and no
//! notification, and "next unread" passes them by. Which bans are quiet and
//! which of them the line lists is the core's
//! (`kyubi_core::inbox::other_bans`, IB-30 and IB-31); they come with the
//! account's list of rooms it was put out of (`put_out.rs`), marked
//! [`OutOf::quiet`].

use gpui::{
    AnyElement, Context, Div, FontWeight, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, div, px,
};
use kyubi_core::inbox::View;
use kyubi_core::inbox::other_bans::{OtherBan, bans_listed};
use kyubi_matrix::account::put_out::OutOf;
use kyubi_matrix::account::rows::RoomKey;

use super::inbox::{Line, Place};
use super::key_tip::Words;
use super::{Workspace, id_draw, labels, people, put_out};
use crate::a11y::Pressable as _;
use crate::assets::{Icon, MONO, icon};
use crate::notify::actions::{MarkRead, RowArg, Select};
use crate::theme::{RADIUS_CONTROL, scaled};

/// What a label or a snapshot calls a room without a known name, whose ID is
/// drawn.
const UNNAMED_ROOM: &str = "A room without a name";

/// What the window keeps of the folded line.
#[derive(Default)]
pub(super) struct BansUi {
    /// Whether it is open.
    open: bool,
    /// The listed ones that the user has not seen, in order.
    unseen: Vec<Place>,
}

impl BansUi {
    /// The listed bans that the user has not seen.
    pub(super) fn unseen(&self) -> &[Place] {
        &self.unseen
    }
}

/// What the line says.
pub(super) fn bans_words(count: usize) -> String {
    match count {
        1 => "Banned from 1 other room".to_owned(),
        n => format!("Banned from {n} other rooms"),
    }
}

/// What a label or a snapshot calls the room.
pub(super) fn room_label(out: &OutOf) -> String {
    if out.named {
        out.room.name.clone()
    } else {
        UNNAMED_ROOM.to_owned()
    }
}

/// What an entry's row says after the name of the room.
pub(super) fn ban_words(out: &OutOf) -> String {
    let words = put_out::row_words(out);
    match &out.by {
        Some(by) => format!("{} {words}", people::label_of(by)),
        None => words,
    }
}

impl Workspace {
    /// The line and, where it is open, its entries, as `view` lists them.
    pub(super) fn ban_lines(&mut self, view: View) -> Vec<Line> {
        let mut places = Vec::new();
        let mut bans = Vec::new();
        for (index, model) in self.accounts.iter().enumerate() {
            if model.removed {
                continue;
            }
            let muted = self.account_mute_holds(index) || model.muted_by_level;
            for out in model.out.iter().filter(|out| out.quiet) {
                // One of a room the account is on its way into says nothing.
                let said = self.put_out_of(index, out.room.room);
                if said.is_some_and(|said| said.event == out.event) {
                    places.push((index, out.room.room));
                    bans.push(OtherBan {
                        at: out.removal.at,
                        seen: out.removal.seen,
                        muted,
                    });
                }
            }
        }
        let listed: Vec<(Place, OtherBan)> = bans_listed(&bans, view)
            .into_iter()
            .filter_map(|at| Some((*places.get(at)?, *bans.get(at)?)))
            .collect();
        let state = &mut self.inbox.bans;
        state.unseen = listed
            .iter()
            .filter(|(_, ban)| !ban.seen)
            .map(|(at, _)| *at)
            .collect();
        if listed.is_empty() {
            return Vec::new();
        }
        let mut lines = vec![Line::Bans {
            count: listed.len(),
            unseen: state.unseen.len(),
            open: state.open,
        }];
        if state.open {
            lines.extend(listed.into_iter().map(|(at, ban)| Line::Ban {
                at,
                read: ban.seen,
                time: ban.at,
            }));
        }
        lines
    }

    /// Whether the inbox lists the line now.
    pub(super) fn lists_bans(&self) -> bool {
        let mut lines = self.inbox.lines.iter();
        lines.any(|line| matches!(line, Line::Bans { .. }))
    }

    /// `notifications::ToggleBans`: opens the line, or folds it.
    pub(super) fn toggle_bans(&mut self, cx: &mut Context<'_, Self>) {
        self.refresh_inbox();
        if !self.lists_bans() {
            self.refuse_in_inbox("Refused: the inbox lists no bans from other rooms", cx);
            return;
        }
        self.status = None;
        self.inbox.bans.open ^= true;
        self.inbox_is_stale();
        // The line stays where the user looks, and so does the selection
        // that stood on an entry of it.
        self.inbox_acted(cx);
        self.select_inbox_row(None, None, Some(RowArg::Bans), cx);
    }

    /// Counts bans as seen, each with its own account. Nothing is sent.
    pub(super) fn see_bans(&mut self, bans: &[Place], cx: &mut Context<'_, Self>) {
        for account in 0..self.accounts.len() {
            let rooms: Vec<RoomKey> = bans
                .iter()
                .filter(|(of, _)| *of == account)
                .map(|(_, room)| *room)
                .collect();
            if !rooms.is_empty() {
                self.see_put_out(account, &rooms, cx);
            }
        }
    }

    /// Whether `at` is a quiet ban.
    pub(super) fn is_other_ban(&self, at: Place) -> bool {
        self.put_out_of(at.0, at.1).is_some_and(|out| out.quiet)
    }

    /// What the folded line says to a screen reader, and what it draws.
    pub(super) fn bans_row(&self, p: u64, line: Line) -> Option<(String, Vec<AnyElement>)> {
        let Line::Bans {
            count,
            unseen,
            open,
        } = line
        else {
            return None;
        };
        let t = &self.tokens;
        let words = bans_words(count);
        let sign = if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        let mut body = vec![
            icon(sign, 12.)
                .flex_none()
                .text_color(t.text_muted)
                .into_any_element(),
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(scaled(12.5))
                .text_color(t.text_muted)
                .child(words.clone())
                .into_any_element(),
        ];
        if unseen > 0 {
            body.push(self.mark_bans_button(p));
        }
        Some((words, body))
    }

    /// The button that marks the listed bans read, on their line.
    fn mark_bans_button(&self, p: u64) -> AnyElement {
        let t = &self.tokens;
        let id = format!("kyubi.panel.notifications.{p}.bans.mark_read");
        let select = Select {
            room: None,
            message: None,
            row: Some(RowArg::Bans),
        };
        let all: Vec<Box<dyn gpui::Action>> = vec![Box::new(select), Box::new(MarkRead::default())];
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Button)
            .aria_label("Mark these bans read")
            .debug_selector(|| id.clone())
            .pressable(id, super::timeline_view::click_all(p, all))
            .tooltip(self.key_tip(
                Words::say("Mark these bans read"),
                Some(p),
                Box::new(MarkRead::default()),
            ))
            .cursor_pointer()
            .flex_none()
            .size(scaled(22.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(RADIUS_CONTROL)
            .hover(|d| d.bg(t.surface_raised))
            .child(icon(Icon::Check, 14.).text_color(t.text_muted))
            .into_any_element()
    }

    /// What an entry says to a screen reader, and what it draws: the room,
    /// who, the reason and when. The room has no avatar: none is fetched for
    /// it.
    pub(super) fn ban_row(
        &self,
        p: u64,
        key: u64,
        line: Line,
    ) -> Option<(String, Vec<AnyElement>)> {
        let Line::Ban { at, read, time } = line else {
            return None;
        };
        let t = &self.tokens;
        let out = self.put_out_of(at.0, at.1)?;
        let model = self.accounts.get(at.0)?;
        let mut label = labels::row_head(&room_label(out), Some(time), &ban_words(out));
        if read {
            label.push_str(", read");
        }
        let label = format!("{label}, {}", model.label);
        let ink = if read { t.text_muted } else { t.text };
        let named = |text: Div| {
            text.flex_none()
                .max_w(gpui::relative(0.3))
                .truncate()
                .text_size(scaled(12.5))
                .text_color(ink)
        };
        let room = if out.named {
            named(div())
                .font_weight(FontWeight::SEMIBOLD)
                .child(crate::emoji::text(out.room.name.clone()))
        } else {
            named(id_draw::name_or_id(&out.room.address, true))
        };
        let mut body = Vec::from_iter(self.inbox_account(p, key, at.0));
        body.push(room.into_any_element());
        if let Some(by) = &out.by {
            let name = id_draw::name_or_id(&by.name, by.display_name().is_none());
            body.push(named(name).into_any_element());
        }
        body.push(
            div()
                .flex_1()
                .min_w(px(0.))
                .truncate()
                .text_size(scaled(12.5))
                .text_color(t.text_muted)
                .child(crate::emoji::text(put_out::row_words(out)))
                .into_any_element(),
        );
        body.extend(labels::lately(time).map(|time| {
            div()
                .flex_none()
                .font_family(MONO)
                .text_size(scaled(11.))
                .text_color(t.text_muted)
                .child(time)
                .into_any_element()
        }));
        Some((label, body))
    }
}
