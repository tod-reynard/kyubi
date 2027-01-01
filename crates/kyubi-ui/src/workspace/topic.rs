// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A room's topic, whole
//! ([D950](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, The topic](../../../../docs/ui-and-keyboard.md#the-topic)).
//!
//! The header of a room has one line of it. A click there, or
//! `timeline::ShowTopic`, opens a card under the header with all of it,
//! drawn as a message is. The card takes no keys from the messages or the
//! composer: `escape`, a press elsewhere and whatever it leads to close it.
//!
//! What a topic says comes from the account's actor, which follows the
//! rooms of open timelines as it does those of room info views
//! (`room_info.rs`). Until it has answered, no topic is shown: the room
//! list's plain text may say what a spoiler hides.

use std::collections::{HashMap, HashSet};

use gpui::{
    AnyElement, Context, Div, FontWeight, InteractiveElement as _, IntoElement as _, MouseButton,
    ParentElement as _, Pixels, Role, ScrollHandle, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, div, point, prelude::FluentBuilder as _,
    px, relative,
};
use kyubi_core::layout::PanelId;
use kyubi_matrix::account::room_admin::EditKind;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::topic::Topic;

use super::key_tip::Words;
use super::room_sidebar::keeps_keys;
use super::timeline_view::HEADER;
use super::{PanelKind, Workspace};
use crate::a11y::Pressable as _;
use crate::assets::Icon;
use crate::scroll::scrolled;
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled, shape::Depth as _};

/// The actions about a room's topic (D25).
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument structs hold integers"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    gpui::actions!(
        timeline,
        [
            /// Show the room's whole topic under the panel's header, or close
            /// it where it is open.
            ShowTopic,
        ]
    );

    gpui::actions!(
        topic,
        [
            /// Close the topic's card.
            Close,
            /// Scroll that card down.
            ScrollDown,
            /// Scroll that card up.
            ScrollUp,
            /// Change the topic of the room in focus: its Manage view opens
            /// with the keys in the topic's field.
            Edit,
        ]
    );

    /// Open a link of the topic a panel shows, as `timeline::OpenLink` opens
    /// a message's.
    #[derive(Clone, PartialEq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = topic)]
    pub struct OpenLink {
        /// The panel's ID, as the snapshot gives it; the focused panel when
        /// absent.
        #[serde(default)]
        pub panel: Option<u64>,
        /// The link's place among the topic's links, from 0.
        #[serde(default)]
        pub link: usize,
        /// Ask which browser opens it, whatever is set.
        #[serde(default)]
        pub ask: bool,
    }

    /// Reveal the spoilers of the topic a panel shows, or mask them again.
    #[derive(Clone, PartialEq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = topic)]
    pub struct ToggleSpoilers {
        /// The panel's ID, as the snapshot gives it; the focused panel when
        /// absent.
        #[serde(default)]
        pub panel: Option<u64>,
    }
}

/// The widest the card is, in design pixels, and how much of the panel's
/// height it may take.
const WIDEST: f32 = 620.;
const TALLEST: f32 = 0.6;

/// A panel's open card.
struct Card {
    /// The room it was opened for.
    at: (usize, RoomKey),
    scroll: ScrollHandle,
}

/// What the workspace keeps about the topics its panels show.
#[derive(Default)]
pub(super) struct TopicsUi {
    /// The open cards, by panel.
    cards: HashMap<u64, Card>,
    /// The panels that show the spoilers of a room's topic.
    revealed: HashSet<(u64, usize, RoomKey)>,
    /// The panel whose card the press under way was not in. It closes once
    /// the press is through, unless it was on the topic in the header, whose
    /// click closes the card itself.
    pressed_out: Option<u64>,
}

impl TopicsUi {
    /// Whether panel `panel` shows the card.
    pub(super) fn is_open(&self, panel: u64) -> bool {
        self.cards.contains_key(&panel)
    }

    /// Whether panel `p` shows the spoilers of the topic of `(account,
    /// room)`.
    pub(super) fn revealed(&self, p: u64, (account, room): (usize, RoomKey)) -> bool {
        self.revealed.contains(&(p, account, room))
    }

    /// Closes the card of panel `panel`, and says whether one was open.
    pub(super) fn close(&mut self, panel: u64) -> bool {
        self.cards.remove(&panel).is_some()
    }

    /// Drops what is kept by panel number.
    pub(super) fn forget_panels(&mut self) {
        *self = Self::default();
    }
}

/// `topic` in one line.
pub(super) fn one_line(topic: &str) -> String {
    topic.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Workspace {
    /// The topic of (`account`, `room`) as its actor read it.
    fn topic_read(&self, account: usize, room: RoomKey) -> Option<&Topic> {
        self.room_details(account, room)?.topic.as_ref()
    }

    /// What the topic of (`account`, `room`) says, without formatting: as
    /// its actor read it, or, of a room it does not follow, as the room list
    /// has it.
    pub(super) fn topic_text(&self, account: usize, room: RoomKey) -> Option<&str> {
        let text = match self.room_details(account, room) {
            Some(details) => &*details.topic.as_ref()?.text,
            None if self.follows_room(account, room) => return None,
            None => Self::timeline_entry(self.accounts.get(account)?, room)?
                .topic
                .as_deref()?
                .trim(),
        };
        (!text.is_empty()).then_some(text)
    }

    /// The topic panel `panel` draws with its formatting, and the account
    /// and the room it is of: that of an open card, of a room info view, or
    /// of a Manage view whose account cannot change it.
    pub(super) fn topic_in(&self, panel: PanelId) -> Option<((usize, RoomKey), &Topic)> {
        let (at, topic) = match self.panel_kind(panel) {
            PanelKind::Timeline(account, room) if self.topics.is_open(panel.raw()) => {
                ((account, room), self.topic_read(account, room)?)
            }
            PanelKind::RoomInfo(account, room) => {
                ((account, room), self.topic_read(account, room)?)
            }
            PanelKind::Manage(account, room) => {
                let admin = self.admin_of(account, room)?;
                // Whoever may change it has its Markdown in a field.
                admin.refuses(room, EditKind::Topic)?;
                ((account, room), admin.topic.as_ref()?)
            }
            _ => return None,
        };
        Some((at, topic))
    }

    /// Whether the account may change the topic of the room in focus, as far
    /// as is known.
    pub(super) fn may_set_topic(&self) -> bool {
        self.room_in_focus()
            .is_some_and(|(account, room)| self.may_set_topic_of(account, room))
    }

    /// Whether the focused panel is one whose header has a topic to show.
    pub(super) fn has_topic_to_show(&self) -> bool {
        match self.panel_kind(self.layout.focused_panel()) {
            PanelKind::Timeline(account, room) => {
                !self.not_joined_yet(account, room)
                    && (self.topic_text(account, room).is_some() || self.may_set_topic())
            }
            _ => false,
        }
    }

    /// Drops the cards of panels that show another room by now, and has the
    /// topics that are drawn parsed.
    pub(super) fn reconcile_topics(&mut self, cx: &mut Context<'_, Self>) {
        let shown: HashMap<u64, (usize, RoomKey)> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|panel| match self.panel_kind(panel) {
                PanelKind::Timeline(account, room)
                | PanelKind::RoomInfo(account, room)
                | PanelKind::Manage(account, room) => Some((panel.raw(), (account, room))),
                _ => None,
            })
            .collect();
        self.topics
            .cards
            .retain(|panel, card| shown.get(panel) == Some(&card.at));
        self.topics
            .revealed
            .retain(|(panel, account, room)| shown.get(panel) == Some(&(*account, *room)));
        self.parse_topics(cx);
    }

    /// Masks the spoilers of the topic of `at` again: it has another one,
    /// which nobody chose to see.
    pub(super) fn mask_topic(&mut self, at: (usize, RoomKey)) {
        self.topics
            .revealed
            .retain(|(_, account, room)| (*account, *room) != at);
    }

    /// `timeline::ShowTopic`: opens the focused panel's card, or closes it.
    pub(super) fn show_topic(&mut self, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        if self.topics.close(panel.raw()) {
            self.data_revision += 1;
            cx.notify();
            return;
        }
        let PanelKind::Timeline(account, room) = self.panel_kind(panel) else {
            self.refuse("Refused: the focused panel is no room's messages", cx);
            return;
        };
        if !self.has_topic_to_show() {
            self.refuse("This room has no topic", cx);
            return;
        }
        self.topics.cards.insert(
            panel.raw(),
            Card {
                at: (account, room),
                scroll: ScrollHandle::new(),
            },
        );
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// `topic::Close`.
    pub(super) fn close_topic(&mut self, cx: &mut Context<'_, Self>) {
        if self.topics.close(self.layout.focused_panel().raw()) {
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// `topic::ScrollDown` and `topic::ScrollUp`: by most of what is seen of
    /// the card.
    pub(super) fn scroll_topic(&mut self, down: bool, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel().raw();
        let Some(scroll) = self.topics.cards.get(&panel).map(|card| &card.scroll) else {
            return;
        };
        let step: Pixels = scroll.bounds().size.height * 0.8;
        let now = scroll.offset();
        let y = if down { now.y - step } else { now.y + step };
        scroll.set_offset(point(now.x, y.clamp(-scroll.max_offset().y, px(0.))));
        cx.notify();
    }

    /// A press that was not in the card of panel `p`.
    fn topic_pressed_out(&mut self, p: u64, window: &Window, cx: &mut Context<'_, Self>) {
        self.topics.pressed_out = Some(p);
        cx.defer_in(window, move |this, _, cx| {
            if this.topics.pressed_out.take() == Some(p) && this.topics.close(p) {
                this.data_revision += 1;
                cx.notify();
            }
        });
    }

    /// A press on the topic in a header, whose click opens the card or
    /// closes it.
    pub(super) fn topic_pressed(&mut self) {
        self.topics.pressed_out = None;
    }

    /// `topic::ToggleSpoilers`.
    pub(super) fn toggle_topic_spoilers(
        &mut self,
        action: &actions::ToggleSpoilers,
        cx: &mut Context<'_, Self>,
    ) {
        match self.topic_with_spoilers(action.panel) {
            Ok(shown) => {
                if !self.topics.revealed.remove(&shown) {
                    self.topics.revealed.insert(shown);
                }
                self.status = None;
                self.data_revision += 1;
                cx.notify();
            }
            Err(why) => self.refuse(why, cx),
        }
    }

    /// `topic::Edit`: opens the Manage view of the room in focus with the
    /// keys in the topic's field.
    pub(super) fn edit_topic(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((account, room)) = self.room_in_focus() else {
            self.refuse("Refused: no room is in focus", cx);
            return;
        };
        self.topics.close(self.layout.focused_panel().raw());
        self.open_manage(account, room, window, cx);
        self.write_topic(window, cx);
    }

    /// Panel `p` where it has no focus, for a press that brings it forward.
    /// In the focused panel the keys stay in the composer, which bringing it
    /// forward would take them from.
    fn away(&self, p: u64) -> Option<u64> {
        (self.layout.focused_panel().raw() != p).then_some(p)
    }

    /// `line` of a header with `topic` in it, which opens the card of panel
    /// `p` and closes it.
    pub(super) fn topic_button(
        &self,
        line: Div,
        p: u64,
        topic: String,
        cx: &Context<'_, Self>,
    ) -> Stateful<Div> {
        let open = self.topics.is_open(p);
        let colour = self.tokens.text;
        let press = crate::a11y::click_handler(self.away(p), Box::new(actions::ShowTopic));
        line.id(SharedString::from(format!("timeline-header-{p}-topic")))
            .role(Role::Button)
            .aria_label(format!("Topic: {topic}"))
            .aria_expanded(open)
            .debug_selector(|| format!("timeline-header-{p}-topic"))
            .tooltip(self.key_tip(
                Words::OnButton("Show the whole topic".into()),
                Some(p),
                Box::new(actions::ShowTopic),
            ))
            .pressable(format!("kyubi.panel.timeline.{p}.topic"), press)
            .cursor_pointer()
            .hover(move |d| d.text_color(colour))
            .when(open, |d| d.text_color(colour))
            // The keys stay where they are, and the click that closes the
            // card finds it open.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, _| {
                    window.prevent_default();
                    this.topic_pressed();
                }),
            )
            .child(crate::emoji::text(topic))
    }

    /// The card of panel `panel`, where it is open.
    pub(super) fn render_topic_card(
        &self,
        panel: PanelId,
        account: usize,
        room: RoomKey,
        cx: &Context<'_, Self>,
    ) -> Option<AnyElement> {
        let p = panel.raw();
        let card = self.topics.cards.get(&p)?;
        let t = &self.tokens;
        let id = format!("kyubi.panel.timeline.{p}.topic_card");
        let head = div()
            .flex()
            .flex_row()
            .flex_none()
            .items_center()
            .gap(scaled(4.))
            .child(
                div()
                    .flex_1()
                    .text_size(scaled(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text_muted)
                    .child("Topic"),
            )
            .children(self.may_set_topic_of(account, room).then(|| {
                keeps_keys(self.icon_button(
                    format!("{id}.edit"),
                    Icon::Pencil,
                    "Edit the topic",
                    false,
                    Some(p),
                    Box::new(actions::Edit),
                ))
            }))
            .child(keeps_keys(self.icon_button(
                format!("{id}.info"),
                Icon::Info,
                "Room info",
                false,
                Some(p),
                Box::new(super::room_info::actions::Open),
            )))
            .child(
                keeps_keys(self.icon_button_with(
                    format!("{id}.close"),
                    Icon::Close,
                    "Close",
                    false,
                    self.away(p),
                    Box::new(actions::Close),
                ))
                .tooltip(self.key_tip(
                    Words::say("Close"),
                    Some(p),
                    Box::new(actions::Close),
                )),
            );
        let said = if let Some(topic) = self.topic_read(account, room) {
            self.draw_topic(("timeline", p), (account, room), topic, cx)
        } else {
            let text = self.topic_text(account, room);
            let shown = text.unwrap_or("This room has no topic").to_owned();
            div()
                .id(SharedString::from(format!("{id}.plain")))
                .role(Role::Paragraph)
                .aria_label(shown.clone())
                .accessibility_id(format!("kyubi.panel.timeline.{p}.topic_text"))
                .text_size(scaled(13.))
                .line_height(scaled(19.))
                .when(text.is_none(), |d| d.text_color(t.text_muted))
                .child(crate::emoji::text(shown))
                .into_any_element()
        };
        let body = div()
            .id(SharedString::from(format!("{id}.body")))
            // As a press on a message does: a link's question and a copy of
            // the selection need the keys here. The card lies over the panel,
            // which does not see the press.
            .capture_any_mouse_down(cx.listener(move |this, _, window, cx| {
                this.activate_panel(p, window, cx);
            }))
            .child(div().pr(scaled(10.)).child(said));
        let scroll = format!("{id}.scroll");
        Some(
            div()
                .id(SharedString::from(id.clone()))
                .role(Role::Group)
                .aria_label("Topic")
                .accessibility_id(id.clone())
                .debug_selector(|| format!("topic-card-{p}"))
                .absolute()
                .top(scaled(HEADER + 4.))
                .left(scaled(8.))
                .right(scaled(8.))
                .max_w(scaled(WIDEST))
                .max_h(relative(TALLEST))
                .occlude()
                .on_mouse_down_out(cx.listener(move |this, _, window, cx| {
                    this.topic_pressed_out(p, window, cx);
                }))
                .p(scaled(10.))
                .flex()
                .flex_col()
                .gap(scaled(6.))
                .rounded(RADIUS_CONTROL)
                .border(OUTLINE)
                .border_color(t.border)
                .bg(t.overlay)
                .floats()
                .child(head)
                .child(scrolled(scroll, div().min_h_0(), body).track(&card.scroll))
                .child(crate::paint::overlay_mark())
                .into_any_element(),
        )
    }

    /// Whether the account may change the topic of (`account`, `room`), as
    /// far as is known.
    pub(super) fn may_set_topic_of(&self, account: usize, room: RoomKey) -> bool {
        self.room_details(account, room)
            .is_some_and(|details| details.may_set_topic)
    }
}
