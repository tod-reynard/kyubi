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
//! The dialog opens under the panel's rows with a caption field, and shows
//! the account it sends as, the name the item is sent under and the event's
//! `body` and `filename`, each read from the core's `outbound_name` and
//! `body_and_filename` with the same inputs the core's permit takes, so the
//! panel shows what the permit will carry (AT-7); the MIME type and size;
//! what the processing step did; and each kind of thing it found in what
//! would be uploaded. In the caption field:
//!
//! - `ctrl-enter` sends (`attachment_review::Send`);
//! - `escape` drops the item (`Cancel`);
//! - `alt-n` keeps or drops the original name (`ToggleKeepName`);
//! - `alt-q` asks for original quality, which runs the step again
//!   (`ToggleOriginalQuality`);
//! - `alt-c` confirms every finding listed (`ConfirmFindings`), the
//!   explicit confirmation an item that is not clean needs under
//!   `privacy.attachments.unstrippable = ask`.
//!
//! An item whose parse failed has nothing to confirm: no confirmation gets
//! it a permit ([Q141](../../../../docs/open-questions.md#for-the-user),
//! read fail closed), and the dialog says nothing will be sent. An item the
//! step could not process (a still image's re-encode has no core decision
//! yet) says why and sends nothing either.
//!
//! The file's name and the caption are the user's content: the snapshot
//! gives lengths, kinds and flags, and the outbound name only while it is
//! the neutral one.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    AnyElement, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _,
    IntoElement as _, ParentElement as _, PathPromptOptions, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div,
};
use gpui_base::input::{Input, InputAccessibility, InputState};
use kyubi_core::attachment::{FindingKind, body_and_filename, neutral_name, outbound_name};
use kyubi_core::layout::PanelId;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::attachments::{Attachment, Done, PrepareError, Review};

use super::send_as::PendingSend;
use super::status::StatusLine;
use super::{PanelKind, Workspace};
use crate::accounts::{AccountModel, Text};

/// The dialog's actions, bound in its caption field.
pub mod actions {
    gpui::actions!(
        attachment_review,
        [
            /// Send the attachment as the review panel shows it.
            Send,
            /// Drop the attachment without sending it.
            Cancel,
            /// Keep the file's original name, or send it under the neutral
            /// one.
            ToggleKeepName,
            /// Ask for original quality, or drop the request: the file is
            /// processed again.
            ToggleOriginalQuality,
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
    Cancel,
    ToggleKeepName,
    ToggleOriginalQuality,
    ConfirmFindings,
}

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
    /// Its original name.
    name: String,
    /// Whether the original name is kept.
    keep_name: bool,
    /// Whether original quality is asked for.
    original_quality: bool,
    /// Whether the user set the two toggles: until then each follows the
    /// room's setting as the actor's answer gives it.
    keep_name_set: bool,
    original_quality_set: bool,
    /// Whether the user confirmed every finding listed.
    confirmed: bool,
    /// Whether a send waits for the actor's answer.
    sending: bool,
    /// Bumped each time the step is asked to run, so an answer to an
    /// earlier run is dropped.
    run: u64,
    stage: Stage,
    pub(super) caption: Entity<InputState>,
}

/// The open review dialogs, by `PanelId`.
#[derive(Default)]
pub(super) struct ReviewDialogs {
    pub(super) dialogs: HashMap<u64, ReviewDraft>,
}

/// The word a finding's kind is shown and snapshotted as.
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

/// What the processing step did, as shown and snapshotted.
const fn done_word(done: Done) -> &'static str {
    match done {
        Done::Processed => "stripped",
        Done::AsIs => "as_is",
        Done::Ask => "ask",
        Done::Refused => "refused",
    }
}

impl ReviewDraft {
    /// The caption as the core takes it: none when the field is empty.
    fn caption(&self, cx: &gpui::App) -> Option<String> {
        let text = self.caption.read(cx).value().to_string();
        (!text.is_empty()).then_some(text)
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
        let panel = panel.raw();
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
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _opened = this.update_in(cx, |_, window, cx| {
                Self::attach_path(panel, path, window, cx);
            });
        })
        .detach();
    }

    /// Reads the file at `path` off the UI thread and opens the review
    /// dialog with it. The path is never shown, logged or sent; its last
    /// component is the original name, sent only when the user keeps it.
    fn attach_path(panel: u64, path: PathBuf, window: &mut Window, cx: &mut Context<'_, Self>) {
        let read = cx.background_spawn(async move {
            let name = path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            std::fs::read(&path).map(|bytes| (bytes, name))
        });
        cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            let _opened = this.update_in(cx, |this, window, cx| {
                if let Ok((bytes, name)) = read {
                    this.open_review(panel, bytes, name, window, cx);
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
    /// place of one already open there, and runs the processing step.
    pub(super) fn open_review(
        &mut self,
        panel: u64,
        bytes: Vec<u8>,
        name: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.drop_review(panel);
        let caption = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput))
                    .with_label(Some("Caption".into()))
                    .with_accessibility_id(Some(
                        format!("kyubi.panel.timeline.{panel}.attachment.caption").into(),
                    )),
            );
            state
        });
        let handle = caption.read(cx).focus_handle(cx);
        self.review_dialogs.dialogs.insert(
            panel,
            ReviewDraft {
                bytes: Arc::new(bytes),
                name,
                keep_name: false,
                original_quality: false,
                keep_name_set: false,
                original_quality_set: false,
                confirmed: false,
                sending: false,
                run: 0,
                stage: Stage::Preparing,
                caption,
            },
        );
        window.focus(&handle, cx);
        self.prepare_review(panel, window, cx);
    }

    /// Asks the panel's account actor to run the processing step on the
    /// dialog's file, with original quality as the dialog says. An answer
    /// for an earlier run, or for a dialog that is gone, is discarded.
    fn prepare_review(&mut self, panel: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(id) = self.layout.panels().into_iter().find(|p| p.raw() == panel) else {
            return;
        };
        let PanelKind::Timeline(account, room) = self.panel_kind(id) else {
            return;
        };
        let Some(handle) = self.accounts.get(account).map(|m| Arc::clone(&m.handle)) else {
            return;
        };
        let Some(draft) = self.review_dialogs.dialogs.get_mut(&panel) else {
            return;
        };
        if let Stage::Ready(review) = &draft.stage {
            let _sent = handle.command(Command::DiscardAttachment { item: review.item });
        }
        draft.run += 1;
        draft.confirmed = false;
        draft.stage = Stage::Preparing;
        let run = draft.run;
        let (done, answer) = kyubi_matrix::account::actor::prepare_reply();
        let command = Command::PrepareAttachment {
            room,
            attachment: Attachment {
                bytes: draft.bytes.as_ref().clone(),
                name: draft.name.clone(),
            },
            original_quality: draft.original_quality_set.then_some(draft.original_quality),
            done,
        };
        if handle.command(command).is_err() {
            draft.stage = Stage::Failed(PrepareError::Gone);
        }
        self.data_revision += 1;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await.unwrap_or(Err(PrepareError::Gone));
            let _updated = this.update_in(cx, |this, _window, cx| {
                this.prepared(panel, run, account, answer, cx);
            });
        })
        .detach();
    }

    /// Carries out the actor's answer to run `run` of the panel's dialog.
    fn prepared(
        &mut self,
        panel: u64,
        run: u64,
        account: usize,
        answer: Result<Review, PrepareError>,
        cx: &mut Context<'_, Self>,
    ) {
        let current = self
            .review_dialogs
            .dialogs
            .get_mut(&panel)
            .filter(|d| d.run == run);
        match (current, answer) {
            (Some(draft), answer) => {
                draft.stage = match answer {
                    Ok(review) => {
                        // The toggles the user has not set show the room's
                        // `privacy.attachments.original_quality` and
                        // `.keep_filenames`, as the step ran under them.
                        if !draft.original_quality_set {
                            draft.original_quality = review.original_quality;
                        }
                        if !draft.keep_name_set {
                            draft.keep_name = review.room.keep_filenames;
                        }
                        Stage::Ready(review)
                    }
                    Err(e) => Stage::Failed(e),
                };
            }
            // A dialog that is gone or ran again: the item is not wanted.
            (None, Ok(review)) => {
                if let Some(model) = self.accounts.get(account) {
                    let _sent = model
                        .handle
                        .command(Command::DiscardAttachment { item: review.item });
                }
            }
            (None, Err(_)) => {}
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Closes the panel's dialog and tells the actor to forget its item.
    fn drop_review(&mut self, panel: u64) {
        let Some(draft) = self.review_dialogs.dialogs.remove(&panel) else {
            return;
        };
        if let Stage::Ready(review) = draft.stage
            && let Some(id) = self.layout.panels().into_iter().find(|p| p.raw() == panel)
            && let PanelKind::Timeline(account, _) = self.panel_kind(id)
            && let Some(model) = self.accounts.get(account)
        {
            let _sent = model
                .handle
                .command(Command::DiscardAttachment { item: review.item });
        }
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
        match step {
            ReviewStep::ToggleKeepName => {
                draft.keep_name = !draft.keep_name;
                draft.keep_name_set = true;
            }
            ReviewStep::ConfirmFindings => draft.confirmed = !draft.confirmed,
            ReviewStep::ToggleOriginalQuality => {
                draft.original_quality = !draft.original_quality;
                draft.original_quality_set = true;
                self.prepare_review(raw, window, cx);
                return;
            }
            ReviewStep::Cancel => {
                self.drop_review(raw);
                let handle = self.handle_for(panel, cx);
                window.focus(&handle, cx);
            }
            ReviewStep::Send => {
                self.send_review(raw, window, cx);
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
        let confirmed = if draft.confirmed {
            review.findings.iter().map(|f| f.id).collect()
        } else {
            Vec::new()
        };
        let pending = PendingSend::Attachment {
            item: review.item,
            caption: draft.caption(cx),
            keep_name: draft.keep_name,
            confirmed,
        };
        draft.sending = true;
        self.dispatch_send(panel, account, room, pending, false, window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// The actor's answer to the panel's attachment send: a queued one
    /// closes the dialog, a refused one keeps it for another try.
    pub(super) fn review_sent(&mut self, panel: u64, queued: bool) {
        if queued {
            // The actor gave the item up when it queued it.
            self.review_dialogs.dialogs.remove(&panel);
        } else if let Some(draft) = self.review_dialogs.dialogs.get_mut(&panel) {
            draft.sending = false;
        }
    }

    /// Forgets the dialogs of panels that are gone. `live` lists the open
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
            // The panel is gone, so its account is not known from it any
            // more; the actor keeps the item until it stops.
            self.review_dialogs.dialogs.remove(&panel);
        }
    }

    /// The names the dialog shows: the name the item is sent under, and
    /// the event's `body` and `filename`, from the core's functions with
    /// the inputs the permit takes (AT-7).
    fn review_names(
        draft: &ReviewDraft,
        review: &Review,
        cx: &gpui::App,
    ) -> (String, String, Option<String>) {
        let caption = draft.caption(cx);
        let name = outbound_name(draft.keep_name, review.sniffed, &draft.name);
        let (body, filename) = body_and_filename(
            caption.as_deref(),
            draft.keep_name,
            review.sniffed,
            &draft.name,
        );
        (name, body, filename)
    }

    /// The name, `body` and `filename` the panel's dialog shows, once the
    /// step has run.
    #[cfg(test)]
    pub(super) fn review_shown(
        &self,
        p: u64,
        cx: &gpui::App,
    ) -> Option<(String, String, Option<String>)> {
        let draft = self.review_dialogs.dialogs.get(&p)?;
        match &draft.stage {
            Stage::Ready(review) => Some(Self::review_names(draft, review, cx)),
            Stage::Preparing | Stage::Failed(_) => None,
        }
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
        let line = |id: &str, text: Text| {
            div()
                .id(SharedString::from(format!("attachment-{p}-{id}")))
                .role(Role::Paragraph)
                .aria_label(text.label)
                .accessibility_id(format!("{base}.{id}"))
                .child(crate::emoji::text(text.drawn))
        };
        let mut lines: Vec<AnyElement> = Vec::new();
        let sent_as = Text::new(|reader| format!("Sent as {}", model.name(reader)));
        lines.push(line("account", sent_as).into_any_element());
        let status = match &draft.stage {
            Stage::Preparing => "Processing the file…".to_owned(),
            Stage::Failed(e) => format!("Nothing can be sent: {e}"),
            Stage::Ready(review) => {
                let (name, body, filename) = Self::review_names(draft, review, cx);
                lines.push(
                    line("name", format!("Sent as the file {name}").into()).into_any_element(),
                );
                lines.push(line("body", format!("body: {body}").into()).into_any_element());
                lines.push(
                    line(
                        "filename",
                        filename
                            .map_or_else(|| "No filename".to_owned(), |f| format!("filename: {f}"))
                            .into(),
                    )
                    .into_any_element(),
                );
                lines.push(
                    line(
                        "type",
                        format!("{}, {} bytes", review.mime_type, review.len).into(),
                    )
                    .into_any_element(),
                );
                for (at, finding) in review.findings.iter().enumerate() {
                    lines.push(
                        div()
                            .id(SharedString::from(format!("attachment-{p}-finding-{at}")))
                            .role(Role::ListItem)
                            .aria_label(SharedString::from(format!(
                                "Found: {}",
                                kind_word(finding.kind)
                            )))
                            .accessibility_id(format!("{base}.finding_{at}"))
                            .child(format!("Found: {}", kind_word(finding.kind)))
                            .into_any_element(),
                    );
                }
                review_status(draft, review)
            }
        };
        let quality = if draft.original_quality {
            "Original quality: metadata removed, pixels kept (alt-q)"
        } else {
            "Re-encoded (alt-q for original quality)"
        };
        let name = if draft.keep_name {
            "The original name is sent (alt-n)"
        } else {
            "A neutral name is sent (alt-n keeps the original)"
        };
        let text = "Review the attachment before it is sent";
        Some(
            div()
                .id(SharedString::from(format!("attachment-dialog-{p}")))
                .role(Role::Dialog)
                .aria_label(text)
                .accessibility_id(base.clone())
                .key_context("AttachmentReview")
                .border_1()
                .border_color(t.divider)
                .p_1()
                .flex()
                .flex_col()
                .gap_1()
                .child(text)
                .children(lines)
                .child(line("status", status.into()))
                .child(div().text_color(t.text_muted).child(quality))
                .child(
                    div()
                        .text_color(t.text_muted)
                        .child(crate::emoji::text(name)),
                )
                .child(
                    div()
                        .key_context("AttachmentCaption")
                        .child(Input::new(&draft.caption)),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .text_color(t.text_muted)
                        .child("ctrl-enter: send")
                        .child("alt-c: confirm what was found")
                        .child("escape: cancel"),
                )
                .into_any_element(),
        )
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
            keep_name: draft.keep_name,
            original_quality: draft.original_quality,
            sending: draft.sending,
            name: None,
            mime_type: None,
            len: None,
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
                // The neutral name only: a kept original is the user's.
                let name = outbound_name(draft.keep_name, review.sniffed, &draft.name);
                snap.name = (name == neutral_name(review.sniffed)).then_some(name);
            }
        }
        Some(snap)
    }
}

/// What the dialog says will happen on `Send`.
fn review_status(draft: &ReviewDraft, review: &Review) -> String {
    if !review.parse_ok {
        return "The file could not be read, so nothing will be sent".to_owned();
    }
    if review.done == Done::Refused {
        return "Metadata was found and privacy.attachments.unstrippable refuses it: nothing will be sent".to_owned();
    }
    if review.findings.is_empty() {
        return "Nothing was found: ready to send".to_owned();
    }
    if draft.confirmed {
        "You confirmed sending what was found".to_owned()
    } else {
        "Confirm what was found (alt-c) to send it".to_owned()
    }
}

/// What a panel's open review dialog holds, without the file's name or the
/// caption: the timeline's snapshot gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewSnap {
    /// `preparing`, `ready` or `failed`.
    pub stage: &'static str,
    /// What the processing step did: `stripped`, `as_is`, `ask` or
    /// `refused`.
    pub done: Option<&'static str>,
    /// The kinds of thing found, in order.
    pub findings: Vec<&'static str>,
    /// Whether the parse of what would be uploaded succeeded.
    pub parse_ok: bool,
    /// Whether the user confirmed every finding.
    pub confirmed: bool,
    /// Whether the original name is kept.
    pub keep_name: bool,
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
