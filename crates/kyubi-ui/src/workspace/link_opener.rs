// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The link opener
//! ([privacy-and-security.md, Links and permalinks](../../../../docs/privacy-and-security.md#matrix-leak-controls);
//! inventory row 9; D6, D16).
//!
//! A link in a message (`timeline::OpenLink`) gets the action the core's
//! `link_action_for` gives for the panel's network policy (LA-1 to LA-11):
//! the workspace keeps the policy each account was started under, and reads
//! the resolved `network.require_tor` for it when a link is opened
//! ([`Workspace::panel_policy`]). Where the setting cannot be read, the
//! policy is not known, and the core answers as for the strictest one
//! (LA-11). The answer is carried out as it stands:
//!
//! - `OpenInApp`: the panel's account finds what the Matrix link names
//!   (`rich_rows.rs`), and the core's `link_opens` says what opens: a
//!   joined room, or a question before a join or a new chat, which the
//!   panel asks here; `link::Confirm` sends the link again, confirmed;
//! - `Confirm`: the panel asks first, showing the full link and, for a
//!   `proxy` account, that the browser does not use the proxy;
//!   `link::Confirm` (`enter`) opens it in the browser and `link::Copy`
//!   (`c`, `ctrl-c`) copies it instead;
//! - `CopyOnly`: the panel offers "Copy link" alone, and `link::Confirm`
//!   copies;
//! - `Refuse`: the status line says so, and nothing happens.
//!
//! The one call that hands a link to the operating system is
//! [`open_in_browser`]. It asks the core again with the policy as it stands
//! when the user confirms, and opens nothing unless the answer is still
//! `Confirm`. The question keeps the link it showed; it is never read again
//! from the message, which an edit could change. `link::Cancel` (`escape`)
//! drops the question.
//!
//! One question waits a panel: while it, a pooled row's confirmation or a
//! send's confirmation waits, another link is refused with a reason in the
//! status line (TODO.md, "Matrix links in the shell", for the core's rule).
//! The dialog's label and the snapshot name what is asked, never the link,
//! which may hold a Matrix identifier: the link itself is drawn as text
//! with no role or label, as the source panel's JSON is.
//!
//! `link::OpenUri` takes a `matrix:` URI as its argument, as the operating
//! system would hand one over (TODO.md, "Matrix links in the shell": the
//! hand-over itself waits for the single-instance lock). The text is read
//! with the core's `MatrixUri::parse` (ID-9) and goes to the focused
//! timeline's account as a link in a message would, never confirmed: its
//! `action` changes nothing (LA-10), so a join or a new chat asks first.
//!
//! The way back: `timeline::CopyPermalink` (`shift-y`) copies the selected
//! row's `matrix.to` permalink, which the panel's account writes through
//! the core (`kyubi_matrix::account::links::permalink`, ID-13, ID-14). The
//! permalink is text that contacts nothing (inventory row 10); it goes to
//! the clipboard alone, never to the status line, a snapshot or a log.

use gpui::{
    AnyElement, App, Context, IntoElement, ParentElement as _, Role, Styled as _, Window, div,
};
use kyubi_core::egress::{LinkAction, LinkFacts, PanelPolicy, link_action_for};
use kyubi_core::ids::MatrixUri;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::links::{LinkCommand, permalink_reply};

use super::questions::Answer;
use super::status::StatusLine;
use super::{PanelKind, Workspace};
use crate::clipboard::{self, ClipboardError};
use crate::settings::SettingsGlobal;
use crate::snapshot::LinkAskSnap;
use crate::theme::scaled;

/// The answers to a link's question, `matrix:` URIs given as text, and
/// permalinks.
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument struct holds a string"
    )]

    gpui::actions!(
        link,
        [
            /// Do what the link's question asks: open the link in the
            /// browser, copy it where the account copies only, join the room
            /// or start the chat it names.
            Confirm,
            /// Copy the link the question shows, and open nothing.
            Copy,
            /// Drop the question; nothing happens.
            Cancel,
        ]
    );

    gpui::actions!(
        timeline,
        [
            /// Copy the selected row's permalink, a `matrix.to` link to its
            /// event through the room's servers, written by the panel's
            /// account. Nothing is fetched.
            CopyPermalink,
        ]
    );

    /// Open a `matrix:` URI given as text in the focused timeline's account,
    /// as a link in a message opens: a joined room opens, and a join or a
    /// new chat asks first, whatever the URI's `action` says. What the
    /// operating system's hand-over of a URI is to dispatch.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = link)]
    pub struct OpenUri {
        /// The URI, such as `matrix:roomid/room:example.org`.
        pub uri: String,
    }
}

/// What the status line says of a link refused because a question waits
/// in its panel.
pub(super) const LINK_WAITS: &str = "Refused: a question waits for an answer in this panel";

/// What the status line says of a join or a chat the user agreed to, done
/// when they were elsewhere.
pub(super) const LINK_DONE: &str = "What the link asked for is done: it is in the room list";

/// What a question offers to copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Copied {
    /// A link.
    Link(String),
    /// The text that a bot's button copies (D921).
    Text(String),
}

impl Copied {
    /// The link or the text.
    pub(super) fn as_str(&self) -> &str {
        match self {
            Self::Link(said) | Self::Text(said) => said,
        }
    }
}

/// A question a panel asks before it acts on a link, with the link
/// it shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum LinkAsk {
    /// The core's `Confirm`: open the link in the browser.
    Open {
        /// The link, as the dialog shows it.
        href: String,
        /// Whether the browser's traffic misses the account's proxy.
        bypasses_proxy: bool,
    },
    /// The core's `CopyOnly`: offer to copy the link; or copy the text that
    /// a bot's button copies.
    Copy {
        /// The link or the text.
        href: Copied,
    },
    /// The core's `AskJoin`: join the room the Matrix link names.
    Join {
        /// The link.
        href: String,
    },
    /// The core's `AskChat`: start a direct chat with the user the Matrix
    /// link names.
    Chat {
        /// The link.
        href: String,
    },
}

impl LinkAsk {
    /// Asks before `href` is copied.
    pub(super) const fn copy(href: String) -> Self {
        Self::Copy {
            href: Copied::Link(href),
        }
    }

    /// Asks before `text`, which a bot's button copies, is.
    pub(super) const fn copy_text(text: String) -> Self {
        Self::Copy {
            href: Copied::Text(text),
        }
    }

    /// What the question offers to copy.
    fn copied(self) -> Copied {
        match self {
            Self::Copy { href } => href,
            ask => Copied::Link(ask.href().to_owned()),
        }
    }

    /// The text the question shows, where that is no link.
    const fn shown_text(&self) -> Option<&String> {
        match self {
            Self::Copy {
                href: Copied::Text(text),
            } => Some(text),
            _ => None,
        }
    }

    /// The link the question shows, or the text.
    pub(super) fn href(&self) -> &str {
        match self {
            Self::Copy { href } => href.as_str(),
            Self::Open { href, .. }
            // Only what is copied may be no link.
            | Self::Join { href }
            | Self::Chat { href } => href,
        }
    }

    /// What is asked, as snapshots name it.
    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::Open { .. } => "open",
            Self::Copy { .. } if self.shown_text().is_some() => "text",
            Self::Copy { .. } => "copy",
            Self::Join { .. } => "join",
            Self::Chat { .. } => "chat",
        }
    }

    /// Whether the dialog warns that the browser misses the proxy.
    pub(super) fn bypasses_proxy(&self) -> bool {
        matches!(
            self,
            Self::Open {
                bypasses_proxy: true,
                ..
            }
        )
    }

    /// The question, without the link, which the dialog draws below it.
    pub(super) fn text(&self) -> String {
        match self {
            Self::Open {
                bypasses_proxy: true,
                ..
            } => "Open this link in the browser? The browser does not use this account's proxy: \
                  the site learns your real address, your browser and the time."
                .to_owned(),
            Self::Open { .. } => "Open this link in the browser? The site learns your address, \
                                  your browser and the time."
                .to_owned(),
            Self::Copy { .. } if self.shown_text().is_some() => {
                "Copy this text? A bot wrote it: read it before you paste it, above all in a \
                 terminal."
                    .to_owned()
            }
            Self::Copy { .. } => {
                "This account never opens links in the browser. Copy the link?".to_owned()
            }
            Self::Join { .. } => "This account has not joined the room this link names. Join \
                                  it? The servers the link names may learn that it was followed."
                .to_owned(),
            Self::Chat { .. } => "This account has no direct chat with the user this link \
                                  names. Start one? It creates a room and invites them."
                .to_owned(),
        }
    }

    /// The answers the dialog has buttons for.
    fn answers(&self) -> Vec<Answer> {
        let (yes, copies) = match self {
            Self::Open { .. } => ("Open in the browser", true),
            Self::Copy { .. } if self.shown_text().is_some() => ("Copy the text", false),
            Self::Copy { .. } => ("Copy link", false),
            Self::Join { .. } => ("Join", true),
            Self::Chat { .. } => ("Start the chat", true),
        };
        let mut answers = vec![Answer::strong("yes", yes.to_owned(), actions::Confirm)];
        if copies {
            answers.push(Answer::plain("copy", "Copy link".to_owned(), actions::Copy));
        }
        answers.push(Answer::cancel(actions::Cancel));
        answers
    }
}

/// What the core's link decision reads of a link (`LinkFacts`): the one
/// reading of it that a bot's button gets too.
pub(super) fn facts(href: &str) -> LinkFacts {
    kyubi_matrix::account::links::link_facts(href)
}

/// The text that `ask` offers to copy, each line of it, with its characters
/// all seen; none where it asks about a link.
fn shown_text(ask: &LinkAsk) -> Option<impl IntoElement> {
    let text = kyubi_matrix::account::buttons::shown_whole(ask.shown_text()?);
    let lines = text.lines().map(|line| {
        let line = if line.is_empty() { " " } else { line };
        div().child(line.to_owned())
    });
    let lines: Vec<_> = lines.collect();
    let shown = div().flex().flex_col().font_family(crate::assets::MONO);
    Some(shown.children(lines))
}

/// Hands `href` to the operating system's browser: the one call that does
/// (rust.md, Sanctioned sites; privacy-and-security.md, inventory row 9).
/// It asks the core's `link_action_for` with `policy`, the panel's policy
/// as it stands now, and opens the link only on `Confirm` (LA-2, LA-6,
/// LA-11), so a `tor` or `tor-external` account, `network.require_tor`, or
/// a policy not known never reaches the browser.
#[expect(
    clippy::disallowed_methods,
    reason = "the link opener: the browser hop happens only on the core's Confirm for the panel's policy (D6, D16; inventory row 9)"
)]
pub(super) fn open_in_browser(
    href: &str,
    policy: PanelPolicy,
    cx: &App,
) -> Result<(), &'static str> {
    match link_action_for(&facts(href), policy) {
        LinkAction::Confirm { .. } => {
            cx.open_url(href);
            Ok(())
        }
        LinkAction::OpenInApp | LinkAction::CopyOnly | LinkAction::Refuse => {
            Err("Refused: this account does not open links in the browser")
        }
    }
}

impl Workspace {
    /// What the workspace knows of account `account`'s network policy: the
    /// policy it was started under, and the resolved `network.require_tor`
    /// for it. Where the setting cannot be read, or there is no settings
    /// store, the policy is not known, which the core answers as the
    /// strictest one (LA-11). It is not known either while the account is
    /// on its way to another connection or did not get it: the user may
    /// have chosen one the browser does not go through (D541).
    pub(super) fn panel_policy(&self, account: usize, cx: &App) -> PanelPolicy {
        if self.reroutes.unsettled(account) {
            return PanelPolicy::Unknown;
        }
        self.policy_it_has(account, cx)
    }

    /// The same of the connection account `account` has, whatever it is to
    /// get.
    pub(super) fn policy_it_has(&self, account: usize, cx: &App) -> PanelPolicy {
        let Some(model) = self.accounts.get(account) else {
            return PanelPolicy::Unknown;
        };
        let acct = model.acct.to_string();
        let require_tor = cx
            .try_global::<SettingsGlobal>()
            .and_then(|settings| {
                settings
                    .0
                    .stack(&kyubi_settings::store::Context::Account {
                        account: &acct,
                        place: kyubi_settings::store::Place::Account,
                    })
                    .and_then(|stack| stack.group::<kyubi_settings::groups::Network>())
                    .ok()
            })
            .map(|group| group.require_tor);
        match require_tor {
            Some(require_tor) => PanelPolicy::Known {
                policy: model.policy,
                require_tor,
            },
            None => PanelPolicy::Unknown,
        }
    }

    /// Puts `ask` before the user in panel `panel`, which shows the
    /// message the link is in, unless a question already waits there.
    pub(super) fn ask_link(&mut self, panel: u64, ask: LinkAsk, cx: &mut Context<'_, Self>) {
        let deleting = self.edits.is_asking(panel);
        let sends = self.thread_send_confirming(panel);
        let ui = self.timeline_ui.entry(panel).or_default();
        if deleting
            || sends
            || ui.link.is_some()
            || ui.confirm.is_some()
            || ui.send_confirm.is_some()
        {
            self.status = Some(LINK_WAITS.into());
        } else {
            ui.link = Some(ask);
            self.status = None;
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The focused panel's question, taken from it, with the panel's
    /// account.
    fn take_link(&mut self) -> Option<(u64, usize, LinkAsk)> {
        let panel = self.layout.focused_panel();
        let account = self.message_panel(panel)?.account;
        let ask = self.timeline_ui.get_mut(&panel.raw())?.link.take()?;
        Some((panel.raw(), account, ask))
    }

    /// `link::Confirm`: does what the focused panel's question asks.
    pub(super) fn link_confirm(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((panel, account, ask)) = self.take_link() else {
            return;
        };
        match ask {
            LinkAsk::Open { href, .. } => {
                let policy = self.panel_policy(account, cx);
                self.status = Some(match open_in_browser(&href, policy, cx) {
                    Ok(()) => "Link opened in the browser".into(),
                    Err(why) => why.into(),
                });
            }
            LinkAsk::Copy { href } => self.copy_link(&href, cx),
            LinkAsk::Join { href } | LinkAsk::Chat { href } => {
                self.send_link(panel, account, href, true, window, cx);
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `link::Copy`: copies the link the focused panel's question shows.
    pub(super) fn link_copy(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((panel, _, ask)) = self.take_link() else {
            return;
        };
        self.chat_declined(panel, window, cx);
        self.copy_link(&ask.copied(), cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// `link::Cancel`: drops the focused panel's question.
    pub(super) fn link_cancel(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some((panel, ..)) = self.take_link() {
            self.chat_declined(panel, window, cx);
            self.status = None;
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// `link::OpenUri`: reads `uri` with the core's parser and sends it to
    /// the focused timeline's account, unconfirmed, as a link in a message
    /// is sent.
    pub(super) fn open_uri(&mut self, uri: &str, window: &mut Window, cx: &mut Context<'_, Self>) {
        let focused = self.layout.focused_panel();
        let PanelKind::Timeline(account, _) = self.panel_kind(focused) else {
            self.status = Some("Refused: open a matrix: URI from a room's timeline".into());
            cx.notify();
            return;
        };
        if MatrixUri::parse(uri).is_err() {
            self.status = Some("Refused: not a matrix: URI".into());
            cx.notify();
            return;
        }
        if self.link_asking(focused.raw()) {
            self.status = Some(LINK_WAITS.into());
            cx.notify();
            return;
        }
        self.send_link(focused.raw(), account, uri.to_owned(), false, window, cx);
    }

    /// `timeline::CopyPermalink`: asks the focused timeline's account for
    /// the selected row's permalink and puts it on the clipboard.
    pub(super) fn copy_permalink(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        // The copy is made once the account has answered, when nothing
        // tells any more who asked for it.
        if self.copy_withheld("Permalink", cx) {
            return;
        }
        let focused = self.layout.focused_panel();
        let PanelKind::Timeline(account, room) = self.panel_kind(focused) else {
            self.status = Some("Refused: the focused panel is no timeline".into());
            cx.notify();
            return;
        };
        let panel = focused.raw();
        let Some(row) = self.timeline_ui.get(&panel).and_then(|ui| ui.selected) else {
            self.status = Some("Refused: no message selected".into());
            cx.notify();
            return;
        };
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let (done, answer) = permalink_reply();
        let command = LinkCommand::Permalink { room, row, done };
        if model.handle.command(Command::Links(command)).is_err() {
            self.status = Some("Refused: the account is not connected".into());
            cx.notify();
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.update(cx, |this, cx| {
                this.status = Some(match outcome {
                    Ok(Ok(link)) => {
                        let from = this.origin(account);
                        StatusLine::copied("Permalink", clipboard::copy(&link, from.as_ref(), cx))
                    }
                    Ok(Err(e)) => format!("Refused: {e}").into(),
                    Err(_gone) => "Refused: the account is not connected".into(),
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether copies are withheld from who asks now (D156), which the
    /// status line then says of the copy of `what`.
    pub(super) fn copy_withheld(&mut self, what: &str, cx: &mut Context<'_, Self>) -> bool {
        let withheld = clipboard::withheld(cx);
        if withheld {
            self.status = Some(StatusLine::copied(what, Err(ClipboardError::Withheld)));
            cx.notify();
        }
        withheld
    }

    /// Puts `href` on the clipboard, as `timeline::CopySource` puts a
    /// row's source, and says whether it got there.
    fn copy_link(&mut self, href: &Copied, cx: &mut Context<'_, Self>) {
        let from = self.focused_origin();
        let what = match href {
            Copied::Link(_) => "Link",
            Copied::Text(_) => "Text",
        };
        let copied = clipboard::copy(href.as_str(), from.as_ref(), cx);
        self.status = Some(StatusLine::copied(what, copied));
    }

    /// Whether panel `panel` waits for an answer to a link's question.
    pub(super) fn link_asking(&self, panel: u64) -> bool {
        self.timeline_ui
            .get(&panel)
            .is_some_and(|ui| ui.link.is_some())
    }

    /// Panel `panel`'s question, as snapshots show it.
    pub(super) fn link_snap(&self, panel: u64) -> Option<LinkAskSnap> {
        let ask = self.timeline_ui.get(&panel)?.link.as_ref()?;
        Some(LinkAskSnap {
            ask: ask.name(),
            bypasses_proxy: ask.bypasses_proxy(),
            text: ask.text(),
        })
    }

    /// Panel `p`'s question, while one waits: an `AlertDialog`
    /// labelled with the question, the full link as text with no role or
    /// label, and a button for each answer. It is drawn in the panel, or over
    /// the media viewer while that is open, which asks for it `in_viewer`.
    pub(super) fn render_link_ask(&self, p: u64, in_viewer: bool) -> Option<AnyElement> {
        if self.viewer.is_some() != in_viewer {
            return None;
        }
        let ask = self.timeline_ui.get(&p)?.link.as_ref()?;
        let t = &self.tokens;
        let text = ask.text();
        let id = format!("kyubi.panel.{}.{p}.link", self.message_view(p));
        Some(
            self.question(Role::AlertDialog, &id, text.clone())
                .child(crate::emoji::text(text))
                .child(
                    div()
                        .text_size(scaled(12.))
                        .text_color(if ask.shown_text().is_some() {
                            t.text
                        } else {
                            t.link
                        })
                        .children(shown_text(ask))
                        .children(ask.shown_text().is_none().then(|| ask.href().to_owned())),
                )
                .child(self.answers(p, &id, ask.answers(), &[]))
                .into_any_element(),
        )
    }
}
