// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The message a reply answers, as the quote over the reply and the line
//! over a composer show it
//! ([D690, D691, D692](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#replies)).
//!
//! The account looks for a message that is not loaded
//! (`kyubi_matrix::account::quotes`). Its homeserver is asked only for what
//! is on screen: each quote notes itself where it is painted, in whichever
//! panel, and after the frame the core names the messages to ask for
//! (`quotes_to_ask`, RP-7). An account's messages wait in one line, which
//! takes the account's turn among the requests for older rows
//! (`page_turns.rs`, D332) for each request, and one request is out at a
//! time. A message that has left the screen when its turn comes is not
//! asked for (`still_to_ask`).
//!
//! `timeline::LoadReplied` asks again after a failure, as the user's press.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, Div, FontWeight, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _,
    canvas, div, relative,
};
use kyubi_core::replied::{quotes_to_ask, still_to_ask};
use kyubi_core::send_queue::switch_due;
use kyubi_core::sync_restart::restart_due;
use kyubi_core::timeline_list::Screen;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::one_line::Run;
use kyubi_matrix::account::quotes::QuoteCommand;
use kyubi_matrix::account::rows::{QuoteShown, QuoteText, Quoted, ReplyPreview, RoomKey};
use tokio::sync::oneshot;

use super::Workspace;
use super::answered::Answered;
use super::id_draw;
use super::identity::Element;
use super::messages_at::MessagesAt;
use super::navigator_view::id_text;
use super::people::plain_name;
use super::rich_rows::line_words;
use super::row_actions::badge_text;
use super::timeline_list::Ask;
use super::timeline_view::{AVATAR_GAP, ROW_GAP, SENDER_AVATAR, click_all, come_late};
use crate::a11y::Pressable as _;
use crate::accounts::{GoToReplied, Reader, UNNAMED_SENDER};
use crate::assets::{Icon, icon};
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled, shape::Depth as _};

/// What a screen reader calls the quote that leads to its message.
const TO_REPLIED: &str = "Go to the message this replies to";

/// The height of a quote's words, in design pixels, as all of these.
const QUOTE_WORDS: f32 = 17.;
/// The height of a quote over a reply's head (D693): its words in a box
/// (D1252).
const QUOTE_LINE: f32 = QUOTE_WORDS + 2.;
/// How far a quote moves its message down: its line and the gap below it.
pub(super) const QUOTE_APART: f32 = QUOTE_LINE + ROW_GAP;
/// The size of a quote's text, smaller than the message's.
const QUOTE_TEXT: f32 = 12.;
/// The gap between what stands on a quote's line.
const QUOTE_GAP: f32 = 5.;
/// The room between the sides of a quote's box and what stands in it.
const QUOTE_PAD: f32 = 7.;
/// The widest a name is before a thread's latest reply.
const LATEST_NAME: f32 = 120.;
/// The width of the curve from the avatar to the quote.
const CURVE: f32 = 1.5;

/// The action over a replied-to message.
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument struct holds integers"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Ask again for the message a reply answers, after it could not be
    /// loaded. With no arguments, the one the selected message answers, or
    /// else the one the composer's draft does.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = timeline)]
    pub struct LoadReplied {
        /// The panel's ID, as the snapshot gives it; the focused panel when
        /// absent. A click names the panel it was in.
        #[serde(default)]
        pub panel: Option<u64>,
        /// The key of the reply's row, as the snapshot gives it; the
        /// selected row when absent.
        #[serde(default)]
        pub row: Option<u64>,
        /// Whether the message that the composer's draft answers is meant,
        /// whatever is selected.
        #[serde(default)]
        pub draft: bool,
    }
}

/// The messages of an account that wait for its turn to ask for one.
#[derive(Default)]
struct Line {
    /// By number, in the order they were seen. Behind a cell of its own, so
    /// that a turn can tell whether anything still waits.
    waiting: Rc<RefCell<Vec<u64>>>,
    /// Whether a request is out.
    out: bool,
}

/// What the window's quotes ask for.
#[derive(Default)]
pub(super) struct QuotesUi {
    /// The quotes the latest frame painted where they can be seen, with
    /// their accounts' indices. The paint writes it.
    painted: Rc<RefCell<Vec<(usize, Quoted)>>>,
    /// By the account's index.
    lines: HashMap<usize, Line>,
    /// The loaded messages that composers show as what their drafts answer
    /// (D1251), by the panel.
    pub(super) answered: HashMap<u64, Answered>,
}

impl QuotesUi {
    /// A new frame notes its quotes afresh.
    pub(super) fn begin_frame(&self) {
        self.painted.borrow_mut().clear();
    }

    /// The window shows another workspace: nothing is on screen here, and
    /// nothing waits for a turn.
    pub(super) fn step_back(&self) {
        self.begin_frame();
        for line in self.lines.values() {
            line.waiting.borrow_mut().clear();
        }
    }

    /// The painted quotes of `account`, and all of them as the rows on
    /// screen: only what can be seen notes itself.
    fn on_screen(&self, account: usize) -> (Vec<Option<Quoted>>, Option<Screen>) {
        let rows: Vec<Option<Quoted>> = self
            .painted
            .borrow()
            .iter()
            .filter(|(of, _)| *of == account)
            .map(|(_, quoted)| Some(*quoted))
            .collect();
        let end = rows.len();
        (rows, Some(Screen { first: 0, end }))
    }

    /// An element that covers a quote and notes it when it is painted, if
    /// any of it shows.
    pub(super) fn noted(&self, account: usize, quoted: Quoted) -> AnyElement {
        let painted = Rc::clone(&self.painted);
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let shows = bounds.intersect(&window.content_mask().bounds);
                if !shows.is_empty() {
                    painted.borrow_mut().push((account, quoted));
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
    }
}

/// The formatted line of a message that a quote shows, if it is one (D696).
fn line_of(reply: &ReplyPreview) -> Option<&[Run]> {
    match (reply.shown, &reply.text) {
        (QuoteShown::Own | QuoteShown::Pooled, Some(QuoteText::Line(runs))) => Some(runs),
        _ => None,
    }
}

/// What a quote says, on one line (D691).
pub(super) fn words(reply: &ReplyPreview) -> String {
    let said = match reply.shown {
        // Of a room that is only read, nobody looks for it (D731).
        QuoteShown::Loading if reply.quoted.is_none() => "An older message, not loaded",
        QuoteShown::Loading => "Loading the message…",
        QuoteShown::Own | QuoteShown::Pooled => match &reply.text {
            Some(QuoteText::Said(text)) => {
                return text.split_whitespace().collect::<Vec<_>>().join(" ");
            }
            Some(QuoteText::Line(runs)) => return line_words(runs),
            Some(QuoteText::Location) => "A shared location",
            Some(QuoteText::Sticker) => "A sticker",
            Some(QuoteText::Wordless) | None => "A message without text",
        },
        QuoteShown::Undecryptable => "This message can't be decrypted",
        QuoteShown::Deleted => "This message was deleted",
        QuoteShown::Ignored => "A message from someone you ignore",
        QuoteShown::Refused => "This message does not exist, or this account may not see it",
        QuoteShown::Failed => "The message could not be loaded",
    };
    said.to_owned()
}

/// Why a draft that answers a message shown as `shown` is not sent.
pub(super) const fn refusal(shown: QuoteShown) -> &'static str {
    match shown {
        QuoteShown::Deleted => {
            "Refused: the message this draft answers was deleted; escape drops it from the draft"
        }
        QuoteShown::Ignored => {
            "Refused: the message this draft answers is from someone you ignore; escape drops it from the draft"
        }
        QuoteShown::Refused => {
            "Refused: the message this draft answers does not exist, or this account may not see it; escape drops it from the draft"
        }
        QuoteShown::Failed => {
            "Refused: the message this draft answers could not be loaded; try again, or escape drops it from the draft"
        }
        QuoteShown::Loading | QuoteShown::Own | QuoteShown::Pooled | QuoteShown::Undecryptable => {
            "Refused: the message this draft answers is still loading; escape drops it from the draft"
        }
    }
}

/// What came of looking for `reply`'s message once more: its number where
/// that failed.
fn to_try_again(reply: &ReplyPreview) -> Result<u64, &'static str> {
    match (reply.shown, reply.quoted) {
        (QuoteShown::Failed, Some(quoted)) => Ok(quoted.number),
        (QuoteShown::Loading, _) => Err("Refused: the message is still loading"),
        _ => Err("Refused: the message did not fail to load"),
    }
}

/// Whose a message is: by their display name, or by their user ID where they
/// have none, or not known.
#[derive(Clone, Default)]
pub(super) struct Whose {
    name: Option<String>,
    id: Option<String>,
}

impl Whose {
    /// The user ID the text for the eye names, if it names one.
    pub(super) fn id(&self) -> Option<&str> {
        self.id.as_deref()
    }

    /// The person, as [`Self::text`] has them, where the words before are
    /// about them and not about their message.
    pub(super) fn person(&self, reader: Reader) -> &str {
        match (&self.name, &self.id) {
            (None, None) => "the person you reply to",
            _ => self.text(reader),
        }
    }

    /// The person. Only the drawn text names a user ID (D92).
    pub(super) fn text(&self, reader: Reader) -> &str {
        match (&self.name, &self.id, reader) {
            (Some(name), ..) => name,
            (None, Some(id), Reader::Eye) => id,
            (None, Some(_), Reader::Tree) => UNNAMED_SENDER,
            (None, None, _) => "a message",
        }
    }
}

/// Who sent the message of `reply` as labels and snapshots name them, where
/// it says who: without a user ID (D92).
pub(super) fn sender_said(reply: &ReplyPreview) -> Option<String> {
    if reply.named_by_id {
        return Some(UNNAMED_SENDER.to_owned());
    }
    Some(plain_name(&reply.sender_name)).filter(|name| !name.is_empty())
}

impl Workspace {
    /// What the message of `reply` says, on one line that ends where its room
    /// does: with its formatting (D696), or in words.
    pub(super) fn draw_said(&self, account: usize, room: RoomKey, reply: &ReplyPreview) -> Div {
        match line_of(reply) {
            Some(runs) => self.draw_quote_line(account, room, runs),
            None => div().truncate().child(crate::emoji::text(words(reply))),
        }
    }

    /// The latest reply of a thread on one line (D1250): who sent it, where
    /// that may be said, and what it says. `id` is the element's that shows
    /// it.
    pub(super) fn latest_line(
        &self,
        (account, room): (usize, RoomKey),
        reply: &ReplyPreview,
        id: &str,
    ) -> Div {
        let name = if reply.named_by_id {
            let name = &reply.sender_name;
            Some(id_text(format!("{name}:"), &[name.as_str()]))
        } else {
            sender_said(reply).map(|name| crate::emoji::text(format!("{name}:")))
        };
        div()
            .min_w_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(4.))
            .children(name.map(|name| {
                div()
                    .flex_none()
                    .max_w(scaled(LATEST_NAME))
                    .truncate()
                    .child(name)
            }))
            .children(self.pool_mark(reply, format!("{id}-keys"), id))
            .child(
                self.draw_said(account, room, reply)
                    .flex_initial()
                    .min_w_0()
                    .debug_selector(|| format!("{id}-latest")),
            )
    }

    /// The message a row replies to, on one line, over row `row` of panel
    /// `p`, which shows `room` of `account`.
    pub(super) fn render_quote(
        &self,
        reply: &ReplyPreview,
        (p, row): (u64, u64),
        (account, room): (usize, RoomKey),
    ) -> AnyElement {
        let t = &self.tokens;
        let id = format!("kyubi.panel.{}.{p}.row.{row}.quote", self.message_view(p));
        // The quote leads to its message (D521), but not to one that this
        // account can't see. Its words, its curve and the edge of its box are
        // in full strength while the pointer is on it (D693).
        let leads = reply.shown != QuoteShown::Refused;
        let pointed = SharedString::from(format!("quote-{p}-{row}-pointed"));
        let text = div()
            .debug_selector(|| format!("quote-{p}-{row}-words"))
            .flex_initial()
            .min_w_0()
            .child(self.draw_said(account, room, reply));
        // What the device holds comes in a moment, and is not announced as
        // loading first: nor is a box drawn with nothing in it.
        let late = reply.shown == QuoteShown::Loading && reply.quoted.is_some();
        let nameless = reply.sender_name.is_empty();
        let text = if late && !nameless {
            come_late(format!("quote-{p}-{row}-loading"), text)
        } else {
            text.id(SharedString::from(format!("quote-{p}-{row}-words")))
                .group_hover(pointed.clone(), |d| d.text_color(t.text))
                .into_any_element()
        };
        let by_id = reply.named_by_id.then_some(0..reply.sender_name.len());
        let name = id_draw::draw_ids(&reply.sender_name, by_id.as_slice());
        let said = div()
            .flex()
            .flex_row()
            .flex_initial()
            .min_w_0()
            .h_full()
            .items_center()
            .gap(scaled(QUOTE_GAP))
            .px(scaled(QUOTE_PAD))
            .when(!nameless, |d| {
                d.child(
                    // A long name leaves half of the line to the words.
                    div()
                        .debug_selector(|| format!("quote-{p}-{row}-name"))
                        .flex_none()
                        .max_w(relative(0.5))
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(
                            self.identity(Element::TimelineNames, reply.face.seed)
                                .unwrap_or(t.text),
                        )
                        .child(id_draw::styled(name, &[])),
                )
            })
            .child(text);
        let said = if leads {
            said.id(SharedString::from(id.clone()))
                .role(Role::Link)
                .aria_label(TO_REPLIED)
                .cursor_pointer()
                .pressable(
                    id.clone(),
                    click_all(p, vec![Box::new(GoToReplied { row: Some(row) })]),
                )
                .into_any_element()
        } else {
            said.into_any_element()
        };
        // The box tells the line from a sender's, which also begins with a
        // coloured name in bold (D1252). It is a thread's line's.
        let boxed = div()
            .debug_selector(|| format!("quote-{p}-{row}-box"))
            .flex()
            .flex_row()
            .flex_initial()
            .min_w_0()
            .h_full()
            .items_center()
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(t.divider)
            .bg(t.surface_raised)
            .when(leads, |d| {
                d.stands_out(false)
                    .group_hover(pointed.clone(), |d| d.border_color(t.border))
            })
            .children(
                self.pool_mark(reply, format!("quote-{p}-{row}-keys"), &id)
                    .map(|mark| div().flex_none().pl(scaled(QUOTE_PAD)).child(mark)),
            )
            .child(said);
        let boxed = if late && nameless {
            come_late(format!("quote-{p}-{row}-loading"), boxed)
        } else {
            boxed.into_any_element()
        };
        div()
            .relative()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(QUOTE_GAP))
            .h(scaled(QUOTE_LINE))
            .line_height(scaled(QUOTE_WORDS))
            .text_size(scaled(QUOTE_TEXT))
            .text_color(t.text_muted)
            .when(leads, |d| d.group(pointed.clone()))
            .child(self.quote_curve((p, row), pointed))
            .debug_selector(|| format!("quote-{p}-{row}"))
            .child(boxed)
            .when(reply.shown == QuoteShown::Failed, |d| {
                let again = actions::LoadReplied {
                    panel: Some(p),
                    row: Some(row),
                    draft: false,
                };
                d.child(self.try_again(p, format!("{id}.retry"), again))
            })
            .children(
                reply
                    .quoted
                    .map(|quoted| self.quotes.noted(account, quoted)),
            )
            .into_any_element()
    }

    /// The curve from the top of the replier's avatar up and over to the
    /// quote (D693). It stands beside the quote's own box, over the avatar,
    /// and says nothing that the row's words don't.
    fn quote_curve(&self, (p, row): (u64, u64), pointed: SharedString) -> Stateful<Div> {
        let t = &self.tokens;
        let from = self.sender_margin.width() - SENDER_AVATAR / 2. + AVATAR_GAP;
        div()
            .id(SharedString::from(format!("quote-{p}-{row}-curve")))
            .debug_selector(|| format!("quote-{p}-{row}-curve"))
            .absolute()
            .left(scaled(-from - CURVE / 2.))
            .w(scaled(from + CURVE / 2. - AVATAR_GAP / 2.))
            .top(scaled((QUOTE_LINE - CURVE) / 2.))
            .h(scaled(f32::midpoint(QUOTE_LINE, CURVE) + ROW_GAP))
            .border_color(t.faint(t.text_muted, 0.6))
            .group_hover(pointed, |d| d.border_color(t.text_muted))
            .border_t(scaled(CURVE))
            .border_l(scaled(CURVE))
            .rounded_tl(scaled(6.))
    }

    /// The mark of a text that another account's keys decrypted (D46), as a
    /// row's badge says it.
    pub(super) fn pool_mark(
        &self,
        reply: &ReplyPreview,
        id: String,
        of: &str,
    ) -> Option<AnyElement> {
        let (by, _) = reply.by?;
        let says = |reader| badge_text(&self.decrypter(reader, by).1);
        let drawn = says(Reader::Eye);
        let named = self.decrypter(Reader::Eye, by).1;
        Some(
            div()
                .id(SharedString::from(id))
                .role(Role::Image)
                .aria_label(says(Reader::Tree))
                .accessibility_id(format!("{of}.keys"))
                .flex_none()
                .tooltip(self.id_tip(drawn, &[named.as_str()]))
                .child(icon(Icon::Key, 11.).text_color(self.tokens.text_muted))
                .into_any_element(),
        )
    }

    /// The *Try again* beside what could not be loaded, which runs `again`.
    pub(super) fn try_again(&self, p: u64, id: String, again: actions::LoadReplied) -> AnyElement {
        let t = &self.tokens;
        div()
            .id(SharedString::from(id.clone()))
            .debug_selector(|| id.clone())
            .role(Role::Button)
            .aria_label("Try again")
            .flex_none()
            .px(scaled(5.))
            .rounded(RADIUS_CONTROL)
            .text_color(t.link)
            .cursor_pointer()
            .hover(|d| d.bg(t.hover))
            .pressable(id, click_all(p, vec![Box::new(again)]))
            .child("Try again")
            .into_any_element()
    }

    /// Whose message the draft of `at` answers, as far as it is known, if it
    /// answers one of its room's messages.
    pub(super) fn answered_said(&self, at: MessagesAt) -> Option<Whose> {
        if at.thread.is_some() {
            return None;
        }
        let known = |name: &str, by_id: bool| Whose {
            name: Some(name.to_owned()).filter(|name| !name.is_empty() && !by_id),
            id: Some(name.to_owned()).filter(|name| !name.is_empty() && by_id),
        };
        if self.drafts.reply_waits(at) {
            let quote = self.drafts.waiting_quote(at).map(|quote| &quote.preview);
            return Some(
                quote.map_or_else(Whose::default, |of| known(&of.sender_name, of.named_by_id)),
            );
        }
        let reply = self.timeline_ui.get(&at.panel.raw())?.reply_to?;
        let row = self.row_of(at, reply.row);
        Some(row.map_or_else(Whose::default, |row| {
            known(&row.sender_name, row.named_by_id())
        }))
    }

    /// After a frame: the messages on screen that are to be asked for join
    /// their account's line. Gives the turns the lines take.
    pub(super) fn quotes_laid_out(&mut self) -> Vec<Ask> {
        let mut accounts: Vec<usize> = self
            .quotes
            .painted
            .borrow()
            .iter()
            .map(|(account, _)| *account)
            .collect();
        accounts.sort_unstable();
        accounts.dedup();
        let mut asks = Vec::new();
        for account in accounts {
            if !self.asks_for_quotes(account) {
                continue;
            }
            let (rows, screen) = self.quotes.on_screen(account);
            let line = self.quotes.lines.entry(account).or_default();
            let new = quotes_to_ask(&rows, screen, &line.waiting.borrow());
            if new.is_empty() {
                continue;
            }
            // A line that waits has its turn, and one whose request is out
            // takes the next when that is answered.
            let takes = line.waiting.borrow().is_empty() && !line.out;
            line.waiting.borrow_mut().extend(new);
            if takes {
                asks.push(Ask::Quotes {
                    account,
                    waiting: Rc::downgrade(&line.waiting),
                });
            }
        }
        asks
    }

    /// Whether `account` is online and the window shows its profile, so that
    /// its messages may be asked for.
    fn asks_for_quotes(&self, account: usize) -> bool {
        let model = self.accounts.get(account);
        self.shown && model.is_some_and(|model| !model.removed && switch_due(model.state))
    }

    /// The turn of `account`'s line has come: the first message of it that
    /// is still on screen and unasked is asked for.
    pub(super) fn quotes_turn(&mut self, account: usize, cx: &mut Context<'_, Self>) {
        let asks = self.asks_for_quotes(account);
        let (rows, screen) = self.quotes.on_screen(account);
        let Some(line) = self.quotes.lines.get_mut(&account) else {
            return;
        };
        let next = {
            let mut waiting = line.waiting.borrow_mut();
            if !asks {
                waiting.clear();
            }
            let at = waiting
                .iter()
                .position(|number| still_to_ask(&rows, screen, *number));
            // Those before it have left the screen, or were found meanwhile.
            let passed = at.map_or(waiting.len(), |at| at + 1);
            waiting.drain(..passed).next_back().filter(|_| at.is_some())
        };
        let Some(quote) = next else {
            return;
        };
        let (done, answered) = oneshot::channel();
        let command = Command::Quotes(QuoteCommand::Turn { quote, done });
        let model = self.accounts.get(account);
        if model.is_none_or(|model| model.handle.command(command).is_err()) {
            line.waiting.borrow_mut().clear();
            return;
        }
        line.out = true;
        cx.spawn(async move |this, cx| {
            // Dropped where the account asked nobody, which ends it too.
            let _asked = answered.await;
            let _gone = this.update(cx, |ws, cx| {
                let Some(line) = ws.quotes.lines.get_mut(&account) else {
                    return;
                };
                line.out = false;
                if !line.waiting.borrow().is_empty() {
                    let waiting = Rc::downgrade(&line.waiting);
                    ws.ask_in_turn(vec![Ask::Quotes { account, waiting }], cx);
                }
            });
        })
        .detach();
    }

    /// Asks `account`'s homeserver for message `quote` again, as the user's
    /// press.
    pub(super) fn quote_pressed(&mut self, account: usize, quote: u64, cx: &mut Context<'_, Self>) {
        let (done, answered) = oneshot::channel();
        let command = Command::Quotes(QuoteCommand::Press { quote, done });
        let model = self.accounts.get(account);
        if model.is_none_or(|model| model.handle.command(command).is_err()) {
            self.refuse("Refused: the account is not connected", cx);
            return;
        }
        cx.spawn(async move |this, cx| {
            // One that waits for the request that is out is asked for after
            // it, as any other on screen.
            if answered.await.is_err() {
                let _gone = this.update(cx, |ws, cx| {
                    ws.refuse("Refused: there is nothing to load any more", cx);
                });
            }
        })
        .detach();
    }

    /// `timeline::LoadReplied`: asks again for the message a reply answers,
    /// after it could not be loaded.
    pub(super) fn load_replied(
        &mut self,
        action: &actions::LoadReplied,
        cx: &mut Context<'_, Self>,
    ) {
        match self.find_replied(action) {
            Ok((account, quote)) => {
                self.status = None;
                self.ask_at_press(Ask::Pressed { account, quote }, cx);
                self.data_revision += 1;
                cx.notify();
            }
            Err(why) => self.refuse(why, cx),
        }
    }

    /// Whether `timeline::LoadReplied` has something to do in the focused
    /// panel.
    pub(super) fn replied_failed(&self) -> bool {
        self.find_replied(&actions::LoadReplied::default()).is_ok()
    }

    /// The account and the number of the message `action` asks for again.
    fn find_replied(&self, action: &actions::LoadReplied) -> Result<(usize, u64), &'static str> {
        let (account, quote) = self.failed_quote(action)?;
        if !self
            .accounts
            .get(account)
            .is_some_and(|model| restart_due(model.state))
        {
            return Err("Refused: the account is not running");
        }
        Ok((account, quote))
    }

    fn failed_quote(&self, action: &actions::LoadReplied) -> Result<(usize, u64), &'static str> {
        let of_row = if action.draft {
            Err("Refused: the draft answers no message that is not loaded")
        } else {
            self.message_row(action.panel, action.row)
                .and_then(|found| {
                    let reply = self.row_at(found).and_then(|row| row.reply.as_deref());
                    let reply = reply.ok_or("Refused: the message is not a reply")?;
                    Ok((found.at.account, to_try_again(reply)?))
                })
        };
        if of_row.is_ok() || action.row.is_some() {
            return of_row;
        }
        let panel = match action.panel {
            Some(raw) => {
                let mut panels = self.layout.panels().into_iter();
                panels
                    .find(|panel| panel.raw() == raw)
                    .ok_or("Refused: no such panel")?
            }
            None => self.layout.focused_panel(),
        };
        let draft = self
            .messages_at(panel)
            .and_then(|at| Some((at.account, self.drafts.waiting_quote(at)?)));
        match draft {
            Some((account, quote)) => Ok((account, to_try_again(&quote.preview)?)),
            None => of_row,
        }
    }
}
