// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The buttons that a bot puts under its message (D921,
//! [MSC4604](https://github.com/matrix-org/matrix-spec-proposals/pull/4604);
//! [features-and-mscs.md, Buttons of bots](../../../../docs/features-and-mscs.md#buttons-of-bots)).
//!
//! They are drawn under a message of a room's timeline or of a thread where
//! the `bots` module is offered. `kyubi_matrix::account::buttons` reads them
//! from the message, and the core's `press` says what one does or why it does
//! nothing; this file asks it when a button is drawn and again when it is
//! pressed, and the actor asks once more before anything is sent.
//!
//! `timeline::PressButton` presses one of the selected message's buttons, and
//! a click selects the message and presses. A link goes through the link
//! opener and is asked about there; a text to copy is shown whole first; a
//! command that asks for values opens a form (`button_form.rs`); and a command
//! goes to the bot as one typed in the composer does (`to_bot.rs`), after the
//! same questions. Until it was sent the button is under way and takes no
//! second press.
//!
//! What a bot wrote on a button is a stranger's text: no identifier in it is
//! in a label or in the snapshot (D92).

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, Div, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
};
use kyubi_core::bot_button::{Press, Why};
use kyubi_core::send::PrivacyRead;
use kyubi_matrix::account::bots::{Argument, BotCommand};
use kyubi_matrix::account::buttons::{
    Allowed, Button, ButtonCommand, ButtonKey, Buttons, Does, Icon as Sign, Pressed, Style,
    off_text,
};
use kyubi_matrix::account::mentions::DraftText;
use kyubi_matrix::account::rows::{
    RoomKey, RowContent, RowKey, RowThread, SendFailure, TimelineRow,
};
use kyubi_settings::theme::Token;
use tokio::sync::oneshot;

use super::Workspace;
use super::bot_commands::{BotName, Order, spoken};
use super::button_form::ButtonForm;
use super::key_tip::Words;
use super::link_opener::LinkAsk;
use super::link_panel::Followed;
use super::messages_at::MessagesAt;
use super::pointing::Shows as _;
use super::previews::Shown;
use super::status::StatusLine;
use super::timeline_view::{click_all, selects};
use crate::a11y::Pressable as _;
use crate::accounts::{Reader, Text};
use crate::assets::{Icon, icon};
use crate::picture::{Cut, Picture, pictured};
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled};

/// How high a button's picture is, in design pixels: as a line of its label.
const PICTURE: f32 = 16.;
/// How many times as wide as high its place is at most.
const PICTURE_WIDTHS: f32 = 3.;

/// The press of a button by its place.
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument struct holds a number"
    )]

    /// Press a button under the selected message, as a click on it does. A
    /// link and a text to copy are asked about first, and a command that takes
    /// values asks for them.
    #[derive(Clone, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action)]
    #[action(namespace = timeline)]
    pub struct PressButton {
        /// The button's place, from 1, in the order they are drawn.
        pub nth: usize,
        /// What the buttons were drawn from when this was offered, if it was
        /// offered then: nothing is pressed once the bot has edited its
        /// message. A key presses what is drawn when it is pressed.
        #[serde(default)]
        pub shown: Option<u64>,
    }

    impl PressButton {
        /// Presses the button at place `nth`, from 1, of what is drawn then.
        #[must_use]
        pub const fn nth(nth: usize) -> Self {
            Self { nth, shown: None }
        }
    }

    impl PartialEq for PressButton {
        /// By the place alone, so that a menu finds the key of its entry.
        fn eq(&self, other: &Self) -> bool {
            self.nth == other.nth
        }
    }
}

/// How wide a button may get before its label is cut.
const WIDEST: f32 = 260.;

/// A button: its account's index, its room, its message and which it is.
type Marked = (usize, RoomKey, RowKey, ButtonKey);

/// What the workspace keeps of buttons.
#[derive(Default)]
pub(super) struct ButtonsUi {
    /// Those whose press is on its way, by the number of the press.
    under_way: HashMap<u64, Marked>,
    /// How many presses there were.
    presses: u64,
    /// The open forms, by `PanelId`.
    pub(super) forms: HashMap<u64, ButtonForm>,
    /// The forms that were sent and that the account has not answered yet, by
    /// `PanelId`: one that is refused is opened again.
    pub(super) sent: HashMap<u64, ButtonForm>,
}

impl ButtonsUi {
    /// Forgets what a removed account had.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.under_way.retain(|_, (of, ..)| *of != account);
        self.forms.retain(|_, form| form.at.account != account);
        self.sent.retain(|_, form| form.at.account != account);
    }

    /// Has what is kept of messages in `room` of `account` follow their keys
    /// into a timeline that was built anew.
    pub(super) fn carry(&mut self, account: usize, room: RoomKey, carried: &HashMap<u64, u64>) {
        let moved = |key: &mut RowKey| {
            if let Some(to) = carried.get(&key.0) {
                *key = RowKey(*to);
            }
        };
        for (of, there, row, _) in self.under_way.values_mut() {
            if (*of, *there) == (account, room) {
                moved(row);
            }
        }
        for form in self.forms.values_mut().chain(self.sent.values_mut()) {
            if (form.at.account, form.at.room) == (account, room) {
                form.carry(moved);
            }
        }
    }

    /// The panels this keeps state for, by what it keeps, for the workspace
    /// walk's check that each names a live panel.
    #[cfg(test)]
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![
            ("ButtonsUi.forms", self.forms.keys().copied().collect()),
            ("ButtonsUi.sent", self.sent.keys().copied().collect()),
        ]
    }
}

/// What a button is called for `reader`: its label, or what stands for one
/// that has a picture alone.
pub(super) fn name_of(button: &Button, reader: Reader) -> String {
    match (&button.label, &button.icon) {
        (Some(label), _) if reader == Reader::Eye => label.to_string(),
        (Some(label), _) => spoken(label),
        // Any short text may stand there.
        (
            None,
            Some(Sign {
                emoji: Some(emoji), ..
            }),
        ) if reader == Reader::Eye => emoji.to_string(),
        (
            None,
            Some(Sign {
                emoji: Some(emoji), ..
            }),
        ) => spoken(emoji),
        (None, _) => "a button with a picture".to_owned(),
    }
}

/// `picture` whole, or its place alone: as high as a line and as wide as the
/// bot states its `size`, at most [`PICTURE_WIDTHS`] times that.
fn framed(picture: Option<Rc<Picture>>, size: Option<(u32, u32)>) -> Div {
    let place = size.map_or(1., proportion).clamp(1., PICTURE_WIDTHS);
    div()
        .flex_none()
        .w(scaled(PICTURE * place))
        .h(scaled(PICTURE))
        .flex()
        .items_center()
        .justify_center()
        .children(picture.map(|picture| {
            // What the bot states may be wrong.
            let own = proportion(picture.dimensions());
            let width = own.min(place);
            pictured(picture, Cut::Square)
                .w(scaled(PICTURE * width))
                .h(scaled(PICTURE * width / own))
        }))
}

/// How many times as wide as high something of this width and height is.
#[expect(clippy::cast_precision_loss, reason = "a proportion need not be exact")]
fn proportion((width, height): (u32, u32)) -> f32 {
    width.max(1) as f32 / height.max(1) as f32
}

/// The user ID of who wrote `row`, and what they are called.
fn writer(row: &TimelineRow) -> (&str, BotName) {
    let id = row.sender_id.as_deref();
    let name = BotName::of_writer(&row.sender_name, id);
    (id.unwrap_or(&row.sender_name), name)
}

/// What a press on `command`, a button's, does.
fn sends(command: &ButtonCommand, form: bool, bot: &str) -> String {
    let first = if form {
        "Asks for values, then sends"
    } else {
        "Sends"
    };
    let trace = if command.hidden {
        ". No message shows it, but the room gets it as an event"
    } else {
        " as a message"
    };
    format!("{first} /{} to {bot}{trace}", command.shown)
}

impl Workspace {
    /// The buttons under message `row` of `room`, where they are offered.
    pub(super) fn buttons_of(
        &self,
        account: usize,
        room: RoomKey,
        row: &TimelineRow,
    ) -> Option<Buttons> {
        if !matches!(row.content, RowContent::Message { .. }) {
            return None;
        }
        let model = self.accounts.get(account)?;
        let me = model.user_id.as_deref().unwrap_or_default();
        let buttons = Buttons::of(row.source.as_deref()?, me)?;
        self.bots_on(account, room).then_some(buttons)
    }

    /// What presses each button that is under message `row` of `at` now, and
    /// what it is called, in the order they are drawn.
    pub(super) fn button_names(
        &self,
        at: MessagesAt,
        row: &TimelineRow,
    ) -> Vec<(actions::PressButton, Text)> {
        let Some(buttons) = self.buttons_of(at.account, at.room, row) else {
            return Vec::new();
        };
        let shown = Some(buttons.stamp);
        let drawn = (1..).zip(buttons.drawn.iter());
        drawn
            .map(|(nth, (_, button))| {
                let name = Text::new(|reader| name_of(button, reader));
                (actions::PressButton { nth, shown }, name)
            })
            .collect()
    }

    /// What the buttons are called that the keys press now: those of the
    /// focused panel's selected message.
    pub(crate) fn buttons_in_reach(&self) -> Vec<Text> {
        let Some((at, row)) = self.focused_message() else {
            return Vec::new();
        };
        let named = self.button_names(at, row).into_iter();
        named.map(|(_, name)| name).collect()
    }

    /// What the account of `at` may do there. What only the homeserver's
    /// power levels say is left to the actor, which reads them.
    pub(super) fn may_press(&self, at: MessagesAt) -> Allowed {
        let rights = self.rights_of(at.account, at.room);
        Allowed {
            joined: !self.is_preview(at.panel) && rights.is_none_or(|rights| rights.own.joined),
            may_send: true,
            read_only: PrivacyRead::Value(self.reads_only(at.panel)),
        }
    }

    /// Whether the last press of `button` is still on its way.
    pub(super) fn is_under_way(&self, at: MessagesAt, row: RowKey, button: &Button) -> bool {
        let marked = (at.account, at.room, row, button.key());
        self.buttons.under_way.values().any(|of| *of == marked)
    }

    /// What a press on `button` of message `row` does now.
    fn press_does(&self, at: MessagesAt, row: RowKey, button: &Button) -> Press {
        let under_way = self.is_under_way(at, row, button);
        button.press(&[], self.may_press(at), true, under_way)
    }

    /// `timeline::PressButton`: presses a button of the focused panel's
    /// selected message.
    pub(super) fn press_button(
        &mut self,
        &actions::PressButton { nth, shown }: &actions::PressButton,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((at, row)) = self.chosen_in_focus(cx) else {
            return;
        };
        let Some(buttons) = self.buttons_of(at.account, at.room, &row) else {
            return self.refuse("Refused: the message has no buttons", cx);
        };
        // What a menu offers may be of an earlier revision.
        if shown.is_some_and(|shown| shown != buttons.stamp) {
            return self.press_refused(Why::Outdated, cx);
        }
        let pressed = nth.checked_sub(1).and_then(|i| buttons.pressed(i, row.key));
        let Some(pressed) = pressed else {
            return self.refuse("Refused: the message has no button at that place", cx);
        };
        match (
            self.press_does(at, row.key, &pressed.button),
            &pressed.button.does,
        ) {
            (Press::Off(why), _) => self.press_refused(why, cx),
            (Press::Open, Does::Link(address)) => {
                let panel = at.panel.raw();
                let followed = Followed {
                    panel,
                    account: at.account,
                    room: at.room,
                    thread: at.thread.is_some(),
                    row: Some(row.key),
                    href: address.to_string(),
                    text: pressed.button.label.as_deref().map(str::to_owned),
                    drawn: format!(".{panel}.row.{}.button.{nth}", row.key.0),
                    pooled: row.pool.is_some(),
                };
                self.open_followed(followed, false, window, cx);
            }
            (Press::Copy, Does::Copy(text)) => {
                let text = text.to_string();
                self.ask_link(at.panel.raw(), LinkAsk::copy_text(text), cx);
            }
            (Press::Form, Does::Command(_)) => {
                let (id, bot) = writer(&row);
                let bot = (Arc::from(id), bot);
                self.open_button_form(at, pressed, bot, &row, window, cx);
            }
            (Press::Send { .. }, Does::Command(_)) => {
                let (id, bot) = writer(&row);
                let bot = (Arc::from(id), bot);
                self.send_press(at, pressed, bot, &row, Vec::new(), window, cx);
            }
            // The core answers each kind of button with its own press.
            _ => {}
        }
    }

    /// Sends the command of `pressed`, a button of message `row`, to the bot
    /// that wrote it, `bot`, with `given`: each value with its parameter's key
    /// and as it was typed.
    #[expect(
        clippy::too_many_arguments,
        reason = "the panel, the button, its bot and message, and the values, each needed once"
    )]
    pub(super) fn send_press(
        &mut self,
        at: MessagesAt,
        pressed: Pressed,
        (id, bot): (Arc<str>, BotName),
        row: &TimelineRow,
        given: Vec<(Arc<str>, Argument, String)>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (Does::Command(command), Some(sender)) = (&pressed.button.does, row.sender) else {
            return;
        };
        let clicked = format!("Clicked “{}”", name_of(&pressed.button, Reader::Eye));
        let body = if given.is_empty() {
            clicked
        } else {
            let values = given
                .iter()
                .map(|(key, _, typed)| format!("{key}: {typed}"));
            let values = values.collect::<Vec<_>>().join(", ");
            format!("{clicked} ({values})")
        };
        let order = Order {
            command: BotCommand {
                bot: sender,
                bot_name: Arc::from(row.sender_name.as_str()),
                bot_id: id,
                name: Arc::clone(&command.name),
                typed: Arc::clone(&command.shown),
                description: None,
                parameters: Arc::clone(&command.parameters),
                hidden: command.hidden,
            },
            bot,
            arguments: given
                .into_iter()
                .map(|(key, value, _)| (key, value))
                .collect(),
            draft: DraftText {
                text: body,
                ..DraftText::default()
            },
        };
        // It goes to the thread of its message, also from the room's timeline.
        let thread = at.thread.or(match &row.thread {
            Some(RowThread::Reply { thread }) => Some(*thread),
            _ => None,
        });
        self.send_pressed(at, thread, order, pressed, window, cx);
    }

    /// Holds the button of `pressed` as under way until `over` says that its
    /// event was sent, or that it never will be, which the status line says.
    pub(super) fn follow_press(
        &mut self,
        at: MessagesAt,
        pressed: &Pressed,
        over: oneshot::Receiver<Option<SendFailure>>,
        cx: &mut Context<'_, Self>,
    ) {
        let marked = (at.account, at.room, pressed.row, pressed.button.key());
        self.buttons.presses += 1;
        let press = self.buttons.presses;
        self.buttons.under_way.insert(press, marked);
        cx.spawn(async move |this, cx| {
            // Nothing was sent where the actor dropped it, and its answer says
            // why.
            let failure = over.await.ok().flatten();
            let _updated = this.update(cx, |this, cx| {
                this.buttons.under_way.remove(&press);
                if let Some(failure) = failure {
                    let why = format!("The bot did not get your press: {}", failure.text());
                    this.status = Some(StatusLine::failed(why));
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// The buttons under message `r` of the panel of `at`, in the rows that
    /// the bot asked for.
    pub(super) fn render_buttons(&self, at: MessagesAt, r: &TimelineRow) -> Option<AnyElement> {
        let buttons = self.buttons_of(at.account, at.room, r)?;
        let (view, p, row) = (at.view(), at.panel.raw(), r.key.0);
        let id = format!("kyubi.panel.{view}.{p}.row.{row}.buttons");
        let mut rows: Vec<(usize, Vec<AnyElement>)> = Vec::new();
        let all = buttons.drawn.len();
        for (i, (line, button)) in buttons.drawn.iter().enumerate() {
            let drawn = self.render_button(at, r, (i, all), (button, buttons.stamp));
            match rows.last_mut() {
                Some((last, drawn_there)) if last == line => drawn_there.push(drawn),
                _ => rows.push((*line, vec![drawn])),
            }
        }
        let rows = rows.into_iter().map(|(_, line)| {
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(scaled(6.))
                .children(line)
        });
        let more = (buttons.more > 0).then(|| {
            div()
                .text_size(scaled(11.8))
                .text_color(self.tokens.text_muted)
                .child(format!("and {} more, too many to show", buttons.more))
        });
        Some(
            div()
                .id(SharedString::from(format!("buttons-{p}-{row}")))
                .role(Role::List)
                .aria_label("Buttons")
                .accessibility_id(id)
                .flex()
                .flex_col()
                .gap(scaled(6.))
                .pt(scaled(4.))
                .children(rows)
                .children(more)
                .into_any_element(),
        )
    }

    /// The button at place `i` of `all` under message `r`, drawn from the
    /// revision `shown`.
    fn render_button(
        &self,
        at: MessagesAt,
        r: &TimelineRow,
        (i, all): (usize, usize),
        (button, shown): (&Button, u64),
    ) -> AnyElement {
        let tokens = &self.tokens;
        let (view, p, row) = (at.view(), at.panel.raw(), r.key.0);
        let id = format!("kyubi.panel.{view}.{p}.row.{row}.button.{}", i + 1);
        let (writer_id, bot) = writer(r);
        let does = self.press_does(at, r.key, button);
        let says = |reader| match (does, &button.does) {
            (Press::Off(why), _) => {
                let why = off_text(why);
                let mut letters = why.chars();
                let first = letters.next().into_iter().flat_map(char::to_uppercase);
                first.chain(letters).collect()
            }
            (_, Does::Link(address)) if reader == Reader::Eye => format!("Opens {address}"),
            (_, Does::Link(_)) => "Opens a link".to_owned(),
            (_, Does::Copy(_)) => "Copies a text, which is shown first".to_owned(),
            (_, Does::Command(command)) => sends(command, button.has_form(), &bot.said(reader)),
            (_, Does::Nothing | Does::Unknown) => String::new(),
        };
        let name = name_of(button, Reader::Eye);
        let cut = button
            .label
            .as_ref()
            .is_some_and(|label| label.chars().count() > 24);
        let words = if cut {
            format!("{name}\n{}", says(Reader::Eye))
        } else {
            says(Reader::Eye)
        };
        let press = actions::PressButton {
            nth: i + 1,
            shown: Some(shown),
        };
        // The keys press buttons of the selected message alone.
        let keyed = self.chosen_message(at) == Some(r.key) && self.selection_shown(p);
        let tip = self.key_tip_for(Words::naming(&words, &[writer_id]), Some(p), {
            let press = press.clone();
            move |_| {
                if keyed {
                    vec![Box::new(press.clone())]
                } else {
                    Vec::new()
                }
            }
        });
        let off = matches!(does, Press::Off(_));
        let (text, edge, back) = match button.style {
            _ if off => (tokens.text_disabled, tokens.divider, None),
            Style::Primary => (tokens.on_accent, tokens.accent, Some(tokens.accent)),
            Style::Success => (tokens.success, tokens.success, None),
            Style::Warning => (tokens.warning, tokens.warning, None),
            Style::Danger => (tokens.danger, tokens.danger, None),
            Style::Secondary | Style::Neutral => {
                (tokens.text, tokens.border, Some(tokens.surface_raised))
            }
        };
        let sign = |which| icon(which, 12.).flex_none().text_color(text);
        let after = match &button.does {
            _ if self.is_under_way(at, r.key, button) => Some(sign(Icon::Clock)),
            Does::Link(_) => Some(sign(Icon::Globe)),
            Does::Copy(_) => Some(sign(Icon::Copy)),
            _ => None,
        };
        let place = (at.account, at.room);
        let before = button.icon.as_ref().map(|shown| {
            let picture = shown.picture.as_ref();
            let picture =
                picture.map(|picture| (picture, self.emoji_picture(place, r, &picture.uri)));
            // One that may not load, or did not, has the emoji or a sign in
            // its place.
            match (picture, &shown.emoji) {
                (Some((stated, Some(Shown::Picture(picture)))), _) => {
                    let id = format!("{id}.picture");
                    let picture = framed(Some(picture), stated.size);
                    picture.debug_selector(|| id).into_any_element()
                }
                (_, Some(emoji)) => crate::emoji::text(emoji.to_string()).into_any_element(),
                (Some((stated, Some(Shown::Loading))), None) => {
                    framed(None, stated.size).into_any_element()
                }
                (_, None) => sign(Icon::File).into_any_element(),
            }
        });
        let label = button.label.as_ref().map(|label| {
            let dots = if button.has_form() { "…" } else { "" };
            crate::emoji::text(format!("{label}{dots}"))
        });
        let said = format!("{}: {}", name_of(button, Reader::Tree), says(Reader::Tree));
        div()
            // A button that takes its place while the pointer is down is
            // another element, and is not clicked.
            .id(SharedString::from(format!(
                "button-{p}-{row}-{:x}",
                button.stamp()
            )))
            .debug_selector(|| id.clone())
            .role(Role::Button)
            .aria_label(said)
            .aria_position_in_set(i + 1)
            .aria_size_of_set(all)
            .tooltip(tip)
            .pressable(id, click_all(p, vec![selects(view, row), Box::new(press)]))
            .min_h(scaled(27.))
            .max_w(scaled(WIDEST))
            .px(scaled(11.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(6.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(edge)
            .text_size(scaled(12.8))
            .text_color(text)
            .when_some(back, gpui::Styled::bg)
            .when(!off && matches!(button.style, Style::Primary), |d| {
                d.shows(Token::Accent)
            })
            .when(!off, |d| {
                let d = d.cursor_pointer();
                match button.style {
                    Style::Primary => d.hover(|d| d.border_color(tokens.focus_ring)),
                    _ => d.hover(|d| d.bg(tokens.hover)),
                }
            })
            .children(before)
            .children(label.map(|label| div().min_w_0().truncate().child(label)))
            .children(after)
            .into_any_element()
    }
}
