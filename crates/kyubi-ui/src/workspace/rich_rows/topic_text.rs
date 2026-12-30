// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A room's topic drawn with its formatting (D950): the blocks a message
//! is drawn as, from the same sanitizer and the same parse cache.
//!
//! Its `details` are open, and a custom emoji is its name, since nothing is
//! fetched for a topic. A spoiler is masked until it is pressed, and a link
//! acts as one in a message.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, Context, FontWeight, HighlightStyle, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    div,
};
use gpui_base::ElementExt as _;
use kyubi_core::layout::PanelId;
use kyubi_matrix::account::links::LinkCame;
use kyubi_matrix::account::rows::{RoomKey, RowKey};
use kyubi_matrix::account::topic::Topic;

use super::super::Workspace;
use super::super::link_panel::Followed;
use super::super::topic::actions;
use super::{
    HIDDEN_LINK, Prepared, Presses, RichSource, Slot, Spot, cached, clear_text, draw_blocks,
    parse_then, prepared_now, reading, text_select,
};
use crate::theme::scaled;

/// The row a selection in a topic names: no message has it.
const NO_ROW: RowKey = RowKey(u64::MAX);

/// How a topic's links came (D713): the topic is a state event, which the
/// homeserver reads too.
const IN_THE_CLEAR: LinkCame = LinkCame {
    encrypted: false,
    pooled: false,
};

/// What a topic's formatting is made from.
fn source(topic: &Topic) -> RichSource {
    match &topic.html {
        Some(html) => RichSource::html(html),
        None => RichSource {
            text: Arc::clone(&topic.text),
            plain: true,
        },
    }
}

impl Workspace {
    /// Has the topics that panels draw parsed on the background executor,
    /// where they are not yet.
    pub(in crate::workspace) fn parse_topics(&self, cx: &mut Context<'_, Self>) {
        let theme = reading(&self.tokens);
        for panel in self.layout.panels() {
            if let Some((_, topic)) = self.topic_in(panel) {
                let source = source(topic);
                if cached(&source.text, theme).is_none() {
                    parse_then(source, theme, cx, |ws| ws.data_revision += 1);
                }
            }
        }
    }

    /// `topic`, of `at`, in panel `p`, a `view`: with its formatting once it
    /// is parsed, and its text until then.
    pub(in crate::workspace) fn draw_topic(
        &self,
        (view, p): (&str, u64),
        at: (usize, RoomKey),
        topic: &Topic,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let id = format!("kyubi.panel.{view}.{p}.topic_text");
        let revealed = self.topics.revealed(p, at);
        let rich = match cached(&source(topic).text, reading(t)) {
            Some(Slot::Done(rich)) => rich,
            Some(Slot::Pending) | None => None,
        };
        let label = match &rich {
            Some(rich) if revealed => clear_text(rich),
            _ => topic.text.to_string(),
        };
        let shown = match &rich {
            Some(rich) => self.topic_blocks((p, at), &id, rich, revealed, cx),
            None => div().child(crate::emoji::text(topic.text.to_string())),
        };
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Paragraph)
            .aria_label(label)
            .accessibility_id(id)
            .debug_selector(|| format!("topic-text-{p}"))
            .min_w_0()
            .text_size(scaled(13.))
            .line_height(scaled(19.))
            .child(shown)
            // A selection stays in the topic (D207).
            .contain_text_selection("text")
            .into_any_element()
    }

    /// The blocks of a topic in panel `p`, drawn under the name `id`.
    fn topic_blocks(
        &self,
        (p, (account, room)): (u64, (usize, RoomKey)),
        id: &str,
        rich: &Arc<Prepared>,
        revealed: bool,
        cx: &Context<'_, Self>,
    ) -> gpui::Div {
        let workspace = cx.weak_entity();
        let t = &self.tokens;
        let name = format!("{p}-topic");
        let presses = Presses {
            link: Rc::new(move |link, ask| {
                Box::new(actions::OpenLink {
                    panel: Some(p),
                    link,
                    ask,
                })
            }),
            spoiler: Rc::new(move || Box::new(actions::ToggleSpoilers { panel: Some(p) })),
        };
        let blocks = draw_blocks(rich, revealed, t, &|_| true, |at, block, left| {
            let spot = Spot {
                place: (p, NO_ROW, at),
                order: text_select::order(at, 0),
                name: &name,
                id,
                revealed,
                picked: &self.picked,
                presses: &presses,
                account: Some(account),
                actor: HighlightStyle::default(),
                emoji: &|_| None,
                workspace: &workspace,
                links_in: Some((account, room, IN_THE_CLEAR)),
            };
            let (line, _layout) = self.draw_block(rich, block, &spot, cx);
            let line = line.ml(left);
            let line = if block.fold.summary.is_some() {
                line.font_weight(FontWeight::BOLD)
            } else {
                line
            };
            line.into_any_element()
        });
        blocks.children(rich.shortened.then(|| {
            div()
                .text_size(scaled(12.))
                .text_color(t.text_muted)
                .child("The end of this topic is not shown")
        }))
    }

    /// The topic that panel `raw`, or the focused one, shows.
    fn topic_shown(
        &self,
        raw: Option<u64>,
    ) -> Result<(PanelId, (usize, RoomKey), &Topic), &'static str> {
        let panel = match raw {
            Some(raw) => self.panel_numbered(raw).ok_or("Refused: no such panel")?,
            None => self.layout.focused_panel(),
        };
        let (at, topic) = self
            .topic_in(panel)
            .ok_or("Refused: the panel shows no topic")?;
        Ok((panel, at, topic))
    }

    /// Panel `raw`, or the focused one, with the room whose topic it shows,
    /// where that has a spoiler.
    pub(in crate::workspace) fn topic_with_spoilers(
        &self,
        raw: Option<u64>,
    ) -> Result<(u64, usize, RoomKey), &'static str> {
        let (panel, (account, room), topic) = self.topic_shown(raw)?;
        prepared_now(&source(topic), reading(&self.tokens))
            .filter(|rich| rich.has_spoilers())
            .map(|_| (panel.raw(), account, room))
            .ok_or("Refused: the topic has no spoilers")
    }

    /// The link `action` names, with the panel and the account it is
    /// followed from. No masked spoiler hides it (B38).
    pub(in crate::workspace) fn find_topic_link(
        &self,
        action: &actions::OpenLink,
    ) -> Result<Followed, &'static str> {
        let (panel, at, topic) = self.topic_shown(action.panel)?;
        let rich = prepared_now(&source(topic), reading(&self.tokens));
        let rich = rich.ok_or("Refused: the topic has no links")?;
        let href = rich
            .links
            .get(action.link)
            .ok_or("Refused: the topic has no such link")?;
        if rich.in_spoiler(action.link) && !self.topics.revealed(panel.raw(), at) {
            return Err(HIDDEN_LINK);
        }
        Ok(Followed {
            panel: panel.raw(),
            account: at.0,
            room: at.1,
            thread: false,
            row: None,
            href: href.clone(),
            text: Some(rich.link_text(action.link)),
            drawn: format!(".{}.topic_text.link.{}", panel.raw(), action.link),
            pooled: false,
        })
    }

    /// `topic::OpenLink`: does with a link of the topic what
    /// `timeline::OpenLink` does with a message's, and closes the card it was
    /// in, which would lie over the question or what opens.
    pub(in crate::workspace) fn open_topic_link(
        &mut self,
        action: &actions::OpenLink,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match self.find_topic_link(action) {
            Ok(link) => {
                if self.topics.close(link.panel) {
                    // Whatever pressed the link: a question it asks is
                    // answered with the keys, which a composer would take.
                    self.activate_panel(link.panel, window, cx);
                }
                self.data_revision += 1;
                self.open_followed(link, action.ask, window, cx);
            }
            Err(why) => self.refuse(why, cx),
        }
    }
}
