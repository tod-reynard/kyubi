// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The picture in the Manage view
//! ([D1264](../../../../docs/architecture.md#decision-records)).
//!
//! `manage::SetPicture` asks for a file, which the account cleans at once
//! (`kyubi_matrix::account::room_picture`): what is drawn from then on is
//! what would be uploaded. It waits among the view's other changes until they
//! are saved, and nothing leaves this machine before. `manage::TakeOff` on
//! the line takes the picture away.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    AnyElement, AppContext as _, Context, InteractiveElement as _, IntoElement as _,
    ParentElement as _, PathPromptOptions, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div,
};
use image::RgbaImage;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::moderation::ModerationCommand;
use kyubi_matrix::account::room_admin::{EditKind, RoomAdmin};
use kyubi_matrix::account::room_picture::NewPicture;
use kyubi_matrix::account::rows::RoomKey;

use super::Workspace;
use super::manage::{Line, PanelState, Wants, actions};
use super::own_member;
use super::staged::InPlace as _;
use super::status::StatusLine;
use crate::picture::Picture;
use crate::theme::scaled;

/// How large the picture is drawn, in design pixels.
const SIDE: f32 = 56.;

/// What a save does to the picture.
#[derive(Clone)]
pub(super) enum PictureChange {
    /// Takes it away.
    Off,
    /// Gives this one, drawn as it would be uploaded.
    New(NewPicture, Option<Rc<Picture>>),
}

impl PictureChange {
    /// The picture the room has then.
    pub(super) fn picture(&self) -> Option<NewPicture> {
        match self {
            Self::Off => None,
            Self::New(picture, _) => Some(picture.clone()),
        }
    }
}

impl PartialEq for PictureChange {
    fn eq(&self, other: &Self) -> bool {
        self.picture() == other.picture()
    }
}

impl Eq for PictureChange {}

/// The value of the line for a snapshot.
pub(super) const fn value(change: Option<&PictureChange>, has: bool) -> &'static str {
    match (change, has) {
        (Some(PictureChange::New(..)), _) => "new",
        (Some(PictureChange::Off), _) | (None, false) => "none",
        (None, true) => "set",
    }
}

impl Workspace {
    /// `manage::SetPicture` in the focused Manage view: the file `path`
    /// names, or the one the platform's file dialog gives.
    pub(super) fn set_picture(
        &mut self,
        path: Option<String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((panel, ..)) = self.managed() else {
            return self.refuse("Refused: go to a room's Manage view first", cx);
        };
        let mut lines = self.manage_lines(panel).iter();
        let Some(line) = lines.position(|line| *line == Line::Picture) else {
            return self.refuse("Refused: the room is still being read", cx);
        };
        self.select_line(line, cx);
        self.choose_picture(path, window, cx);
    }

    /// Asks for a file for the selected line, which is the picture's.
    pub(super) fn choose_picture(
        &mut self,
        path: Option<String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((panel, _)) = self.editable_line(cx) else {
            return;
        };
        let Some(at) = self.manage.panel(panel).map(PanelState::at) else {
            return;
        };
        if let Some(path) = path {
            return self.clean_picture(panel, at, PathBuf::from(path), window, cx);
        }
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let path = match chosen.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                // Closed without a choice.
                Ok(Ok(None)) | Err(_) => None,
                Ok(Err(_no_dialog)) => {
                    let _said = this.in_place(cx, |this, _, cx| {
                        let why = "The system's file dialog did not open";
                        this.say(StatusLine::failed(why), cx);
                    });
                    None
                }
            };
            if let Some(path) = path {
                let _asked = this.in_place(cx, |this, window, cx| {
                    this.clean_picture(panel, at, path, window, cx);
                });
            }
        })
        .detach();
    }

    /// Has the account clean the file at `path`, and puts it among the
    /// changes of panel `panel`, which shows the room `at`.
    fn clean_picture(
        &mut self,
        panel: u64,
        at: (usize, RoomKey),
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let handle = self.accounts.get(at.0).filter(|model| !model.removed);
        let Some(handle) = handle.map(|model| std::sync::Arc::clone(&model.handle)) else {
            return self.refuse("Refused: the account is not connected", cx);
        };
        // The dialog may have been open for long.
        if self.manage.panel(panel).is_some_and(PanelState::is_saving) {
            return self.refuse("Refused: the changes are being saved", cx);
        }
        let Some(asked) = self.manage.cleans_picture(panel, at) else {
            return;
        };
        self.data_revision += 1;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let bytes = cx.background_spawn(async move { own_member::read(&path) });
            let cleaned = match bytes.await {
                None => Err("the file could not be read, or is too large".to_owned()),
                Some(bytes) => {
                    let (done, came) = tokio::sync::oneshot::channel();
                    let clean = ModerationCommand::CleanPicture { bytes, done };
                    // A stopped actor drops the answer.
                    let _stopped = handle.command(Command::Moderation(clean));
                    match came.await {
                        Ok(Ok(picture)) => Ok(picture),
                        Ok(Err(why)) => Err(why.to_string()),
                        Err(_gone) => Err("the account is not connected".to_owned()),
                    }
                }
            };
            let _put = this.in_place(cx, |this, _, cx| {
                this.picture_cleaned(asked, cleaned, cx);
            });
        })
        .detach();
    }

    /// The picture `asked` for came, or did not.
    pub(super) fn picture_cleaned(
        &mut self,
        asked: u64,
        cleaned: Result<NewPicture, String>,
        cx: &mut Context<'_, Self>,
    ) {
        let change = cleaned.map(|picture| {
            let drawn = picture
                .shown()
                .and_then(|made| RgbaImage::from_raw(made.width, made.height, made.rgba.clone()));
            let drawn = drawn.map(|pixels| Rc::new(Picture::new(pixels)));
            PictureChange::New(picture, drawn)
        });
        let change = change.map_err(|why| format!("No new picture: {why}"));
        self.data_revision += 1;
        cx.notify();
        match (self.manage.picture_came(asked), change) {
            (Wants::Panel(panel), Ok(change)) => {
                self.change(panel, EditKind::Picture, cx, |draft, _| {
                    draft.picture = Some(change);
                });
            }
            (Wants::Panel(_), Err(why)) => self.say(StatusLine::failed(why), cx),
            (Wants::Aside(state), change) => state.take_picture(change),
            (Wants::Nobody, _) => {}
        }
    }

    /// Takes the picture away, or a change of it back.
    pub(super) fn take_picture_off(&mut self, panel: u64, cx: &mut Context<'_, Self>) {
        let at = self.manage.panel(panel).map(PanelState::at);
        let has = at.and_then(|(account, room)| self.admin_of(account, room));
        let has = has.is_some_and(|admin| admin.picture);
        let change = self.manage.panel(panel).map(|state| &state.draft.picture);
        let change = match change {
            Some(None) if !has => return self.refuse("Refused: it has no picture", cx),
            Some(None) => Some(PictureChange::Off),
            _ => None,
        };
        self.change(panel, EditKind::Picture, cx, |draft, _| {
            draft.picture = change;
        });
    }

    /// The picture as it would be after a save, with its buttons where it can
    /// be changed.
    pub(super) fn render_picture(
        &self,
        p: u64,
        id: &str,
        state: &PanelState,
        admin: &RoomAdmin,
        (at, open): (usize, bool),
    ) -> Vec<AnyElement> {
        let (account, room) = state.at();
        let model = self.accounts.get(account);
        let entry = model.and_then(|model| Self::timeline_entry(model, room));
        let name = entry.map_or("", |entry| entry.name.as_str());
        let face = entry.map(|entry| entry.face);
        let change = state.draft.picture.as_ref();
        let drawn = face.map(|face| match change {
            None => self.room_face(account, room, face, name, SIDE),
            Some(PictureChange::Off) => self.room_tile(None, face, name, SIDE),
            Some(PictureChange::New(_, drawn)) => self.room_tile(drawn.clone(), face, name, SIDE),
        });
        let label = match value(change, admin.picture) {
            "new" => "The new picture",
            "set" => "The picture",
            _ => "No picture of its own",
        };
        let drawn = drawn.map(|face| {
            div()
                .id(SharedString::from(format!("{id}.shown")))
                .debug_selector(|| "manage-picture".to_owned())
                .role(Role::Image)
                .aria_label(label)
                .accessibility_id(format!("{id}.shown"))
                .flex_none()
                .child(face)
        });
        let choose = Box::new(actions::Choose { line: at, value: 0 });
        let off = Box::new(actions::Choose { line: at, value: 1 });
        let has = admin.picture || change.is_some();
        let off_label = if change.is_some() {
            "Undo"
        } else {
            "Take it off"
        };
        let buttons = open.then(|| {
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(scaled(6.))
                .child(self.text_button(
                    p,
                    format!("{id}.choose"),
                    "Choose a picture",
                    false,
                    choose,
                ))
                .children(
                    has.then(|| self.text_button(p, format!("{id}.off"), off_label, false, off)),
                )
        });
        let note = if state.cleaning.is_some() {
            Some("Getting the picture ready…")
        } else if admin.now.encrypted && change.is_some_and(|c| c.picture().is_some()) {
            Some("Unlike the messages, the picture is not encrypted.")
        } else if change.is_some_and(|c| c.picture().is_some_and(|new| new.moves())) {
            Some("It moves for everybody who sees it, though it stands still here.")
        } else if !admin.picture && change.is_none() {
            Some("It has no picture of its own.")
        } else {
            None
        };
        let note = note.map(|note| {
            div()
                .text_size(scaled(11.5))
                .text_color(self.tokens.text_muted)
                .child(note)
        });
        let row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(12.))
            .min_h(scaled(SIDE))
            .children(drawn)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(scaled(5.))
                    .children(buttons)
                    .children(note),
            );
        vec![row.into_any_element()]
    }
}
