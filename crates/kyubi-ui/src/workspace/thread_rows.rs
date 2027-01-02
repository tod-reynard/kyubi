// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a room's main timeline shows of threads
//! ([features-and-mscs.md, Threads](../../../../docs/features-and-mscs.md#threads)):
//! under a thread root's row, its reply count, its latest reply and, where
//! the threads module is active, its unread mark; under a thread reply
//! shown inline, because the timeline does not hide thread replies (the
//! module is off), an "in thread" link to its root.
//!
//! The actor carries both in the row ([`RowThread`]). Whether a root shows
//! as unread is the core's `thread_badge` over the thread's facts
//! (TH-3 to TH-5), asked here. The link is `timeline::SelectThreadRoot`
//! (`g r`), a core timeline action, because the module's `threads::`
//! actions are installed only where the module is active (D25).

use std::fmt::Write as _;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
};
use kyubi_core::levels::everyone::RoomMentions;
use kyubi_core::thread_rules::{ThreadBadge, ThreadMark, thread_badge};
use kyubi_matrix::account::focused::FocusTarget;
use kyubi_matrix::account::rows::{RootSummary, RowKey, RowThread, TimelineRow};
use kyubi_matrix::account::threads::ThreadKey;

use super::page_turns::AskedBy;
use super::quotes::{sender_said, words};
use super::threads::{badge_text, mark_name};
use super::timeline_view::{RowButton, THREADS};
use super::{PanelKind, Workspace};
use crate::a11y::Pressable as _;
use crate::accounts::{SelectRow, SelectThreadRoot};
use crate::actions::ActivatePanel;
use crate::assets::{Icon, icon};
use crate::snapshot::RowThreadSnap;
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled, shape::Depth as _};

/// The text of an inline reply's link to its root.
pub(super) const IN_THREAD_TEXT: &str = "in thread";

/// A root's badge, the core's answer over its facts, once they are read, in
/// a room where `@room` counts as `setting`.
fn root_badge(summary: &RootSummary, setting: RoomMentions) -> Option<ThreadBadge> {
    summary.info.map(|info| thread_badge(info.facts(setting)))
}

/// How many replies a thread has, in words. 0 is a count nobody knows, or
/// a thread whose replies were all deleted: it is only named a thread.
pub(super) fn replies_text(replies: u32) -> String {
    match replies {
        0 => "Thread".to_owned(),
        1 => "1 reply".to_owned(),
        n => format!("{n} replies"),
    }
}

/// What a root's row says of its thread: its reply count, its latest
/// reply, and its badge where the facts are read and something is unread.
pub(super) fn root_text(summary: &RootSummary, setting: RoomMentions) -> String {
    let mut text = replies_text(summary.replies);
    if let Some(latest) = &summary.latest {
        text.push_str(", latest ");
        if let Some(sender) = sender_said(latest) {
            let _written = write!(text, "{sender}: ");
        }
        text.push_str(&words(latest));
    }
    if let Some(badge) = root_badge(summary, setting)
        && !matches!(badge.mark, ThreadMark::None)
    {
        text.push_str(", ");
        text.push_str(&badge_text(badge));
    }
    text
}

/// What a row's thread part adds to its accessible label.
pub(super) fn label_part(thread: &RowThread, setting: RoomMentions) -> String {
    match thread {
        RowThread::Root(summary) => root_text(summary, setting),
        RowThread::Reply { .. } => IN_THREAD_TEXT.to_owned(),
    }
}

/// A row's thread part, for its snapshot.
pub(super) fn snap(thread: &RowThread, setting: RoomMentions) -> RowThreadSnap {
    match thread {
        RowThread::Root(summary) => {
            let badge = root_badge(summary, setting);
            RowThreadSnap {
                thread: summary.thread.0,
                role: "root",
                replies: Some(summary.replies),
                latest: summary
                    .latest
                    .as_ref()
                    .map(|latest| (sender_said(latest).unwrap_or_default(), words(latest))),
                mark: badge.map(|b| mark_name(b.mark)),
                count: badge.map(|b| b.count),
                mentions: badge.map(|b| b.mentions),
            }
        }
        RowThread::Reply { thread } => RowThreadSnap {
            thread: thread.0,
            role: "reply",
            replies: None,
            latest: None,
            mark: None,
            count: None,
            mentions: None,
        },
    }
}

/// Why `timeline::SelectThreadRoot` did nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RootRefusal {
    /// The row is not a thread reply.
    NotInThread,
    /// The thread's root is not among the loaded rows: it opens in an
    /// event panel (D68, `focused.rs`).
    NotLoaded(ThreadKey),
}

impl RootRefusal {
    fn text(self) -> &'static str {
        match self {
            Self::NotInThread => "Refused: that message is not in a thread",
            Self::NotLoaded(_) => "Refused: the thread's root is not loaded",
        }
    }
}

/// The loaded row that roots the thread row `row` replies in.
pub(super) fn root_of<'a>(
    rows: impl IntoIterator<Item = &'a TimelineRow> + Clone,
    row: RowKey,
) -> Result<RowKey, RootRefusal> {
    let thread = rows
        .clone()
        .into_iter()
        .find(|r| r.key == row)
        .and_then(|r| match &r.thread {
            Some(RowThread::Reply { thread }) => Some(*thread),
            _ => None,
        })
        .ok_or(RootRefusal::NotInThread)?;
    rows.into_iter()
        .find(|r| matches!(&r.thread, Some(RowThread::Root(s)) if s.thread == thread))
        .map(|r| r.key)
        .ok_or(RootRefusal::NotLoaded(thread))
}

impl Workspace {
    /// The thread part under a main-timeline row of panel `p`: a root's
    /// summary as a `Status`, or an inline reply's link to its root. A press
    /// on the summary opens the thread where the threads module is on for the
    /// panel's account; where it is off nothing would, so it is text alone
    /// (D650).
    pub(super) fn render_row_thread(&self, p: u64, row: &TimelineRow) -> Option<AnyElement> {
        let t = &self.tokens;
        let id = format!("kyubi.panel.timeline.{p}.row.{}.thread", row.key.0);
        let element = match row.thread.as_ref()? {
            RowThread::Root(summary) => {
                let key = row.key.0;
                let place = self
                    .panel_numbered(p)
                    .and_then(|panel| self.message_panel(panel));
                let setting = place.map_or(RoomMentions::Mention, |at| {
                    self.room_mentions(at.account, at.room)
                });
                let text = root_text(summary, setting);
                let line = format!("thread-{p}-{key}");
                let opens = place.is_some_and(|at| {
                    self.features.account_active(at.account, THREADS) == Some(true)
                });
                let said = if opens { t.link } else { t.text_muted };
                let unread = root_badge(summary, setting)
                    .is_some_and(|b| matches!(b.mark, ThreadMark::Unread | ThreadMark::Mention));
                div()
                    .id(SharedString::from(format!("thread-{p}-{}", row.key.0)))
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .map(|d| {
                        if !opens {
                            return d.accessibility_id(id);
                        }
                        d.pressable(id, move |_, window, cx| {
                            // The row is selected and its thread opened, as
                            // `threads::Open` on the selected row does.
                            cx.stop_propagation();
                            window.dispatch_action(Box::new(ActivatePanel { panel: p }), cx);
                            window.dispatch_action(Box::new(SelectRow { row: key }), cx);
                            if let Some(open) = RowButton::Thread.action(cx) {
                                window.dispatch_action(open, cx);
                            }
                        })
                        .cursor_pointer()
                        .hover(|d| d.border_color(t.border))
                    })
                    .self_start()
                    .max_w_full()
                    .h(scaled(24.))
                    .px(scaled(8.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(7.))
                    .rounded(RADIUS_CONTROL)
                    .border(OUTLINE)
                    .stands_out(false)
                    .border_color(t.divider)
                    .bg(t.surface_raised)
                    .text_size(scaled(11.5))
                    .child(icon(Icon::Thread, 12.).text_color(said))
                    .when(unread, |d| {
                        d.child(div().flex_none().size(scaled(6.)).rounded_full().bg(t.link))
                    })
                    .child(
                        div()
                            .flex_none()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(said)
                            .child(replies_text(summary.replies)),
                    )
                    .children(summary.latest.as_ref().zip(place).map(|(latest, at)| {
                        self.latest_line((at.account, at.room), latest, &line)
                            .text_color(t.text_muted)
                    }))
                    .into_any_element()
            }
            RowThread::Reply { .. } => {
                let key = row.key.0;
                div()
                    .id(SharedString::from(format!("thread-{p}-{key}")))
                    .role(Role::Link)
                    .aria_label(IN_THREAD_TEXT)
                    .cursor_pointer()
                    .self_start()
                    .text_size(scaled(11.5))
                    .text_color(t.link)
                    .pressable(id, move |_, window, cx| {
                        cx.stop_propagation();
                        window.dispatch_action(Box::new(SelectThreadRoot { row: Some(key) }), cx);
                    })
                    .child(IN_THREAD_TEXT)
                    .into_any_element()
            }
        };
        Some(element)
    }

    /// `timeline::SelectThreadRoot`: selects, in the focused timeline, the
    /// root of the thread that row `row`, or else the selected row, replies
    /// in. Says in the status line why it refuses.
    /// `timeline::SelectThreadRoot`: selects the root of the thread `row`
    /// (else the selected row) replies in, among the timeline's loaded
    /// rows; a root the timeline has not loaded opens in an event panel
    /// from the timeline (D68), and the timeline's selection stays.
    pub(super) fn select_thread_root(
        &mut self,
        row: Option<u64>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel();
        let PanelKind::Timeline(account, room) = self.panel_kind(panel) else {
            return;
        };
        let p = panel.raw();
        let Some(row) = row
            .map(RowKey)
            .or_else(|| self.timeline_ui.get(&p).and_then(|u| u.selected))
        else {
            self.status = Some("Refused: select a message first".into());
            cx.notify();
            return;
        };
        let found = self
            .accounts
            .get(account)
            .and_then(|m| m.timelines.get(&room))
            .map_or(Err(RootRefusal::NotInThread), |rows| {
                root_of(rows.iter(), row)
            });
        match found {
            Ok(root) => {
                // Selected where the core finds its row, and scrolled into
                // view.
                if !self.jump_to_row(panel, root, Some(row.0), AskedBy::Press, cx) {
                    self.status = Some("Refused: that message is not here any more".into());
                }
            }
            Err(RootRefusal::NotLoaded(thread)) => {
                let target = FocusTarget::Thread(thread);
                self.open_focused(panel, account, room, target, window, cx);
            }
            Err(refusal) => self.status = Some(refusal.text().into()),
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use kyubi_core::thread_rules::{Subscription, UnreadCounts};
    use kyubi_matrix::account::rows::{
        QuoteShown, QuoteText, ReplyPreview, RowContent, SendState, SentAs,
    };
    use kyubi_matrix::account::threads::{Counts, ThreadInfo};

    use super::*;

    fn row(key: u64, thread: Option<RowThread>) -> TimelineRow {
        TimelineRow {
            time: None,
            key: RowKey(key),
            sender: None,
            sender_name: "Carol".to_owned(),
            sender_id: None,
            own: false,
            send_state: SendState::Remote,
            content: RowContent::Message {
                body: format!("message {key}"),
                sent_as: SentAs::Text,
            },
            pool: None,
            source: None,
            pooled_html: None,
            fallback: None,
            poll: None,
            thread,
            pinned: false,
            face: kyubi_matrix::account::avatars::Face::default(),
            mention: false,
            everyone: false,
            edited: false,
            reply: None,
            reactions: Vec::new(),
            readers: Vec::new(),
        }
    }

    /// A reply by `name` that says `text`.
    fn said(name: &str, text: &str) -> ReplyPreview {
        ReplyPreview {
            shown: QuoteShown::Own,
            sender_name: name.to_owned(),
            text: Some(QuoteText::Said(text.to_owned())),
            ..ReplyPreview::default()
        }
    }

    /// A latest reply that may not be read, or whose sender has no display
    /// name, is told of without what may not be said.
    #[test]
    fn a_roots_part_says_no_more_than_a_quote() {
        let told = |latest: ReplyPreview| {
            let mut root = summary(None);
            root.latest = Some(latest);
            root_text(&root, RoomMentions::Mention)
        };
        let ignored = ReplyPreview {
            shown: QuoteShown::Ignored,
            ..ReplyPreview::default()
        };
        assert_eq!(
            told(ignored),
            "2 replies, latest A message from someone you ignore"
        );
        let unnamed = ReplyPreview {
            named_by_id: true,
            ..said("@bob:example.org", "hello")
        };
        assert_eq!(
            told(unnamed),
            "2 replies, latest A sender without a display name: hello"
        );
    }

    fn summary(info: Option<ThreadInfo>) -> RootSummary {
        RootSummary {
            thread: ThreadKey(7),
            replies: 2,
            latest: Some(said("Bob", "a\n\n reply")),
            info,
        }
    }

    fn info(subscription: Subscription, messages: u64, mentions: u64) -> ThreadInfo {
        ThreadInfo {
            subscription,
            participated: false,
            mentioned: mentions > 0,
            counts: Counts {
                unread: UnreadCounts {
                    messages,
                    notifications: messages,
                    mentions,
                },
                everyone: 0,
            },
        }
    }

    /// A root's text and snapshot carry its summary, and its mark is the
    /// core's `thread_badge` over its facts: none before they are read, and
    /// `quiet` for an unread thread not treated as subscribed (TH-5).
    #[test]
    fn a_roots_part_is_its_summary_and_the_cores_badge() {
        let unread = summary(Some(info(Subscription::Subscribed, 3, 0)));
        assert_eq!(
            root_text(&unread, RoomMentions::Mention),
            "2 replies, latest Bob: a reply, 3 unread"
        );
        let s = snap(&RowThread::Root(Arc::new(unread)), RoomMentions::Mention);
        assert_eq!((s.thread, s.role, s.replies), (7, "root", Some(2)));
        assert_eq!(s.mark, Some("unread"));
        assert_eq!((s.count, s.mentions), (Some(3), Some(0)));
        assert_eq!(s.latest, Some(("Bob".to_owned(), "a reply".to_owned())));

        let quiet = summary(Some(info(Subscription::Unsubscribed, 3, 0)));
        assert_eq!(
            snap(
                &RowThread::Root(Arc::new(quiet.clone())),
                RoomMentions::Mention
            )
            .mark,
            Some("quiet")
        );
        assert_eq!(
            root_text(&quiet, RoomMentions::Mention),
            "2 replies, latest Bob: a reply, unread, not counted"
        );

        let unread_mention = summary(Some(info(Subscription::Unavailable, 1, 1)));
        assert_eq!(
            snap(
                &RowThread::Root(Arc::new(unread_mention)),
                RoomMentions::Mention
            )
            .mark,
            Some("mention")
        );

        let unknown = summary(None);
        assert_eq!(
            root_text(&unknown, RoomMentions::Mention),
            "2 replies, latest Bob: a reply"
        );
        assert_eq!(
            snap(&RowThread::Root(Arc::new(unknown)), RoomMentions::Mention).mark,
            None
        );

        let read = summary(Some(info(Subscription::Subscribed, 0, 0)));
        assert_eq!(
            root_text(&read, RoomMentions::Mention),
            "2 replies, latest Bob: a reply"
        );
        let mut one = summary(None);
        one.replies = 1;
        one.latest = None;
        assert_eq!(root_text(&one, RoomMentions::Mention), "1 reply");
    }

    /// An inline reply's part is its link, and `SelectThreadRoot` finds the
    /// loaded root of its thread, or says why not.
    #[test]
    fn an_inline_reply_links_to_its_loaded_root() {
        let reply = RowThread::Reply {
            thread: ThreadKey(7),
        };
        assert_eq!(label_part(&reply, RoomMentions::Mention), IN_THREAD_TEXT);
        let s = snap(&reply, RoomMentions::Mention);
        assert_eq!(
            (s.thread, s.role, s.replies, s.mark),
            (7, "reply", None, None)
        );

        let rows = [
            row(1, Some(RowThread::Root(Arc::new(summary(None))))),
            row(2, None),
            row(3, Some(reply.clone())),
            row(
                4,
                Some(RowThread::Reply {
                    thread: ThreadKey(8),
                }),
            ),
        ];
        assert_eq!(root_of(rows.iter(), RowKey(3)), Ok(RowKey(1)));
        assert_eq!(
            root_of(rows.iter(), RowKey(2)),
            Err(RootRefusal::NotInThread)
        );
        assert_eq!(
            root_of(rows.iter(), RowKey(1)),
            Err(RootRefusal::NotInThread)
        );
        assert_eq!(
            root_of(rows.iter(), RowKey(9)),
            Err(RootRefusal::NotInThread)
        );
        assert_eq!(
            root_of(rows.iter(), RowKey(4)),
            Err(RootRefusal::NotLoaded(ThreadKey(8)))
        );
    }
}
