// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The link opener
//! ([privacy-and-security.md, Links and permalinks](../../../../docs/privacy-and-security.md#matrix-leak-controls);
//! inventory row 9; D6, D16).
//!
//! A link in a message (`timeline::OpenLink`) or in a text file of the
//! media viewer gets what the core's `link_browser` decides (LB-1 to LB-14,
//! D900): `link_panel.rs` asks it, and shows the panel that asks which
//! browser. The workspace keeps the policy each account was started under,
//! and reads the resolved `network.tor.required` for it when a link is opened
//! ([`Workspace::panel_policy`]); where the setting cannot be read, the
//! policy is not known, which counts as Tor (LB-2).
//!
//! The one call that hands such a link to another program is [`hand_over`],
//! which asks the core again as things stand when the user presses. The page
//! of a browser login or of an identity reset goes through
//! [`open_in_browser`] instead, under the core's `link_action_for`: such an
//! account's browser would show the homeserver its real address, so there
//! the rule of D6 stays.
//!
//! A link to a user opens their profile view (the core's `link_shows`,
//! LA-12, D714). For any other Matrix link the panel's account finds what
//! it names (`rich_rows.rs`), and the core's `link_opens` says what opens:
//! a joined room, or a question before a join.
//!
//! The rest is asked in the panel of messages ([`LinkAsk`]): a link that no
//! program gets is copied; before a join or a new chat that a Matrix link
//! names, `link::Confirm` sends the link again, confirmed. The question
//! keeps the link it showed; it is never read again from the message, which
//! an edit could change. `link::Cancel` (`escape`) drops the question.
//!
//! One question waits a panel: while it, a pooled row's confirmation or a
//! send's confirmation waits, another link is refused with a reason in the
//! status line (TODO.md, "Matrix links in the shell", for the core's rule).
//! The dialog's label and the snapshot name what is asked, never the link,
//! which may hold a Matrix identifier: the link itself is drawn as text
//! with no role or label, as the source panel's JSON is.
//!
//! A link to something in Kyubi (`kyubi://settings/<key>`, D710) never
//! reaches `link_action_for`, which would refuse it: the core's
//! `app_link::parse` reads it, and [`Workspace::open_app_link`] shows what it
//! names. That changes nothing, asks no account and sends nothing.
//!
//! `link::OpenUri` takes a `matrix:` URI as its argument, as the operating
//! system would hand one over (TODO.md, "Matrix links in the shell": the
//! hand-over itself waits for the single-instance lock). The text is read
//! with the core's `MatrixUri::parse` (ID-9) and goes to the focused
//! timeline's account as a link in a message would, never confirmed: its
//! `action` changes nothing (LA-10), so a join asks first.
//!
//! The way back: `timeline::CopyPermalink` (`shift-y`) copies the selected
//! row's `matrix.to` permalink, which the panel's account writes through
//! the core (`kyubi_matrix::account::links::permalink`, ID-13, ID-14). The
//! permalink is text that contacts nothing (inventory row 10); it goes to
//! the clipboard alone, never to the status line, a snapshot or a log.

use std::io;

use gpui::{
    AnyElement, App, Context, IntoElement, ParentElement as _, Role, Styled as _, Task, Window, div,
};
use kyubi_core::app_link::{self, AppLink};
use kyubi_core::egress::{LinkAction, LinkFacts, PanelPolicy, link_action_for};
use kyubi_core::ids::{MatrixUri, UriKind};
use kyubi_core::link_browser::{Leaves, Running, Start, Target, may_open, start};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::links::{LinkCommand, Permalink, Through, permalink_reply};
use kyubi_matrix::account::reach::OwnAsked;
use kyubi_matrix::account::rows::RoomKey;

use super::link_address::Address;
use super::link_browsers::{LinkBrowsers, Listed, Program, for_core};
use super::navigator_view::id_wrap;
use super::questions::Answer;
use super::several_messages::MessageAct;
use super::status::StatusLine;
use super::{PanelKind, Workspace};
use crate::accounts::Text;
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
            /// Do what the link's question asks: open the link in the marked
            /// browser, copy it where links of its kind are only copied,
            /// join the room or start the chat it names.
            Confirm,
            /// Copy the link the question shows, and open nothing.
            Copy,
            /// Drop the question; nothing happens.
            Cancel,
            /// Mark the next browser of the panel at a link.
            NextBrowser,
            /// Mark the browser before it.
            PrevBrowser,
            /// Tick "Don't ask again" in the panel at a link, or untick it:
            /// links then open in the browser chosen now, without asking.
            ToggleRemember,
            /// Have "Don't ask again" hold for the next place: this room,
            /// this account or this profile.
            NextScope,
            /// Go back to the browsers, after the link was copied because
            /// Tor Browser is already open.
            ChooseAnother,
            /// Have links in the focused room ask again which browser opens
            /// them.
            AskAgain,
            /// Look again for the browsers of this computer, which links are
            /// offered to.
            FindBrowsers,
        ]
    );

    /// Add a program to the browsers that links are offered to: the one at
    /// a path, or without one the one chosen in the system's file dialog.
    #[derive(
        Clone, PartialEq, Eq, Debug, Default, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = link)]
    pub struct AddBrowser {
        /// The program's full path.
        #[serde(default)]
        pub path: Option<String>,
    }

    /// Open the link of the panel at a link in one of its browsers.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = link)]
    pub struct OpenWith {
        /// The browser's place in the panel, from 1.
        pub nth: usize,
    }

    gpui::actions!(
        timeline,
        [
            /// Copy the selected row's permalink, a `matrix.to` link to its
            /// event, written by the panel's account. It names servers of the
            /// room to join through, and asks first where there are none but
            /// your own.
            CopyPermalink,
        ]
    );

    /// Open a link given as text as one in a message opens. A `kyubi:` link
    /// shows what it names, such as a setting. A `matrix:` URI goes to the
    /// focused timeline's account: a joined room opens, and a join or a new
    /// chat asks first, whatever the URI's `action` says.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = link)]
    pub struct OpenUri {
        /// The link, such as `matrix:roomid/room:example.org` or
        /// `kyubi://settings/appearance.colours.theme`.
        pub uri: String,
    }

    /// Ask about a link as if another program had given it to Kyubi: a card
    /// over the window shows it, and nothing opens before the answer.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = link)]
    pub struct FromOutside {
        /// The link, such as `matrix:roomid/room:example.org` or
        /// `kyubi://settings/appearance.colours.theme`.
        pub uri: String,
    }
}

/// What pressing an app link says that this version cannot read (D710).
pub(crate) const UNKNOWN_LINK: &str =
    "Refused: this version of Kyubi does not know what this link opens";

/// What the status line says of a link refused because a question waits
/// in its panel.
pub(super) const LINK_WAITS: &str = "Refused: a question waits for an answer in this panel";

/// What the status line says of a link that names no server but the user's
/// own, where the panel that would ask about it is gone.
const NAMES_OWN: &str =
    "Not copied: the link names your own homeserver. Copy it again from the room to agree";

/// What a link without a server is good for, after it was copied.
const NO_SERVER: &str =
    "It names no server to join through, so it opens only for those in the room";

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
    /// Links that Kyubi wrote to messages, one a line, which name no server
    /// but the user's own (D1320).
    Own(String),
}

impl Copied {
    /// The link or the text.
    pub(super) fn as_str(&self) -> &str {
        match self {
            Self::Link(said) | Self::Text(said) | Self::Own(said) => said,
        }
    }
}

/// Whether the user agreed to what a link asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Agreed {
    /// They were not asked.
    No,
    /// They were, also about an account of their own where that was in the
    /// question (D821).
    To(Option<OwnAsked>),
}

/// The user ID a Matrix link names, to draw.
pub(super) fn linked_user(href: &str) -> Option<String> {
    let uri = MatrixUri::parse_link(href)?;
    let id = (uri.kind() == UriKind::User).then(|| uri.id().to_vec())?;
    String::from_utf8(id).ok()
}

/// A question a panel asks before it acts on a link, with the link
/// it shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum LinkAsk {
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
        /// Set where the user is another of the user's own accounts, which
        /// the question then says and the answer gives back (D821).
        own: Option<OwnAsked>,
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

    /// Asks before `links` to messages are copied, one a line, which name no
    /// server but the user's own (D1320).
    pub(super) const fn names_own(links: String) -> Self {
        Self::Copy {
            href: Copied::Own(links),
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
            // Only what is copied may be no link.
            Self::Join { href } | Self::Chat { href, .. } => href,
        }
    }

    /// What is asked, as snapshots name it.
    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::Copy { .. } if self.shown_text().is_some() => "text",
            Self::Copy {
                href: Copied::Own(_),
            } => "own-server",
            Self::Copy { .. } => "copy",
            Self::Join { .. } => "join",
            Self::Chat { .. } => "chat",
        }
    }

    /// What there is to say of an account of the user's own.
    const fn own(&self) -> Option<OwnAsked> {
        match self {
            Self::Chat { own, .. } => *own,
            Self::Copy { .. } | Self::Join { .. } => None,
        }
    }

    /// The question, without the link, which the dialog draws below it, and
    /// without what [`Self::own`] adds.
    pub(super) fn text(&self) -> String {
        match self {
            Self::Copy { .. } if self.shown_text().is_some() => {
                "Copy this text? A bot wrote it: read it before you paste it, above all in a \
                 terminal."
                    .to_owned()
            }
            Self::Copy {
                href: Copied::Own(_),
            } => "No server but yours is known in this room, so this names the homeserver you use \
                  to everybody who gets it. Copy it?"
                .to_owned(),
            Self::Copy { .. } => {
                "Kyubi hands links of this kind to no other program. Copy the link?".to_owned()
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
            Self::Copy { .. } if self.shown_text().is_some() => ("Copy the text", false),
            Self::Copy { .. } => ("Copy link", false),
            Self::Join { .. } => ("Join", true),
            Self::Chat { .. } => ("Start the chat", true),
        };
        let mut answers = vec![Answer::strong("yes", yes.to_owned(), actions::Confirm)];
        if matches!(self, Self::Join { .. }) {
            answers.push(Answer::plain(
                "preview",
                "Preview".to_owned(),
                super::room_preview::actions::Open,
            ));
        }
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

/// Whether `href` is for a browser, so that there is one to choose: not a
/// link that opens in Kyubi, nor one for another program.
pub(super) fn is_web(href: &str) -> bool {
    let link = facts(href);
    let web = ["http", "https"]
        .iter()
        .any(|scheme| link.scheme.eq_ignore_ascii_case(scheme));
    web && !link.matrix
}

/// Hands `href` to the operating system's browser: the one call that does
/// (rust.md, Sanctioned sites; privacy-and-security.md, inventory row 9).
/// It asks the core's `link_action_for` with `policy`, the panel's policy
/// as it stands now, and opens the link only on `Confirm` (LA-2, LA-6,
/// LA-11), so a `tor` or `tor-external` account, `network.tor.required`, or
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

/// What a link is handed to, and what the core reads to allow it.
pub(super) struct Handing<'a> {
    /// The browser, or the system's program.
    pub(super) target: Target,
    /// The browsers as the user saw them.
    pub(super) listed: &'a [Listed],
    /// What the user was told that the link leaves behind, or agreed to
    /// before.
    pub(super) warned: Leaves,
    /// The connection of the panel's account, as it is now.
    pub(super) policy: PanelPolicy,
    /// Whether only another account could read the message.
    pub(super) pooled: bool,
}

/// What came of handing a link over.
pub(super) enum Handed {
    /// The program was started with it.
    Opened {
        /// Whether that started a Tor Browser that did not run.
        tor_started: bool,
    },
    /// A Tor Browser runs that takes no links (LB-13): nothing was started.
    TakesNone,
    /// The program did not start, with what the system says.
    Failed(io::ErrorKind),
}

/// Hands `address` to a browser or to the system's program for it: the one
/// call that does for the links of messages (rust.md, Sanctioned sites;
/// privacy-and-security.md, inventory row 9). It asks the core's `may_open`
/// with the account's connection as it stands now; `None` where that says
/// no, and then nothing left (LB-8).
#[expect(
    clippy::disallowed_methods,
    reason = "the link opener: a link of a message leaves only where the core's may_open allows it for what the user was told (D900, D902; inventory row 9)"
)]
pub(super) fn hand_over(address: &Address, to: &Handing<'_>, cx: &mut App) -> Option<Task<Handed>> {
    let browsers = for_core(to.listed);
    let link = address.facts();
    if !may_open(&link, to.target, &browsers, to.warned, to.policy, to.pooled) {
        return None;
    }
    let one = match to.target {
        Target::Browser(key) => to.listed.iter().find(|one| one.key == key)?,
        Target::System => {
            // The system opens no private window, so where the user wants
            // one Kyubi starts the system's browser itself.
            let own = to.listed.iter().find(|one| one.known.system);
            let web = matches!(link.scheme.as_str(), "http" | "https");
            let Some(own) = own.filter(|one| web && one.private && one.known.takes_private) else {
                cx.open_url(address.as_str());
                return Some(Task::ready(Handed::Opened { tor_started: false }));
            };
            own
        }
    };
    let (tor, private) = (one.known.tor, one.private);
    let program = one.known.program.clone();
    let started = cx.default_global::<LinkBrowsers>().tor_started();
    let address = address.as_str().to_owned();
    // It reads files and starts a program, which the interface does not wait
    // for.
    Some(cx.background_executor().spawn(async move {
        let running = if tor {
            program.running(started)
        } else {
            Running::Unknown
        };
        if start(tor, running) == Start::CopyInstead {
            return Handed::TakesNone;
        }
        let went = match &program {
            Program::Found(browser) => browser.open(&address, private),
            #[cfg(test)]
            Program::Fake(fake) => fake.open(&address, private),
        };
        match went {
            Ok(()) => Handed::Opened {
                tor_started: tor && running != Running::TakesLinks,
            },
            // The kind alone: the whole of it may name a file.
            Err(why) => Handed::Failed(why.kind()),
        }
    }))
}

impl Workspace {
    /// What the workspace knows of account `account`'s network policy: the
    /// policy it was started under, and the resolved `network.tor.required`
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
                    .and_then(|stack| stack.group::<kyubi_settings::groups::Tor>())
                    .ok()
            })
            .map(|group| group.required);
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
        if self.link_waits(panel) {
            self.status = Some(LINK_WAITS.into());
        } else {
            self.timeline_ui.entry(panel).or_default().link = Some(ask);
            self.status = None;
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Whether a question waits in panel `panel`, so that a link asks none.
    pub(super) fn link_waits(&self, panel: u64) -> bool {
        self.link_asking(panel)
            || self.edits.is_asking(panel)
            || self.thread_send_confirming(panel)
            || self.identity_asking(panel)
            || self
                .timeline_ui
                .get(&panel)
                .is_some_and(|ui| ui.confirm.is_some() || ui.send_confirm.is_some())
    }

    /// The focused panel's question, taken from it, with the panel's
    /// account.
    fn take_link(&mut self) -> Option<(u64, usize, LinkAsk)> {
        let panel = self.layout.focused_panel();
        let account = self.panel_account(panel)?;
        let ask = self.timeline_ui.get_mut(&panel.raw())?.link.take()?;
        Some((panel.raw(), account, ask))
    }

    /// `link::Confirm`: does what the focused panel's question asks.
    pub(super) fn link_confirm(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.links.panel.is_some() {
            return self.link_open_marked(window, cx);
        }
        let Some((panel, account, ask)) = self.take_link() else {
            return;
        };
        match ask {
            LinkAsk::Copy { href } => self.copy_link(&href, cx),
            LinkAsk::Join { href } => {
                self.send_link(panel, account, href, Agreed::To(None), window, cx);
            }
            LinkAsk::Chat { href, own } => {
                self.send_link(panel, account, href, Agreed::To(own), window, cx);
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `link::Copy`: copies the link the focused panel's question shows.
    pub(super) fn link_copy(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(panel) = self.links.panel.take() {
            let address = Copied::Link(panel.address().to_owned());
            self.copy_link(&address, cx);
            self.data_revision += 1;
            cx.notify();
            return;
        }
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
        if self.links.panel.take().is_some() {
            self.status = None;
            self.data_revision += 1;
            cx.notify();
            return;
        }
        if let Some((panel, ..)) = self.take_link() {
            self.chat_declined(panel, window, cx);
            self.status = None;
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// Opens what an app link names (D710): a setting is shown, and a link
    /// this version does not know does nothing.
    pub(crate) fn open_app_link(
        &mut self,
        link: &AppLink,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match link {
            AppLink::Setting { key } => self.show_setting(key.as_str(), window, cx),
            AppLink::Unknown => {
                self.refuse(UNKNOWN_LINK, cx);
            }
        }
    }

    /// `link::OpenUri`: reads `uri` with the core's parsers. An app link
    /// opens as one in a message does. A `matrix:` URI goes to the focused
    /// timeline's account, unconfirmed, as a link in a message is sent.
    pub(super) fn open_uri(&mut self, uri: &str, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(link) = app_link::parse(uri) {
            self.open_app_link(&link, window, cx);
            return;
        }
        let focused = self.layout.focused_panel();
        let PanelKind::Timeline(account, _) = self.panel_kind(focused) else {
            self.status = Some("Refused: go to a room first".into());
            cx.notify();
            return;
        };
        if MatrixUri::parse(uri).is_err() {
            self.status = Some("Refused: not a matrix: or kyubi: link".into());
            cx.notify();
            return;
        }
        if super::rich_rows::names_a_person(uri) && !self.link_asking(focused.raw()) {
            self.show_linked_person(focused.raw(), account, uri.to_owned(), window, cx);
            return;
        }
        if self.link_asking(focused.raw()) {
            self.status = Some(LINK_WAITS.into());
            cx.notify();
            return;
        }
        self.send_link(
            focused.raw(),
            account,
            uri.to_owned(),
            Agreed::No,
            window,
            cx,
        );
    }

    /// `timeline::CopyPermalink`: asks the focused timeline's account for
    /// the selected row's permalink and puts it on the clipboard.
    pub(super) fn copy_permalink(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.act_on_ticked(MessageAct::Links, window, cx) {
            return;
        }
        // The copy is made once the account has answered, when nothing
        // tells any more who asked for it.
        if self.copy_withheld("Permalink", cx) {
            return;
        }
        let focused = self.layout.focused_panel();
        let PanelKind::Timeline(account, room) = self.panel_kind(focused) else {
            self.status = Some("Refused: go to a room first".into());
            cx.notify();
            return;
        };
        let panel = focused.raw();
        let Some(row) = self.timeline_ui.get(&panel).and_then(|ui| ui.selected) else {
            self.status = Some("Refused: select a message first".into());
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
                match outcome {
                    Ok(Ok(link)) => {
                        this.copy_permalink_text("Permalink", panel, (account, room), link, cx);
                    }
                    Ok(Err(e)) => this.status = Some(format!("Refused: {e}").into()),
                    Err(_gone) => {
                        this.status = Some("Refused: the account is not connected".into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Puts `links` to messages of `room`, one a line, on the clipboard, and
    /// says so of `what`. Where they name no server but the user's own, panel
    /// `panel` asks first (D1320).
    pub(super) fn copy_permalink_text(
        &mut self,
        what: &str,
        panel: u64,
        (account, room): (usize, RoomKey),
        links: Permalink,
        cx: &mut Context<'_, Self>,
    ) {
        if links.through == Through::OwnOnly {
            // The homeserver may have been asked meanwhile, and the panel may
            // show something else by now.
            let there = self
                .panel_numbered(panel)
                .map(|panel| self.panel_kind(panel));
            if matches!(there, Some(PanelKind::Timeline(a, r)) if (a, r) == (account, room)) {
                self.ask_link(panel, LinkAsk::names_own(links.link), cx);
            } else {
                self.status = Some(NAMES_OWN.into());
            }
            return;
        }
        let from = self.origin(account);
        let copied = clipboard::copy(&links.link, from.as_ref(), cx);
        let made = copied.is_ok();
        let said = StatusLine::copied(what, copied);
        self.status = Some(if made && links.through == Through::Nobody {
            said.with_text(format!("{}. {NO_SERVER}", said.text()))
        } else {
            said
        });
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
            Copied::Own(links) if links.contains('\n') => "Links",
            Copied::Own(_) => "Permalink",
        };
        let copied = clipboard::copy(href.as_str(), from.as_ref(), cx);
        self.status = Some(StatusLine::copied(what, copied));
    }

    /// Whether panel `panel` waits for an answer to a link's question, in it
    /// or in the panel at a link.
    pub(super) fn link_asking(&self, panel: u64) -> bool {
        self.links
            .panel
            .as_ref()
            .is_some_and(|open| open.is_for(panel))
            || self
                .timeline_ui
                .get(&panel)
                .is_some_and(|ui| ui.link.is_some())
    }

    /// The one of `contexts` for the keys of panel `panel` while a link's
    /// question waits: for a question in the panel, for the panel at a link
    /// that shows browsers, and for the one that says the link was copied.
    pub(super) fn link_context(&self, contexts: [&'static str; 3], panel: u64) -> &'static str {
        let [asks, browsers, copied] = contexts;
        let open = self.links.panel.as_ref();
        match open.filter(|open| open.is_for(panel)) {
            Some(open) if open.is_copied() => copied,
            Some(_) => browsers,
            None => asks,
        }
    }

    /// The question `ask` puts to the user in a panel of `account`.
    fn link_text(&self, account: Option<usize>, ask: &LinkAsk) -> Text {
        let text = ask.text();
        match account {
            Some(account) => {
                let other = linked_user(ask.href());
                self.with_own_text(&text, account, ask.own(), other.as_deref())
            }
            None => text.into(),
        }
    }

    /// The account of the panel numbered `panel`, whatever it shows: a topic
    /// has links too (B980).
    fn account_of(&self, panel: u64) -> Option<usize> {
        self.panel_account(self.panel_numbered(panel)?)
    }

    /// Panel `panel`'s question, as snapshots show it.
    pub(super) fn link_snap(&self, panel: u64) -> Option<LinkAskSnap> {
        if let Some(open) = self.link_panel_snap(panel) {
            return Some(open);
        }
        let ask = self.timeline_ui.get(&panel)?.link.as_ref()?;
        Some(LinkAskSnap {
            ask: ask.name(),
            text: self.link_text(self.account_of(panel), ask).label,
            browser: None,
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
        let view = match self.panel_numbered(p).map(|panel| self.panel_kind(panel)) {
            Some(PanelKind::RoomInfo(..)) => super::room_info::ROOM_INFO_VIEW,
            Some(PanelKind::Manage(..)) => super::manage::MANAGE_VIEW,
            _ => self.message_view(p),
        };
        let account = self.account_of(p);
        let text = self.link_text(account, ask);
        let other = linked_user(ask.href());
        let ids = account
            .filter(|_| ask.own().is_some())
            .map_or_default(|account| self.own_ids(account, other.as_deref()));
        let id = format!("kyubi.panel.{view}.{p}.link");
        Some(
            self.question(Role::AlertDialog, &id, text.label)
                .child(id_wrap(&text.drawn, &ids, &format!("{id}-text")))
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
