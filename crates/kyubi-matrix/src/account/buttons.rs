// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The buttons under a message (D921,
//! [MSC4604](https://github.com/matrix-org/matrix-spec-proposals/pull/4604);
//! component 170 of [verification.md](../../../../docs/verification.md)).
//!
//! A view reads them from a row's source with [`Buttons::of`]: those of the
//! message's latest revision, which are the only ones that count. Which are
//! drawn and in which rows (`placed`), what a press does or why it does
//! nothing (`press`) and which addresses are opened (`address_opens`) are the
//! core's; this file reads the JSON and converts.
//!
//! A press that sends a command goes to the actor as a bot's command does
//! (`Command::SendToBot`), with a [`Pressed`]. The actor reads the buttons
//! again and asks the core again before it sends ([`Pressed::now`]). A
//! button's press is under way until the event was sent or has left the send
//! queue ([`UnderWay`]), and the core says when that is (`reported`).
//!
//! A message that another account's keys opened has no buttons: its row has no
//! source of this account's.
//!
//! What a bot wrote is a stranger's text: a label is cut to one line and loses
//! the characters that are not seen, and nothing of it goes into a log.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use kyubi_core::bot_button::{
    Audience, ButtonFacts, Deed, Given, Press, PressFacts, Report, Stand, Why, address_opens,
    has_form, placed, press, reported,
};
use kyubi_core::bot_command::ParameterFacts;
use kyubi_core::send::PrivacyRead;
use kyubi_core::text_file::{CharShown, char_name, char_shown};
use matrix_sdk::ruma::events::MessageLikeEventType;
use matrix_sdk::ruma::{OwnedEventId, OwnedRoomId, TransactionId};
use matrix_sdk::send_queue::{LocalEcho, RoomSendQueueUpdate, SendHandle};
use matrix_sdk::{Room, RoomState};
use serde_json::{Value, json};
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::oneshot;

use super::bots::{Argument, HIDDEN_INVOCATION, Parameter, clean, own_parameters, short};
use super::links::link_facts;
use super::previews::locked;
use super::rows::{RowKey, RowSource, SendFailure};

/// Where a message has its buttons, by the name the proposal has until it is
/// accepted.
const BUTTONS: &str = "com.beeper.msc4604.buttons";
/// What a press says of the button.
const PRESS: &str = "com.beeper.msc4604.button_press";

/// The longest label, in characters.
const LABEL: usize = 80;
/// The longest emoji, in characters: the longest of Unicode's has ten.
const EMOJI: usize = 16;
/// The longest ID, in bytes.
const ID: usize = 255;
/// The longest text a button copies, in characters.
const COPIED: usize = 4_000;
/// The longest address a button opens, in characters.
const ADDRESS: usize = 4_000;

/// The colours a bot picks from; Kyubi's theme says what each looks like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    /// None, or one Kyubi does not know.
    #[default]
    Neutral,
    /// The answer the bot would have.
    Primary,
    /// Another answer.
    Secondary,
    /// Something good.
    Success,
    /// Something to be careful with.
    Warning,
    /// Something that harms.
    Danger,
}

/// What a button shows beside its label, or in place of it.
#[derive(Clone, PartialEq, Eq)]
pub enum Icon {
    /// An emoji.
    Emoji(Arc<str>),
    /// A picture. Kyubi does not fetch it, and draws a sign for one.
    Picture,
}

/// What a button is for.
#[derive(Clone, PartialEq, Eq)]
pub enum Does {
    /// Nothing: the bot switched it off.
    Nothing,
    /// Something Kyubi does not know.
    Unknown,
    /// Opens an address.
    Link(Arc<str>),
    /// Copies a text.
    Copy(Arc<str>),
    /// Sends a command to who wrote the message.
    Command(ButtonCommand),
}

/// The command of a button.
#[derive(Clone, PartialEq, Eq)]
pub struct ButtonCommand {
    /// Its name, as it is sent.
    pub name: Arc<str>,
    /// Its name, as it is shown.
    pub shown: Arc<str>,
    /// The parameters that a form asks for, in order.
    pub parameters: Arc<[Parameter]>,
    /// What the core is told of all its parameters; `None` where one cannot be
    /// read.
    facts: Option<Arc<[ParameterFacts]>>,
    /// Whether it goes out without a message.
    pub hidden: bool,
}

/// A button.
#[derive(Clone, PartialEq, Eq)]
pub struct Button {
    /// The bot's name for it, unique in its message.
    id: Arc<str>,
    /// Its text.
    pub label: Option<Arc<str>>,
    /// Its picture.
    pub icon: Option<Icon>,
    /// Its colours.
    pub style: Style,
    /// What it is for.
    pub does: Does,
    /// Who may press it.
    audience: Audience,
}

/// Which button of its message one is: the bot's ID for it, for telling two
/// apart alone.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ButtonKey(Arc<str>);

impl std::fmt::Debug for ButtonKey {
    /// Without the ID.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ButtonKey(..)")
    }
}

/// Why a button does nothing, in words that follow "Refused: ".
#[must_use]
pub const fn off_text(why: Why) -> &'static str {
    match why {
        Why::NoAction => "the bot switched this button off",
        Why::UnknownAction => "Kyubi does not know what this button does",
        Why::ForOthers => "this button is for somebody else",
        Why::Shared => "the message was opened with another account's keys",
        Why::Outdated => "the bot has edited this message since",
        Why::Changed => "the bot has changed this button since",
        Why::Address => "Kyubi does not open an address like this one",
        Why::Unreadable => "Kyubi cannot read what this button asks for",
        Why::NotOnServer => "the message is not on the homeserver yet",
        Why::CannotWrite => "this account may not write in this room",
        Why::UnderWay => "your last press is still on its way",
    }
}

/// The whole of `text`, which a stranger wrote, with a sign for each character
/// that is not drawn as itself, so that who copies it sees all of it.
#[must_use]
pub fn shown_whole(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    let mut before = None;
    for c in text.chars() {
        match char_shown(c, before) {
            // It ends a line for a terminal, and none that is drawn (B957).
            CharShown::Itself if c == '\r' => shown.push_str(&char_name(c)),
            CharShown::Itself => shown.push(c),
            CharShown::Tab => shown.push_str("[tab]"),
            CharShown::Named => shown.push_str(&char_name(c)),
        }
        before = Some(c);
    }
    shown
}

impl std::fmt::Debug for Button {
    /// Without the bot's texts.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Button")
            .field("style", &self.style)
            .finish_non_exhaustive()
    }
}

/// The buttons of one revision of a message.
#[derive(Clone, PartialEq, Eq)]
pub struct Buttons {
    /// The event of the revision they are of.
    revision: Arc<str>,
    /// Those that are drawn, each with its row, from 0.
    pub drawn: Arc<[(usize, Arc<Button>)]>,
    /// How many more the bot sent.
    pub more: usize,
}

impl std::fmt::Debug for Buttons {
    /// Without the event's ID.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Buttons")
            .field("drawn", &self.drawn.len())
            .field("more", &self.more)
            .finish_non_exhaustive()
    }
}

/// What the account and its room allow, for the core's `press`.
#[derive(Clone, Copy, Debug)]
pub struct Allowed {
    /// Whether the account is in the room.
    pub joined: bool,
    /// Whether its power level lets it send there.
    pub may_send: bool,
    /// What reading `composer.read_only` gave.
    pub read_only: PrivacyRead,
}

impl Allowed {
    /// What the account may send in `room` from a button whose command goes
    /// out without a message if `hidden`. Power levels are asked of the type
    /// that the homeserver sees; where they cannot be read it decides.
    pub(crate) async fn in_room(room: &Room, hidden: bool, read_only: PrivacyRead) -> Self {
        let kind = if room.encryption_state().is_encrypted() {
            MessageLikeEventType::RoomEncrypted
        } else if hidden {
            MessageLikeEventType::from(HIDDEN_INVOCATION)
        } else {
            MessageLikeEventType::RoomMessage
        };
        let levels = room.power_levels().await.ok();
        Self {
            joined: room.state() == RoomState::Joined,
            may_send: levels
                .is_none_or(|levels| levels.user_can_send_message(room.own_user_id(), kind)),
            read_only,
        }
    }
}

impl Buttons {
    /// The buttons of the message `source` holds, for the account of user
    /// `me`; `None` for a message without any.
    #[must_use]
    pub fn of(source: &RowSource, me: &str) -> Option<Self> {
        Self::read(
            source.original.as_deref(),
            source.latest_edit.as_deref(),
            me,
        )
    }

    /// The same, of the event `original` and its newest edit.
    pub(crate) fn read(original: Option<&str>, edit: Option<&str>, me: &str) -> Option<Self> {
        let json = edit.or(original)?;
        // Most messages have none, and views ask at each frame.
        if !json.contains(BUTTONS) {
            return None;
        }
        let event: Value = serde_json::from_str(json).ok()?;
        if event.get("type")?.as_str()? != "m.room.message" {
            return None;
        }
        let revision = Arc::from(event.get("event_id")?.as_str()?);
        let mut content = event.get("content")?;
        if edit.is_some() {
            content = content.get("m.new_content")?;
        }
        let list = content.get(BUTTONS)?.as_array()?;
        // Each ID has a number of its own: the place where it stands first.
        let first = |id: &str| {
            let at = list.iter().position(|value| id_of(value) == Some(id))?;
            u64::try_from(at).ok()
        };
        let mut read: Vec<Option<Button>> =
            list.iter().map(|value| Button::of(value, me)).collect();
        let facts: Vec<ButtonFacts> = list
            .iter()
            .zip(&read)
            .map(|(value, button)| ButtonFacts {
                id: button.as_ref().and_then(|button| first(&button.id)),
                label: button.as_ref().is_some_and(|button| button.label.is_some()),
                icon: button.as_ref().is_some_and(|button| button.icon.is_some()),
                row: value.get("row").and_then(Value::as_u64),
            })
            .collect();
        let places = placed(&facts);
        let drawn: Arc<[_]> = places
            .buttons
            .iter()
            .filter_map(|place| Some((place.row, Arc::new(read.get_mut(place.at)?.take()?))))
            .collect();
        (!drawn.is_empty()).then_some(Self {
            revision,
            drawn,
            more: places.more,
        })
    }

    /// The button at place `at` of those that are drawn, with what an actor
    /// needs to find it again in message `row`.
    #[must_use]
    pub fn pressed(&self, at: usize, row: RowKey) -> Option<Pressed> {
        let (_, button) = self.drawn.get(at)?;
        Some(Pressed {
            row,
            revision: Arc::clone(&self.revision),
            button: Arc::clone(button),
        })
    }

    /// The button that has the ID of `other`, if it is still drawn.
    #[must_use]
    pub fn same(&self, other: &Button) -> Option<&Arc<Button>> {
        let mut drawn = self.drawn.iter().map(|(_, button)| button);
        drawn.find(|button| button.id == other.id)
    }
}

/// The ID of the button `value`, if it has one.
fn id_of(value: &Value) -> Option<&str> {
    let id = value.get("id")?.as_str()?;
    (1..=ID).contains(&id.len()).then_some(id)
}

impl Button {
    /// The button `value`; `None` without an ID.
    fn of(value: &Value, me: &str) -> Option<Self> {
        let id = id_of(value)?;
        let label = value.get("label").and_then(Value::as_str);
        let label = label
            .and_then(|label| clean(label, LABEL))
            // The empty Braille pattern is drawn, and is nothing to see.
            .filter(|label| label.chars().any(|c| c != '\u{2800}' && c != ' '));
        Some(Self {
            id: Arc::from(id),
            label,
            icon: value.get("icon").and_then(Icon::of),
            style: match value.get("style").and_then(Value::as_str) {
                Some("primary") => Style::Primary,
                Some("secondary") => Style::Secondary,
                Some("success") => Style::Success,
                Some("warning") => Style::Warning,
                Some("danger") => Style::Danger,
                _ => Style::Neutral,
            },
            does: match value.get("action") {
                None | Some(Value::Null) => Does::Nothing,
                Some(action) => Does::of(action).unwrap_or(Does::Unknown),
            },
            audience: match value.get("target_users") {
                None | Some(Value::Null) => Audience::Everybody,
                Some(users) => Audience::Named {
                    me: users
                        .as_array()
                        .is_some_and(|users| users.iter().any(|user| user.as_str() == Some(me))),
                },
            },
        })
    }

    /// What a press does, from a form with `given` or, where that is empty,
    /// from the button itself, whose message stands in a timeline.
    ///
    /// `same` is whether the button is still the one that was pressed, or that
    /// the form was opened on, and `under_way` whether its last press is still
    /// on its way.
    #[must_use]
    pub fn press(&self, given: &[Given], allowed: Allowed, same: bool, under_way: bool) -> Press {
        self.asks(given, allowed, (same, true), under_way)
    }

    fn asks(
        &self,
        given: &[Given],
        allowed: Allowed,
        (same_button, same_revision): (bool, bool),
        under_way: bool,
    ) -> Press {
        let facts = PressFacts {
            audience: self.audience,
            // Such a row has no source, and so no buttons.
            pooled: false,
            // A timeline's item has the latest revision, and a deleted
            // message has no content.
            latest: true,
            deleted: false,
            same_button,
            same_revision,
            // It has an event ID, or it would have no source.
            on_server: true,
            joined: allowed.joined,
            may_send: allowed.may_send,
            read_only: allowed.read_only,
            under_way,
        };
        press(self.deed(given), facts)
    }

    /// Which button of its message it is.
    #[must_use]
    pub fn key(&self) -> ButtonKey {
        ButtonKey(Arc::clone(&self.id))
    }

    /// Whether a form comes first, which its label tells.
    #[must_use]
    pub fn has_form(&self) -> bool {
        has_form(self.deed(&[]))
    }

    /// What it is for, as the core takes it.
    fn deed<'a>(&'a self, given: &'a [Given]) -> Deed<'a> {
        match &self.does {
            Does::Nothing => Deed::Nothing,
            Does::Unknown => Deed::Unknown,
            Does::Link(address) => Deed::Link {
                opens: address_opens(&link_facts(address)),
            },
            Does::Copy(_) => Deed::Copy,
            Does::Command(command) => Deed::Command {
                parameters: command.facts.as_deref(),
                given,
                hidden: command.hidden,
            },
        }
    }
}

impl ButtonCommand {
    /// What the core is told of its parameters, for `filled`.
    #[must_use]
    pub fn facts(&self) -> &[ParameterFacts] {
        self.facts.as_deref().unwrap_or_default()
    }
}

impl Icon {
    fn of(value: &Value) -> Option<Self> {
        let emoji = value.get("emoji").and_then(Value::as_str);
        let emoji = emoji
            .filter(|emoji| short(emoji, EMOJI))
            .and_then(|emoji| clean(emoji, EMOJI));
        let picture = || value.get("url").or_else(|| value.get("file")).is_some();
        emoji
            .map(Self::Emoji)
            .or_else(|| picture().then_some(Self::Picture))
    }
}

impl Does {
    /// What `action` does, if it can be read.
    fn of(action: &Value) -> Option<Self> {
        let text = |key: &str, most: usize| {
            let text = action.get(key)?.as_str()?;
            (!text.is_empty() && short(text, most)).then(|| Arc::from(text))
        };
        match action.get("type")?.as_str()? {
            "link" => text("url", ADDRESS).map(Self::Link),
            "copy" => text("text", COPIED).map(Self::Copy),
            "command" => {
                let name = text("command", LABEL)?;
                let read = own_parameters(action.get("parameters"));
                let (facts, parameters) = read.map_or_else(
                    || (None, None),
                    |(facts, parameters)| (Some(Arc::from(facts)), parameters),
                );
                Some(Self::Command(ButtonCommand {
                    shown: clean(&name, LABEL)?,
                    name,
                    parameters: parameters.unwrap_or_default(),
                    facts,
                    hidden: action.get("hide_invocation").and_then(Value::as_bool) == Some(true),
                }))
            }
            _ => None,
        }
    }
}

/// A press on a button that sends a command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pressed {
    /// The message.
    pub row: RowKey,
    /// The event of the revision that was drawn when it was pressed.
    revision: Arc<str>,
    /// The button that was pressed, or that its form was opened on.
    pub button: Arc<Button>,
}

impl Pressed {
    /// The same press on `now`, the buttons that are drawn when a form is sent
    /// and that still have its button: what the message says may have been
    /// edited meanwhile.
    #[must_use]
    pub fn on(self, now: &Buttons) -> Self {
        Self {
            revision: Arc::clone(&now.revision),
            ..self
        }
    }

    /// What the press does with `arguments` now that its message has the
    /// buttons `now`, or none.
    ///
    /// # Errors
    ///
    /// Why nothing is sent.
    pub(crate) fn now(
        &self,
        now: Option<&Buttons>,
        arguments: &[(Arc<str>, Argument)],
        allowed: Allowed,
        under_way: bool,
    ) -> Result<bool, Why> {
        let same = now.and_then(|now| now.same(&self.button));
        let same_button = same.is_some_and(|button| **button == *self.button);
        let same_revision = now.is_some_and(|now| now.revision == self.revision);
        let given: Vec<Given> = match &self.button.does {
            Does::Command(command) if !arguments.is_empty() || self.button.has_form() => {
                let has = |key: &Arc<str>| arguments.iter().any(|(of, _)| of == key);
                let fields = command.parameters.iter();
                let given = |has| if has { Given::Fits } else { Given::Nothing };
                fields.map(|field| given(has(&field.key))).collect()
            }
            _ => Vec::new(),
        };
        let same = (same_button, same_revision);
        match self.button.asks(&given, allowed, same, under_way) {
            Press::Send { hidden } => Ok(hidden),
            Press::Off(why) => Err(why),
            // A value is missing: the form is not the button's any more.
            Press::Form | Press::Open | Press::Copy => Err(Why::Changed),
        }
    }

    /// What the event says of the press on a button of the message `event`.
    pub(crate) fn said(&self, event: &OwnedEventId) -> (&'static str, Value) {
        let press = json!({ "event_id": event, "button_id": &*self.button.id });
        (PRESS, press)
    }

    /// The button's place among the presses under way.
    pub(crate) fn mark(&self, room: OwnedRoomId, event: OwnedEventId) -> Mark {
        (room, event, Arc::clone(&self.button.id))
    }
}

/// A button: its room, its message and its ID.
pub(crate) type Mark = (OwnedRoomId, OwnedEventId, Arc<str>);

/// The buttons whose press is on its way to the homeserver. A press that an
/// earlier run left in the send queue is not among them.
#[derive(Clone, Debug, Default)]
pub(crate) struct UnderWay(Arc<Mutex<HashSet<Mark>>>);

impl UnderWay {
    pub(crate) fn holds(&self, mark: &Mark) -> bool {
        locked(&self.0).contains(mark)
    }

    /// Holds `mark` until the event of `handle`, queued in `room`, was sent or
    /// has left the queue, and then answers `over`: with the reason where the
    /// homeserver refused it for good, after which it is taken out. `updates`
    /// are the queue's from before it was queued.
    pub(crate) fn follow(
        &self,
        mark: Mark,
        room: Room,
        handle: SendHandle,
        mut updates: Receiver<RoomSendQueueUpdate>,
        over: oneshot::Sender<Option<SendFailure>>,
    ) {
        locked(&self.0).insert(mark.clone());
        let marks = self.clone();
        tokio::spawn(async move {
            let mut refused = None;
            loop {
                let report = match updates.recv().await {
                    Ok(update) => {
                        if let RoomSendQueueUpdate::SendError { error, .. } = &update {
                            refused = Some(SendFailure::of(error));
                        }
                        report(&update, handle.transaction_id())
                    }
                    Err(RecvError::Lagged(_)) => Some(waits(&room, handle.transaction_id()).await),
                    Err(RecvError::Closed) => Some(Report::Gone),
                };
                match report.map(reported) {
                    None | Some(Stand::OnItsWay) => {}
                    // What holds the room back says so by itself
                    // (`super::held`); this one would never go.
                    Some(Stand::TakeOut) => {
                        let _taken = handle.abort().await;
                        break;
                    }
                    Some(Stand::Over) => {
                        refused = None;
                        break;
                    }
                }
            }
            locked(&marks.0).remove(&mark);
            let _gone = over.send(refused);
        });
    }
}

/// What `update` says of the event of `transaction`.
fn report(update: &RoomSendQueueUpdate, transaction: &TransactionId) -> Option<Report> {
    let (of, report) = match update {
        RoomSendQueueUpdate::SentEvent { transaction_id, .. } => (transaction_id, Report::Sent),
        RoomSendQueueUpdate::CancelledLocalEvent { transaction_id } => {
            (transaction_id, Report::Gone)
        }
        RoomSendQueueUpdate::RetryEvent { transaction_id } => (transaction_id, Report::Waits),
        RoomSendQueueUpdate::SendError {
            transaction_id,
            is_recoverable,
            ..
        } => {
            let recoverable = *is_recoverable;
            (transaction_id, Report::Failed { recoverable })
        }
        RoomSendQueueUpdate::NewLocalEvent(_)
        | RoomSendQueueUpdate::ReplacedLocalEvent { .. }
        | RoomSendQueueUpdate::MediaUpload { .. } => return None,
    };
    (**of == *transaction).then_some(report)
}

/// Whether the event of `transaction` is still in the queue of `room`, after
/// updates were missed. A queue that cannot be read is taken to hold it.
async fn waits(room: &Room, transaction: &TransactionId) -> Report {
    let is_it = |echo: &LocalEcho| *echo.transaction_id == *transaction;
    match room.send_queue().subscribe().await {
        Ok((echoes, _)) if !echoes.iter().any(is_it) => Report::Gone,
        _ => Report::Waits,
    }
}

#[cfg(test)]
mod tests {
    use kyubi_core::bot_button::Press;
    use kyubi_core::send::PrivacyRead;
    use serde_json::{Value, json};

    use super::{Allowed, BUTTONS, Buttons, Does, Icon, Style, Why, shown_whole};

    const ALLOWED: Allowed = Allowed {
        joined: true,
        may_send: true,
        read_only: PrivacyRead::Value(false),
    };

    fn event(buttons: &Value) -> Value {
        json!({
            "type": "m.room.message",
            "event_id": "$ask:hs.test",
            "content": { "msgtype": "m.text", "body": "ask", BUTTONS: buttons },
        })
    }

    fn read(buttons: &Value) -> Option<Buttons> {
        Buttons::read(Some(&event(buttons).to_string()), None, "@me:hs.test")
    }

    /// What a press on the only button of `button` does.
    fn pressed(button: &Value) -> Press {
        let buttons = read(&json!([button])).expect("a button");
        buttons.drawn[0].1.press(&[], ALLOWED, true, false)
    }

    /// Buttons stand in the rows the bot asked for, in its order; one without
    /// an ID or anything to show, or with an ID that was there before, is not
    /// drawn.
    #[test]
    fn buttons_are_read_in_order() {
        let shown = json!([
            { "id": "a", "label": "One\ntwo", "row": 1, "style": "primary" },
            { "id": "b", "icon": { "emoji": "\u{1f98a}" }, "row": 2, "style": "odd" },
            { "id": "a", "label": "Again", "row": 2 },
            { "label": "Nameless", "row": 2 },
            { "id": "", "label": "Nameless", "row": 2 },
            { "id": "c", "label": "\u{200b}", "row": 2 },
            { "id": "d", "label": "Far", "row": 2, "style": "danger" },
            { "id": "e", "icon": { "url": "mxc://hs.test/a" }, "row": 2 },
        ]);
        let buttons = read(&shown).expect("buttons");
        let labels: Vec<_> = buttons
            .drawn
            .iter()
            .map(|(_, button)| button.label.as_deref())
            .collect();
        assert_eq!(labels, [Some("One two"), None, Some("Far"), None]);
        let rows: Vec<usize> = buttons.drawn.iter().map(|(row, _)| *row).collect();
        assert_eq!(rows, [0, 1, 1, 1]);
        let styles = [0, 1, 2].map(|at: usize| buttons.drawn[at].1.style);
        assert_eq!(styles, [Style::Primary, Style::Neutral, Style::Danger]);
        assert!(buttons.drawn[1].1.icon == Some(Icon::Emoji("\u{1f98a}".into())));
        assert!(buttons.drawn[3].1.icon == Some(Icon::Picture));
        assert_eq!(buttons.more, 0);
        let mut odd = shown;
        odd[5] = json!(7);
        let buttons = read(&odd).expect("buttons");
        assert!(
            buttons.drawn.iter().all(|(row, _)| *row == 0),
            "one has no row"
        );
        assert_eq!(read(&json!([])), None);
        assert_eq!(read(&json!({ "id": "a", "label": "a" })), None);
    }

    /// Of more than are drawn it says how many there are.
    #[test]
    fn too_many_buttons_are_counted() {
        let many: Vec<Value> = (0..53)
            .map(|n| json!({ "id": n.to_string(), "label": "a" }))
            .collect();
        let buttons = read(&json!(many)).expect("buttons");
        assert_eq!((buttons.drawn.len(), buttons.more), (50, 3));
    }

    /// The buttons of an edited message are those of its newest edit, none if
    /// that has none.
    #[test]
    fn an_edit_replaces_the_buttons() {
        let original = event(&json!([{ "id": "a", "label": "a" }])).to_string();
        let edit = |new: Value| {
            let mut edit = event(&json!([{ "id": "b", "label": "fallback" }]));
            edit["event_id"] = json!("$edit:hs.test");
            edit["content"]["m.new_content"] = new;
            edit.to_string()
        };
        let new = edit(json!({ BUTTONS: [{ "id": "c", "label": "c" }] }));
        let buttons = Buttons::read(Some(&original), Some(&new), "").expect("buttons");
        assert_eq!(buttons.drawn[0].1.label.as_deref(), Some("c"));
        assert_eq!(&*buttons.revision, "$edit:hs.test");
        let none = edit(json!({ "body": "done" }));
        assert_eq!(Buttons::read(Some(&original), Some(&none), ""), None);
        let mut deleted = event(&json!([]));
        deleted["content"] = json!({});
        assert_eq!(Buttons::read(Some(&deleted.to_string()), None, ""), None);
    }

    /// Each kind of action does what it is for, and one that cannot be read,
    /// or is for somebody else, says so.
    #[test]
    fn a_press_does_what_the_button_is_for() {
        let with = |action: Value| json!({ "id": "a", "label": "a", "action": action });
        let link = |url: &str| pressed(&with(json!({ "type": "link", "url": url })));
        assert_eq!(link("https://example.org/a"), Press::Open);
        assert_eq!(link("file:///etc/hosts"), Press::Off(Why::Address));
        assert_eq!(link("javascript:alert(1)"), Press::Off(Why::Address));
        let copy = |text: &str| pressed(&with(json!({ "type": "copy", "text": text })));
        assert_eq!(copy("a"), Press::Copy);
        for text in [String::new(), "a".repeat(4_001)] {
            assert_eq!(copy(&text), Press::Off(Why::UnknownAction));
        }
        let command = json!({ "type": "command", "command": "a", "hide_invocation": true });
        assert_eq!(
            pressed(&with(command.clone())),
            Press::Send { hidden: true }
        );
        let mut form = command.clone();
        form["parameters"] = json!([
            { "key": "a b", "schema": { "schema_type": "primitive", "type": "string" } },
        ]);
        assert_eq!(pressed(&with(form.clone())), Press::Form);
        form["parameters"][0]["schema"]["type"] = json!("colour");
        assert_eq!(pressed(&with(form)), Press::Off(Why::Unreadable));
        assert_eq!(
            pressed(&with(json!({ "type": "dance" }))),
            Press::Off(Why::UnknownAction)
        );
        assert_eq!(pressed(&with(Value::Null)), Press::Off(Why::NoAction));
        let mut named = with(command);
        for (users, does) in [
            (json!(["@me:hs.test"]), Press::Send { hidden: true }),
            (json!(["@you:hs.test"]), Press::Off(Why::ForOthers)),
            (json!([]), Press::Off(Why::ForOthers)),
            (json!("@me:hs.test"), Press::Off(Why::ForOthers)),
        ] {
            named["target_users"] = users;
            assert_eq!(pressed(&named), does);
        }
    }

    /// A name with an identifier or a text goes into no debug output, and a
    /// text to copy hides nothing.
    #[test]
    fn what_a_bot_wrote_is_shown_and_not_logged() {
        let button = json!({
            "id": "secret-id",
            "label": "secret-label",
            "action": { "type": "copy", "text": "secret-text" },
        });
        let buttons = read(&json!([button])).expect("a button");
        let (_, only) = &buttons.drawn[0];
        assert!(matches!(only.does, Does::Copy(_)));
        let said = format!("{buttons:?} {only:?} {:?}", only.key());
        assert!(!said.contains("secret"), "{said}");
        assert_eq!(
            shown_whole("a\u{202e}b\n\tc\r"),
            "a[U+202E]b\n[tab]c[U+000D]"
        );
    }
}
