// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How the inbox is drawn (`inbox.rs`, D430;
//! [ui-and-keyboard.md, The inbox](../../../../docs/ui-and-keyboard.md#the-inbox)),
//! and its button in the status line.

use std::ops::Range;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Context, Div, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    div, px, transparent_black, uniform_list,
};
use kyubi_core::appearance::RowMark;
use kyubi_core::inbox::{Filter, Tab, Waiting};
use kyubi_core::layout::PanelId;
use kyubi_matrix::account::rows::RoomKey;

use super::badges::Badged as _;
use super::context_menu::HasMenu as _;
use super::context_menu::actions::Subject;
use super::identity::Element;
use super::inbox::{Asking, InboxUi, Line, Says, filter_name, older_words, tab_name};
use super::key_tip::Words;
use super::keys_mark::wedge;
use super::membership::InvitationWords;
use super::membership::actions::{AcceptInvitation, DeclineInvitation};
use super::membership_view::waiting_text;
use super::status_bar::Ways;
use super::timeline_view::{RoundEdge, account_edge};
use super::whole_time::{self, SENT};
use super::{PanelKind, Workspace, id_draw, labels};
use crate::a11y::{self, Pressable as _};
use crate::accounts::Reader;
use crate::assets::{Icon, icon};
use crate::notify::actions::{
    CancelMarkAll, ConfirmMarkAll, FilterArg, MarkAllRead, MarkRead, OpenInbox, RowArg, Select,
    SetFilter, SetTab, SplitArg, SplitSelected, TabArg, ToggleInbox, ToggleRead, WriteSelected,
};
use crate::scroll::scroll_bar;
use crate::theme::{FOCUS, OUTLINE, RADIUS_CONTROL, fonts, row_height, scaled, spaced};
use crate::views::ViewKind;

/// The height of a row, in design pixels.
fn high() -> f32 {
    row_height(28., 18.)
}
/// The height of an invitation and of a request to join, whose rows have two
/// lines.
fn two_lines_high() -> f32 {
    row_height(46., 36.)
}
/// The height of the head.
const HEAD: f32 = 34.;
/// How far a message stands in from its room.
const INDENT: f32 = 26.;
/// The widest a sender's name is drawn before it is cut.
const SENDER: f32 = 160.;

/// The filters, in the order the core steps through them (IB-11).
const FILTERS: [(Filter, FilterArg); 4] = [
    (Filter::All, FilterArg::All),
    (Filter::Mentions, FilterArg::Mentions),
    (Filter::Direct, FilterArg::Direct),
    (Filter::Threads, FilterArg::Threads),
];

/// The tabs, in the order the core steps through them (IB-23).
const TABS: [(Tab, TabArg); 4] = [
    (Tab::Messages, TabArg::Messages),
    (Tab::Invites, TabArg::Invites),
    (Tab::Requests, TabArg::Requests),
    (Tab::Removals, TabArg::Removals),
];

/// `count` of `one`, or of `many`.
fn counted(count: u64, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// What stands where the inbox lists nothing.
fn nothing(inbox: &InboxUi) -> &'static str {
    let filter = match inbox.tab() {
        Tab::Invites => Filter::Invites,
        Tab::Requests => return "Nobody asks to join",
        Tab::Removals => return "No removals, bans or deleted messages",
        Tab::Messages => inbox.filter(),
    };
    match filter {
        Filter::Invites => "No invitations",
        // Rooms are still to be looked through for older messages.
        _ if inbox.to_look() > 0 => "Looking for older unread messages\u{2026}",
        Filter::All if inbox.waiting().count > 0 => "No unread messages",
        // How far back is known is said here, and not beside every room (D1145).
        _ if inbox.reaches_not_back() => "Nothing unread as far back as Kyubi has looked",
        Filter::All => "You're all caught up",
        Filter::Mentions => "No unread mentions",
        Filter::Direct => "No unread direct messages",
        Filter::Threads => "No unread replies in threads",
    }
}

impl Workspace {
    /// The inbox panel: its head, its rows, and over them the question
    /// before "Mark all read".
    pub(super) fn render_inbox(&self, panel: PanelId, cx: &Context<'_, Self>) -> AnyElement {
        let p = panel.raw();
        let t = &self.tokens;
        let count = self.inbox.lines.len();
        let list = uniform_list(
            SharedString::from(format!("inbox-{p}-rows")),
            count,
            cx.processor(move |this: &mut Self, range: Range<usize>, _window, _cx| {
                range
                    .filter_map(|i| this.render_inbox_row(p, i))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.inbox.scroll)
        .flex_grow(1.)
        .min_h(px(0.));
        let nothing = nothing(&self.inbox);
        let listed = match self.inbox.tab() {
            Tab::Messages => "Unread messages",
            Tab::Invites => "Invitations",
            Tab::Requests => "Requests to join",
            Tab::Removals => "Removals, bans and deleted messages",
        };
        let empty = div()
            .id(SharedString::from(format!("inbox-{p}-empty")))
            .role(Role::Status)
            .aria_label(nothing)
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(scaled(8.))
            .text_size(scaled(13.))
            .text_color(t.text_muted)
            .child(icon(Icon::Inbox, 22.).text_color(t.text_muted))
            .child(nothing);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_inbox_head(p))
            .children(self.render_mark_all_question(p))
            .children(self.render_leaving(p, "notifications").map(|question| {
                // The question about an invitation, as its page draws it.
                div().flex_none().px(scaled(8.)).child(question)
            }))
            .child(
                div()
                    .id(SharedString::from(format!("inbox-{p}")))
                    .role(Role::ListBox)
                    .aria_label(listed)
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .py(spaced(3.))
                    .map(|d| {
                        if count == 0 {
                            d.child(empty)
                        } else {
                            d.child(list).child(scroll_bar(&self.inbox.scroll))
                        }
                    }),
            )
            .into_any_element()
    }

    /// The tabs, and for the messages the filters, "Show read" and "Mark all
    /// read", which go to a line of their own where the panel is narrow.
    fn render_inbox_head(&self, p: u64) -> Div {
        let tabs = TABS.map(|(tab, arg)| self.inbox_tab(p, tab, arg));
        let head = div()
            .flex_none()
            .min_h(scaled(HEAD))
            .px(scaled(7.))
            .py(scaled(4.))
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_x(scaled(8.))
            .gap_y(scaled(3.))
            .border_b(OUTLINE)
            .border_color(self.tokens.divider)
            .child(
                div()
                    .id(SharedString::from(format!("inbox-{p}-tabs")))
                    .role(Role::TabList)
                    .aria_label("Parts of the inbox")
                    .flex_none()
                    .flex()
                    .flex_row()
                    .gap(scaled(2.))
                    .children(tabs),
            );
        match self.inbox.tab() {
            Tab::Messages => self.render_inbox_filters(p, head),
            Tab::Removals => head.child(self.render_inbox_marks(p)),
            Tab::Invites | Tab::Requests => head,
        }
    }

    /// One of the head's tabs, with how many wait on it.
    fn inbox_tab(&self, p: u64, tab: Tab, arg: TabArg) -> impl IntoElement + use<> {
        let t = &self.tokens;
        let (name, title) = tab_name(tab);
        let Waiting { count, mention } = self.inbox.waits_on(tab);
        let called = mention || tab == Tab::Messages && self.inbox.calls();
        let shown = self.inbox.tab() == tab;
        let label = match count {
            0 => title.to_owned(),
            n => format!("{title}, {}", counted(n as u64, "waits", "wait")),
        };
        let id = format!("kyubi.panel.notifications.{p}.tab.{name}");
        let action: Box<dyn gpui::Action> = Box::new(SetTab { tab: arg });
        let tip = self.key_tip(Words::OnButton(title.into()), Some(p), action.boxed_clone());
        let line = div()
            .absolute()
            .left(scaled(8.))
            .right(scaled(8.))
            .bottom(px(0.))
            .h(scaled(2.))
            .rounded(crate::theme::shape::Corner::Small(2.))
            .bg(t.accent)
            .debug_selector(|| format!("inbox-{p}-tab-{name}-line"));
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Tab)
            .aria_label(label)
            .aria_selected(shown)
            .selectable(id, Some(p), action)
            .tooltip(tip)
            .cursor_pointer()
            .relative()
            .debug_selector(|| format!("inbox-{p}-tab-{name}"))
            .flex_none()
            .h(scaled(26.))
            .px(scaled(8.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(6.))
            .rounded(RADIUS_CONTROL)
            .text_size(scaled(12.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if shown { t.text } else { t.text_muted })
            .when(!shown, |d| d.hover(|d| d.bg(t.hover)))
            .child(title)
            .when(count > 0, |d| {
                d.child(self.unread_pill(count as u64, called, None))
            })
            .when(shown, |d| d.child(line))
    }

    /// "Show read" and "Mark all read", at the end of their line.
    fn render_inbox_marks(&self, p: u64) -> Div {
        let show_read = self
            .inbox_choice(
                p,
                format!("kyubi.panel.notifications.{p}.show_read"),
                "Show read",
                self.inbox.shows_read(),
                ToggleRead,
            )
            .role(Role::Button)
            .aria_toggled(if self.inbox.shows_read() {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            });
        let mark_all = self.inbox.can_mark().then(|| {
            self.inbox_choice(
                p,
                format!("kyubi.panel.notifications.{p}.mark_all"),
                "Mark all read",
                false,
                MarkAllRead,
            )
            .role(Role::Button)
        });
        div()
            .flex_none()
            .ml_auto()
            .flex()
            .flex_row()
            .gap(scaled(8.))
            .child(show_read)
            .children(mark_all)
    }

    /// Adds what is about messages alone to the head.
    fn render_inbox_filters(&self, p: u64, head: Div) -> Div {
        let filters = FILTERS.map(|(filter, arg)| {
            let (name, label) = filter_name(filter);
            self.inbox_choice(
                p,
                format!("kyubi.panel.notifications.{p}.filter.{name}"),
                label,
                self.inbox.filter() == filter,
                SetFilter { filter: arg },
            )
            .role(Role::Tab)
            .aria_selected(self.inbox.filter() == filter)
        });
        head.child(
            div()
                .id(SharedString::from(format!("inbox-{p}-filters")))
                .role(Role::TabList)
                .aria_label("Which messages are listed")
                .flex_none()
                .flex()
                .flex_row()
                .gap(scaled(2.))
                .children(filters),
        )
        .child(self.render_inbox_marks(p))
    }

    /// One of the head's buttons, drawn as chosen where it is `on`.
    fn inbox_choice(
        &self,
        p: u64,
        id: String,
        label: &'static str,
        on: bool,
        action: impl gpui::Action,
    ) -> gpui::Stateful<Div> {
        let t = &self.tokens;
        let action: Box<dyn gpui::Action> = Box::new(action);
        let tip = self.badge_tip(Words::OnButton(label.into()), Some(p), action.boxed_clone());
        div()
            .id(SharedString::from(id.clone()))
            .aria_label(label)
            .selectable(id, Some(p), action)
            .key_tipped(tip)
            .cursor_pointer()
            .flex_none()
            .h(scaled(22.))
            .px(scaled(8.))
            .flex()
            .items_center()
            .rounded(RADIUS_CONTROL)
            .text_size(scaled(12.))
            .text_color(if on { t.text } else { t.text_muted })
            .when(on, |d| d.bg(t.selection).font_weight(FontWeight::SEMIBOLD))
            .when(!on, |d| d.hover(|d| d.bg(t.hover)))
            .child(label)
    }

    /// The question before every room the inbox shows is marked read.
    fn render_mark_all_question(&self, p: u64) -> Option<AnyElement> {
        let asking = self.inbox.asking.as_ref()?;
        let t = &self.tokens;
        let Asking { rooms } = asking;
        let mut accounts: Vec<usize> = rooms.iter().map(|(account, _)| *account).collect();
        accounts.sort_unstable();
        accounts.dedup();
        let rooms = counted(rooms.len() as u64, "room", "rooms");
        let title = format!("Mark {rooms} read?");
        let across = match accounts.len() {
            0 | 1 => String::new(),
            n => format!("They are in {n} of your accounts, which take turns. "),
        };
        let line = format!("{across}This can't be undone.");
        let base = format!("kyubi.panel.notifications.{p}.mark_all_question");
        Some(
            div()
                .id(SharedString::from(format!("inbox-{p}-question")))
                .role(Role::AlertDialog)
                .aria_label(format!("{title} {line}"))
                .accessibility_id(base.clone())
                .flex_none()
                .m(scaled(8.))
                .px(scaled(12.))
                .py(spaced(10.))
                .rounded(RADIUS_CONTROL)
                .border(OUTLINE)
                .border_color(t.border)
                .bg(t.overlay)
                .flex()
                .flex_col()
                .gap(scaled(7.))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(scaled(14.))
                        .child(title),
                )
                .child(div().text_size(scaled(12.5)).child(line))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(scaled(8.))
                        .child(self.text_button(
                            p,
                            format!("{base}.confirm"),
                            "Mark read",
                            true,
                            Box::new(ConfirmMarkAll),
                        ))
                        .child(self.text_button(
                            p,
                            format!("{base}.cancel"),
                            "Cancel",
                            false,
                            Box::new(CancelMarkAll),
                        )),
                )
                .into_any_element(),
        )
    }

    /// Row `i`: a room's line, an invitation, or a message.
    fn render_inbox_row(&mut self, p: u64, i: usize) -> Option<AnyElement> {
        let line = self.inbox.lines.get(i).copied()?;
        let count = self.inbox.lines.len();
        let key = line.place().map_or(0, |(account, room)| {
            self.timeline_context(account, room).raw()
        });
        let of_room = |row| Select {
            room: Some(key),
            row,
            ..Select::default()
        };
        let (select, id) = match line {
            Line::Room { .. } | Line::Ban { .. } => (of_room(None), format!("room.{key}")),
            Line::Bans { .. } => (
                Select {
                    row: Some(RowArg::Bans),
                    ..Select::default()
                },
                "bans".to_owned(),
            ),
            Line::Unchecked { .. } => (
                Select {
                    row: Some(RowArg::Unchecked),
                    ..Select::default()
                },
                "unchecked".to_owned(),
            ),
            Line::Note { event, .. } => (
                Select {
                    message: Some(event),
                    ..Select::default()
                },
                format!("message.{event}"),
            ),
            Line::Request { user, .. } => (
                Select {
                    user: Some(user.0),
                    ..of_room(None)
                },
                format!("room.{key}.asks.{}", user.0),
            ),
            Line::More { .. } => (of_room(Some(RowArg::More)), format!("more.{key}")),
            Line::Older { .. } => (of_room(Some(RowArg::Older)), format!("older.{key}")),
        };
        // A question about an invitation or a request has the keys, and names
        // it itself.
        let asks = self.membership.question(p).is_some() || self.acting.question(p).is_some();
        let selected = !asks && self.inbox.selected() == Some(i);
        let focused = self.panel_kind(self.layout.focused_panel())
            == PanelKind::View(ViewKind::Notifications);
        let keys = self.row_mark(focused, selected);
        let t = &self.tokens;
        let (label, body) = match line {
            Line::Room {
                at, invited: true, ..
            } => self.inbox_invitation_row(p, key, at)?,
            Line::Room { .. } => self.inbox_room_row(p, key, line)?,
            Line::Note { .. } => self.inbox_message_row(p, line)?,
            Line::More { at, more } => {
                let words = self.inbox.more_words(more);
                self.inbox_act_row(at, words, Icon::ChevronDown)?
            }
            Line::Bans { .. } => self.bans_row(p, line)?,
            Line::Ban { .. } => self.ban_row(p, key, line)?,
            Line::Request { .. } => self.request_row(p, key, line)?,
            Line::Older {
                at,
                missing,
                looking,
            } => self.inbox_act_row(at, older_words(missing, looking), Icon::Clock)?,
            Line::Unchecked { .. } => self.unchecked_row(p, line)?,
        };
        // The rows of one tab are of one height.
        let height = match self.inbox.tab() {
            Tab::Messages | Tab::Removals => high(),
            Tab::Invites | Tab::Requests => two_lines_high(),
        };
        let pick = select.clone();
        let split = select.clone();
        let subject = Subject::Inbox {
            room: select.room,
            message: select.message,
            user: select.user,
            row: select.row.filter(|row| *row == RowArg::Unchecked),
        };
        let entry = div()
            .id(SharedString::from(format!("inbox-{p}-{id}")))
            .role(Role::ListBoxOption)
            .aria_label(label)
            .aria_selected(selected)
            .aria_position_in_set(i + 1)
            .aria_size_of_set(count)
            .map(|d| match line {
                Line::Bans { open, .. } => d.aria_expanded(open),
                _ => d,
            })
            .on_a11y_action(
                gpui::AccessibleAction::Click,
                a11y::select_handler(Some(p), Box::new(select)),
            )
            .pressable_or_split(
                format!("kyubi.panel.notifications.{p}.{id}"),
                move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                    window.dispatch_action(Box::new(pick.clone()), cx);
                    window.dispatch_action(Box::new(WriteSelected), cx);
                },
                move |window, cx| {
                    window.dispatch_action(Box::new(split.clone()), cx);
                    let right = SplitSelected {
                        direction: SplitArg::Right,
                    };
                    window.dispatch_action(Box::new(right), cx);
                },
            )
            .menu_of(subject)
            // The keys move the selection while the focus stays on the
            // panel, so the selected row is its active descendant.
            .when(
                selected,
                gpui::StatefulInteractiveElement::aria_active_descendant,
            )
            .cursor_pointer()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .px(scaled(6.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(7.))
            .rounded(RADIUS_CONTROL)
            .border(FOCUS)
            .border_color(if keys == RowMark::Outline {
                t.focus_ring
            } else {
                transparent_black()
            })
            .when(selected, |d| d.bg(t.hover))
            .when(!selected, |d| d.hover(|d| d.bg(t.hover)))
            .children(body)
            .when(keys == RowMark::Wedge, |d| {
                d.child(wedge(t, false).debug_selector(|| format!("inbox-{p}-keys-{id}")))
            });
        Some(
            div()
                .w_full()
                .h(scaled(height))
                .px(scaled(5.))
                .flex()
                .flex_row()
                .when(
                    !matches!(
                        line,
                        Line::Room { .. }
                            | Line::Bans { .. }
                            | Line::Unchecked { .. }
                            | Line::Request { .. }
                    ),
                    |d| d.pl(scaled(5. + INDENT)),
                )
                .child(entry)
                .into_any_element(),
        )
    }

    /// What a row that does something with its room's messages says to a
    /// screen reader, and what it draws.
    fn inbox_act_row(
        &self,
        at: (usize, RoomKey),
        words: String,
        sign: Icon,
    ) -> Option<(String, Vec<AnyElement>)> {
        let t = &self.tokens;
        let model = self.accounts.get(at.0)?;
        let room = self.inbox_entry(at).map_or("", |entry| entry.name.as_str());
        let label = format!("{words}, in {room}, {}", model.label);
        let body = vec![
            icon(sign, 12.)
                .flex_none()
                .text_color(t.text_muted)
                .into_any_element(),
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(scaled(12.))
                .text_color(t.text_muted)
                .child(words)
                .into_any_element(),
        ];
        Some((label, body))
    }

    /// What a room's line says to a screen reader, and what it draws.
    fn inbox_room_row(&self, p: u64, key: u64, line: Line) -> Option<(String, Vec<AnyElement>)> {
        let Line::Room {
            at,
            unread,
            mention,
            waits,
            mentions,
            ..
        } = line
        else {
            return None;
        };
        let t = &self.tokens;
        let (account, room) = at;
        let model = self.accounts.get(account)?;
        let entry = self.inbox_entry(at)?;
        let marking = self.inbox.is_marking(at);
        let mut said = vec![entry.name.clone()];
        let out = self.put_out_of(account, room).is_some();
        if waits > 0 {
            said.push(format!("{waits} unread"));
        }
        if out {
            said.push("you are no longer in it".to_owned());
        } else if mentions > 0 {
            said.push(counted(mentions as u64, "mention", "mentions"));
        } else if mention {
            said.push("you are mentioned".to_owned());
        }
        if marking {
            said.push("marking it read".to_owned());
        }
        said.push(model.label.clone());
        let several = self.live_accounts().len() > 1;
        let named = self.identity(Element::RoomListName, entry.face.seed);
        let mut body = Vec::new();
        if several {
            body.push(
                self.account_face(account, 14.)
                    .id(SharedString::from(format!("inbox-{p}-account-{key}")))
                    .debug_selector(|| format!("inbox-{p}-account-{key}"))
                    .tooltip(self.id_tip(
                        Self::marker_text(Reader::Eye, model),
                        model.user_id.as_deref().as_slice(),
                    ))
                    .into_any_element(),
            );
        }
        body.push(
            self.room_face(account, room, entry.face, &entry.name, 18.)
                .flex_none()
                .into_any_element(),
        );
        body.push(
            div()
                .flex_none()
                .max_w(gpui::relative(0.5))
                .truncate()
                .text_size(scaled(13.))
                .text_color(named.unwrap_or(if unread { t.text } else { t.text_muted }))
                .when(unread, |d| d.font_weight(FontWeight::SEMIBOLD))
                .child(crate::emoji::text(entry.name.clone()))
                .into_any_element(),
        );
        body.push(div().flex_1().min_w_0().into_any_element());
        if mention {
            body.push(self.mention_pill(mentions as u64).into_any_element());
        }
        if waits > 0 {
            let own = self.identity(Element::RoomListUnread, entry.face.seed);
            body.push(
                self.unread_pill(waits as u64, self.is_called(at, waits as u64, 0), own)
                    .into_any_element(),
            );
        }
        if marking {
            body.push(self.row_note("Marking read…"));
        } else if unread {
            body.push(self.mark_read_button(p, key));
        }
        Some((said.join(", "), body))
    }

    /// The avatar of an invitation's account, where several accounts are
    /// live.
    pub(super) fn inbox_account(&self, p: u64, key: u64, account: usize) -> Option<AnyElement> {
        let model = self.accounts.get(account)?;
        if self.live_accounts().len() < 2 {
            return None;
        }
        Some(
            self.account_face(account, 14.)
                .id(SharedString::from(format!("inbox-{p}-account-{key}")))
                .debug_selector(|| format!("inbox-{p}-account-{key}"))
                .tooltip(super::navigator_view::tip(Self::marker_text(
                    Reader::Eye,
                    model,
                )))
                .into_any_element(),
        )
    }

    /// What an invitation says to a screen reader, and what it draws: the
    /// room over who invited and what this device knows of them, then the
    /// answers.
    fn inbox_invitation_row(
        &self,
        p: u64,
        key: u64,
        at: (usize, RoomKey),
    ) -> Option<(String, Vec<AnyElement>)> {
        let t = &self.tokens;
        let (account, room) = at;
        let model = self.accounts.get(account)?;
        let entry = self.inbox_entry(at)?;
        let words = self.invitation_words(account, room);
        let several = self.live_accounts().len() > 1;
        let named = self.identity(Element::RoomListName, entry.face.seed);
        let mut said = vec![entry.name.clone(), "invitation".to_owned()];
        said.extend(words.as_ref().map(InvitationWords::said));
        said.push(model.label.clone());
        let name = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(6.))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(scaled(13.))
                    .text_color(named.unwrap_or(t.text))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(crate::emoji::text(entry.name.clone())),
            )
            // Accepting as the wrong account is hard to undo.
            .when(several, |d| {
                d.child(
                    div()
                        .flex_none()
                        .flex()
                        .flex_row()
                        .gap(scaled(4.))
                        .text_size(scaled(12.))
                        .text_color(t.text_muted)
                        .debug_selector(|| format!("inbox-{p}-as-{key}"))
                        .child("as")
                        .child(
                            id_draw::name_on_one_line(
                                model.drawn_name(),
                                model.drawn_id().is_some(),
                            )
                            .max_w(scaled(SENDER))
                            .font_weight(FontWeight::BOLD),
                        ),
                )
            });
        let mut body = Vec::from_iter(self.inbox_account(p, key, account));
        body.push(
            self.room_face(account, room, entry.face, &entry.name, 26.)
                .flex_none()
                .into_any_element(),
        );
        body.push(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(scaled(1.))
                .child(name)
                .child(self.inbox_inviter(p, key, words))
                .into_any_element(),
        );
        match self.membership.sent(at) {
            Some(ask) => {
                let words = waiting_text(ask);
                said.push(words.to_owned());
                body.push(self.row_note(words));
            }
            None => body.extend(self.answer_buttons(p, key, at)),
        }
        Some((said.join(", "), body))
    }

    /// An invitation's second line: who sent it, by name and by user ID,
    /// what this device knows of them, and the reason they gave. It is empty
    /// until the invitation was read, and as high.
    fn inbox_inviter(&self, p: u64, key: u64, words: Option<InvitationWords>) -> Div {
        let t = &self.tokens;
        let line = div()
            .h(scaled(16.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(6.))
            .text_size(scaled(12.))
            .text_color(t.text_muted);
        let Some(words) = words else {
            return line;
        };
        line.debug_selector(|| format!("inbox-{p}-inviter-{key}"))
            .when(words.named, |d| {
                d.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(t.text)
                        .child(crate::emoji::text(words.sender)),
                )
            })
            .child(
                // GPUI finds where to cut a text by the element's own face.
                div()
                    .min_w_0()
                    .truncate()
                    .font_family(fonts::code())
                    .text_size(scaled(11.))
                    .debug_selector(|| format!("inbox-{p}-inviter-id-{key}"))
                    .child(id_draw::styled(id_draw::draw_id(&words.user_id), &[])),
            )
            // A lost verification and strangers are said whole.
            .child(div().flex_none().child(words.known))
            .children(words.reason.map(|reason| {
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(crate::emoji::text(format!("\u{201c}{reason}\u{201d}")))
            }))
    }

    /// What a row's room is doing, at the row's end.
    fn row_note(&self, words: &'static str) -> AnyElement {
        div()
            .flex_none()
            .text_size(scaled(11.5))
            .text_color(self.tokens.text_muted)
            .child(words)
            .into_any_element()
    }

    /// The buttons that answer the invitation to the room of `key`, as the
    /// core offers them (D280). Each selects its row first, since the answer
    /// is about the selected one.
    fn answer_buttons(&self, p: u64, key: u64, at: (usize, RoomKey)) -> Vec<AnyElement> {
        let offered = self.offers_for(at.0, at.1);
        let button = |name: &str, label: &'static str, action: Box<dyn gpui::Action>| {
            let id = format!("kyubi.panel.notifications.{p}.room.{key}.{name}");
            let select = Select {
                room: Some(key),
                ..Select::default()
            };
            self.inbox_row_button(p, id, label, select, action)
        };
        let mut buttons = Vec::new();
        if offered.accept {
            buttons.push(button("accept", "Accept", Box::new(AcceptInvitation)));
        }
        if offered.decline {
            buttons.push(button("decline", "Decline", Box::new(DeclineInvitation)));
        }
        buttons
    }

    /// A button on a row that `select` names: it selects the row and does
    /// `action`.
    pub(super) fn inbox_row_button(
        &self,
        p: u64,
        id: String,
        label: &'static str,
        select: Select,
        action: Box<dyn gpui::Action>,
    ) -> AnyElement {
        let t = &self.tokens;
        let tip = self.key_tip(Words::OnButton(label.into()), Some(p), action.boxed_clone());
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Button)
            .aria_label(label)
            .debug_selector(|| id.clone())
            // The row under it opens the room.
            .pressable(
                id,
                super::timeline_view::click_all(p, vec![Box::new(select), action]),
            )
            .tooltip(tip)
            .cursor_pointer()
            .flex_none()
            .h(scaled(20.))
            .px(scaled(8.))
            .flex()
            .items_center()
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(t.divider)
            .bg(t.surface_raised)
            .hover(|d| d.border_color(t.border))
            .text_size(scaled(12.))
            .child(label)
            .into_any_element()
    }

    /// The button that marks the room of `key` read, on its line.
    fn mark_read_button(&self, p: u64, key: u64) -> AnyElement {
        let t = &self.tokens;
        let id = format!("kyubi.panel.notifications.{p}.room.{key}.mark_read");
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Button)
            .aria_label("Mark read")
            .debug_selector(|| id.clone())
            .pressable(id, move |_, window, cx| {
                // The row under it opens the room.
                cx.stop_propagation();
                window.dispatch_action(Box::new(MarkRead { room: Some(key) }), cx);
            })
            .tooltip(self.key_tip(
                Words::say("Mark read"),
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

    /// The number of a room's unread mentions, or the sign alone where the
    /// homeserver counts one that was not found yet.
    fn mention_pill(&self, count: u64) -> Div {
        let t = &self.tokens;
        div()
            .flex_none()
            .h(scaled(16.))
            .px(scaled(4.))
            .flex()
            .items_center()
            .rounded(crate::theme::shape::Corner::Small(4.))
            .bg(t.highlight_badge)
            .text_color(t.on_accent)
            .font_family(fonts::code())
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(scaled(10.))
            .child(match count {
                0 => "@".to_owned(),
                n => format!("@{}", super::navigator_view::count_text(n)),
            })
    }

    /// What a message's row says to a screen reader, and what it draws.
    pub(super) fn inbox_message_row(
        &self,
        p: u64,
        line: Line,
    ) -> Option<(String, Vec<AnyElement>)> {
        let Line::Note {
            at,
            event,
            mention,
            everyone,
            thread,
            read,
            time,
        } = line
        else {
            return None;
        };
        let t = &self.tokens;
        let said = self.inbox.text(event)?;
        let model = self.accounts.get(at.0)?;
        let room = self.inbox_entry(at).map_or("", |entry| entry.name.as_str());
        let mut label = if said.sender.is_empty() {
            said.shown().to_owned()
        } else {
            labels::row_head(&said.sender_label(), Some(time), said.shown())
        };
        for (holds, words) in [
            (
                mention && said.says == Says::Message && !everyone,
                "mentions you",
            ),
            (everyone, "to everyone"),
            (thread, "in a thread"),
            (read, "read"),
        ] {
            if holds {
                label.push_str(", ");
                label.push_str(words);
            }
        }
        let mut label = format!("{label}, in {room}, {}", model.label);
        let also = self.also_in_faces(p, at.0, event);
        if let Some((words, _)) = &also {
            label.push_str(", ");
            label.push_str(words);
        }
        let ink = if read { t.text_muted } else { t.text };
        let edge = account_edge(t.highlight_badge, 2.5, RoundEdge::ROW, || {
            format!("inbox-{p}-mention-{event}")
        });
        let note = |sign: Icon, words: &'static str| {
            div()
                .flex_none()
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(4.))
                .text_size(scaled(11.5))
                .text_color(t.text_muted)
                .child(icon(sign, 11.).text_color(t.text_muted))
                .child(words)
                .into_any_element()
        };
        let mut body = Vec::new();
        if mention {
            body.push(edge.into_any_element());
        }
        if !said.sender.is_empty() {
            body.push(
                div()
                    .flex_none()
                    .max_w(scaled(SENDER))
                    .text_size(scaled(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ink)
                    .child(id_draw::name_on_one_line(&said.sender, !said.named))
                    .into_any_element(),
            );
        }
        if everyone {
            body.push(note(Icon::Members, "To everyone"));
        }
        if thread {
            body.push(note(Icon::Thread, "In a thread"));
        }
        body.push(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(scaled(12.5))
                .text_color(if said.text.is_empty() {
                    t.text_muted
                } else {
                    ink
                })
                .child(crate::emoji::text(said.shown().to_owned()))
                .into_any_element(),
        );
        body.extend(also.map(|(_, faces)| faces));
        body.extend(labels::lately(time).map(|short| {
            let drawn = div()
                .flex_none()
                .font_family(fonts::code())
                .text_size(scaled(11.))
                .text_color(t.text_muted)
                .child(short);
            let id = format!("inbox-{p}-time-{event}");
            whole_time::timed(drawn, id, SENT, Some(time)).into_any_element()
        }));
        Some((label, body))
    }

    /// The button that opens the inbox, with how many messages, invitations
    /// and requests to join wait.
    pub(super) fn render_inbox_button(&self) -> AnyElement {
        let t = &self.tokens;
        let Waiting {
            count: waiting,
            mention,
        } = self.inbox.waiting();
        let label = match waiting {
            0 => "Inbox, nothing waits".to_owned(),
            n => format!(
                "Inbox, {}{}",
                counted(n as u64, "waits", "wait"),
                if mention { ", you are mentioned" } else { "" }
            ),
        };
        let ink = if waiting > 0 { t.text } else { t.text_muted };
        self.status_view_button(
            "inbox",
            label,
            "Inbox",
            ViewKind::Notifications,
            Ways {
                open: Box::new(OpenInbox),
                toggle: Box::new(ToggleInbox),
            },
        )
        .child(icon(Icon::Inbox, 13.).text_color(ink))
        .when(waiting > 0, |d| {
            let called = mention || self.inbox.calls();
            d.child(self.unread_pill(waiting as u64, called, None))
        })
        .into_any_element()
    }
}
