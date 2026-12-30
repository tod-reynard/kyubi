// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The pre-send review panel of a timeline panel's attachment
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
//! composer, and a file dropped on the timeline open the same dialog
//! (`pasted.rs`).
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
//! - `ctrl-enter` sends (`attachment_review::Send`), and `enter` starts a
//!   new line;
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
//!   is no finding on the screen to confirm.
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
    Action, AnyElement, AppContext as _, Context, Entity, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement as _, ParentElement as _, PathPromptOptions, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
};
use gpui_base::input::{InputAccessibility, Textarea, TextareaState};
use image::RgbaImage;
use kyubi_core::attachment::{FindingKind, NameMode, Unstrippable};
use kyubi_core::layout::PanelId;
use kyubi_matrix::account::actor::{AccountHandle, Command};
use kyubi_matrix::account::attachments::{Attachment, Done, PrepareError, Review, ReviewedFile};
use kyubi_matrix::account::rows::RoomKey;

use super::badges::Badged as _;
use super::broadcast::{ForwardRoom, SeveralFile, rooms_text};
use super::key_tip::Words;
use super::motions::{Made, Scene, Source, Spot, UNSAID, moving};
use super::navigator_view::id_wrap;
use super::previews::in_words;
use super::saved_layouts::PanelAt;
use super::send_as::PendingSend;
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::timeline_view::click_all;
use super::{PanelKind, Workspace};
use crate::a11y::Pressable as _;
use crate::accounts::{AccountModel, Text};
use crate::device_px::preview_size;
use crate::picture::{Cut, Picture, pictured_later};
use crate::theme::{MARK, OUTLINE, RADIUS_CONTROL, RADIUS_SMALL, scaled, spaced};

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
            /// Play the animated image under review, or pause it.
            PlayPicture,
            /// Confirm every kind of thing found in the attachment, or take
            /// the confirmation back.
            ConfirmFindings,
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
    PlayPicture,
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
}

/// One timeline panel's attachment under review.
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
        FindingKind::Unknown => "parts Kyubi cannot read",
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
    /// The ways the file can be named: its own name only where it has one.
    fn names(&self) -> impl Iterator<Item = (NameMode, &'static str)> + '_ {
        NAMES
            .into_iter()
            .filter(|(naming, _)| *naming != NameMode::Original || !self.name.is_empty())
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

    /// The handle of the prepared item, if there is one.
    const fn item(&self) -> Option<u64> {
        match &self.stage {
            Stage::Ready(review) => Some(review.item),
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
            Stage::Preparing | Stage::Failed(_) => None,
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
        if let Stage::Ready(review) = &self.stage {
            let _sent = self
                .handle
                .command(Command::DiscardAttachment { item: review.item });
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
            Stage::Preparing | Stage::Failed(_) => None,
        }
    }

    /// Whether a send of the item as it stands could go out.
    fn sendable(&self) -> bool {
        matches!(&self.stage, Stage::Ready(review)
            if !self.sending
                && review.parse_ok
                && !refused(review)
                && review.sent_name(self.naming).is_some()
                && (review.findings.is_empty() || self.confirmed))
    }
}

impl Workspace {
    /// `composer::Attach` in timeline panel `panel`: the file `path` names,
    /// or the one the platform's file dialog gives.
    pub(super) fn attach(
        &mut self,
        panel: PanelId,
        path: Option<String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !matches!(self.panel_kind(panel), PanelKind::Timeline(..)) {
            return;
        }
        if self.refuse_read_only(panel, cx) {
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

    /// Opens the review dialog in timeline panel `panel` for a file, in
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
        let Some(id) = self.layout.panels().into_iter().find(|p| p.raw() == panel) else {
            return;
        };
        let PanelKind::Timeline(account, _) = self.panel_kind(id) else {
            return;
        };
        let Some(account) = self.accounts.get(account).map(|m| Arc::clone(&m.handle)) else {
            return;
        };
        if self
            .review_dialogs
            .dialogs
            .get(&panel)
            .is_some_and(|draft| draft.sending)
        {
            self.say_attaching("The file before this one is still being sent", cx);
            return;
        }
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
                        format!("kyubi.panel.timeline.{panel}.attachment.caption").into(),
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
                wants_keys: true,
                asked: None,
                run: 0,
                stage: Stage::Preparing,
                rooms: Vec::new(),
                caption,
            },
        );
        if free {
            self.sync_focus(window, cx);
        }
        self.prepare_review(panel, window, cx);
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
        let Some(id) = self.layout.panels().into_iter().find(|p| p.raw() == panel) else {
            return;
        };
        let PanelKind::Timeline(_, room) = self.panel_kind(id) else {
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
            room,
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
        self.data_revision += 1;
        cx.notify();
    }

    /// Closes the panel's dialog and tells the actor to forget its item. A
    /// send of it that waits for the user's confirmation goes with it.
    fn drop_review(&mut self, panel: u64) {
        let Some(draft) = self.review_dialogs.dialogs.remove(&panel) else {
            return;
        };
        if let Some(ui) = self.timeline_ui.get_mut(&panel)
            && matches!(ui.send_confirm, Some(PendingSend::Attachment { item, .. })
                if Some(item) == draft.item())
        {
            ui.send_confirm = None;
        }
        if let Some(item) = draft.item() {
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
        // What is on its way is what the dialog showed when it was sent.
        if draft.sending && step != ReviewStep::Cancel {
            return;
        }
        // A press on a button leaves the keys with the caption, where the
        // dialog's other keys are.
        if step != ReviewStep::Cancel {
            let caption = draft.caption.read(cx).focus_handle(cx);
            window.focus(&caption, cx);
        }
        match step {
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
            ReviewStep::PlayPicture => {
                let scene = self
                    .review_dialogs
                    .dialogs
                    .get(&raw)
                    .and_then(|draft| self.review_scene(raw, draft));
                let done = scene.map_or(Err("Refused: there is no picture"), |s| s.press());
                self.status = done.err().map(Into::into);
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

    /// Sends the panel's attachment as the dialog shows it, through the
    /// send-as check (`send_as.rs`). Only an item the step processed
    /// whose parse succeeded goes: a failed parse has nothing to confirm
    /// (Q141), so the dialog keeps it and says so.
    fn send_review(&mut self, panel: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(id) = self.layout.panels().into_iter().find(|p| p.raw() == panel) else {
            return;
        };
        let PanelKind::Timeline(account, room) = self.panel_kind(id) else {
            return;
        };
        let Some(draft) = self.review_dialogs.dialogs.get_mut(&panel) else {
            return;
        };
        let Stage::Ready(review) = &draft.stage else {
            return;
        };
        if draft.sending || !review.parse_ok {
            return;
        }
        if review.sent_name(draft.naming).is_none() {
            self.say_attaching(NO_NAME, cx);
            return;
        }
        let confirmed = if draft.confirmed {
            review.findings.iter().map(|f| f.id).collect()
        } else {
            Vec::new()
        };
        let pending = PendingSend::Attachment {
            item: review.item,
            caption: draft.caption(cx),
            name: draft.naming,
            confirmed,
        };
        draft.set_sending(true, cx);
        self.dispatch_send(panel, account, room, pending, false, window, cx);
        self.data_revision += 1;
        cx.notify();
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
    /// or says why it cannot go yet. The dialog
    /// stays until the sending begins.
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
            Stage::Preparing => "Refused: the file is still being processed",
            Stage::Ready(review) if draft.sendable() => {
                let file = SeveralFile {
                    file: ReviewedFile {
                        item: review.reviewed.clone(),
                        name: draft.naming,
                        confirmed: if draft.confirmed {
                            review.findings.iter().map(|f| f.id).collect()
                        } else {
                            Vec::new()
                        },
                    },
                    handle: review.item,
                    name: match draft.naming {
                        // Each room's upload draws its own.
                        NameMode::Random => "A random name, another in each room".to_owned(),
                        _ => review.sent_name(draft.naming).unwrap_or_default(),
                    },
                    is: what_it_is(review),
                    holds: review.findings.iter().map(|f| kind_named(f.kind)).collect(),
                    picture: draft.picture.clone(),
                };
                let caption = draft.caption(cx).unwrap_or_default();
                let rooms: Vec<_> = draft.rooms.iter().map(|room| room.target).collect();
                let rooms = (!rooms.is_empty()).then_some(rooms);
                let item = review.item;
                // No picker covers the dialog while the rooms are read, so it
                // is held as it is, like one that goes to its own room.
                if rooms.is_some() {
                    self.hold_review(panel.raw(), cx);
                }
                self.open_file_broadcast(panel, file, caption, rooms, window, cx);
                if !self.broadcasts.forwards_file(panel.raw(), item) {
                    self.review_sent(panel.raw(), item, false, cx);
                }
                return;
            }
            Stage::Ready(review) if review.sent_name(draft.naming).is_none() => NO_NAME,
            Stage::Ready(review) if review.parse_ok && !refused(review) => {
                "Refused: confirm what was found in the file first"
            }
            Stage::Ready(_) | Stage::Failed(_) => "Refused: the file cannot be sent",
        };
        self.say_attaching(why, cx);
    }

    /// Lets nothing in the panel's dialog change while its attachment is on
    /// its way.
    fn hold_review(&mut self, panel: u64, cx: &mut gpui::App) {
        if let Some(draft) = self.review_dialogs.dialogs.get_mut(&panel) {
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
        if self
            .review_dialogs
            .dialogs
            .get(&panel)
            .is_some_and(|draft| draft.item() == Some(item))
        {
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

    /// Drops the dialogs of panels that are gone, and their items. `live` lists the open
    /// panels' raw IDs.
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
            Stage::Ready(review) => review.sent_name(draft.naming),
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
        let base = format!("kyubi.panel.timeline.{p}.attachment");
        let caption = draft.caption.read(cx).focus_handle(cx);
        let title = "Review the attachment before it is sent";
        let several = self
            .panel_numbered(p)
            .is_some_and(|panel| draft.rooms.is_empty() && self.offers_rooms(panel))
            .then(|| {
                self.text_button_in(
                    p,
                    vec![caption.clone()],
                    format!("{base}.several"),
                    "Send to several rooms\u{2026}",
                    false,
                    vec![Box::new(actions::SendToRooms)],
                )
            });
        let buttons = div()
            .flex()
            .flex_row()
            .justify_end()
            .gap(scaled(8.))
            .child(self.text_button_in(
                p,
                vec![caption.clone()],
                format!("{base}.cancel"),
                "Cancel",
                false,
                vec![Box::new(actions::Cancel)],
            ))
            .children(several)
            .child(self.text_button_in(
                p,
                vec![caption.clone()],
                format!("{base}.send"),
                match draft.rooms.len() {
                    0 => "Send".to_owned(),
                    n => format!("Send to {}", rooms_text(n)),
                },
                draft.sendable(),
                vec![Box::new(actions::Send)],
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
                                .children(self.review_lines(&base, draft, model)),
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
                        .children(self.review_toggles(p, &base, draft, &caption)),
                )
                .child(
                    div()
                        .key_context("AttachmentCaption")
                        .min_h(scaled(30.))
                        .py(spaced(4.))
                        .px(scaled(8.))
                        .flex()
                        .items_center()
                        .rounded(RADIUS_CONTROL)
                        .border(OUTLINE)
                        .border_color(t.divider)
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
        draft: &ReviewDraft,
        model: &AccountModel,
    ) -> Vec<AnyElement> {
        let t = &self.tokens;
        let line = |id: &str, text: Text| {
            div()
                .id(SharedString::from(format!("{base}.{id}")))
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
        let status = match &draft.stage {
            Stage::Preparing => "Processing the file…".to_owned(),
            Stage::Failed(e) => format!("Nothing can be sent: {e}"),
            Stage::Ready(review) => {
                // The event's `body` is the caption, or this name when there
                // is none, so the dialog shows nothing else of either.
                let name = review.sent_name(draft.naming).map_or_else(
                    || "The system gave no random name. Choose another.".to_owned(),
                    |name| format!("Sent as the file {name}"),
                );
                lines.push(line("name", name.into()).into_any_element());
                if let Some(note) = draft.name_note() {
                    lines.push(quiet("name_note", note.to_owned()));
                }
                lines.push(quiet("type", what_it_is(review)));
                if let Some(note) = not_pictured(review) {
                    lines.push(quiet("picture_note", note.to_owned()));
                }
                for (at, finding) in review.findings.iter().enumerate() {
                    let found = format!("Found: {}", kind_named(finding.kind));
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

    /// The dialog's choices: how the file is named, and as boxes to tick
    /// original quality for a picture and the confirmation where there is
    /// something to confirm.
    fn review_toggles(
        &self,
        p: u64,
        base: &str,
        draft: &ReviewDraft,
        caption: &FocusHandle,
    ) -> Vec<AnyElement> {
        let mut toggles = Vec::new();
        let other = matches!(&draft.stage, Stage::Ready(review) if review.dimensions.is_none());
        let toggle = |id: &str, label, on, action| {
            self.review_toggle((p, format!("{base}.{id}")), label, on, action, caption)
        };
        if !other {
            toggles.push(toggle(
                "original_quality",
                "Original quality",
                draft.original_quality,
                Box::new(actions::ToggleOriginalQuality),
            ));
        }
        if draft.asks() {
            toggles.push(toggle(
                "confirm",
                "Send it with what was found",
                draft.confirmed,
                Box::new(actions::ConfirmFindings),
            ));
        }
        toggles.push(self.review_names(p, base, draft, caption));
        toggles
    }

    /// The ways to name the file, one of which is chosen.
    fn review_names(
        &self,
        p: u64,
        base: &str,
        draft: &ReviewDraft,
        caption: &FocusHandle,
    ) -> AnyElement {
        let t = &self.tokens;
        let ways = draft.names().map(|(naming, label)| {
            let id = format!("{base}.name.{}", naming_word(naming));
            let chosen = naming == draft.naming;
            let tip = self.key_tip_in(
                Words::OnButton(label.into()),
                vec![caption.clone()],
                move |_| vec![naming_action(naming)],
            );
            div()
                .id(SharedString::from(id.clone()))
                .role(Role::RadioButton)
                .aria_label(label)
                .aria_toggled(chosen.into())
                .pressable(id, click_all(p, vec![naming_action(naming)]))
                .tooltip(tip)
                .cursor_pointer()
                .px(scaled(7.))
                .py(scaled(2.))
                .rounded(RADIUS_CONTROL)
                .text_color(if chosen { t.text } else { t.text_muted })
                .when(chosen, |d| d.bg(t.selection))
                .when(!chosen, |d| d.hover(|d| d.bg(t.hover)))
                .child(label)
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

    /// One of the dialog's boxes to tick.
    fn review_toggle(
        &self,
        (p, id): (u64, String),
        label: &'static str,
        on: bool,
        action: Box<dyn Action>,
        caption: &FocusHandle,
    ) -> AnyElement {
        let t = &self.tokens;
        let named = action.boxed_clone();
        let tip = self.badge_tip_in(
            Words::OnButton(label.into()),
            vec![caption.clone()],
            move |_| vec![named.boxed_clone()],
        );
        let mark = div()
            .flex_none()
            .size(scaled(14.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(RADIUS_SMALL)
            .border(MARK)
            .border_color(if on { t.accent } else { t.border })
            .when(on, |d| {
                d.child(
                    div()
                        .size(scaled(8.))
                        .rounded(crate::theme::shape::Corner::Small(1.5))
                        .bg(t.accent),
                )
            });
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::CheckBox)
            .aria_label(label)
            .aria_toggled(on.into())
            .pressable(id, click_all(p, vec![action]))
            .key_tipped(tip)
            .cursor_pointer()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .child(mark)
            .child(label)
            .into_any_element()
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
        };
        match &draft.stage {
            Stage::Preparing => {}
            Stage::Failed(_) => snap.stage = "failed",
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
/// caption: the timeline's snapshot gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewSnap {
    /// `preparing`, `ready` or `failed`.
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
