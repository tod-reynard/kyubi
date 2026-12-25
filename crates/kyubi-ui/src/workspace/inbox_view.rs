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
use kyubi_core::inbox::Filter;
use kyubi_core::layout::PanelId;

use super::badges::Badged as _;
use super::context_menu::HasMenu as _;
use super::context_menu::actions::Subject;
use super::identity::Element;
use super::inbox::{Line, filter_name};
use super::key_tip::Words;
use super::keys_mark::wedge;
use super::nav_style::LatestLine;
use super::status_bar::Ways;
use super::{PanelKind, Workspace, id_draw, labels};
use crate::a11y::{self, Pressable as _};
use crate::accounts::Reader;
use crate::assets::{Icon, MONO, icon};
use crate::notify::actions::{
    CancelMarkAll, ConfirmMarkAll, FilterArg, MarkAllRead, MarkRead, OpenInbox, Select, SetFilter,
    SplitArg, SplitSelected, ToggleInbox, ToggleRead, WriteSelected,
};
use crate::scroll::scroll_bar;
use crate::theme::{RADIUS_CONTROL, scaled};
use crate::views::ViewKind;

/// The height of a row, in design pixels.
const ROW: f32 = 28.;
/// The height of the head.
const HEAD: f32 = 34.;
/// How far a message stands in from its room.
const INDENT: f32 = 26.;
/// The widest a sender's name is drawn before it is cut.
const SENDER: f32 = 160.;

/// The filters, in the order the core steps through them (IB-11).
const FILTERS: [(Filter, FilterArg); 5] = [
    (Filter::All, FilterArg::All),
    (Filter::Mentions, FilterArg::Mentions),
    (Filter::Direct, FilterArg::Direct),
    (Filter::Threads, FilterArg::Threads),
    (Filter::Invites, FilterArg::Invites),
];

/// `count` of `one`, or of `many`.
fn counted(count: u64, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// What stands where the inbox lists nothing.
const fn nothing(filter: Filter) -> &'static str {
    match filter {
        Filter::All => "You're all caught up",
        Filter::Mentions => "No unread mentions",
        Filter::Direct => "No unread direct messages",
        Filter::Threads => "No unread replies in threads",
        Filter::Invites => "No invitations",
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
        let empty = div()
            .id(SharedString::from(format!("inbox-{p}-empty")))
            .role(Role::Status)
            .aria_label(nothing(self.inbox.filter()))
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(scaled(8.))
            .text_size(scaled(13.))
            .text_color(t.text_muted)
            .child(icon(Icon::Inbox, 22.).text_color(t.text_muted))
            .child(nothing(self.inbox.filter()));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_inbox_head(p))
            .children(self.render_mark_all_question(p))
            .child(
                div()
                    .id(SharedString::from(format!("inbox-{p}")))
                    .role(Role::ListBox)
                    .aria_label("Unread rooms and invitations")
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .py(scaled(3.))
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

    /// The filters, "Show read" and "Mark all read".
    fn render_inbox_head(&self, p: u64) -> Div {
        let t = &self.tokens;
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
            .h(scaled(HEAD))
            .px(scaled(7.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .border_b_1()
            .border_color(t.divider)
            .child(
                div()
                    .id(SharedString::from(format!("inbox-{p}-filters")))
                    .role(Role::TabList)
                    .aria_label("What the inbox lists")
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .flex()
                    .flex_row()
                    .gap(scaled(2.))
                    .children(filters),
            )
            .child(show_read)
            .children(mark_all)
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
        let rooms = self.inbox.asking.as_ref()?;
        let t = &self.tokens;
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
                .py(scaled(10.))
                .rounded(RADIUS_CONTROL)
                .border_1()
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
        let (account, room) = line.place();
        let key = self.timeline_context(account, room).raw();
        let (select, id) = match line {
            Line::Room { .. } => (
                Select {
                    room: Some(key),
                    message: None,
                },
                format!("room.{key}"),
            ),
            Line::Note { event, .. } => (
                Select {
                    room: None,
                    message: Some(event),
                },
                format!("message.{event}"),
            ),
        };
        let selected = self.inbox.selected() == Some(i);
        let focused = self.panel_kind(self.layout.focused_panel())
            == PanelKind::View(ViewKind::Notifications);
        let keys = self.row_mark(focused, selected);
        let t = &self.tokens;
        let (label, body) = match line {
            Line::Room { .. } => self.inbox_room_row(p, key, line)?,
            Line::Note { .. } => self.inbox_message_row(p, line)?,
        };
        let pick = select.clone();
        let split = select.clone();
        let subject = Subject::Inbox {
            room: select.room,
            message: select.message,
        };
        let entry = div()
            .id(SharedString::from(format!("inbox-{p}-{id}")))
            .role(Role::ListBoxOption)
            .aria_label(label)
            .aria_selected(selected)
            .aria_position_in_set(i + 1)
            .aria_size_of_set(count)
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
            .border_1()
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
                .h(scaled(ROW))
                .px(scaled(5.))
                .flex()
                .flex_row()
                .when(matches!(line, Line::Note { .. }), |d| {
                    d.pl(scaled(5. + INDENT))
                })
                .child(entry)
                .into_any_element(),
        )
    }

    /// What a room's line says to a screen reader, and what it draws.
    fn inbox_room_row(&self, p: u64, key: u64, line: Line) -> Option<(String, Vec<AnyElement>)> {
        let Line::Room {
            at,
            invited,
            unread,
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
        let latest = self.inbox_latest(line);
        let mut said = vec![entry.name.clone()];
        if invited {
            said.push("invitation".to_owned());
        }
        if entry.messages > 0 {
            said.push(format!("{} unread", entry.messages));
        }
        if entry.highlights > 0 {
            said.push(counted(entry.highlights, "mention", "mentions"));
        }
        if marking {
            said.push("marking it read".to_owned());
        }
        said.extend(latest.as_ref().map(LatestLine::said));
        said.push(model.label.clone());
        let several = self.live_accounts().len() > 1;
        let named = self.identity(Element::RoomListName, entry.face.seed);
        let mut body = Vec::new();
        if several {
            body.push(
                self.account_avatar(account, 14., Element::TabAccountAvatar)
                    .id(SharedString::from(format!("inbox-{p}-account-{key}")))
                    .debug_selector(|| format!("inbox-{p}-account-{key}"))
                    .tooltip(super::navigator_view::id_tip(
                        Self::marker_text(Reader::Eye, model),
                        model.user_id.as_deref().as_slice(),
                    ))
                    .into_any_element(),
            );
        }
        body.push(
            self.room_avatar(
                account,
                room,
                entry.face,
                &entry.name,
                18.,
                Element::RoomListAvatar,
            )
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
                .when(unread || invited, |d| d.font_weight(FontWeight::SEMIBOLD))
                .child(crate::emoji::text(entry.name.clone()))
                .into_any_element(),
        );
        body.push(
            div()
                .flex_1()
                .min_w_0()
                .text_size(scaled(12.))
                .text_color(t.text_muted)
                .children(latest.map(|line| line.draw(&format!("inbox-{p}-latest-{key}"))))
                .into_any_element(),
        );
        if invited {
            body.push(self.word_pill("Invitation").into_any_element());
            return Some((said.join(", "), body));
        }
        if entry.highlights > 0 {
            body.push(self.mention_pill(entry.highlights).into_any_element());
        }
        if entry.messages > 0 {
            body.push(self.count_pill(entry.messages, false).into_any_element());
        }
        if marking {
            body.push(
                div()
                    .flex_none()
                    .text_size(scaled(11.5))
                    .text_color(t.text_muted)
                    .child("Marking read…")
                    .into_any_element(),
            );
        } else if unread {
            body.push(self.mark_read_button(p, key));
        }
        Some((said.join(", "), body))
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

    /// The number of a room's unread mentions.
    fn mention_pill(&self, count: u64) -> Div {
        let t = &self.tokens;
        div()
            .flex_none()
            .h(scaled(16.))
            .px(scaled(4.))
            .flex()
            .items_center()
            .rounded(scaled(4.))
            .bg(t.highlight_badge)
            .text_color(t.on_accent)
            .font_family(MONO)
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(scaled(10.))
            .child(format!("@{}", super::navigator_view::count_text(count)))
    }

    /// What a message's row says to a screen reader, and what it draws.
    fn inbox_message_row(&self, p: u64, line: Line) -> Option<(String, Vec<AnyElement>)> {
        let Line::Note {
            at,
            event,
            mention,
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
        let mut label = labels::row_head(&said.sender_label(), Some(time), said.shown());
        for (holds, words) in [
            (mention, "mentions you"),
            (thread, "in a thread"),
            (read, "read"),
        ] {
            if holds {
                label.push_str(", ");
                label.push_str(words);
            }
        }
        let label = format!("{label}, in {room}, {}", model.label);
        let ink = if read { t.text_muted } else { t.text };
        let edge = div()
            .absolute()
            .left(scaled(-1.))
            .top(scaled(4.))
            .bottom(scaled(4.))
            .w(scaled(2.5))
            .rounded(scaled(2.))
            .bg(t.highlight_badge)
            .debug_selector(|| format!("inbox-{p}-mention-{event}"));
        let mut body = Vec::new();
        if mention {
            body.push(edge.into_any_element());
        }
        body.push(
            div()
                .flex_none()
                .max_w(scaled(SENDER))
                .truncate()
                .text_size(scaled(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ink)
                .child(id_draw::name_or_id(&said.sender, !said.named))
                .into_any_element(),
        );
        if thread {
            body.push(
                div()
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(4.))
                    .text_size(scaled(11.5))
                    .text_color(t.text_muted)
                    .child(icon(Icon::Thread, 11.).text_color(t.text_muted))
                    .child("In a thread")
                    .into_any_element(),
            );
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

    /// The button that opens the inbox, with how many rooms and invitations
    /// wait.
    pub(super) fn render_inbox_button(&self) -> AnyElement {
        let t = &self.tokens;
        let (waiting, mention) = self.inbox.waiting();
        let label = match waiting {
            0 => "Inbox, nothing waits".to_owned(),
            n => format!(
                "Inbox, {}{}",
                counted(n as u64, "room waits", "rooms wait"),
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
            d.child(self.count_pill(waiting as u64, mention))
        })
        .into_any_element()
    }
}
