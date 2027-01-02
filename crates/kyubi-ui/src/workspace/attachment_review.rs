// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The pre-send review panel of a file attached in a timeline or a thread panel
//! ([privacy-and-security.md, The pre-send review panel](../../../../docs/privacy-and-security.md#the-pre-send-review-panel);
//! [verification.md §17](../../../../docs/verification.md#17-attachment-decisions),
//! AT-7; D25).
//!
//! `composer::Attach` (`secondary-u` in the composer) asks the platform's
//! file dialog for a file, or takes the path its argument names (how
//! `kyubi-ctl` attaches one). The file's bytes go to the panel's account
//! actor (`Command::PrepareAttachment`), which runs `kyubi-media`'s
//! processing step and answers with what it found. Nothing leaves the
//! machine before `Send`.
//!
//! A file copied in a file manager, or a copied picture, pasted into the
//! composer, and a file dropped on the panel open the same dialog
//! (`pasted.rs`). The file goes where the composer's text goes: to the
//! thread of a thread's panel, or as the answer to the message the composer
//! replies to, which the dialog names (B1060). `nontext.rs` sends it.
//!
//! The dialog opens under the panel's rows with a caption field, and shows
//! a small picture made of the bytes that would be uploaded; the account it
//! sends as; the name the item is sent under, the core's answer from the
//! same inputs its permit takes, so the panel shows what the permit will
//! carry (AT-7); the MIME type, the
//! dimensions and the size; what the processing step did; and each kind of
//! thing it found in what would be uploaded. Every choice is a button and a
//! key of the caption field, which each button's tooltip names:
//!
//! - `enter` sends (`attachment_review::Send`), as it does in the composer,
//!   and so does `ctrl-enter`; `shift-enter` starts a new line;
//! - `escape` drops the item (`Cancel`);
//! - `alt-1` to `alt-4` choose how the file is named, by its type
//!   (`NameByType`), at random (`NameRandom`), by its hash (`NameHash`) or as
//!   on the user's computer (`NameOriginal`), and `alt-n` goes to the next
//!   of them (`NextName`, D583);
//! - `alt-q` asks for original quality, which runs the step again
//!   (`ToggleOriginalQuality`);
//! - `alt-c` confirms every finding listed (`ConfirmFindings`), the
//!   explicit confirmation an item that is not clean needs under
//!   `privacy.attachments.unstrippable = ask`. It does nothing while there
//!   is no finding on the screen to confirm;
//! - `tab` and `shift-tab` move the keys through the dialog's buttons and
//!   back to the caption (`NextControl`, `PrevControl`), and `enter`
//!   there presses the one that has them (`PressControl`), which alone is
//!   drawn with the focus ring. So does `space`, as on every button, but
//!   with Vim's keys, whose sequences begin with it (D564).
//!
//! An encrypted file that is forwarded as it is (D1372) has no processing
//! step: the dialog says that the file was neither fetched nor looked at,
//! gives its type and size as its sender does, and has a button for a new
//! copy instead, which `alt-m` presses too (`MakeCopy`). The file is then
//! fetched and the step runs on it, in the same dialog.
//!
//! An item whose parse failed has nothing to confirm: no confirmation gets
//! it a permit ([Q141](../../../../docs/open-questions.md#for-the-user),
//! read fail closed), and the dialog says nothing will be sent. An item the
//! step could not process says why and sends nothing either.
//!
//! The file's name and the caption are the user's content: the snapshot
//! gives lengths, kinds and flags, and the outbound name only while it is
//! the neutral one.

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, AppContext as _, Context, Div, Entity, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement as _, MouseButton, ParentElement as _, PathPromptOptions,
    Role, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Task, Window, div,
};
use gpui_base::input::{InputAccessibility, Textarea, TextareaState};
use image::RgbaImage;
use kyubi_core::attachment::{FindingKind, NameMode, Unstrippable};
use kyubi_core::layout::PanelId;
use kyubi_core::navigator::Step;
use kyubi_core::replied::ReplyBell;
use kyubi_core::tasks::Item;
use kyubi_matrix::account::actor::{AccountHandle, Command};
use kyubi_matrix::account::attachments::{
    Attachment, AttachmentSend, Done, PrepareError, Review, ReviewedFile, SvgGoes,
};
use kyubi_matrix::account::downloads::{FileKey, NotFetched, ReceivedFile};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::same_file::{SameFile, SameReview};
use tokio::sync::oneshot;

use super::badges::Badged as _;
use super::broadcast::{ForwardRoom, SeveralFile, rooms_text};
use super::key_tip::Words;
use super::messages_at::MessagesAt;
use super::motions::{Made, Scene, Source, Spot, UNSAID, moving};
use super::navigator_view::id_wrap;
use super::nontext::What;
use super::previews::in_words;
use super::questions::keep_focus;
use super::quotes::Whose;
use super::saved_layouts::PanelAt;
use super::send_as::PendingSend;
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::timeline_view::click_all;
use super::{PanelKind, Workspace, move_in, tasks};
use crate::a11y::{Pressable as _, field_border, ring_around};
use crate::accounts::{AccountModel, Text};
use crate::device_px::preview_size;
use crate::picture::{Cut, Picture, pictured_later};
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled, spaced};

/// The longest side the picture is drawn at, in design pixels.
const PICTURE_MOST: f32 = 160.;

/// What the empty caption field says.
const CAPTION_HINT: &str = "Add a caption";

/// The dialog's actions, bound in its caption field.
pub mod actions {
    gpui::actions!(
        attachment_review,
        [
            /// Send the attachment as the review panel shows it.
            Send,
            /// Send the attachment as the review panel shows it to several
            /// rooms, chosen next.
            SendToRooms,
            /// Drop the attachment without sending it.
            Cancel,
            /// Name the attachment by its type, such as image.jpg.
            NameByType,
            /// Give the attachment a random name.
            NameRandom,
            /// Name the attachment by the hash of what is sent.
            NameHash,
            /// Send the attachment under the name it has on your computer.
            NameOriginal,
            /// Name the attachment in the next way.
            NextName,
            /// Ask for original quality, or drop the request: the file is
            /// processed again.
            ToggleOriginalQuality,
            /// Fetch the forwarded file and send a new copy of it, instead of
            /// the same file again.
            MakeCopy,
            /// Play the animated image under review, or pause it.
            PlayPicture,
            /// Confirm every kind of thing found in the attachment, or take
            /// the confirmation back.
            ConfirmFindings,
            /// Have the file notify the person it answers, or not.
            ToggleReplyBell,
            /// Give the keys to the dialog's next button or box.
            NextControl,
            /// Give the keys to the dialog's button or box before.
            PrevControl,
            /// Press the button or tick the box that has the keys.
            PressControl,
        ]
    );
}

/// One of the dialog's actions, as [`Workspace::review_step`] takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ReviewStep {
    Send,
    SendToRooms,
    Cancel,
    Name(NameMode),
    NextName,
    ToggleOriginalQuality,
    ConfirmFindings,
    MakeCopy,
    PlayPicture,
    ToggleReplyBell,
    /// Gives the keys to the control after or before the one that has them.
    Move(Step),
    /// Presses the control that has the keys.
    Press,
}

/// What of the dialog can have the keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Control {
    OriginalQuality,
    Confirm,
    /// A way to name the file.
    Name(NameMode),
    Bell,
    Caption,
    Send,
    SendToRooms,
    MakeCopy,
    Cancel,
}

impl Control {
    /// Those that are pressed.
    const PRESSED: [Self; 11] = [
        Self::OriginalQuality,
        Self::Confirm,
        Self::Name(NameMode::Neutral),
        Self::Name(NameMode::Random),
        Self::Name(NameMode::Hash),
        Self::Name(NameMode::Original),
        Self::Bell,
        Self::Send,
        Self::SendToRooms,
        Self::MakeCopy,
        Self::Cancel,
    ];

    /// What a press of it does; nothing for the caption.
    const fn step(self) -> Option<ReviewStep> {
        Some(match self {
            Self::OriginalQuality => ReviewStep::ToggleOriginalQuality,
            Self::Confirm => ReviewStep::ConfirmFindings,
            Self::Name(naming) => ReviewStep::Name(naming),
            Self::Bell => ReviewStep::ToggleReplyBell,
            Self::Caption => return None,
            Self::Send => ReviewStep::Send,
            Self::SendToRooms => ReviewStep::SendToRooms,
            Self::MakeCopy => ReviewStep::MakeCopy,
            Self::Cancel => ReviewStep::Cancel,
        })
    }
}

/// The most lines of a caption the dialog shows at once; past them it
/// scrolls.
const CAPTION_LINES: usize = 4;

/// Where a panel's attachment stands.
enum Stage {
    /// The account actor runs the processing step.
    Preparing,
    /// The step ran: what it found.
    Ready(Review),
    /// The step could not run, and why: nothing can be sent.
    Failed(PrepareError),
    /// A received file is forwarded as it is: no step ran (D1372).
    Same(Same),
}

/// A file that is fetched for a new copy of it. Whatever drops it, such as
/// the end of its dialog, ends its background task too.
pub(super) struct FetchingCopy {
    _task: Task<()>,
    /// Its background task.
    listed: u64,
}

/// A received file under review, to be forwarded as it is.
pub(super) struct Same {
    pub(super) review: SameReview,
    /// The file and the room it is shown in, for a new copy instead.
    pub(super) file: FileKey,
    pub(super) name: Arc<str>,
    pub(super) bytes: Option<u64>,
    pub(super) from: RoomKey,
    /// Fetches it for one; none until it is asked for.
    pub(super) fetching: Option<FetchingCopy>,
}

/// One timeline or thread panel's attachment under review.
pub(super) struct ReviewDraft {
    /// The file as the user gave it, kept to run the step again.
    bytes: Arc<Vec<u8>>,
    /// Its original name; empty for a pasted picture, which has none.
    name: String,
    /// The account that holds the item, to tell it to forget the item when
    /// the panel is gone.
    handle: Arc<dyn AccountHandle>,
    /// The picture of what would be uploaded, kept while the step runs
    /// again so that the dialog does not jump.
    picture: Option<Rc<Picture>>,
    /// How the file is named.
    naming: NameMode,
    /// Whether original quality is asked for.
    pub(super) original_quality: bool,
    /// Whether the user chose the two: until then each follows the room's
    /// setting as the actor's answer gives it.
    naming_set: bool,
    original_quality_set: bool,
    /// Whether the user confirmed every finding listed.
    confirmed: bool,
    /// Whether a send of the item is under way: it waits for the actor's
    /// answer, or for the user's to the send-as question (`send_as.rs`).
    /// What goes is what the dialog showed then, so until it is answered
    /// nothing in the dialog can be changed.
    sending: bool,
    /// Whose message the file on its way answers, if it answers one: the
    /// composer may answer another by then.
    answers: Option<Whose>,
    /// Whether the caption takes the keys when its panel is next focused.
    wants_keys: bool,
    /// The original quality the current run was asked for.
    asked: Option<bool>,
    /// Bumped each time the step is asked to run, so an answer to an
    /// earlier run is dropped.
    run: u64,
    stage: Stage,
    /// The rooms a forwarded file goes to (D235); none for the panel's own
    /// room.
    pub(super) rooms: Vec<ForwardRoom>,
    /// Whether it is another message's file, which answers nothing.
    pub(super) forwarded: bool,
    /// What gives the keys to each control but the caption.
    controls: Vec<(Control, FocusHandle)>,
    /// Lines are kept: a forwarded caption may have several (D252).
    pub(super) caption: Entity<TextareaState>,
}

/// The open review dialogs, by `PanelId`.
#[derive(Default)]
pub(super) struct ReviewDialogs {
    pub(super) dialogs: HashMap<u64, ReviewDraft>,
}

/// The word a finding's kind is snapshotted as.
const fn kind_word(kind: FindingKind) -> &'static str {
    match kind {
        FindingKind::Location => "location",
        FindingKind::Device => "device",
        FindingKind::Person => "person",
        FindingKind::Time => "time",
        FindingKind::Software => "software",
        FindingKind::Thumbnail => "thumbnail",
        FindingKind::Embedded => "embedded",
        FindingKind::Pictures => "pictures",
        FindingKind::Unknown => "unknown",
    }
}

/// What was found, in words.
const fn kind_named(kind: FindingKind) -> &'static str {
    match kind {
        FindingKind::Location => "a place",
        FindingKind::Device => "the device it was made with",
        FindingKind::Person => "a person's name",
        FindingKind::Time => "dates or times",
        FindingKind::Software => "the software it was made with",
        FindingKind::Thumbnail => "a small copy of the picture",
        FindingKind::Embedded => "other data stored in the file",
        FindingKind::Pictures => "what its camera or encoder may have written between the pictures",
        FindingKind::Unknown => "parts Kyubi cannot read",
    }
}

/// Whether `kind` stands for all of the file under review, since kyubi has
/// no parser for its type (Q186).
fn nothing_read(review: &Review, kind: FindingKind) -> bool {
    kind == FindingKind::Unknown && !kyubi_media::has_parser(review.sniffed.mime)
}

/// The dialog's line for something that was found.
fn found_line(review: &Review, kind: FindingKind) -> String {
    if nothing_read(review, kind) {
        "Kyubi can't read this kind of file. It can't tell you what is hidden in it, such as \
         a place, a name, a time or your camera, and it removes nothing"
            .to_owned()
    } else {
        format!("Found: {}", kind_named(kind))
    }
}

/// The same after "The file still holds".
fn held_named(review: &Review, kind: FindingKind) -> &'static str {
    if nothing_read(review, kind) {
        "whatever is hidden in it, which Kyubi can't read"
    } else {
        kind_named(kind)
    }
}

/// What the processing step did, as snapshotted.
const fn done_word(done: Done) -> &'static str {
    match done {
        Done::Processed => "stripped",
        Done::ReEncoded => "re_encoded",
        Done::AsIs => "as_is",
        Done::Ask => "ask",
        Done::Refused => "refused",
    }
}

/// Whether the room's settings refuse the item for what was found in it, so
/// that no confirmation gets it a permit.
fn refused(review: &Review) -> bool {
    review.done == Done::Refused
        || (!review.findings.is_empty() && review.room.unstrippable == Unstrippable::Refuse)
}

/// What is said of a file that is to have a random name where the system gave
/// no random bytes.
const NO_NAME: &str = "Refused: the system gave no random name. Choose another way to name it";

/// How a file can be named, from the safest (D583), as its button says.
const NAMES: [(NameMode, &str); 4] = [
    (NameMode::Neutral, "By type"),
    (NameMode::Random, "Random"),
    (NameMode::Hash, "Hash"),
    (NameMode::Original, "Its own name"),
];

/// The word a way of naming is snapshotted as: the setting's.
const fn naming_word(naming: NameMode) -> &'static str {
    match naming {
        NameMode::Neutral => "neutral",
        NameMode::Random => "random",
        NameMode::Hash => "hash",
        NameMode::Original => "original",
    }
}

/// The action that chooses a way of naming.
fn naming_action(naming: NameMode) -> Box<dyn Action> {
    match naming {
        NameMode::Neutral => Box::new(actions::NameByType),
        NameMode::Random => Box::new(actions::NameRandom),
        NameMode::Hash => Box::new(actions::NameHash),
        NameMode::Original => Box::new(actions::NameOriginal),
    }
}

/// What a press on a control of panel `p`'s dialog does, which `keys` gives
/// the keys: they stay on it when `space` presses it.
fn press_on(
    p: u64,
    keys: &FocusHandle,
    action: Box<dyn Action>,
) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static {
    let (here, alone) = (keys.clone(), action.boxed_clone());
    let click = click_all(p, vec![action]);
    move |event, window, cx| {
        if here.is_focused(window) {
            cx.stop_propagation();
            window.dispatch_action(alone.boxed_clone(), cx);
        } else {
            click(event, window, cx);
        }
    }
}

/// What the name chosen gives away, in words, if it needs saying.
fn name_note(naming: NameMode, unchanged: bool) -> Option<&'static str> {
    match naming {
        NameMode::Hash if unchanged => Some(
            "Whoever sees this name twice can tell that it is the same file. The file is sent \
             as it is, so the name also tells whoever has the file already.",
        ),
        NameMode::Hash => Some("Whoever sees this name twice can tell that it is the same file."),
        NameMode::Neutral | NameMode::Random | NameMode::Original => None,
    }
}

impl ReviewDraft {
    /// The ways the file can be named: its own name only where it has one,
    /// and its hash only where its bytes are there.
    fn names(&self) -> impl Iterator<Item = (NameMode, &'static str)> + '_ {
        let same = self.same().map(|same| &same.review.file);
        let named = same.map_or(!self.name.is_empty(), SameFile::has_name);
        NAMES.into_iter().filter(move |(naming, _)| match naming {
            NameMode::Original => named,
            NameMode::Hash => same.is_none(),
            NameMode::Neutral | NameMode::Random => true,
        })
    }

    /// The received file under review, where it is forwarded as it is.
    const fn same(&self) -> Option<&Same> {
        match &self.stage {
            Stage::Same(same) => Some(same),
            Stage::Preparing | Stage::Ready(_) | Stage::Failed(_) => None,
        }
    }

    /// Whether a new copy can be made instead of the same file, and is not
    /// being made yet.
    fn offers_copy(&self) -> bool {
        self.same().is_some_and(|same| same.fetching.is_none())
    }

    /// `naming`, or the neutral way where the file cannot be named so.
    fn offered(&self, naming: NameMode) -> NameMode {
        let offered = self.names().any(|(other, _)| other == naming);
        if offered { naming } else { NameMode::Neutral }
    }

    /// The caption as the core takes it: none when the field is empty.
    fn caption(&self, cx: &gpui::App) -> Option<String> {
        let text = self.caption.read(cx).value().to_string();
        (!text.is_empty()).then_some(text)
    }

    /// The handle of the item a send names, if there is one.
    fn item(&self) -> Option<u64> {
        match &self.stage {
            Stage::Ready(review) => Some(review.item),
            Stage::Same(same) => Some(same.review.file.item()),
            Stage::Preparing | Stage::Failed(_) => None,
        }
    }

    /// Original quality as the next run is asked for it: the user's choice,
    /// or none, for the room's setting.
    fn wanted(&self) -> Option<bool> {
        self.original_quality_set.then_some(self.original_quality)
    }

    /// What of the picture the dialog does not show.
    #[cfg(test)]
    pub(super) fn note(&self) -> Option<&'static str> {
        match &self.stage {
            Stage::Ready(review) => not_pictured(review),
            Stage::Preparing | Stage::Failed(_) | Stage::Same(_) => None,
        }
    }

    /// What gives the keys to `control`.
    fn handle_of(&self, control: Control, cx: &gpui::App) -> FocusHandle {
        let pressed = self.controls.iter().find(|(of, _)| *of == control);
        pressed.map_or_else(
            || self.caption.read(cx).focus_handle(cx),
            |(_, keys)| keys.clone(),
        )
    }

    /// Which control has the keys, if one of them does.
    pub(super) fn keys_on(&self, window: &Window, cx: &gpui::App) -> Option<Control> {
        let mut all = Control::PRESSED.into_iter().chain([Control::Caption]);
        all.find(|control| self.handle_of(*control, cx).is_focused(window))
    }

    /// The boxes to tick: original quality for a picture, and the
    /// confirmation where there is something to confirm.
    fn boxes(&self) -> impl Iterator<Item = Control> + use<> {
        let other = match &self.stage {
            Stage::Ready(review) => review.dimensions.is_none(),
            Stage::Same(_) => true,
            Stage::Preparing | Stage::Failed(_) => false,
        };
        [
            (!other, Control::OriginalQuality),
            (self.asks(), Control::Confirm),
        ]
        .into_iter()
        .filter_map(|(shown, control)| shown.then_some(control))
    }

    /// Why the item cannot be sent now whatever is confirmed, if it cannot.
    const fn unsendable(&self) -> Option<&'static str> {
        match &self.stage {
            Stage::Preparing => Some("Refused: the file is still being processed"),
            Stage::Same(same) if same.fetching.is_some() => {
                Some("Refused: the file is still being fetched")
            }
            Stage::Same(_) => None,
            Stage::Ready(review) if review.parse_ok => None,
            Stage::Ready(_) | Stage::Failed(_) => Some("Refused: the file cannot be sent"),
        }
    }

    /// Notes whether a send of the item is under way, which holds the
    /// caption as it is.
    fn set_sending(&mut self, sending: bool, cx: &mut gpui::App) {
        self.sending = sending;
        self.caption
            .update(cx, |state, cx| state.set_readonly(sending, cx));
    }

    /// Tells the account to forget the item, if there is one.
    fn discard(&self) {
        if let Some(item) = self.item() {
            let _sent = self.handle.command(Command::DiscardAttachment { item });
        }
    }

    /// Whether the dialog lists something the user may confirm: what was
    /// found, by a step that ran, where the room's setting asks. A strip
    /// can leave something behind too, as of an MP3.
    fn asks(&self) -> bool {
        matches!(&self.stage, Stage::Ready(review)
            if review.parse_ok && !review.findings.is_empty() && !refused(review))
    }

    /// What the dialog says of the name chosen, beside it.
    fn name_note(&self) -> Option<&'static str> {
        match &self.stage {
            Stage::Ready(review) => name_note(self.naming, review.unchanged()),
            Stage::Preparing | Stage::Failed(_) | Stage::Same(_) => None,
        }
    }

    /// Whether a send of the item as it stands could go out.
    fn sendable(&self) -> bool {
        let named = self.sent_name().is_some();
        !self.sending
            && named
            && match &self.stage {
                Stage::Ready(review) => {
                    review.parse_ok
                        && !refused(review)
                        && (review.findings.is_empty() || self.confirmed)
                }
                Stage::Same(same) => same.fetching.is_none(),
                Stage::Preparing | Stage::Failed(_) => false,
            }
    }

    /// The name the item is sent under as the dialog stands, if there is one.
    fn sent_name(&self) -> Option<String> {
        match &self.stage {
            Stage::Ready(review) => review.sent_name(self.naming),
            Stage::Same(same) => same.review.sent_name(self.naming),
            Stage::Preparing | Stage::Failed(_) => None,
        }
    }

    /// The findings the user confirmed, by ID.
    fn confirmed(&self) -> Vec<u64> {
        match &self.stage {
            Stage::Ready(review) if self.confirmed => {
                review.findings.iter().map(|f| f.id).collect()
            }
            _ => Vec::new(),
        }
    }

    /// The file as it goes to several rooms; nothing for one that has no item
    /// yet.
    fn several(&self) -> Option<SeveralFile> {
        let (item, handle, is, holds) = match &self.stage {
            Stage::Ready(review) => (
                review.reviewed.clone().into(),
                review.item,
                what_it_is(review),
                review
                    .findings
                    .iter()
                    .map(|f| held_named(review, f.kind))
                    .collect(),
            ),
            Stage::Same(same) => {
                let file = &same.review.file;
                let is = format!("{}. {SAME}", what_it_is_said_to_be(file));
                (file.clone().into(), file.item(), is, Vec::new())
            }
            Stage::Preparing | Stage::Failed(_) => return None,
        };
        Some(SeveralFile {
            file: ReviewedFile {
                item,
                name: self.naming,
                confirmed: self.confirmed(),
            },
            handle,
            name: match self.naming {
                // Each room's upload draws its own.
                NameMode::Random => "A random name, another in each room".to_owned(),
                _ => self.sent_name().unwrap_or_default(),
            },
            is,
            holds,
            picture: self.picture.clone(),
        })
    }
}

impl Workspace {
    /// `composer::Attach` in timeline or thread panel `panel`: the file `path`
    /// names, or the one the platform's file dialog gives.
    pub(super) fn attach(
        &mut self,
        panel: PanelId,
        path: Option<String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.messages_at(panel).is_none() || self.refuse_read_only(panel, cx) {
            return;
        }
        let panel = self.panel_at(panel);
        if let Some(path) = path {
            Self::attach_path(panel, PathBuf::from(path), window, cx);
            return;
        }
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let chosen = match chosen.await {
                Ok(Ok(paths)) => paths,
                Ok(Err(_no_dialog)) => {
                    let _said = this.update(cx, |this, cx| {
                        let why = "Not attached: the system's file dialog did not open";
                        this.status = Some(StatusLine::failed(why));
                        cx.notify();
                    });
                    return;
                }
                Err(_) => return,
            };
            let Some(path) = chosen.and_then(|paths| paths.into_iter().next()) else {
                return;
            };
            let _opened = this.in_place(cx, |_, window, cx| {
                Self::attach_path(panel, path, window, cx);
            });
        })
        .detach();
    }

    /// Reads the file at `path` off the UI thread and opens the review
    /// dialog with it. The path is never shown, logged or sent; its last
    /// component is the original name, sent only when the user keeps it.
    pub(super) fn attach_path(
        at: PanelAt,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let read = cx.background_spawn(async move {
            let name = path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            std::fs::read(&path).map(|bytes| (bytes, name))
        });
        cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            let _opened = this.in_place(cx, |this, window, cx| {
                // The user chose the file for the room that was there.
                if !this.still_shows(at, cx) {
                    return;
                }
                if let Ok((bytes, name)) = read {
                    this.open_review(at.panel.raw(), bytes, name, window, cx);
                } else {
                    this.status = Some(StatusLine::failed("The file could not be read"));
                    this.data_revision += 1;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Opens the review dialog in timeline or thread panel `panel` for a file, in
    /// place of one already open there, and runs the processing step. While
    /// that one's send is under way the file is refused instead: its answer
    /// would find another dialog. The caption field gets the keys, unless
    /// the focus has gone to another panel meanwhile or something else has
    /// them: then it gets them when its panel is next given them.
    pub(super) fn open_review(
        &mut self,
        panel: u64,
        bytes: Vec<u8>,
        name: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self
            .review_dialogs
            .dialogs
            .get(&panel)
            .is_some_and(|draft| draft.sending)
        {
            self.say_attaching("The file before this one is still being sent", cx);
            return;
        }
        self.show_review(panel, (bytes, name), Stage::Preparing, window, cx);
        self.prepare_review(panel, window, cx);
    }

    /// Opens the review dialog in timeline panel `panel` for a received file
    /// that is forwarded as it is (D1372).
    pub(super) fn open_same_review(
        &mut self,
        panel: u64,
        same: Same,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let naming = same.review.filename_mode;
        self.show_review(
            panel,
            (Vec::new(), String::new()),
            Stage::Same(same),
            window,
            cx,
        );
        if let Some(draft) = self.review_dialogs.dialogs.get_mut(&panel) {
            draft.naming = draft.offered(naming);
        }
    }

    /// Puts a dialog at `stage` into `panel`, in place of one that is there.
    fn show_review(
        &mut self,
        panel: u64,
        (bytes, name): (Vec<u8>, String),
        stage: Stage,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(at) = self.messages_in(panel) else {
            return;
        };
        let Some(account) = self.accounts.get(at.account).map(|m| Arc::clone(&m.handle)) else {
            return;
        };
        self.drop_review(panel);
        let free = self.layout.focused_panel().raw() == panel && !self.holds_the_keys();
        let caption = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx)
                .auto_grow(1, CAPTION_LINES)
                .placeholder(CAPTION_HINT);
            state.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput))
                    .with_label(Some("Caption".into()))
                    .with_placeholder(Some(CAPTION_HINT.into()))
                    .with_accessibility_id(Some(
                        format!("kyubi.panel.{}.{panel}.attachment.caption", at.view()).into(),
                    )),
            );
            state
        });
        self.review_dialogs.dialogs.insert(
            panel,
            ReviewDraft {
                bytes: Arc::new(bytes),
                name,
                handle: account,
                picture: None,
                naming: NameMode::Neutral,
                original_quality: false,
                naming_set: false,
                original_quality_set: false,
                confirmed: false,
                sending: false,
                answers: None,
                wants_keys: true,
                asked: None,
                run: 0,
                stage,
                rooms: Vec::new(),
                forwarded: false,
                controls: Control::PRESSED
                    .map(|control| (control, cx.focus_handle()))
                    .into(),
                caption,
            },
        );
        if free {
            self.sync_focus(window, cx);
        }
    }

    /// `attachment_review::MakeCopy`: has the account fetch the file that
    /// `panel`'s dialog would forward as it is, and then reviews a new copy of
    /// it there. The caption and the rooms stay.
    fn copy_instead(&mut self, panel: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(draft) = self.review_dialogs.dialogs.get_mut(&panel) else {
            return;
        };
        let handle = Arc::clone(&draft.handle);
        let same = match &mut draft.stage {
            Stage::Same(same) => same,
            Stage::Failed(PrepareError::Altered) => {
                return self.say_attaching("Refused: the file cannot be sent", cx);
            }
            Stage::Preparing | Stage::Ready(_) | Stage::Failed(_) => {
                return self.say_attaching("Refused: this is a new copy already", cx);
            }
        };
        if same.fetching.is_some() {
            return;
        }
        let (file, room, item) = (same.file, same.from, same.review.file.item());
        let what = tasks::What::Save {
            name: same.name.to_string(),
            bytes: same.bytes,
            to: tasks::FetchedTo::Copy,
        };
        let (done, answer) = oneshot::channel();
        if handle
            .command(Command::FetchFile { file, room, done })
            .is_err()
        {
            return self.say_attaching("Refused: the account is not connected", cx);
        }
        let (ended, over) = oneshot::channel();
        let task = cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            let _heard = ended.send(match &answer {
                Ok(Ok(_file)) => Ok(()),
                Ok(Err(why)) => Err(Some(why.to_string())),
                Err(_stopped) => Err(None),
            });
            let _closed = this.in_place(cx, |this, window, cx| {
                this.fetched_to_copy(panel, item, answer, window, cx);
            });
        });
        let acct = handle.acct();
        let account = self.accounts.iter().position(|a| a.handle.acct() == acct);
        let listed = self.begin_task(account, what, vec![tasks::About::Unnamed], None, cx);
        cx.spawn(async move |this, cx| {
            let (item, why) = match over.await {
                Ok(Ok(())) => (Item::Done, None),
                Ok(Err(why)) => (Item::Failed, why),
                // Dropped with its dialog, or by the user's cancel.
                Err(_dropped) => (Item::NotSent, None),
            };
            let _gone = this.update(cx, |this, cx| {
                this.task_heard(listed, 0, item, why, cx);
            });
        })
        .detach();
        if let Some(Stage::Same(same)) = self
            .review_dialogs
            .dialogs
            .get_mut(&panel)
            .map(|draft| &mut draft.stage)
        {
            same.fetching = Some(FetchingCopy {
                _task: task,
                listed,
            });
        }
        self.keep_review_keys(panel, window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// Fetches the file of background task `listed` no more. Its dialog
    /// offers it again as it is.
    pub(super) fn give_up_copy(&mut self, listed: u64) {
        for draft in self.review_dialogs.dialogs.values_mut() {
            if let Stage::Same(same) = &mut draft.stage {
                same.fetching.take_if(|copy| copy.listed == listed);
            }
        }
        self.data_revision += 1;
    }

    /// Runs the processing step on the file fetched for a new copy, if
    /// `panel`'s dialog is still that of `item`. One that could not be fetched
    /// leaves the dialog as it was. One that was altered goes nowhere, not as
    /// it is either (D841).
    fn fetched_to_copy(
        &mut self,
        panel: u64,
        item: u64,
        answer: Result<Result<ReceivedFile, NotFetched>, oneshot::error::RecvError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.reviews(panel, item) {
            return;
        }
        let altered = matches!(answer, Ok(Err(NotFetched::Altered)));
        let parts = match answer {
            Ok(Ok(file)) => file.into_parts().map_err(|why| why.to_string()),
            Ok(Err(why)) => Err(why.to_string()),
            Err(_stopped) => Err("the account is not connected".to_owned()),
        };
        let Some(draft) = self.review_dialogs.dialogs.get_mut(&panel) else {
            return;
        };
        if altered {
            draft.discard();
            draft.stage = Stage::Failed(PrepareError::Altered);
            self.keep_review_keys(panel, window, cx);
            self.data_revision += 1;
            cx.notify();
            return;
        }
        match parts {
            Ok((bytes, name)) => {
                (draft.bytes, draft.name) = (Arc::new(bytes), name);
                self.prepare_review(panel, window, cx);
            }
            Err(why) => {
                if let Stage::Same(same) = &mut draft.stage {
                    // The task this runs in: it is over when this returns.
                    let _done = same.fetching.take();
                }
                let why = format!("No new copy was made: {why}");
                self.status = Some(StatusLine::failed(why));
                self.data_revision += 1;
                cx.notify();
            }
        }
    }

    /// The caption of `panel`'s dialog, when it is to take the keys now that
    /// the panel has them; asked once, so that they can leave it again. A
    /// question that waits in the panel goes first: its answers are keys of
    /// the panel's own.
    pub(super) fn review_wants_keys(&mut self, panel: u64, cx: &gpui::App) -> Option<FocusHandle> {
        let asks = |ui: &super::TimelineUi| ui.send_confirm.is_some() || ui.confirm.is_some();
        if self.timeline_ui.get(&panel).is_some_and(asks)
            || self.link_asking(panel)
            || self.edits.is_asking(panel)
            || self.threads.waits(panel)
            || self.identity_asking(panel)
        {
            return None;
        }
        let draft = self.review_dialogs.dialogs.get_mut(&panel)?;
        std::mem::take(&mut draft.wants_keys).then(|| draft.caption.read(cx).focus_handle(cx))
    }

    /// Asks the panel's account actor to run the processing step on the
    /// dialog's file, with original quality as the dialog says. An answer
    /// for a dialog that is gone is discarded. A dialog has one run at a
    /// time: a choice made during one is asked for when it ends.
    fn prepare_review(&mut self, panel: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(at) = self.messages_in(panel) else {
            return;
        };
        let Some(draft) = self.review_dialogs.dialogs.get_mut(&panel) else {
            return;
        };
        draft.discard();
        let handle = Arc::clone(&draft.handle);
        draft.run += 1;
        draft.confirmed = false;
        draft.stage = Stage::Preparing;
        draft.asked = draft.wanted();
        let run = draft.run;
        let (done, answer) = kyubi_matrix::account::actor::prepare_reply();
        let command = Command::PrepareAttachment {
            room: at.room,
            thread: at.thread,
            attachment: Attachment {
                bytes: draft.bytes.as_ref().clone(),
                name: draft.name.clone(),
            },
            original_quality: draft.asked,
            done,
        };
        if handle.command(command).is_err() {
            draft.stage = Stage::Failed(PrepareError::Gone);
        }
        self.keep_review_keys(panel, window, cx);
        self.data_revision += 1;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await.unwrap_or(Err(PrepareError::Gone));
            let _updated = this.in_place(cx, |this, window, cx| {
                this.prepared(panel, run, &handle, answer, window, cx);
            });
        })
        .detach();
    }

    /// Carries out the actor's answer to run `run` of the panel's dialog.
    fn prepared(
        &mut self,
        panel: u64,
        run: u64,
        handle: &Arc<dyn AccountHandle>,
        answer: Result<Review, PrepareError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let current = self
            .review_dialogs
            .dialogs
            .get_mut(&panel)
            .filter(|d| d.run == run);
        match (current, answer) {
            // Another choice was made while this run went on.
            (Some(draft), answer) if draft.asked != draft.wanted() => {
                if let Ok(review) = answer {
                    let _sent = handle.command(Command::DiscardAttachment { item: review.item });
                }
                self.prepare_review(panel, window, cx);
                return;
            }
            (Some(draft), answer) => {
                draft.picture = answer
                    .as_ref()
                    .ok()
                    .and_then(|review| review.picture.as_ref())
                    .and_then(|made| {
                        RgbaImage::from_raw(made.width, made.height, made.rgba.clone())
                    })
                    .map(|pixels| Rc::new(Picture::new(pixels)));
                draft.stage = match answer {
                    Ok(review) => {
                        // The toggles the user has not set show the room's
                        // `privacy.attachments.original_quality` and
                        // `.filename_mode`, as the step ran under them.
                        if !draft.original_quality_set {
                            draft.original_quality = review.original_quality;
                        }
                        if !draft.naming_set {
                            draft.naming = draft.offered(review.room.filename_mode);
                        }
                        Stage::Ready(review)
                    }
                    Err(e) => Stage::Failed(e),
                };
            }
            // A dialog that is gone or holds another file: the item is not
            // wanted.
            (None, Ok(review)) => {
                let _sent = handle.command(Command::DiscardAttachment { item: review.item });
            }
            (None, Err(_)) => {}
        }
        self.keep_review_keys(panel, window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// Closes the panel's dialog and tells the actor to forget its item. A
    /// send of it that waits for the user's confirmation goes with it.
    fn drop_review(&mut self, panel: u64) {
        let Some(draft) = self.review_dialogs.dialogs.remove(&panel) else {
            return;
        };
        if let Some(item) = draft.item() {
            if let Some(ui) = self.timeline_ui.get_mut(&panel)
                && matches!(&ui.send_confirm, Some(PendingSend::NonText(send))
                    if send.file() == Some(item))
            {
                ui.send_confirm = None;
            }
            if self.threads.file_waits(panel, item) {
                let _dropped = self.threads.drop_waiting(panel);
            }
            self.broadcasts.forget_file(panel, item);
        }
        draft.discard();
    }

    /// Carries out one of the dialog's actions on the focused panel's
    /// dialog.
    pub(super) fn review_step(
        &mut self,
        step: ReviewStep,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel();
        let raw = panel.raw();
        let Some(draft) = self.review_dialogs.dialogs.get_mut(&raw) else {
            return;
        };
        let at = draft.keys_on(window, cx);
        let step = match step {
            ReviewStep::Move(step) => return self.move_review_keys(raw, step, window, cx),
            ReviewStep::Press => match at.and_then(Control::step) {
                Some(pressed) => pressed,
                None => return,
            },
            step => step,
        };
        // What is on its way is what the dialog showed when it was sent.
        if draft.sending && step != ReviewStep::Cancel {
            return;
        }
        // The keys stay where the user moved them. Else a press on a button
        // leaves them with the caption, where the dialog's other keys are.
        if step != ReviewStep::Cancel && at.is_none() {
            let caption = draft.caption.read(cx).focus_handle(cx);
            window.focus(&caption, cx);
        }
        match step {
            ReviewStep::ToggleReplyBell => {
                if self.review_bell(raw).is_some() {
                    self.toggle_reply_bell(panel, cx);
                }
                return;
            }
            // Answered above.
            ReviewStep::Move(_) | ReviewStep::Press => return,
            ReviewStep::Name(naming) => {
                draft.naming = draft.offered(naming);
                draft.naming_set = true;
            }
            ReviewStep::NextName => {
                let next = {
                    let mut names = draft.names().map(|(naming, _)| naming);
                    let _here = names.find(|naming| *naming == draft.naming);
                    names.next().unwrap_or(NameMode::Neutral)
                };
                draft.naming = next;
                draft.naming_set = true;
            }
            // Only what the dialog shows can be confirmed (AT-2 of the audit
            // of 2026-12-16): not what a step still running will find.
            ReviewStep::ConfirmFindings => {
                if !draft.asks() {
                    return;
                }
                draft.confirmed = !draft.confirmed;
            }
            ReviewStep::MakeCopy => return self.copy_instead(raw, window, cx),
            ReviewStep::PlayPicture => {
                let scene = self
                    .review_dialogs
                    .dialogs
                    .get(&raw)
                    .and_then(|draft| self.review_scene(raw, draft));
                let done = scene.map_or(Err("Refused: there is no picture"), |s| s.press());
                self.status = done.err().map(Into::into);
            }
            ReviewStep::ToggleOriginalQuality if draft.same().is_some() => {
                // There are no bytes to process before the copy is made.
                let why = "Refused: make a new copy first, to send it in original quality";
                return self.say_attaching(why, cx);
            }
            ReviewStep::ToggleOriginalQuality => {
                draft.original_quality = !draft.original_quality;
                draft.original_quality_set = true;
                if !matches!(draft.stage, Stage::Preparing) {
                    self.prepare_review(raw, window, cx);
                    return;
                }
            }
            ReviewStep::Cancel => {
                self.drop_review(raw);
                let handle = self.handle_for(panel, cx);
                window.focus(&handle, cx);
            }
            ReviewStep::Send if draft.rooms.is_empty() => {
                self.send_review(raw, window, cx);
                return;
            }
            ReviewStep::Send | ReviewStep::SendToRooms => {
                self.review_to_rooms(panel, window, cx);
                return;
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The controls panel `panel`'s dialog shows, in the order the keys go
    /// through them.
    fn review_controls(&self, panel: u64, draft: &ReviewDraft) -> Vec<Control> {
        let several = self.offers_review_rooms(panel, draft);
        let buttons = [
            Some(Control::Caption),
            Some(Control::Send),
            several.then_some(Control::SendToRooms),
            draft.offers_copy().then_some(Control::MakeCopy),
            Some(Control::Cancel),
        ];
        let buttons = buttons.into_iter().flatten();
        let names = draft.names().map(|(naming, _)| Control::Name(naming));
        let bell = self.review_bell(panel).map(|_| Control::Bell);
        let choices = draft.boxes().chain(names).chain(bell);
        choices.chain(buttons).collect()
    }

    /// Whether the file of `panel`'s dialog notifies the person it answers,
    /// where the reply it goes as has a bell (D695).
    fn review_bell(&self, panel: u64) -> Option<bool> {
        let draft = self.review_dialogs.dialogs.get(&panel)?;
        if !self.review_answers(panel, draft) {
            return None;
        }
        match self.bell_at(self.messages_in(panel)?) {
            ReplyBell::Hidden => None,
            ReplyBell::Notifies => Some(true),
            ReplyBell::Silent => Some(false),
        }
    }

    /// `attachment_review::NextControl` and `PrevControl`: gives the keys to
    /// the dialog's next control, and from its last one to its first.
    fn move_review_keys(
        &self,
        panel: u64,
        step: Step,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(draft) = self.review_dialogs.dialogs.get(&panel) else {
            return;
        };
        let controls = self.review_controls(panel, draft);
        let at = controls
            .iter()
            .position(|control| draft.handle_of(*control, cx).is_focused(window));
        let around = match step {
            Step::Prev => Step::Last,
            _ => Step::First,
        };
        let to = move_in(at, controls.len(), step)
            .filter(|to| Some(*to) != at)
            .or_else(|| move_in(at, controls.len(), around));
        if let Some(to) = to.and_then(|to| controls.get(to)) {
            window.focus(&draft.handle_of(*to, cx), cx);
        }
        cx.notify();
    }

    /// Gives the keys to the caption where the control that had them is no
    /// longer shown, or nothing would hear them.
    fn keep_review_keys(&self, panel: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(draft) = self.review_dialogs.dialogs.get(&panel) else {
            return;
        };
        let shown = self.review_controls(panel, draft);
        let at = draft.keys_on(window, cx);
        if at.is_some_and(|at| !shown.contains(&at)) {
            window.focus(&draft.handle_of(Control::Caption, cx), cx);
        }
    }

    /// Sends the panel's attachment as the dialog shows it, through the
    /// send-as check (`nontext.rs`). Only an item the step processed
    /// whose parse succeeded goes: a failed parse has nothing to confirm
    /// (Q141), so the dialog keeps it and says so.
    fn send_review(&mut self, panel: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(at) = self.messages_in(panel) else {
            return;
        };
        let Some(draft) = self.review_dialogs.dialogs.get(&panel) else {
            return;
        };
        if let Some(why) = draft.unsendable() {
            return self.say_attaching(why, cx);
        }
        let Some(item) = draft.item() else {
            return;
        };
        if draft.sent_name().is_none() {
            return self.say_attaching(NO_NAME, cx);
        }
        let file = What::File(AttachmentSend {
            item,
            caption: draft.caption(cx),
            name: draft.naming,
            confirmed: draft.confirmed(),
        });
        let send = match self.to_send(at, file, self.review_answers(panel, draft)) {
            Ok(send) => send,
            Err(why) => return self.say_attaching(why, cx),
        };
        let answers = self.review_reply(at, draft);
        self.hold_review(panel, answers, cx);
        self.send_nontext(send, false, window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// Whether the file under review in `panel` answers what the panel's
    /// draft answers.
    fn review_answers(&self, panel: u64, draft: &ReviewDraft) -> bool {
        !draft.forwarded && draft.rooms.is_empty() && !self.is_editing(panel)
    }

    /// Whose message the file of `draft`, the dialog of the panel of `at`,
    /// answers: what the panel's draft answers now, and once the file is on
    /// its way, what it answered then.
    pub(super) fn review_reply(&self, at: MessagesAt, draft: &ReviewDraft) -> Option<Whose> {
        if draft.sending {
            return draft.answers.clone();
        }
        self.review_answers(at.panel.raw(), draft)
            .then(|| self.answered_said(at))?
    }

    /// Whether the dialog of `panel` is open on the attachment `item`.
    pub(super) fn reviews(&self, panel: u64, item: u64) -> bool {
        let draft = self.review_dialogs.dialogs.get(&panel);
        draft.is_some_and(|draft| draft.item() == Some(item))
    }

    /// Whether the dialog of `panel` offers to send to several rooms: not a
    /// file forwarded as it is, which was asked about for its own rooms.
    fn offers_review_rooms(&self, panel: u64, draft: &ReviewDraft) -> bool {
        draft.rooms.is_empty()
            && draft.same().is_none()
            && self
                .panel_numbered(panel)
                .is_some_and(|panel| self.offers_rooms(panel))
    }

    /// Whether the broadcast module is on in the room of `panel`, so that
    /// its dialog offers several rooms.
    fn offers_rooms(&self, panel: PanelId) -> bool {
        let PanelKind::Timeline(account, room) = self.panel_kind(panel) else {
            return false;
        };
        self.sends_to_rooms(account, room)
    }

    /// Whether the broadcast module is on in `room` of `account`.
    pub(super) fn sends_to_rooms(&self, account: usize, room: RoomKey) -> bool {
        self.features
            .resolutions(account, Some(room))
            .iter()
            .any(|(module, resolution)| module.as_str() == "broadcast" && resolution.active)
    }

    /// Whether the keys are in the caption of `panel`'s dialog.
    pub(super) fn in_caption(&self, panel: u64, window: &Window, cx: &gpui::App) -> bool {
        self.review_dialogs
            .dialogs
            .get(&panel)
            .is_some_and(|draft| draft.caption.read(cx).focus_handle(cx).is_focused(window))
    }

    /// Opens the list of rooms with the panel's attachment as the dialog
    /// shows it (`broadcast.rs`), or sends it to those it was forwarded to,
    /// or says why it cannot go yet. The dialog stays until the sending
    /// begins.
    pub(super) fn review_to_rooms(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(draft) = self.review_dialogs.dialogs.get(&panel.raw()) else {
            return;
        };
        let why = match &draft.stage {
            _ if draft.rooms.is_empty() && !self.offers_rooms(panel) => {
                "Refused: sending to several rooms is off here"
            }
            _ if draft.sending => "Refused: the file is already being sent",
            // Whether another room may have the same file was not asked.
            Stage::Same(_) if draft.rooms.is_empty() => {
                "Refused: make a new copy first, to send it to several rooms"
            }
            _ if draft.sendable() => {
                let Some(file) = draft.several() else {
                    return;
                };
                let item = file.handle;
                let caption = draft.caption(cx).unwrap_or_default();
                let rooms: Vec<_> = draft.rooms.iter().map(|room| room.target).collect();
                let rooms = (!rooms.is_empty()).then_some(rooms);
                let was_reply = self
                    .messages_at(panel)
                    .is_some_and(|at| self.review_reply(at, draft).is_some());
                // No picker covers the dialog while the rooms are read, so it
                // is held as it is, like one that goes to its own room.
                if rooms.is_some() {
                    self.hold_review(panel.raw(), None, cx);
                }
                self.open_file_broadcast(panel, file, (caption, was_reply), rooms, window, cx);
                if !self.broadcasts.forwards_file(panel.raw(), item) {
                    self.review_sent(panel.raw(), item, false, cx);
                }
                return;
            }
            Stage::Ready(_) | Stage::Same(_)
                if draft.unsendable().is_none() && draft.sent_name().is_none() =>
            {
                NO_NAME
            }
            Stage::Ready(review) if review.parse_ok && !refused(review) => {
                "Refused: confirm what was found in the file first"
            }
            _ => draft
                .unsendable()
                .unwrap_or("Refused: the file cannot be sent"),
        };
        self.say_attaching(why, cx);
    }

    /// Lets nothing in the panel's dialog change while its attachment is on
    /// its way, as the answer to a message of `answers`, if to any.
    fn hold_review(&mut self, panel: u64, answers: Option<Whose>, cx: &mut gpui::App) {
        if let Some(draft) = self.review_dialogs.dialogs.get_mut(&panel) {
            draft.answers = answers;
            draft.set_sending(true, cx);
        }
    }

    /// Takes the rooms of the removed account `account` out of the reviews
    /// of forwarded files. A review's own room is always one of its rooms,
    /// so one that is left alone needs no list.
    pub(super) fn forget_review_account(&mut self, account: usize) {
        for draft in self.review_dialogs.dialogs.values_mut() {
            draft.rooms.retain(|room| room.account != account);
            if draft.rooms.len() < 2 {
                draft.rooms.clear();
            }
        }
    }

    /// The attachment `item` of the panel's dialog is on its way to several
    /// rooms: its dialog closes, if it still holds it.
    pub(super) fn review_left(&mut self, panel: u64, item: u64) {
        if self.reviews(panel, item) {
            self.drop_review(panel);
        }
    }

    /// What became of the send of the panel's attachment `item`: a queued
    /// one closes its dialog, one that did not go keeps it for another try.
    /// A dialog that holds another item by now is left alone.
    pub(super) fn review_sent(&mut self, panel: u64, item: u64, queued: bool, cx: &mut gpui::App) {
        let Some(draft) = self
            .review_dialogs
            .dialogs
            .get_mut(&panel)
            .filter(|draft| draft.item() == Some(item))
        else {
            return;
        };
        draft.set_sending(false, cx);
        draft.wants_keys = true;
        if queued {
            // The actor gave the item up when it queued it.
            self.review_dialogs.dialogs.remove(&panel);
        }
    }

    /// Drops the dialogs of panels that are gone, and their items. `live`
    /// lists the open panels' raw IDs.
    pub(super) fn keep_review_dialogs(&mut self, live: &[u64]) {
        let gone: Vec<u64> = self
            .review_dialogs
            .dialogs
            .keys()
            .filter(|raw| !live.contains(raw))
            .copied()
            .collect();
        for panel in gone {
            self.drop_review(panel);
        }
    }

    /// The name the panel's dialog shows, once the step has run.
    #[cfg(test)]
    pub(super) fn review_shown(&self, p: u64) -> Option<String> {
        let draft = self.review_dialogs.dialogs.get(&p)?;
        match &draft.stage {
            Stage::Ready(_) | Stage::Same(_) => draft.sent_name(),
            Stage::Preparing | Stage::Failed(_) => None,
        }
    }

    /// What the panel's dialog says of the name chosen.
    #[cfg(test)]
    pub(super) fn review_name_note(&self, p: u64) -> Option<&'static str> {
        self.review_dialogs.dialogs.get(&p)?.name_note()
    }

    /// The panel's review dialog, while it is open.
    pub(super) fn render_review(
        &self,
        p: u64,
        model: &AccountModel,
        cx: &gpui::App,
    ) -> Option<AnyElement> {
        let draft = self.review_dialogs.dialogs.get(&p)?;
        let t = &self.tokens;
        let at = self.messages_in(p)?;
        let base = format!("kyubi.panel.{}.{p}.attachment", at.view());
        let caption = draft.caption.read(cx).focus_handle(cx);
        let title = "Review the attachment before it is sent";
        let button = |control, name: &str, label: String, strong| {
            let action: Box<dyn Action> = match control {
                Control::Send => Box::new(actions::Send),
                Control::SendToRooms => Box::new(actions::SendToRooms),
                Control::MakeCopy => Box::new(actions::MakeCopy),
                _ => Box::new(actions::Cancel),
            };
            let button = self.plain_text_button(
                p,
                vec![caption.clone()],
                format!("{base}.{name}"),
                label,
                strong,
                vec![action],
            );
            self.review_control(button, &draft.handle_of(control, cx))
        };
        let send = match draft.rooms.len() {
            0 => "Send".to_owned(),
            n => format!("Send to {}", rooms_text(n)),
        };
        let several = self
            .offers_review_rooms(p, draft)
            .then(|| "Send to several rooms\u{2026}".to_owned())
            .map(|label| button(Control::SendToRooms, "several", label, false));
        let copy = draft.offers_copy().then(|| {
            button(
                Control::MakeCopy,
                "copy",
                "Make a new copy".to_owned(),
                false,
            )
        });
        // The one that carries on first, as in every question, so that the
        // first Tab from the caption goes to it and not to Cancel.
        let buttons = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(scaled(8.))
            .child(button(Control::Send, "send", send, draft.sendable()))
            .children(several)
            .children(copy)
            .child(button(
                Control::Cancel,
                "cancel",
                "Cancel".to_owned(),
                false,
            ));
        Some(
            div()
                .id(SharedString::from(format!("attachment-dialog-{p}")))
                .role(Role::Dialog)
                .aria_label(title)
                .accessibility_id(base.clone())
                .key_context("AttachmentReview")
                .rounded(RADIUS_CONTROL)
                .border(OUTLINE)
                .border_color(t.divider)
                .bg(t.surface_raised)
                .p(scaled(12.))
                .flex()
                .flex_col()
                .gap(scaled(10.))
                .text_size(scaled(12.5))
                .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(title))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        // In a narrow panel the lines go under the picture.
                        .flex_wrap()
                        .gap(scaled(12.))
                        .children(self.review_picture(p, &base, draft, cx))
                        .child(
                            div()
                                .debug_selector(|| format!("attachment-lines-{p}"))
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w(scaled(210.))
                                .gap(scaled(3.))
                                .children(self.review_lines(&base, (at, draft), model)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap_x(scaled(16.))
                        .gap_y(scaled(6.))
                        .when(draft.sending, |d| d.opacity(t.fade(0.5)))
                        .children(self.review_toggles(p, &base, draft, cx)),
                )
                .child(
                    div()
                        .key_context("AttachmentCaption")
                        .relative()
                        .child(field_border(&draft.caption, t))
                        .min_h(scaled(30.))
                        .py(spaced(4.))
                        .px(scaled(8.))
                        .flex()
                        .items_center()
                        .rounded(RADIUS_CONTROL)
                        .bg(t.background)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .child(Textarea::new(&draft.caption)),
                        ),
                )
                .child(buttons)
                .into_any_element(),
        )
    }

    /// The prepared item as it plays, for one that moves (D750).
    fn review_scene(&self, p: u64, draft: &ReviewDraft) -> Option<Scene> {
        let Stage::Ready(review) = &draft.stage else {
            return None;
        };
        let at = self.messages_at(self.panel_numbered(p)?)?;
        let source = Source::Attachment(at.account, at.room, review.item);
        let mut facts = UNSAID;
        facts.learned = Some(review.animated);
        review
            .animated
            .then(|| Scene::of(&self.motions, source, facts, Spot::Review(p)))
    }

    /// The picture of what would be uploaded, when it is one kyubi decodes.
    fn review_picture(
        &self,
        p: u64,
        base: &str,
        draft: &ReviewDraft,
        cx: &gpui::App,
    ) -> Option<AnyElement> {
        let picture = Rc::clone(draft.picture.as_ref()?);
        let (width, height) = preview_size(None, Some(picture.dimensions()), PICTURE_MOST);
        let scene = self.review_scene(p, draft);
        let button = scene.as_ref().and_then(|scene| {
            let play = Box::new(actions::PlayPicture);
            let caption = draft.caption.read(cx).focus_handle(cx);
            self.play_button(base, scene, (width, height), play, vec![caption])
        });
        let cut = Cut::Rounded(RADIUS_CONTROL);
        let drawn = match scene {
            Some(scene) => moving(picture, scene, cut, Made::Later)
                .size_full()
                .into_any_element(),
            None => pictured_later(picture, cut).size_full().into_any_element(),
        };
        Some(
            div()
                .id(SharedString::from(format!("{base}.picture")))
                .debug_selector(|| "attachment-picture".to_owned())
                .role(Role::Image)
                .aria_label("The picture as it is sent")
                .accessibility_id(format!("{base}.picture"))
                .flex_none()
                .w(scaled(width))
                .h(scaled(height))
                .child(drawn)
                .children(button)
                .into_any_element(),
        )
    }

    /// What the dialog says of the item: who sends it, under which names,
    /// what it is, what was found in it and what `Send` does.
    fn review_lines(
        &self,
        base: &str,
        (at, draft): (MessagesAt, &ReviewDraft),
        model: &AccountModel,
    ) -> Vec<AnyElement> {
        let t = &self.tokens;
        let line = |id: &str, text: Text| {
            div()
                .id(SharedString::from(format!("{base}.{id}")))
                .debug_selector(|| format!("attachment-line-{id}"))
                .role(Role::Paragraph)
                .aria_label(text.label)
                .accessibility_id(format!("{base}.{id}"))
                .child(crate::emoji::text(text.drawn))
        };
        let quiet = |id: &str, text: String| {
            line(id, text.into())
                .text_color(t.text_muted)
                .into_any_element()
        };
        let sent_as = Text::new(|reader| format!("Sent as {}", model.name(reader)));
        let account = div()
            .id(SharedString::from(format!("{base}.account")))
            .role(Role::Paragraph)
            .aria_label(sent_as.label)
            .accessibility_id(format!("{base}.account"))
            .child(id_wrap(
                &sent_as.drawn,
                model.drawn_id().as_slice(),
                "attachment-account",
            ));
        let mut lines = if draft.rooms.is_empty() {
            vec![account.into_any_element()]
        } else {
            let names: Vec<&str> = draft.rooms.iter().map(|room| room.name.as_str()).collect();
            vec![
                line("account", self.rooms_summary(&draft.rooms)).into_any_element(),
                quiet("rooms", names.join(", ")),
            ]
        };
        if let Some(whose) = self.review_reply(at, draft) {
            let said = Text::new(|reader| format!("As a reply to {}", whose.text(reader)));
            let id = format!("{base}.reply");
            lines.push(
                div()
                    .id(SharedString::from(id.clone()))
                    .role(Role::Paragraph)
                    .aria_label(said.label)
                    .accessibility_id(id)
                    .debug_selector(|| "attachment-reply".to_owned())
                    .child(id_wrap(
                        &said.drawn,
                        whose.id().as_slice(),
                        "attachment-reply-to",
                    ))
                    .into_any_element(),
            );
        }
        let status = match &draft.stage {
            Stage::Preparing => "Processing the file…".to_owned(),
            Stage::Failed(e) => format!("Nothing can be sent: {e}"),
            Stage::Same(same) => {
                lines.push(line("name", name_line(draft.sent_name()).into()).into_any_element());
                lines.push(quiet("type", what_it_is_said_to_be(&same.review.file)));
                lines.push(quiet("same_note", SAME.to_owned()));
                same_status(draft, same).to_owned()
            }
            Stage::Ready(review) => {
                // The event's `body` is the caption, or this name when there
                // is none, so the dialog shows nothing else of either.
                lines.push(line("name", name_line(draft.sent_name()).into()).into_any_element());
                if let Some(note) = draft.name_note() {
                    lines.push(quiet("name_note", note.to_owned()));
                }
                lines.push(quiet("type", what_it_is(review)));
                if let Some(note) = not_pictured(review) {
                    lines.push(quiet("picture_note", note.to_owned()));
                }
                for (id, note) in of_svg(review).into_iter().flatten() {
                    lines.push(quiet(id, note.to_owned()));
                }
                for (at, finding) in review.findings.iter().enumerate() {
                    let found = found_line(review, finding.kind);
                    lines.push(
                        div()
                            .id(SharedString::from(format!("{base}.finding_{at}")))
                            .role(Role::ListItem)
                            .aria_label(found.clone())
                            .accessibility_id(format!("{base}.finding_{at}"))
                            .child(found)
                            .into_any_element(),
                    );
                }
                review_status(draft, review)
            }
        };
        lines.push(
            line("status", status.into())
                .pt(spaced(3.))
                .into_any_element(),
        );
        lines
    }

    /// The dialog's choices: as boxes to tick original quality for a picture
    /// and the confirmation where there is something to confirm, and how the
    /// file is named.
    fn review_toggles(
        &self,
        p: u64,
        base: &str,
        draft: &ReviewDraft,
        cx: &gpui::App,
    ) -> Vec<AnyElement> {
        let caption = draft.handle_of(Control::Caption, cx);
        let bell = self.review_bell(p);
        let boxes = draft.boxes().chain(bell.map(|_| Control::Bell));
        let toggles = boxes.filter_map(|control| {
            let (id, label, on, action): (_, _, _, Box<dyn Action>) = match control {
                Control::OriginalQuality => (
                    "original_quality",
                    "Original quality",
                    draft.original_quality,
                    Box::new(actions::ToggleOriginalQuality),
                ),
                Control::Confirm => (
                    "confirm",
                    "Send it with what was found",
                    draft.confirmed,
                    Box::new(actions::ConfirmFindings),
                ),
                Control::Bell => (
                    "bell",
                    "Notify the person it replies to",
                    bell == Some(true),
                    Box::new(actions::ToggleReplyBell),
                ),
                _ => return None,
            };
            let id = (p, format!("{base}.{id}"));
            let keys = draft.handle_of(control, cx);
            let toggle = self.review_toggle(id, label, on, action, (&caption, &keys));
            Some(self.review_control(toggle, &keys))
        });
        let names = self.review_names(p, base, draft, cx);
        toggles.chain([names]).collect()
    }

    /// The ways to name the file, one of which is chosen.
    fn review_names(&self, p: u64, base: &str, draft: &ReviewDraft, cx: &gpui::App) -> AnyElement {
        let t = &self.tokens;
        let caption = draft.handle_of(Control::Caption, cx);
        let ways = draft.names().map(|(naming, label)| {
            let id = format!("{base}.name.{}", naming_word(naming));
            let chosen = naming == draft.naming;
            let keys = draft.handle_of(Control::Name(naming), cx);
            let tip = self.badge_tip_in(
                Words::OnButton(label.into()),
                vec![caption.clone()],
                move |_| vec![naming_action(naming)],
            );
            let way = div()
                .id(SharedString::from(id.clone()))
                .role(Role::RadioButton)
                .aria_label(label)
                .aria_toggled(chosen.into())
                .pressable(id, press_on(p, &keys, naming_action(naming)))
                .key_tipped(tip)
                .cursor_pointer()
                .px(scaled(7.))
                .py(scaled(2.))
                .rounded(RADIUS_CONTROL)
                .text_color(if chosen { t.text } else { t.text_muted })
                .when(chosen, |d| d.bg(t.selection))
                .when(!chosen, |d| d.hover(|d| d.bg(t.hover)))
                .child(label);
            self.review_control(way, &keys)
        });
        div()
            .id(SharedString::from(format!("{base}.names")))
            .role(Role::RadioGroup)
            .aria_label("File name")
            .accessibility_id(format!("{base}.names"))
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(scaled(3.))
            .child(div().pr(scaled(4.)).child("File name"))
            .children(ways)
            .into_any_element()
    }

    /// `control`, which `keys` gives the keys: `tab` stops at it, and it has
    /// the focus ring while they are on it. A press of the mouse leaves them
    /// where they are.
    fn review_control(&self, control: Stateful<Div>, keys: &FocusHandle) -> AnyElement {
        control
            .key_context("AttachmentControl")
            .track_focus(keys)
            .on_mouse_down(MouseButton::Left, keep_focus)
            .relative()
            .child(ring_around(keys, self.tokens.focus_ring))
            .into_any_element()
    }

    /// One of the dialog's choices, which `keys` gives the keys. They stay
    /// on it when `space` presses it.
    fn review_toggle(
        &self,
        (p, id): (u64, String),
        label: &'static str,
        on: bool,
        action: Box<dyn Action>,
        (caption, keys): (&FocusHandle, &FocusHandle),
    ) -> Stateful<Div> {
        let named = action.boxed_clone();
        let press = press_on(p, keys, action);
        let tip = self.badge_tip_in(
            Words::OnButton(label.into()),
            vec![caption.clone()],
            move |_| vec![named.boxed_clone()],
        );
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::CheckBox)
            .aria_label(label)
            .aria_toggled(on.into())
            .pressable(id, press)
            .key_tipped(tip)
            .cursor_pointer()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .child(self.tick_mark(on))
            .child(label)
    }

    /// The panel's review dialog, for its snapshot.
    pub(super) fn review_snap(&self, p: u64, cx: &gpui::App) -> Option<ReviewSnap> {
        let draft = self.review_dialogs.dialogs.get(&p)?;
        let caption_chars = draft.caption.read(cx).value().chars().count();
        let mut snap = ReviewSnap {
            stage: "preparing",
            done: None,
            findings: Vec::new(),
            parse_ok: false,
            confirmed: draft.confirmed,
            naming: naming_word(draft.naming),
            original_quality: draft.original_quality,
            sending: draft.sending,
            name: None,
            mime_type: None,
            len: None,
            dimensions: None,
            animated: false,
            pictured: draft.picture.is_some(),
            caption_chars,
            replies: self
                .messages_in(p)
                .is_some_and(|at| self.review_reply(at, draft).is_some()),
        };
        match &draft.stage {
            Stage::Preparing => {}
            Stage::Failed(_) => snap.stage = "failed",
            Stage::Same(same) => {
                let file = &same.review.file;
                snap.stage = if same.fetching.is_some() {
                    "fetching"
                } else {
                    "same"
                };
                snap.len = file.len().and_then(|len| usize::try_from(len).ok());
                snap.name = (draft.naming == NameMode::Neutral)
                    .then(|| draft.sent_name())
                    .flatten();
            }
            Stage::Ready(review) => {
                snap.stage = "ready";
                snap.done = Some(done_word(review.done));
                snap.findings = review.findings.iter().map(|f| kind_word(f.kind)).collect();
                snap.parse_ok = review.parse_ok;
                snap.mime_type = Some(review.mime_type);
                snap.len = Some(review.len);
                snap.dimensions = review.dimensions;
                snap.animated = review.animated;
                // The neutral name only: an original one is the user's, and a
                // hash says which file it is.
                snap.name = (draft.naming == NameMode::Neutral)
                    .then(|| review.sent_name(NameMode::Neutral))
                    .flatten();
            }
        }
        Some(snap)
    }
}

/// What would be uploaded: its MIME type, a picture's dimensions and the
/// size.
fn what_it_is(review: &Review) -> String {
    let size = in_words(u64::try_from(review.len).unwrap_or(u64::MAX));
    match review.dimensions {
        Some((width, height)) => {
            format!("{}, {width} × {height} pixels, {size}", review.mime_type)
        }
        None => format!("{}, {size}", review.mime_type),
    }
}

/// What the dialog says of a file that is forwarded as it is.
const SAME: &str = "The same file and key as in the message it comes from: whoever is in both \
                    rooms can tell";

/// The line that names the file, as `name`.
fn name_line(name: Option<String>) -> String {
    name.map_or_else(
        || "The system gave no random name. Choose another.".to_owned(),
        |name| format!("Sent as the file {name}"),
    )
}

/// The type, the sides and the size of a file nobody looked at, as the message
/// it comes from gives them.
fn what_it_is_said_to_be(file: &SameFile) -> String {
    let mut said = vec![
        file.mime_type()
            .unwrap_or("a file of no stated type")
            .to_owned(),
    ];
    if let Some((width, height)) = file.sides() {
        said.push(format!("{width} × {height} pixels"));
    }
    said.extend(file.len().map(in_words));
    format!("{}, as its sender says", said.join(", "))
}

/// What the dialog says `Send` does with a file that is forwarded as it is.
fn same_status(draft: &ReviewDraft, same: &Same) -> &'static str {
    if same.fetching.is_some() {
        "Fetching the file for a new copy…"
    } else if draft.sending {
        "Being sent as shown"
    } else if draft.sent_name().is_none() {
        "Choose another way to name the file to send it"
    } else {
        "Ready to send: not downloaded, and not checked for metadata"
    }
}

/// What of a picture the dialog does not show: one over the preview's bounds.
const fn not_pictured(review: &Review) -> Option<&'static str> {
    if review.dimensions.is_none() {
        None
    } else if review.picture.is_none() {
        Some("Too large to be shown here")
    } else {
        None
    }
}

/// What the dialog says of an SVG: what it is sent as, and whether its picture
/// may leave something out (D1375). Each with the name of its line.
const fn of_svg(review: &Review) -> [Option<(&'static str, &'static str)>; 2] {
    let Some(svg) = review.svg else {
        return [None, None];
    };
    let goes = match svg.goes {
        SvgGoes::Picture => "A picture of your SVG is sent, which every app can show",
        SvgGoes::Itself => {
            "The SVG itself is sent, with a small picture for apps that can't show it. \
             Whoever opens it may find parts that the picture hides"
        }
        SvgGoes::File => {
            "This SVG could not be drawn, so it is sent as a file without a picture. \
             Whoever opens it may find parts that are hidden"
        }
    };
    let missing = if svg.missing_text {
        Some(("svg_text", "Some text may be missing from the picture"))
    } else {
        None
    };
    [Some(("svg", goes)), missing]
}

/// What the dialog says was done and will happen on `Send`.
fn review_status(draft: &ReviewDraft, review: &Review) -> String {
    let said = if !review.parse_ok {
        "The file could not be read, so nothing will be sent"
    } else if draft.sending {
        "Being sent as shown"
    } else if refused(review) {
        "Metadata was found and privacy.attachments.unstrippable refuses it: nothing will be sent"
    } else if review.sent_name(draft.naming).is_none() {
        "Choose another way to name the file to send it"
    } else if !review.findings.is_empty() {
        if draft.confirmed {
            "You confirmed sending what was found"
        } else {
            "Confirm what was found to send it"
        }
    } else {
        match review.done {
            Done::ReEncoded => "Ready to send: a new copy without the file's metadata",
            Done::Processed => "Ready to send: the file's metadata was removed",
            Done::AsIs | Done::Ask | Done::Refused => "Ready to send: no metadata was found",
        }
    };
    said.to_owned()
}

/// What a panel's open review dialog holds, without the file's name or the
/// caption: the snapshot of the timeline or the thread gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewSnap {
    /// `preparing`, `ready` or `failed`; of a file that is forwarded as it
    /// is, `same`, or `fetching` while it is fetched for a new copy.
    pub stage: &'static str,
    /// What the processing step did: `stripped`, `re_encoded`, `as_is`,
    /// `ask` or `refused`.
    pub done: Option<&'static str>,
    /// The kinds of thing found, in order.
    pub findings: Vec<&'static str>,
    /// Whether the parse of what would be uploaded succeeded.
    pub parse_ok: bool,
    /// Whether the user confirmed every finding.
    pub confirmed: bool,
    /// How the file is named: `neutral`, `random`, `hash` or `original`.
    pub naming: &'static str,
    /// Whether original quality is asked for.
    pub original_quality: bool,
    /// Whether a send waits for the actor's answer.
    pub sending: bool,
    /// The name the item is sent under, while it is the neutral one.
    pub name: Option<String>,
    /// The MIME type the upload declares.
    pub mime_type: Option<&'static str>,
    /// The size of what would be uploaded.
    pub len: Option<usize>,
    /// The width and height the upload declares, of a picture.
    pub dimensions: Option<(u32, u32)>,
    /// Whether the picture to upload has more than one frame.
    pub animated: bool,
    /// Whether the dialog shows a picture of what would be uploaded.
    pub pictured: bool,
    /// How many characters the caption holds.
    pub caption_chars: usize,
    /// Whether it goes as the answer to the message the composer replies to.
    pub replies: bool,
}

#[cfg(test)]
impl ReviewDialogs {
    /// The panels this keeps state for, by what it keeps, for the
    /// workspace walk's check that each names a live panel.
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![(
            "ReviewDialogs.dialogs",
            self.dialogs.keys().copied().collect(),
        )]
    }
}
