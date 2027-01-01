// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A room's topic as it is shown, and the event that sets one
//! ([D950](../../../../docs/architecture.md#decision-records)).
//!
//! An `m.room.topic` event says the topic as plain text in `topic` and,
//! since Matrix 1.15, in several forms in `m.topic`. Which of them counts is
//! the core's decision (`kyubi_core::topic`, TP-1 to TP-4); this file reads
//! the event's JSON for it, since ruma refuses an event that has a part of
//! another shape. What is written is a message's Markdown (D180).

use std::sync::Arc;
use std::time::{Duration, Instant};

use kyubi_core::topic::{TopicForm, TopicShown, TopicText, topic_shown};
use matrix_sdk::Room;
use matrix_sdk::deserialized_responses::RawAnySyncOrStrippedState;
use matrix_sdk::ruma::events::StateEventType;
use matrix_sdk::ruma::events::room::topic::RoomTopicEventContent;
use serde_json::{Map, Value};

use super::encrypted_state::sealed_topic;
use super::moderation::Failure;
use super::room_admin::EditAnswer;
use super::rows::Keys;
use crate::markdown::{self, SpoilerTooLong};

/// The most nodes a topic's HTML may have, and the longest it may take to
/// read: past them the form is one kyubi does not understand. An event of
/// the most bytes the specification allows can ask for far more.
const MOST_NODES: usize = 10_000;
const READ_TIME: Duration = Duration::from_millis(if cfg!(test) { 60_000 } else { 500 });

/// A room's topic. Text other people wrote: it is in no log.
#[derive(Clone, PartialEq, Eq)]
pub struct Topic {
    /// What it says, without formatting and with a word in the place of each
    /// spoiler.
    pub text: Arc<str>,
    /// Its HTML, where that is the form that counts.
    pub html: Option<Arc<str>>,
    /// The plain text its sender gave with it, which may be Markdown.
    pub typed: String,
}

impl std::fmt::Debug for Topic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Topic")
            .field("formatted", &self.html.is_some())
            .finish_non_exhaustive()
    }
}

impl Topic {
    /// The topic `text`, without formatting; `None` where it has no text.
    #[must_use]
    pub fn plain(text: &str) -> Option<Self> {
        let text = text.trim();
        (!text.is_empty()).then(|| Self {
            text: text.into(),
            html: None,
            typed: text.to_owned(),
        })
    }

    /// The topic that an `m.room.topic` event with this content sets.
    #[must_use]
    pub fn read(content: &Value) -> Option<Self> {
        let topic = content.get("topic").and_then(Value::as_str);
        let topic = topic.unwrap_or_default().trim();
        let blank = topic.is_empty();
        // The forms of a blank topic count for nothing (TP-1) and are not
        // read.
        let list = (!blank)
            .then(|| content.get("m.topic"))
            .flatten()
            .and_then(|block| block.get("m.text"))
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        // Each entry as it is, with what it says; one that cannot be read
        // keeps its place.
        let until = Instant::now() + READ_TIME;
        let forms: Vec<(TopicForm, &str, Option<String>)> = list
            .iter()
            .map(|entry| {
                let body = entry.get("body").and_then(Value::as_str);
                let body = body.unwrap_or_default().trim();
                let form = match entry.get("mimetype") {
                    None => TopicForm::Plain,
                    Some(kind) if kind == "text/plain" => TopicForm::Plain,
                    Some(kind) if kind == "text/html" => TopicForm::Html,
                    Some(_) => TopicForm::Other,
                };
                let says = match form {
                    TopicForm::Plain => Some(body.to_owned()),
                    TopicForm::Html => markdown::said_within(body, MOST_NODES, until),
                    TopicForm::Other => None,
                };
                (form, body, says.filter(|says| !says.trim().is_empty()))
            })
            .collect();
        let facts: Vec<TopicText> = forms
            .iter()
            .map(|(form, _, says)| TopicText {
                form: *form,
                blank: says.is_none(),
            })
            .collect();
        match topic_shown(blank, &facts) {
            TopicShown::Unset => None,
            TopicShown::Topic => Self::plain(topic),
            TopicShown::Form(at) => {
                let (form, body, says) = forms.get(at)?;
                let says = says.clone()?;
                let html = (*form == TopicForm::Html).then(|| Arc::from(*body));
                Some(Self {
                    typed: if html.is_some() {
                        topic.to_owned()
                    } else {
                        says.clone()
                    },
                    text: says.into(),
                    html,
                })
            }
        }
    }
}

/// A room's topic as last read, with the content it was read from: a room's
/// details are read again at each change of the room, and its topic seldom
/// is another.
#[derive(Default)]
pub(super) struct Held(Option<(String, Option<Topic>)>);

impl Held {
    /// The topic of `room`, from the account's store alone: the encrypted one
    /// where that counts (D1090).
    pub(super) async fn read(&mut self, keys: &Keys, room: &Room) -> Option<Topic> {
        let content = match sealed_topic(keys, room) {
            Some(content) => Some(content),
            None => stored(room).await,
        };
        let Some(content) = content else {
            return room.topic().as_deref().and_then(Topic::plain);
        };
        let source = content.to_string();
        if let Some((from, topic)) = &self.0
            && *from == source
        {
            return topic.clone();
        }
        let topic = Topic::read(&content);
        self.0 = Some((source, topic.clone()));
        topic
    }
}

/// The content of the `m.room.topic` that the account's store has of `room`.
async fn stored(room: &Room) -> Option<Value> {
    let event = room.get_state_event(StateEventType::RoomTopic, "").await;
    let content = match &event.ok()?? {
        RawAnySyncOrStrippedState::Sync(raw) => raw.get_field::<Value>("content"),
        RawAnySyncOrStrippedState::Stripped(raw) => raw.get_field::<Value>("content"),
    };
    content.ok()?
}

/// Writes the topic that `typed`, Markdown, sets over `content`: every form
/// of it, so that no client goes on showing the old text.
///
/// # Errors
///
/// [`EditAnswer::SpoilerTooLong`] as [`markdown::render`] says, and a failure
/// where there is no topic to send.
pub(super) fn write(content: &mut Map<String, Value>, typed: &str) -> Result<(), EditAnswer> {
    let sent = markdown::render(typed).map_err(|SpoilerTooLong| EditAnswer::SpoilerTooLong)?;
    let topic = match sent.html {
        Some(html) => RoomTopicEventContent::html(sent.body, html),
        None => RoomTopicEventContent::new(sent.body),
    };
    let Ok(Value::Object(new)) = serde_json::to_value(topic) else {
        return Err(EditAnswer::Failed(Failure::Refused));
    };
    // The forms' name before they were in the specification.
    content.remove("org.matrix.msc3765.topic");
    content.extend(new);
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(content: &Value) -> Option<(String, Option<String>)> {
        Topic::read(content).map(|topic| {
            (
                topic.text.to_string(),
                topic.html.map(|html| html.to_string()),
            )
        })
    }

    fn with(forms: &Value) -> Value {
        json!({ "topic": "old way", "m.topic": { "m.text": forms } })
    }

    /// Which form counts, by Matrix 1.20's m.room.topic and D950: the first
    /// that is plain text or HTML with something to show, and `topic` where
    /// there is none. A form without a `mimetype` is plain text.
    #[test]
    fn the_first_form_with_something_to_show_counts() {
        let html = json!({ "body": "An <em>odd</em> topic", "mimetype": "text/html" });
        let plain = json!({ "body": " An odd topic " });
        let said = |text: &str| Some((text.to_owned(), None));
        let formatted = Some((
            "An odd topic".to_owned(),
            Some("An <em>odd</em> topic".to_owned()),
        ));
        for (forms, shown) in [
            (json!([html, plain]), formatted.clone()),
            (json!([plain, html]), said("An odd topic")),
            (
                json!([{ "body": "x", "mimetype": "text/markdown" }, html]),
                formatted.clone(),
            ),
            // Nothing is left to show of these.
            (
                json!([{ "body": "<p> </p><br>", "mimetype": "text/html" }, plain]),
                said("An odd topic"),
            ),
            (
                json!([{ "body": "<p></p>", "mimetype": "text/html" }]),
                said("old way"),
            ),
            (
                json!([5, { "mimetype": "text/html" }, { "body": 1 }, html]),
                formatted,
            ),
            (json!([]), said("old way")),
            (json!("text"), said("old way")),
        ] {
            assert_eq!(read(&with(&forms)), shown, "{forms}");
        }
        assert_eq!(read(&json!({ "topic": "alone" })), said("alone"));
    }

    /// A topic is unset by an empty `topic`, whatever the forms say.
    #[test]
    fn a_blank_topic_is_none() {
        for topic in [json!(""), json!(" \n"), json!(null), json!(5)] {
            let mut content = with(&json!([{ "body": "still here" }]));
            content["topic"] = topic;
            assert_eq!(read(&content), None);
        }
        assert_eq!(read(&json!({})), None);
    }

    /// The text of a formatted topic hides what a spoiler hides, and one
    /// that costs too much to read is one kyubi does not understand.
    #[test]
    fn a_spoiler_and_a_hostile_topic() {
        let spoiler =
            json!([{ "body": "It is <span data-mx-spoiler>tea</span>", "mimetype": "text/html" }]);
        let (text, _) = read(&with(&spoiler)).expect("a topic");
        assert_eq!(text, "It is [Spoiler]");
        let deep = json!([{ "body": "<b><p>".repeat(9_000) + "x", "mimetype": "text/html" }]);
        assert_eq!(read(&with(&deep)), Some(("old way".to_owned(), None)));
    }

    /// What is written is read as it was typed, and formatted; what else
    /// stands in the event stays, but for the forms' old name.
    #[test]
    fn markdown_is_written_in_every_form() {
        let mut content = Map::new();
        content.insert("org.matrix.msc3765.topic".to_owned(), json!([]));
        content.insert("org.unknown".to_owned(), json!(1));
        write(&mut content, "**Tea** and trains").expect("short");
        assert_eq!(
            Value::Object(content.clone()),
            json!({
                "topic": "**Tea** and trains",
                "m.topic": { "m.text": [
                    { "body": "<strong>Tea</strong> and trains", "mimetype": "text/html" },
                    { "body": "**Tea** and trains" },
                ] },
                "org.unknown": 1,
            })
        );
        let topic = Topic::read(&Value::Object(content.clone())).expect("a topic");
        assert_eq!(&*topic.text, "Tea and trains");
        assert_eq!(topic.typed, "**Tea** and trains");

        write(&mut content, "Tea alone").expect("short");
        assert_eq!(content["topic"], "Tea alone");
        assert_eq!(
            content["m.topic"],
            json!({ "m.text": [{ "body": "Tea alone" }] })
        );
        write(&mut content, "").expect("short");
        assert_eq!(Topic::read(&Value::Object(content)), None);
    }
}
