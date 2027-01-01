// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Long messages, and the files they are sent as
//! ([D670](../../../../docs/architecture.md#decision-records)).
//!
//! What a draft goes as, a message or a file, or a question to the user, is
//! the core's to say (`kyubi_core::long_message`, component 135 of
//! [verification.md](../../../../docs/verification.md)). This file measures
//! the draft, reads `composer.long_messages`, asks, and makes the file. A
//! draft is measured as the event it would become: its formatting and its
//! mentions counted, with room for what it answers.
//!
//! The text is a file in memory only. It goes out through
//! [`upload`](super::attachments::upload), as every attachment does, and
//! that is where the file's own event is measured.

use kyubi_core::attachment::{NameMode, Unstrippable};
use kyubi_core::long_message::{
    CAPTION_CHARS, Choice, Draft, Encryption, FileKind, Limits, LongMode, ModeRead, Step,
    caption_end, event_fits, extension_ok, file_kind, kind_of, step,
};
use kyubi_media::{Prepared, TextType};
use matrix_sdk::ruma::events::Mentions;
use matrix_sdk::ruma::events::room::message::RoomMessageEventContentWithoutRelation;
use matrix_sdk::{Client, EncryptionState, Room};

use super::actor::SendError;
use super::attachments::{Reviewed, hash_of};
use super::mentions::{self, DraftMention, DraftText, MentionTo, ReadAs, SentAs};
use super::room_settings::{self, LookupFor};
use super::rows::{Keys, RoomKey};
use super::send_as::{Message, SendChecks, text_as};
use crate::markdown::{Outgoing, json_len};

/// `composer.long_messages.send_as_file`: whether a long message goes as a
/// file.
pub const SEND_AS_FILE: &str = "composer.long_messages.send_as_file";
/// `composer.long_messages.characters`: how many a message may have before it
/// is long.
pub const CHARACTERS: &str = "composer.long_messages.characters";
/// `composer.long_messages.lines`: how many a message may have before it is
/// long.
pub const LINES: &str = "composer.long_messages.lines";
/// `composer.long_messages.file_type`: the kind of file.
pub const FILE_TYPE: &str = "composer.long_messages.file_type";

/// The stem of the file's name, the same for everyone.
const STEM: &str = "message";

/// The most bytes the relation of a reply takes, whether in a thread or not:
/// two event IDs of 255 bytes, a user ID in `m.mentions`, and the keys.
const RELATION: usize = 1024;

/// The most bytes a file's event takes beside its caption, its name and its
/// mentions: the address, the key and the hash of an encrypted file, its type
/// and its size.
const FILE_FIELDS: usize = 1024;

/// The most characters the names after a caption take.
const NAMES: usize = 200;

/// What the user said a draft is sent as.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Goes {
    /// Nothing: as `composer.long_messages` says.
    #[default]
    Setting,
    /// As a message.
    Message,
    /// As a file.
    File(Box<AsFile>),
}

/// How a draft goes as a file, where the user said it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct AsFile {
    /// The extension of its name, which also says its type.
    pub extension: Option<String>,
    /// Its caption; an empty one for none. Without this, the text's own
    /// beginning.
    pub caption: Option<String>,
}

impl std::fmt::Debug for AsFile {
    /// The caption is what a person wrote, and is never printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AsFile")
            .field("extension", &self.extension.is_some())
            .field("caption", &self.caption.is_some())
            .finish()
    }
}

/// What a file cannot do that the message does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loses {
    /// Hide text until it is clicked.
    Hidden,
    /// Say what the sender does (`/me`).
    Emote,
    /// Say that no program is to answer (`/notice`).
    Notice,
}

/// The question about a long message: nothing was sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LongMessage {
    /// Its characters.
    pub characters: u64,
    /// Its lines.
    pub lines: u64,
    /// Whether it can still go as a message.
    pub message: bool,
    /// What it would lose as a file.
    pub loses: Option<Loses>,
}

/// What does not fit into one Matrix event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TooLarge {
    /// An edit, which carries its text twice.
    Edit,
    /// The event of a file: its caption and its mentions.
    File,
    /// One message to several rooms.
    Several,
}

impl std::fmt::Display for TooLarge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Edit => "the text is too long for an edit, which has room for half a message",
            Self::File => "the text beside the file is too long",
            Self::Several => "the text is too long for one message",
        })
    }
}

/// A draft as it is sent.
#[derive(Debug)]
pub(crate) enum Composed {
    /// As a message.
    Message(Box<RoomMessageEventContentWithoutRelation>),
    /// As a file.
    File(TextFile),
}

/// A text as a file, ready for its permit.
#[derive(Debug)]
pub(crate) struct TextFile {
    item: Reviewed,
    caption: Option<String>,
    /// Whom the text mentions, as the file's event says it.
    pub(crate) mentions: Mentions,
}

impl TextFile {
    /// The item, and the core's permit to send it. A text has nothing a
    /// strip would find, so no setting decides over it, and no name of the
    /// user's: its own is kept.
    pub(crate) fn permit(
        self,
        acct: crate::storage::AcctId,
        room: RoomKey,
    ) -> Result<(kyubi_core::attachment::AttachmentPermit, Reviewed, Mentions), SendError> {
        let caption = self.caption.as_deref();
        let policy = Unstrippable::Refuse;
        let permit = self.item.permit(
            (acct, room),
            caption,
            (NameMode::Original, None),
            &[],
            policy,
        )?;
        Ok((permit, self.item, self.mentions))
    }
}

/// `composer.long_messages` as it holds for a room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LongSettings {
    /// Whether a long message goes as a file.
    pub read: ModeRead,
    /// When it is long.
    pub limits: Limits,
    /// The kind of file.
    pub kind: FileKind,
}

impl LongSettings {
    /// The registered defaults.
    pub const DEFAULTS: Self = Self {
        read: ModeRead::Value(LongMode::Ask),
        limits: Limits {
            chars: 4000,
            lines: 100,
        },
        kind: FileKind::Markdown,
    };

    /// Converts the resolved values of the four settings, in the order they
    /// are declared in here. Where any is missing or no value of its
    /// setting, the user is asked.
    #[must_use]
    pub fn from_values(values: &[Option<serde_json::Value>]) -> Self {
        Self::read_all(values).unwrap_or(Self {
            read: ModeRead::Failed,
            ..Self::DEFAULTS
        })
    }

    fn read_all(values: &[Option<serde_json::Value>]) -> Option<Self> {
        let [mode, characters, lines, kind] = values else {
            return None;
        };
        let mode = match mode.as_ref()?.as_str()? {
            "automatic" => LongMode::Automatic,
            "ask" => LongMode::Ask,
            "off" => LongMode::Off,
            _ => return None,
        };
        let kind = match kind.as_ref()?.as_str()? {
            "markdown" => FileKind::Markdown,
            "text" => FileKind::Text,
            _ => return None,
        };
        Some(Self {
            read: ModeRead::Value(mode),
            limits: Limits {
                chars: characters.as_ref()?.as_u64()?,
                lines: lines.as_ref()?.as_u64()?,
            },
            kind,
        })
    }
}

/// What the store says of a room's encryption, for the core.
pub(super) fn encryption(room: &Room) -> Encryption {
    match room.encryption_state() {
        EncryptionState::Encrypted | EncryptionState::StateEncrypted => Encryption::Encrypted,
        EncryptionState::NotEncrypted => Encryption::Clear,
        EncryptionState::Unknown => Encryption::Unknown,
    }
}

/// How many bytes of JSON `mentions` takes; all there are where it cannot be
/// written.
fn mentions_len(mentions: &Mentions) -> usize {
    serde_json::to_vec(mentions).map_or(usize::MAX, |json| json.len())
}

/// Whether a message with this content fits into one event of `room`, as an
/// answer to another one too.
pub(crate) fn fits(room: &Room, content: &RoomMessageEventContentWithoutRelation) -> bool {
    event_fits(message_len(content), encryption(room))
}

/// How many bytes a message with this content takes, with room for what it
/// answers.
fn message_len(content: &RoomMessageEventContentWithoutRelation) -> usize {
    let content = content.clone().with_relation(None);
    let len = serde_json::to_vec(&content).map_or(usize::MAX, |json| json.len());
    len.saturating_add(RELATION)
}

/// Whether the event of a file fits, which `name` and `body` name and
/// describe.
pub(crate) fn file_fits(room: &Room, name: &str, body: &str, mentions: &Mentions) -> bool {
    event_fits(file_len(name, body, mentions), encryption(room))
}

/// How many bytes the event of a file takes, with room for what it answers.
fn file_len(name: &str, body: &str, mentions: &Mentions) -> usize {
    [json_len(name), json_len(body), mentions_len(mentions)]
        .into_iter()
        .fold(FILE_FIELDS + RELATION, usize::saturating_add)
}

/// Whether an edit to `message` fits, which carries the new content and, for
/// clients that know no edits, the same again.
pub(crate) fn edit_fits(room: &Room, message: &Message) -> bool {
    let html = message.text.html.as_deref().map_or(0, json_len);
    let once = [
        json_len(&message.text.body),
        html,
        mentions_len(&message.mentions),
    ]
    .into_iter()
    .fold(FILE_FIELDS, usize::saturating_add);
    let len = once.saturating_mul(2).saturating_add(RELATION);
    event_fits(len, encryption(room))
}

/// Whether one message to several rooms fits into an event of each, which is
/// asked before the first gets it: `draft` with whom it mentions, as it was
/// typed and as each room's `composer.markdown` may format it; or a file of
/// the name `file`, with the text beside it, which mentions nobody. `clear` says that no room of them is encrypted, or may be. The
/// account's actor measures the same for each room.
#[must_use]
pub fn fits_every(draft: &DraftText, file: Option<&str>, clear: bool) -> bool {
    let text = draft.text.as_str();
    let len = if let Some(name) = file {
        let body = if text.is_empty() { name } else { text };
        file_len(name, body, &Mentions::new())
    } else {
        let to = mentions::linked(draft);
        let ways = [false, true]
            .into_iter()
            .filter_map(|markdown| text_as(markdown, draft, &to.named).ok());
        ways.chain([Outgoing::plain(text)])
            .map(|text| {
                let message = Message {
                    text,
                    mentions: to.mentions.clone(),
                    sent_as: draft.sent_as,
                };
                message_len(&message.into())
            })
            .fold(0, usize::max)
    };
    let encryption = if clear {
        Encryption::Clear
    } else {
        Encryption::Unknown
    };
    event_fits(len, encryption)
}

/// How many characters and lines `text` has, as the core counts them: its
/// line breaks, and one line more.
fn measure(text: &str) -> (u64, u64) {
    let count = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
    (count(text.chars().count()), count(text.split('\n').count()))
}

/// The line a caption is taken from, and where it stands in `text`: the
/// first that says something. A code block's fence does not, and the marks
/// before a heading are left out.
fn first_line(text: &str) -> Option<(usize, &str)> {
    let mut at = 0;
    for line in text.split('\n') {
        let said = line.trim();
        if !said.is_empty() && !said.starts_with("```") && !said.starts_with("~~~") {
            let heading = said.trim_start_matches('#');
            let said = match heading.trim_start() {
                "" => said,
                title if title.len() < heading.len() => title,
                _ => said,
            };
            let lead = line.trim_end().len() - said.len();
            return Some((at + lead, said));
        }
        at += line.len() + 1;
    }
    None
}

/// The caption of a text that goes as a file: its beginning, and whom it
/// mentions further on. A text that hides something has none.
fn caption(draft: &DraftText, hides: bool) -> Option<String> {
    let (at, line) = first_line(&draft.text)?;
    let chars: Vec<char> = line.chars().collect();
    let end = caption_end(&chars, CAPTION_CHARS, hides);
    let mut caption: String = chars.iter().take(end).collect();
    if caption.is_empty() {
        return None;
    }
    let shown = at..at + caption.len();
    if end < chars.len() {
        caption.push('…');
    }
    let notified = |mention: &&DraftMention| {
        matches!(
            mention.to,
            MentionTo::User(_) | MentionTo::Everyone | MentionTo::Link(_)
        ) && !(shown.start <= mention.range.start && mention.range.end <= shown.end)
    };
    let mut named: Vec<&str> = Vec::new();
    let mut left = NAMES;
    for mention in draft.mentions.iter().filter(notified) {
        let Some(name) = draft.text.get(mention.range.clone()) else {
            continue;
        };
        let len = name.chars().count();
        if named.contains(&name) || len > left {
            continue;
        }
        left -= len;
        named.push(name);
    }
    if !named.is_empty() {
        caption.push_str(" (");
        caption.push_str(&named.join(", "));
        caption.push(')');
    }
    Some(caption)
}

impl SendChecks {
    /// `composer.long_messages` of the room, or of a thread of it. An actor
    /// started without a settings route takes the registered defaults.
    async fn long_settings(
        &self,
        client: &Client,
        keys: &Keys,
        room: RoomKey,
        target: LookupFor,
    ) -> LongSettings {
        let Some(lookups) = self.lookups() else {
            return LongSettings::DEFAULTS;
        };
        let Some(sdk_room) = keys.room_id(room).and_then(|id| client.get_room(&id)) else {
            return LongSettings::from_values(&[]);
        };
        let inputs = room_settings::read_inputs_for(client, &sdk_room, target).await;
        let asked = [SEND_AS_FILE, CHARACTERS, LINES, FILE_TYPE].map(str::to_owned);
        let values = lookups
            .ask(&self.acct().to_string(), &inputs, &asked)
            .await
            .unwrap_or_default();
        LongSettings::from_values(&values)
    }

    /// What `draft` goes to `room`, or to a thread of it, as.
    ///
    /// # Errors
    ///
    /// [`SendError::Long`] where the user is asked first, and what
    /// [`Self::outgoing`] refuses, but for a hidden text that is too long,
    /// which asks.
    pub(crate) async fn compose(
        &self,
        client: &Client,
        keys: &Keys,
        room: RoomKey,
        target: LookupFor,
        draft: &DraftText,
    ) -> Result<Composed, SendError> {
        let markdown = self
            .reads_markdown(client, keys, room, target, draft)
            .await?;
        let resolved = mentions::resolve(client, keys, draft).await;
        let sdk_room = keys
            .room_id(room)
            .and_then(|id| client.get_room(&id))
            .ok_or(SendError::NotOpen)?;
        // A text that hides something and is too long for a formatted
        // message cannot go as one at all.
        let text = text_as(markdown, draft, &resolved.named).ok();
        let hides = matches!(draft.read_as, ReadAs::Hidden { .. })
            || text.as_ref().is_none_or(Outgoing::hides);
        let message: Option<RoomMessageEventContentWithoutRelation> = text.map(|text| {
            Message {
                text,
                mentions: resolved.mentions.clone(),
                sent_as: draft.sent_as,
            }
            .into()
        });
        let message = message.filter(|content| fits(&sdk_room, content));
        let loses = match draft.sent_as {
            _ if hides => Some(Loses::Hidden),
            SentAs::Text => None,
            SentAs::Emote => Some(Loses::Emote),
            SentAs::Notice => Some(Loses::Notice),
        };
        let (characters, lines) = measure(&draft.text);
        let settings = self.long_settings(client, keys, room, target).await;
        let measured = Draft {
            chars: characters,
            lines,
            fits: message.is_some(),
            loses: loses.is_some(),
        };
        let choice = match draft.goes {
            Goes::Setting => Choice::Unsaid,
            Goes::Message => Choice::Message,
            Goes::File(_) => Choice::File,
        };
        match (
            step(measured, settings.limits, settings.read, choice),
            message,
        ) {
            (Step::Message, Some(message)) => Ok(Composed::Message(Box::new(message))),
            (Step::File, _) => Ok(Composed::File(text_file(
                draft,
                markdown,
                hides,
                settings.kind,
                resolved.mentions,
            ))),
            // The core offers a message only where there is one (LM-6).
            (Step::Ask { .. } | Step::Message, message) => Err(SendError::Long(LongMessage {
                characters,
                lines,
                message: message.is_some(),
                loses,
            })),
        }
    }
}

/// The file `draft` goes as.
fn text_file(
    draft: &DraftText,
    markdown: bool,
    hides: bool,
    setting: FileKind,
    mentions: Mentions,
) -> TextFile {
    let said = match &draft.goes {
        Goes::File(said) => Some(said),
        Goes::Setting | Goes::Message => None,
    };
    let given = said
        .and_then(|said| said.extension.as_deref())
        .map(|extension| (extension, extension.chars().collect::<Vec<char>>()))
        .filter(|(_, chars)| extension_ok(chars));
    let (kind, extension) = match given {
        Some((extension, chars)) => (kind_of(&chars), extension),
        None => match file_kind(markdown, setting) {
            FileKind::Markdown => (FileKind::Markdown, "md"),
            FileKind::Text => (FileKind::Text, "txt"),
        },
    };
    let declared = match kind {
        FileKind::Markdown => TextType::Markdown,
        FileKind::Text => TextType::Plain,
    };
    let caption = match said.and_then(|said| said.caption.clone()) {
        Some(given) => Some(given).filter(|given| !given.trim().is_empty()),
        None => match &draft.read_as {
            // What the reader would see before the hidden text.
            ReadAs::Hidden { reason } => caption(&reason.as_str().into(), false),
            _ => caption(draft, hides),
        },
    };
    let text = Prepared::text(draft.text.clone(), declared);
    TextFile {
        item: Reviewed::new(&format!("{STEM}.{extension}"), hash_of(text.bytes()), text),
        caption,
        mentions,
    }
}

#[cfg(test)]
mod tests {
    use super::{caption, first_line, measure};
    use crate::account::mentions::{DraftMention, DraftText, MentionTo};

    fn draft(text: &str) -> DraftText {
        DraftText::from(text)
    }

    #[test]
    fn lines_are_line_breaks_and_one() {
        assert_eq!(measure(""), (0, 1));
        assert_eq!(measure("a\n\nbé"), (5, 3));
        assert_eq!(measure("a\nbé\n"), (5, 3), "the text as it was typed");
    }

    #[test]
    fn a_caption_is_the_first_line_that_says_something() {
        assert_eq!(
            first_line("\n  \n```rust\n  let a;\n"),
            Some((14, "let a;"))
        );
        assert_eq!(first_line("\n ## The log \nmore"), Some((5, "The log")));
        for whole in ["#general is where", "#", "# "] {
            assert_eq!(first_line(whole), Some((0, whole.trim())));
        }
        assert_eq!(
            caption(&draft("Notes\nmore"), false).as_deref(),
            Some("Notes")
        );
        assert_eq!(caption(&draft("\n \n"), false), None);
        assert_eq!(caption(&draft("Notes ||x||"), true), None);
    }

    #[test]
    fn a_long_first_line_is_cut_and_says_so() {
        let cut = caption(&draft(&"word ".repeat(50)), false).expect("a caption");
        assert!(cut.ends_with("word…"), "{cut}");
        assert!(cut.chars().count() <= 101);
    }

    #[test]
    fn those_mentioned_further_on_are_named_once() {
        let text = "Hello @Bob\nand @Carol, @Carol and @room";
        let of = |name: &str, nth: usize, to: MentionTo| {
            let (at, _) = text.match_indices(name).nth(nth).expect("a name");
            DraftMention {
                range: at..at + name.len(),
                to,
            }
        };
        let link = || MentionTo::Link("https://matrix.to/#/@a:example.org".to_owned());
        let draft = DraftText {
            mentions: vec![
                of("@Bob", 0, link()),
                of("@Carol", 0, link()),
                of("@Carol", 1, link()),
                of("@room", 0, MentionTo::Everyone),
            ],
            ..DraftText::from(text)
        };
        assert_eq!(
            caption(&draft, false).as_deref(),
            Some("Hello @Bob (@Carol, @room)")
        );
    }
}
